use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, hash_map::Entry as HashEntry};
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirEntry, Metadata, ReadDir};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(target_os = "macos")]
mod bulk;

pub mod cache;
mod events;
mod history;
pub use history::History;

const LARGEST_COUNT: usize = 100;
use crate::parallel::LIMIT as BRANCH_BATCH;
const CHILD_COUNT: usize = 6;
const INDEX_DEPTH: usize = 3;
// Bound recursive Rayon joins, not the depth of the iterative directory walk.
const FORK_DEPTH: usize = 16;
// Include in-flight branches in the row budget, not just finished snapshots.
const CHILD_ROWS: usize =
    (16_000 - (CHILD_COUNT + BRANCH_BATCH) * LARGEST_COUNT) / (CHILD_COUNT + BRANCH_BATCH);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub bytes: u64,
    pub is_dir: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Scan {
    pub items: Vec<Item>,
    pub largest: Vec<Item>,
    pub skipped: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Scanned {
    pub current: Arc<Scan>,
    pub children: Vec<(PathBuf, Arc<Scan>)>,
}

#[cfg(test)]
pub fn scan(root: &Path) -> io::Result<Arc<Scan>> {
    scan_while(root, &AtomicBool::new(false), false).map(|scan| scan.current)
}

#[cfg(test)]
pub fn scan_while(root: &Path, cancelled: &AtomicBool, parallel: bool) -> io::Result<Scanned> {
    measure(list(root, cancelled)?, cancelled, parallel, None)
}

pub type Progress = HashMap<PathBuf, AtomicU64>;

pub struct Listing {
    root: PathBuf,
    device: u64,
    inode: u64,
    entries: Vec<(PathBuf, Usage)>,
    skipped: usize,
    progress: Option<Arc<Progress>>,
}

impl Listing {
    pub fn track(&mut self) -> Arc<Progress> {
        let counts = Arc::new(
            self.entries
                .iter()
                .filter(|(_, usage)| usage.is_dir)
                .map(|(path, _)| (path.clone(), AtomicU64::new(0)))
                .collect::<Progress>(),
        );
        self.progress = Some(counts.clone());
        counts
    }
    pub fn preview(&self) -> Option<Scan> {
        if self.entries.len() > 32_768 || !self.entries.iter().any(|(_, usage)| usage.is_dir) {
            return None;
        }
        let mut items = self
            .entries
            .iter()
            .map(|(path, usage)| Item {
                path: path.clone(),
                bytes: if usage.is_dir || usage.hardlink.is_some() {
                    0
                } else {
                    usage.bytes
                },
                is_dir: usage.is_dir,
            })
            .collect::<Vec<_>>();
        items.sort_unstable_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.path.cmp(&b.path)));
        Some(Scan {
            items,
            largest: Vec::new(),
            skipped: self.skipped,
        })
    }
}

pub fn list(root: &Path, cancelled: &AtomicBool) -> io::Result<Listing> {
    check_cancelled(cancelled)?;
    let root: PathBuf = root.components().collect();
    let metadata = fs::symlink_metadata(&root)?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "scan root is not a directory",
        ));
    }
    let mut dir = Directory::open(&root)?;
    let device = metadata.dev();
    let mut skipped = 0;
    let mut entries = Vec::new();
    while let Some(entry) = dir.next() {
        check_cancelled(cancelled)?;
        if let Some((entry, usage)) = inspect(entry, device, &mut skipped) {
            entries.push((entry.path(), usage));
        }
    }
    Ok(Listing {
        root,
        device,
        inode: metadata.ino(),
        entries,
        skipped,
        progress: None,
    })
}

/// Measures allocated blocks, counting a hard-linked inode only at its first encounter.
/// Shared APFS clone blocks are not deduplicated. `skipped` counts traversal errors,
/// not deliberately excluded mount points. Returns `Interrupted` on cancellation.
fn measure(
    listing: Listing,
    cancelled: &AtomicBool,
    parallel: bool,
    index: Option<&history::Index>,
) -> io::Result<Scanned> {
    let scanner = Scanner {
        device: listing.device,
        cancelled,
        pool: if parallel {
            crate::parallel::pool()
        } else {
            None
        },
        index,
        cached: index.is_some_and(history::Index::has_entries),
        progress: listing.progress.as_deref(),
        counter: None,
    };
    let mut walk = Walk {
        items: Vec::with_capacity(listing.entries.len()),
        skipped: listing.skipped,
        ..Walk::default()
    };
    let mut pending = Vec::new();
    for (path, usage) in listing.entries {
        check_cancelled(cancelled)?;
        if usage.is_dir {
            pending.push((path, usage.bytes));
            if pending.len() == BRANCH_BATCH {
                walk.flush(&mut pending, &scanner)?;
            }
        } else {
            // An ordinary root file can't change the attribution of a pending branch.
            if usage.hardlink.is_some() {
                walk.flush(&mut pending, &scanner)?;
            }
            let bytes = if usage
                .hardlink
                .is_none_or(|(inode, expected)| walk.first_link(inode, expected, 1))
            {
                if usage.is_file
                    && walk
                        .largest
                        .accepts(usage.bytes, |worst| path.as_os_str() < worst)
                {
                    walk.largest.push(usage.bytes, path.clone());
                }
                usage.bytes
            } else {
                0
            };
            walk.items.push(Item {
                path,
                bytes,
                is_dir: false,
            });
        }
    }

    walk.flush(&mut pending, &scanner)?;
    let current = Arc::new(finish_scan(walk.items, walk.largest, walk.skipped));
    let children: Vec<_> = walk
        .children
        .into_iter()
        .map(|(_, path, scan)| (path, Arc::new(scan)))
        .collect();
    check_cancelled(cancelled)?;
    if let Some(index) = index {
        if walk.links.values().all(|&remaining| remaining == 0) {
            index.remember(&listing.root, &current);
        }
        for (path, scan) in &children {
            index.remember(path, scan);
        }
    }
    Ok(Scanned { current, children })
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Usage {
    device: u64,
    hardlink: Option<(u64, u64)>,
    bytes: u64,
    is_dir: bool,
    is_file: bool,
}

impl From<Metadata> for Usage {
    fn from(metadata: Metadata) -> Self {
        let is_dir = metadata.is_dir();
        Self {
            device: metadata.dev(),
            hardlink: (!is_dir && metadata.nlink() > 1).then(|| (metadata.ino(), metadata.nlink())),
            bytes: metadata.blocks().saturating_mul(512),
            is_dir,
            is_file: metadata.is_file(),
        }
    }
}

enum Entry<'a> {
    Std(DirEntry),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Named(&'a Path, &'a OsStr),
}

impl Entry<'_> {
    fn path(&self) -> PathBuf {
        match self {
            Self::Std(entry) => entry.path(),
            Self::Named(parent, name) => parent.join(name),
        }
    }

    // Compare the same bytes as the heap, without allocating parent.join(name) for ties.
    fn is_before(&self, path: &OsStr) -> bool {
        match self {
            Self::Std(entry) => entry.path().as_os_str() < path,
            Self::Named(parent, name) => {
                let parent = parent.as_os_str().as_encoded_bytes();
                let path = path.as_encoded_bytes();
                match path.strip_prefix(parent) {
                    None => parent < path,
                    Some([b'/', rest @ ..]) => name.as_encoded_bytes() < rest,
                    Some(rest) => b"/".as_slice() < rest,
                }
            }
        }
    }
}

enum Directory {
    Std(ReadDir),
    #[cfg(target_os = "macos")]
    Bulk(PathBuf, bulk::Bulk),
}

impl Directory {
    fn open(path: &Path) -> io::Result<Self> {
        #[cfg(target_os = "macos")]
        if let Some(dir) = bulk::Bulk::open(path)? {
            return Ok(Self::Bulk(path.into(), dir));
        }
        fs::read_dir(path).map(Self::Std)
    }

    fn next(&mut self) -> Option<io::Result<(Entry<'_>, Usage)>> {
        match self {
            Self::Std(dir) => dir.next().map(|entry| {
                let entry = entry?;
                let usage = entry.metadata()?.into();
                Ok((Entry::Std(entry), usage))
            }),
            #[cfg(target_os = "macos")]
            Self::Bulk(path, dir) => dir.next().transpose().map(|entry| {
                let (name, usage) = entry?;
                let entry = Entry::Named(path, name);
                let usage = match usage {
                    Some(usage) => usage,
                    None => fs::symlink_metadata(entry.path())?.into(),
                };
                Ok((entry, usage))
            }),
        }
    }
}

fn inspect<'a>(
    entry: io::Result<(Entry<'a>, Usage)>,
    device: u64,
    skipped: &mut usize,
) -> Option<(Entry<'a>, Usage)> {
    match entry {
        Ok((entry, usage)) if usage.device == device => Some((entry, usage)),
        Ok(_) => None,
        Err(_) => {
            *skipped += 1;
            None
        }
    }
}

fn open_dir(path: &Path, skipped: &mut usize) -> Option<Directory> {
    match Directory::open(path) {
        Ok(dir) => Some(dir),
        Err(_) => {
            *skipped += 1;
            None
        }
    }
}

#[derive(Clone, Default)]
struct Largest(BinaryHeap<(Reverse<u64>, OsString)>);

impl Largest {
    fn accepts(&self, bytes: u64, before: impl FnOnce(&OsStr) -> bool) -> bool {
        self.0.len() < LARGEST_COUNT
            || self.0.peek().is_some_and(|(Reverse(worst), path)| {
                bytes > *worst || (bytes == *worst && before(path))
            })
    }

    fn push(&mut self, bytes: u64, path: impl Into<OsString>) {
        let rank = (Reverse(bytes), path.into());
        if self.0.len() < LARGEST_COUNT {
            self.0.push(rank);
        } else {
            *self.0.peek_mut().unwrap() = rank;
        }
    }

    fn add(&mut self, bytes: u64, path: impl AsRef<OsStr> + Into<OsString>) {
        if self.accepts(bytes, |worst| path.as_ref() < worst) {
            self.push(bytes, path);
        }
    }
}

fn finish_scan(mut items: Vec<Item>, largest: Largest, skipped: usize) -> Scan {
    items.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    let largest = largest
        .0
        .into_sorted_vec()
        .into_iter()
        .map(|(Reverse(bytes), path)| Item {
            path: path.into(),
            bytes,
            is_dir: false,
        })
        .collect();
    Scan {
        items,
        largest,
        skipped,
    }
}

#[derive(Clone)]
struct Link {
    bytes: u64,
    expected: u64,
    seen: u64,
    file: Option<PathBuf>,
}

#[derive(Clone, Default)]
struct Branch {
    // Defer all hard-linked bytes/files until branches are merged in encounter order.
    bytes: u64,
    links: HashMap<u64, Link>,
    largest: Largest,
    rows: Option<Vec<Item>>,
    skipped: usize,
}

impl Branch {
    fn account(&mut self, usage: Usage, entry: &Entry<'_>) -> u64 {
        if let Some((inode, expected)) = usage.hardlink {
            match self.links.entry(inode) {
                HashEntry::Vacant(slot) => {
                    slot.insert(Link {
                        bytes: usage.bytes,
                        expected,
                        seen: 1,
                        file: (usage.is_file
                            && self
                                .largest
                                .accepts(usage.bytes, |worst| entry.is_before(worst)))
                        .then(|| entry.path()),
                    });
                }
                HashEntry::Occupied(mut slot) => {
                    slot.get_mut().seen += 1;
                    return 0;
                }
            }
        } else {
            self.bytes = self.bytes.saturating_add(usage.bytes);
            if usage.is_file
                && self
                    .largest
                    .accepts(usage.bytes, |worst| entry.is_before(worst))
            {
                self.largest.push(usage.bytes, entry.path());
            }
        }
        usage.bytes
    }

    fn row(&mut self, path: PathBuf, bytes: u64, is_dir: bool) {
        if let Some(rows) = &mut self.rows {
            if rows.len() == CHILD_ROWS {
                self.rows = None;
            } else {
                rows.push(Item {
                    path,
                    bytes,
                    is_dir,
                });
            }
        }
    }

    fn merge_dirs(
        &mut self,
        pending: &mut Vec<(PathBuf, u64)>,
        scanner: &Scanner<'_>,
        depth: usize,
    ) -> io::Result<()> {
        let parts = scanner.batch(pending, depth + 1)?;
        // Merge in directory order, even when a later alias finished first.
        for ((path, own), part) in pending.drain(..).zip(parts) {
            self.bytes = self.bytes.saturating_add(part.bytes);
            self.skipped += part.skipped;
            let mut bytes = own.saturating_add(part.bytes);
            for (inode, link) in part.links {
                check_cancelled(scanner.cancelled)?;
                match self.links.entry(inode) {
                    HashEntry::Vacant(slot) => {
                        bytes = bytes.saturating_add(link.bytes);
                        slot.insert(link);
                    }
                    HashEntry::Occupied(mut slot) => slot.get_mut().seen += link.seen,
                }
            }
            for (Reverse(size), file) in part.largest.0 {
                self.largest.add(size, file);
            }
            self.row(path, bytes, true);
        }
        Ok(())
    }
}

struct Scanner<'a> {
    device: u64,
    cancelled: &'a AtomicBool,
    pool: Option<&'a rayon::ThreadPool>,
    index: Option<&'a history::Index>,
    cached: bool,
    progress: Option<&'a Progress>,
    counter: Option<&'a AtomicU64>,
}

impl Scanner<'_> {
    fn batch(&self, pending: &[(PathBuf, u64)], depth: usize) -> io::Result<Vec<Branch>> {
        let index = self.index.filter(|_| depth <= INDEX_DEPTH);
        let scan = |(path, _): &(PathBuf, u64)| {
            check_cancelled(self.cancelled)?;
            if self.cached
                && let Some(index) = index
                && let Some(branch) = index.get(path)
            {
                if let Some(counter) = self.counter {
                    counter.fetch_add(branch.bytes, Ordering::Relaxed);
                }
                return Ok(branch);
            }
            let rows = depth == 0 || index.is_some_and(history::Index::has_room);
            let scanner = Self {
                counter: self.counter.or_else(|| self.progress?.get(path)),
                progress: None,
                ..*self
            };
            let branch = scanner.scan_branch(path, depth, rows)?;
            if let Some(index) = index {
                index.save(path, &branch, depth == 0);
            }
            Ok(branch)
        };
        if self.pool.is_some() && pending.len() > 1 {
            pending.par_iter().map(scan).collect()
        } else {
            pending.iter().map(scan).collect()
        }
    }

    fn scan_branch(&self, path: &Path, depth: usize, rows: bool) -> io::Result<Branch> {
        let mut branch = Branch::default();
        let Some(entries) = open_dir(path, &mut branch.skipped) else {
            return Ok(branch);
        };
        branch.rows = rows.then(Vec::new);
        // Keep separate totals for the index. Below it, offer siblings to idle workers
        // whenever the local queue empties, including inside a single heavy subtree.
        let split = rows || (depth < INDEX_DEPTH && (self.pool.is_some() || self.index.is_some()));
        let pool = self.pool.filter(|_| depth < FORK_DEPTH);
        let mut pending: Vec<(PathBuf, u64)> = Vec::new();
        let mut dirs = vec![entries];
        let mut unreported = 0u64;
        while let Some(dir) = dirs.last_mut() {
            check_cancelled(self.cancelled)?;
            let next = dir.next();
            // Batch counter writes, but publish even inside a single large directory.
            if unreported > 0 && (next.is_none() || unreported >= 16 * 1024 * 1024) {
                if let Some(counter) = self.counter {
                    counter.fetch_add(unreported, Ordering::Relaxed);
                }
                unreported = 0;
            }
            let Some(entry) = next else {
                dirs.pop();
                if !split && pending.len() == 1 {
                    let (path, _) = pending.pop().unwrap();
                    dirs.extend(open_dir(&path, &mut branch.skipped));
                } else if !pending.is_empty() {
                    branch.merge_dirs(&mut pending, self, depth)?;
                }
                continue;
            };
            let Some((entry, usage)) = inspect(entry, self.device, &mut branch.skipped) else {
                continue;
            };
            if usage.hardlink.is_some() && !pending.is_empty() {
                branch.merge_dirs(&mut pending, self, depth)?;
            }
            let bytes = branch.account(usage, &entry);
            if usage.hardlink.is_none() {
                unreported = unreported.saturating_add(bytes);
            }
            if usage.is_dir {
                let path = entry.path();
                if split
                    || !pending.is_empty()
                    || pool.is_some_and(|p| p.current_thread_has_pending_tasks() == Some(false))
                {
                    pending.push((path, bytes));
                    if pending.len() == BRANCH_BATCH * 4 {
                        branch.merge_dirs(&mut pending, self, depth)?;
                    }
                } else {
                    dirs.extend(open_dir(&path, &mut branch.skipped));
                }
            } else if branch.rows.is_some() {
                branch.row(entry.path(), bytes, false);
            }
        }
        Ok(branch)
    }
}

#[derive(Default)]
struct Walk {
    links: HashMap<u64, u64>,
    largest: Largest,
    items: Vec<Item>,
    children: Vec<(u64, PathBuf, Scan)>,
    skipped: usize,
}

impl Walk {
    // A view is reusable only when every alias is covered by the same event stream.
    fn first_link(&mut self, inode: u64, expected: u64, seen: u64) -> bool {
        let (remaining, first) = match self.links.entry(inode) {
            HashEntry::Vacant(slot) => (slot.insert(expected), true),
            HashEntry::Occupied(slot) => (slot.into_mut(), false),
        };
        *remaining = remaining.checked_sub(seen).unwrap_or(u64::MAX);
        first
    }

    fn flush(
        &mut self,
        pending: &mut Vec<(PathBuf, u64)>,
        scanner: &Scanner<'_>,
    ) -> io::Result<()> {
        if pending.is_empty() {
            return Ok(());
        }
        let branches = if let Some(pool) = scanner.pool {
            pool.install(|| scanner.batch(pending, 0))
        } else {
            scanner.batch(pending, 0)
        }?;
        for ((path, bytes), branch) in pending.drain(..).zip(branches) {
            self.merge(path, bytes, branch, scanner)?;
        }
        Ok(())
    }

    fn merge(
        &mut self,
        path: PathBuf,
        own_bytes: u64,
        Branch {
            bytes,
            links,
            mut largest,
            rows,
            skipped,
        }: Branch,
        scanner: &Scanner<'_>,
    ) -> io::Result<()> {
        let cancelled = scanner.cancelled;
        check_cancelled(cancelled)?;
        let mut bytes = own_bytes.saturating_add(bytes);
        let mut rows = rows.filter(|rows| !rows.is_empty());
        // A child snapshot is independent only when all aliases were found inside it.
        if rows.is_some() {
            for (inode, link) in &links {
                check_cancelled(cancelled)?;
                if link.seen != link.expected || self.links.contains_key(inode) {
                    rows = None;
                    break;
                }
            }
        }
        for (inode, link) in links {
            check_cancelled(cancelled)?;
            if self.first_link(inode, link.expected, link.seen) {
                bytes = bytes.saturating_add(link.bytes);
                if let Some(file) = link.file {
                    if rows.is_some() {
                        largest.add(link.bytes, file);
                    } else {
                        self.largest.add(link.bytes, file);
                    }
                }
            }
        }
        self.skipped += skipped;
        let index = self
            .children
            .partition_point(|(other_bytes, other_path, _)| {
                (Reverse(*other_bytes), other_path) < (Reverse(bytes), &path)
            });
        if let Some(rows) = rows.filter(|_| index < CHILD_COUNT) {
            for (Reverse(bytes), path) in &largest.0 {
                if self
                    .largest
                    .accepts(*bytes, |worst| path.as_os_str() < worst)
                {
                    self.largest.push(*bytes, path.clone());
                }
            }
            if self.children.len() == CHILD_COUNT {
                self.children.pop();
            }
            self.children.insert(
                index,
                (bytes, path.clone(), finish_scan(rows, largest, skipped)),
            );
        } else {
            for (Reverse(bytes), path) in largest.0 {
                self.largest.add(bytes, path);
            }
        }
        // Only the ordered merge can attribute hard links shared by sibling folders.
        if let Some(counter) = scanner.progress.and_then(|progress| progress.get(&path)) {
            counter.store(bytes, Ordering::Relaxed);
        }
        self.items.push(Item {
            path,
            bytes,
            is_dir: true,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn allocated(path: &Path) -> u64 {
        fs::symlink_metadata(path).unwrap().blocks() * 512
    }

    #[test]
    fn scans_hidden_files_and_deduplicates_hard_links_without_following_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = root.path();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        let hidden = sub.join(".hidden");
        fs::write(&hidden, [1; 8192]).unwrap();
        let original = sub.join("original");
        fs::write(&original, [2; 4096]).unwrap();
        fs::hard_link(&original, root.join("alias")).unwrap();
        let sparse = root.join("sparse");
        fs::File::create(&sparse)
            .unwrap()
            .set_len(64 * 1024 * 1024)
            .unwrap();
        fs::write(outside.path().join("ignored"), [1; 4096]).unwrap();
        let link = root.join("link");
        symlink(outside.path(), &link).unwrap();
        symlink(root, sub.join("loop")).unwrap();

        let result = scan(root).unwrap();
        assert_eq!(
            result,
            scan_while(root, &AtomicBool::new(false), true)
                .unwrap()
                .current
        );
        assert_eq!(result.skipped, 0);
        assert_eq!(result.items.len(), 4);
        assert!(
            result
                .items
                .windows(2)
                .all(|pair| pair[0].bytes >= pair[1].bytes)
        );
        assert!(
            result
                .items
                .iter()
                .any(|item| item.path == link && !item.is_dir)
        );
        assert_eq!(
            result.items.iter().map(|item| item.bytes).sum::<u64>(),
            allocated(&hidden)
                + allocated(&original)
                + allocated(&sparse)
                + allocated(&sub)
                + allocated(&link)
                + allocated(&sub.join("loop"))
        );
        assert_eq!(result.largest.len(), 3);
        assert!(result.largest.iter().any(|item| item.path == hidden));
        let inode = result
            .largest
            .iter()
            .find(|item| item.path != sparse && item.path != hidden)
            .unwrap();
        assert!(inode.path == original || inode.path == root.join("alias"));
        assert_eq!(inode.bytes, allocated(&original));
        assert_eq!(
            scan(&link.join(".")).err().unwrap().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn preview_lists_unmeasured_directories_before_descent_and_can_be_cancelled() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let file = temp.path().join("file");
        fs::write(&file, [1; 8192]).unwrap();
        let cancelled = AtomicBool::new(false);
        let listing = list(temp.path(), &cancelled).unwrap();
        let preview = listing.preview().unwrap();
        assert_eq!(preview.items[0].path, folder);
        assert!(preview.items[0].is_dir);
        assert_eq!(preview.items[1].bytes, allocated(&file));
        fs::write(folder.join("new"), [1; 16384]).unwrap();
        let measured = measure(listing, &cancelled, true, None).unwrap();
        assert_eq!(measured.current.largest[0].path, folder.join("new"));
        let listing = list(temp.path(), &cancelled).unwrap();
        cancelled.store(true, Ordering::Relaxed);
        assert_eq!(
            measure(listing, &cancelled, true, None).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn live_totals_match_ordered_hard_link_attribution_in_both_modes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for name in ["a/deep", "b", "c/empty"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::write(root.join("a/deep/data"), [1; 8192]).unwrap();
        fs::write(root.join("b/only"), [2; 4096]).unwrap();
        fs::hard_link(root.join("a/deep/data"), root.join("b/alias")).unwrap();
        let expected = scan(root).unwrap();
        let flag = AtomicBool::new(false);
        for parallel in [false, true] {
            let mut listing = list(root, &flag).unwrap();
            let counts = listing.track();
            let result = measure(listing, &flag, parallel, None).unwrap();
            assert_eq!(result.current, expected);
            for item in &expected.items {
                assert_eq!(counts[&item.path].load(Ordering::Relaxed), item.bytes);
            }
        }
    }

    #[test]
    fn cancelled_scan_returns_interrupted_before_opening_the_root() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        let cancelled = AtomicBool::new(true);
        for parallel in [false, true] {
            assert_eq!(
                scan_while(&missing, &cancelled, parallel)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::Interrupted
            );
        }
    }

    #[test]
    fn cancellable_scan_accounts_for_a_dangling_symlink_without_reporting_an_error() {
        let root = tempfile::tempdir().unwrap();
        let link = root.path().join("dangling");
        symlink(root.path().join("missing"), &link).unwrap();

        let result = scan_while(root.path(), &AtomicBool::new(false), true)
            .unwrap()
            .current;
        let [item] = result.items.as_slice() else {
            panic!("expected a single symlink");
        };
        assert_eq!(item.path, link);
        assert_eq!(item.bytes, allocated(&link));
        assert!(!item.is_dir);
        assert!(result.largest.is_empty());
        assert_eq!(result.skipped, 0);
    }

    #[test]
    fn keeps_only_the_largest_hundred_regular_files() {
        let root = tempfile::tempdir().unwrap();
        let files = (0..103)
            .map(|i| root.path().join(format!("{i:03}")))
            .collect::<Vec<_>>();
        for path in files.iter().rev() {
            fs::File::create(path).unwrap();
        }
        let sub = root.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let big = sub.join("big");
        fs::write(&big, [1; 8192]).unwrap();
        let result = scan(root.path()).unwrap();
        assert_eq!(result.largest.len(), 100);
        assert_eq!(result.largest[0].path, big);
        assert!(
            result.largest[1..]
                .iter()
                .map(|item| &item.path)
                .eq(&files[..99])
        );
    }

    #[test]
    fn tied_sizes_rank_sibling_paths_the_same_with_and_without_lookahead() {
        let temp = tempfile::tempdir().unwrap();
        let top = temp.path().join("top");
        let mut files = Vec::new();
        for name in ["a0", "a", "a.ext", "a/sub"] {
            let path = top.join(name);
            fs::create_dir_all(&path).unwrap();
            for index in 0..40 {
                let file = path.join(format!("{index:02}"));
                fs::File::create(&file).unwrap();
                files.push(file.into_os_string());
            }
        }
        files.sort();
        let result = scan_while(temp.path(), &AtomicBool::new(false), true).unwrap();
        assert_eq!(result.children[0].1, scan(&top).unwrap());
        assert!(
            result
                .current
                .largest
                .iter()
                .map(|file| file.path.as_os_str())
                .eq(files.iter().take(100).map(|file| file.as_os_str()))
        );
    }

    #[test]
    fn parallel_walk_matches_serial_attribution_and_independent_child_maps() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let left = root.join("left");
        let right = root.join("right");
        let useful = root.join("useful");
        let deep = useful.join("deep");
        let small = root.join("small");
        for path in [&left, &right, &useful, &deep, &small] {
            fs::create_dir(path).unwrap();
        }
        let cross = left.join("cross");
        let alias = right.join("alias");
        fs::write(&cross, [1; 32768]).unwrap();
        fs::hard_link(&cross, &alias).unwrap();
        let inside = deep.join("inside");
        fs::write(&inside, [2; 8192]).unwrap();
        fs::hard_link(&inside, useful.join("local-alias")).unwrap();
        symlink(root, useful.join("loop")).unwrap();
        fs::File::create(small.join("leaf")).unwrap();
        for i in 0..103 {
            fs::File::create(deep.join(format!("{i:03}"))).unwrap();
        }

        let mut entries = Directory::open(root).unwrap();
        let first = loop {
            let path = entries.next().unwrap().unwrap().0.path();
            if path == left || path == right {
                break path;
            }
        };
        let cancelled = AtomicBool::new(false);
        let serial = scan_while(root, &cancelled, false).unwrap();
        assert_eq!(serial, scan_while(root, &cancelled, true).unwrap());
        assert_eq!(serial.current.skipped, 0);
        for (dir, link) in [(&left, &cross), (&right, &alias)] {
            let item = serial
                .current
                .items
                .iter()
                .find(|item| &item.path == dir)
                .unwrap();
            assert_eq!(
                item.bytes,
                allocated(dir) + if dir == &first { allocated(link) } else { 0 }
            );
        }
        let cross_files = serial
            .current
            .largest
            .iter()
            .filter(|item| item.path == cross || item.path == alias)
            .map(|item| &item.path)
            .collect::<Vec<_>>();
        assert_eq!(cross_files, [if first == left { &cross } else { &alias }]);
        assert_eq!(serial.children.len(), 2);
        for (path, child) in &serial.children {
            assert!(path == &useful || path == &small);
            assert_eq!(*child, scan(path).unwrap());
        }
        let child = &serial
            .children
            .iter()
            .find(|(path, _)| path == &useful)
            .unwrap()
            .1;
        assert_eq!(child.largest.len(), 100);
        assert_eq!(child.skipped, 0);
        assert!(
            child
                .items
                .iter()
                .any(|item| item.path == useful.join("loop") && !item.is_dir)
        );
    }

    #[test]
    fn nested_parallel_scan_keeps_link_ownership_and_the_child_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let top = temp.path().join("top");
        let nested = top.join("a/b/c/d/e");
        let mut first = None::<PathBuf>;
        for n in 0..BRANCH_BATCH * 2 + 1 {
            let path = nested.join(format!("{n}/nested/leaf"));
            fs::create_dir_all(&path).unwrap();
            let link = path.join("link");
            if let Some(original) = &first {
                fs::hard_link(original, &link).unwrap();
            } else {
                fs::write(&link, [1; 8192]).unwrap();
                first = Some(link);
            }
            fs::write(path.join("unique"), [1; 4096]).unwrap();
        }
        fs::hard_link(first.unwrap(), top.join("alias")).unwrap();
        let cancelled = AtomicBool::new(false);
        let result = scan_while(temp.path(), &cancelled, true).unwrap();
        assert_eq!(result, scan_while(temp.path(), &cancelled, false).unwrap());
        assert_eq!(result.children[0].1, scan(&top).unwrap());
        assert_eq!(result.current.largest.len(), BRANCH_BATCH * 2 + 2);
    }

    #[test]
    fn lookahead_retains_the_best_complete_directories_within_its_limits() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let overflow = root.join("wide");
        fs::create_dir(&overflow).unwrap();
        for i in 0..=CHILD_ROWS {
            fs::File::create(overflow.join(i.to_string())).unwrap();
        }
        for i in 0..CHILD_COUNT + 1 {
            let dir = root.join(i.to_string());
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("leaf"), vec![1; (i + 1) * 4096]).unwrap();
        }
        let cancelled = AtomicBool::new(false);
        let result = scan_while(root, &cancelled, true).unwrap();
        assert_eq!(result, scan_while(root, &cancelled, false).unwrap());
        let expected = result
            .current
            .items
            .iter()
            .filter(|item| item.path != overflow)
            .take(CHILD_COUNT)
            .map(|item| &item.path);
        assert!(result.children.iter().map(|(path, _)| path).eq(expected));
        assert_eq!(result.children.len(), CHILD_COUNT);
        for (path, child) in result.children {
            assert_eq!(child, scan(&path).unwrap());
        }
    }

    #[test]
    fn foreign_devices_are_excluded_without_counting_as_traversal_errors() {
        let mut skipped = 0;
        let usage = Usage {
            device: 2,
            hardlink: None,
            bytes: 4096,
            is_dir: true,
            is_file: false,
        };
        let mount = Entry::Named(Path::new("/"), OsStr::new("other-device"));
        assert!(inspect(Ok((mount, usage)), 1, &mut skipped).is_none());
        assert!(inspect(Err(io::ErrorKind::PermissionDenied.into()), 1, &mut skipped).is_none());
        assert_eq!(skipped, 1);
    }
}
