use super::{Branch, Listing, Scan, Scanned, check_cancelled, events::Watch, finish_scan, measure};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak, atomic::AtomicBool};

#[derive(Default)]
pub struct History(VecDeque<Scope>);

struct Scope {
    identity: (u64, u64),
    watch: Watch,
    index: Index,
}

impl History {
    pub fn cached(&mut self, root: &Path) -> Option<Arc<Scan>> {
        let i = self.0.iter_mut().position(|scope| {
            let Ok(key) = root.strip_prefix(&scope.index.root) else {
                return false;
            };
            let store = scope.index.store.get_mut().unwrap();
            store.views.contains_key(key)
                || store
                    .entries
                    .get(key)
                    .is_some_and(|(_, b)| b.rows.is_some())
        })?;
        let mut scope = self.0.remove(i)?;
        if !scope.update() {
            return None;
        }
        let scan = scope.index.view(root);
        self.0.push_front(scope);
        scan
    }

    pub fn refresh(
        &mut self,
        root: &Path,
        listing: Listing,
        cancelled: &AtomicBool,
        parallel: bool,
    ) -> io::Result<Scanned> {
        check_cancelled(cancelled)?;
        let identity = (listing.device, listing.inode);
        let scope = self
            .0
            .iter()
            .position(|scope| root.starts_with(&scope.index.root))
            .and_then(|i| self.0.remove(i))
            .and_then(|mut scope| {
                let same_root = if scope.index.root == root {
                    scope.identity == identity
                } else {
                    stamp(&scope.index.root).is_some_and(|(dev, ino, _, _)| {
                        (dev, ino) == scope.identity && dev == listing.device
                    })
                };
                (same_root && scope.update()).then_some(scope)
            })
            .or_else(|| {
                Watch::start(root).map(|watch| Scope {
                    identity,
                    watch,
                    index: Index::new(root),
                })
            });
        let Some(scope) = scope else {
            return measure(listing, cancelled, parallel, None);
        };
        let result = measure(listing, cancelled, parallel, Some(&scope.index));
        self.0.truncate(3);
        self.0.push_front(scope);
        result
    }
}

impl Scope {
    fn update(&mut self) -> bool {
        let changes = self.watch.drain();
        if changes.lost {
            return false;
        }
        let store = self.index.store.get_mut().unwrap();
        store.views.retain(|_, (_, view)| view.strong_count() > 0);
        for path in changes.directories.iter().chain(&changes.removed) {
            for dir in path.ancestors() {
                store.remove(dir);
            }
        }
        if !changes.removed.is_empty() {
            let kept = |path: &Path| !path.ancestors().any(|p| changes.removed.contains(p));
            store.entries.retain(|path, _| kept(path));
            store.views.retain(|path, _| kept(path));
            store.rows = store.entries.values().map(|(_, branch)| cost(branch)).sum();
        }
        true
    }
}

// A fresh root listing supplies additions and deletions. The journal catches writes
// below an unchanged parent; the stamp also catches replacement at the same path.
type Stamp = (u64, u64, i64, i64);
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    meta.is_dir()
        .then(|| (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()))
}

fn cost(branch: &Branch) -> usize {
    1 + branch.rows.as_ref().map_or(0, Vec::len) + branch.largest.0.len() + branch.links.len()
}

const NESTED_ROWS: usize = 16_384;

#[derive(Default)]
struct Store {
    entries: HashMap<PathBuf, (Stamp, Branch)>,
    views: HashMap<PathBuf, (Stamp, Weak<Scan>)>,
    rows: usize,
    #[cfg(test)]
    reused: Vec<PathBuf>,
}

impl Store {
    fn remove(&mut self, path: &Path) {
        self.views.remove(path);
        if let Some((_, branch)) = self.entries.remove(path) {
            self.rows -= cost(&branch);
        }
    }
}

pub(super) struct Index {
    root: PathBuf,
    store: Mutex<Store>,
}

impl Index {
    fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            store: Mutex::default(),
        }
    }

    pub fn has_entries(&self) -> bool {
        !self.store.lock().unwrap().entries.is_empty()
    }

    pub fn has_room(&self) -> bool {
        self.store.lock().unwrap().rows < NESTED_ROWS
    }

    // The UI owns the snapshots. A journal entry must never keep an evicted view alive.
    pub fn remember(&self, path: &Path, scan: &Arc<Scan>) {
        if scan.skipped == 0
            && let Ok(key) = path.strip_prefix(&self.root)
            && let Some(id) = stamp(path)
        {
            self.store
                .lock()
                .unwrap()
                .views
                .insert(key.to_owned(), (id, Arc::downgrade(scan)));
        }
    }

    fn view(&mut self, path: &Path) -> Option<Arc<Scan>> {
        let key = path.strip_prefix(&self.root).ok()?;
        let store = self.store.get_mut().unwrap();
        if let Some((id, view)) = store.views.get(key)
            && let Some(scan) = view.upgrade()
        {
            return (stamp(path) == Some(*id)).then_some(scan);
        }

        // A deeper branch may have all rows but no prebuilt, sorted UI snapshot.
        let (id, branch) = store.entries.get(key)?;
        let rows = branch.rows.as_ref()?;
        if stamp(path) != Some(*id) {
            return None;
        }
        let mut largest = branch.largest.clone();
        for link in branch.links.values() {
            if let Some(file) = &link.file
                && largest.accepts(link.bytes, |worst| file.as_os_str() < worst)
            {
                largest.push(link.bytes, file.clone());
            }
        }
        let scan = Arc::new(finish_scan(rows.clone(), largest, 0));
        store
            .views
            .insert(key.to_owned(), (*id, Arc::downgrade(&scan)));
        Some(scan)
    }

    pub fn get(&self, path: &Path) -> Option<Branch> {
        let key = path.strip_prefix(&self.root).ok()?;
        let id = self.store.lock().unwrap().entries.get(key)?.0;
        let same = stamp(path) == Some(id);
        let mut store = self.store.lock().unwrap();
        if same {
            #[cfg(test)]
            store.reused.push(key.to_owned());
            return store.entries.get(key).map(|(_, branch)| branch.clone());
        }
        store.remove(key);
        None
    }

    pub fn save(&self, path: &Path, branch: &Branch, top: bool) {
        // External aliases can be written through another, unwatched directory.
        if branch.skipped != 0 || branch.links.values().any(|l| l.seen != l.expected) {
            return;
        }
        let Ok(key) = path.strip_prefix(&self.root) else {
            return;
        };
        let rows = cost(branch);
        let limit = if top { 32_768 } else { NESTED_ROWS };
        if self.store.lock().unwrap().rows + rows > limit {
            return;
        }
        let Some(id) = stamp(path) else { return };
        let mut store = self.store.lock().unwrap();
        if store.rows + rows <= limit {
            store.rows += rows;
            store.entries.insert(key.to_owned(), (id, branch.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::{list, scan};

    fn refresh(history: &mut History, root: &Path, parallel: bool) -> Arc<Scan> {
        let cancelled = AtomicBool::new(false);
        let listing = list(root, &cancelled).unwrap();
        let actual = history
            .refresh(root, listing, &cancelled, parallel)
            .unwrap()
            .current;
        assert_eq!(actual, scan(root).unwrap());
        actual
    }

    fn reused(history: &mut History) -> Vec<PathBuf> {
        std::mem::take(&mut history.0[0].index.store.get_mut().unwrap().reused)
    }

    #[test]
    fn descent_and_back_reuse_views_until_that_subtree_changes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let child = root.join("child");
        let deep = child.join("a/b/c");
        let sibling = root.join("sibling");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir(&sibling).unwrap();
        fs::write(sibling.join("keep"), [1; 8192]).unwrap();
        let file = deep.join("file");
        fs::write(&file, [1; 16384]).unwrap();
        fs::hard_link(&file, deep.join("alias")).unwrap();
        let mut history = History::default();
        let flag = AtomicBool::new(false);
        let result = history
            .refresh(root, list(root, &flag).unwrap(), &flag, true)
            .unwrap();
        for (path, view) in &result.children {
            assert!(Arc::ptr_eq(&history.cached(path).unwrap(), view));
        }
        for dir in [child.join("a"), child.join("a/b"), deep.clone()] {
            let cached = history.cached(&dir).unwrap();
            assert_eq!(cached, scan(&dir).unwrap());
            assert!(Arc::ptr_eq(&history.cached(&dir).unwrap(), &cached));
        }
        fs::write(&file, [2; 65536]).unwrap();
        assert!(history.cached(&child).is_none());
        assert!(history.cached(&deep).is_none());
        assert_eq!(history.cached(&sibling).unwrap(), scan(&sibling).unwrap());
        let child_view = refresh(&mut history, &child, false);
        assert_eq!(child_view.largest[0].bytes, 65536);
        fs::remove_dir_all(&child).unwrap();
        assert!(history.cached(&child).is_none());
    }

    #[test]
    fn cached_parent_is_invalidated_by_a_deep_edit_and_by_root_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("view");
        let leaf = root.join("group/edit");
        fs::create_dir_all(&leaf).unwrap();
        let file = leaf.join("file");
        fs::write(&file, [1; 4096]).unwrap();
        let mut history = History::default();
        let original = refresh(&mut history, &root, true);
        assert!(Arc::ptr_eq(&history.cached(&root).unwrap(), &original));
        fs::write(&file, [2; 16384]).unwrap();
        assert!(history.cached(&root).is_none());
        let updated = refresh(&mut history, &root, true);
        fs::rename(&root, temp.path().join("old")).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(history.cached(&root).is_none());
        assert_eq!(updated.largest[0].bytes, 16384);
    }

    #[test]
    fn deleted_directory_drops_from_totals_and_refills_the_largest_hundred() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let remove = root.join("remove");
        let keep = root.join("keep");
        fs::create_dir(&remove).unwrap();
        fs::create_dir(&keep).unwrap();
        for n in 0..105 {
            fs::write(keep.join(n.to_string()), [1; 4096]).unwrap();
        }
        fs::write(remove.join("big"), [1; 65536]).unwrap();
        let mut history = History::default();
        let initial = refresh(&mut history, root, true);
        assert!(initial.largest[0].path.starts_with(&remove));
        fs::remove_dir_all(&remove).unwrap();
        let current = refresh(&mut history, root, false);
        assert_eq!(current.items.len(), 1);
        assert_eq!(current.largest.len(), 100);
        assert!(
            current
                .largest
                .iter()
                .all(|item| item.path.starts_with(&keep))
        );
        assert_eq!(reused(&mut history), [Path::new("keep")]);
    }

    #[test]
    fn nested_writes_deletes_and_replacements_keep_unrelated_branches() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let leaf = root.join("group/edit/deep");
        let untouched = root.join("group/stable");
        fs::create_dir_all(&leaf).unwrap();
        fs::create_dir_all(&untouched).unwrap();
        fs::create_dir(root.join("other")).unwrap();
        let file = leaf.join("file");
        fs::write(&file, [1; 4096]).unwrap();
        fs::write(untouched.join("keep"), [2; 8192]).unwrap();
        let mut history = History::default();
        refresh(&mut history, root, false);
        fs::write(&file, [3; 65536]).unwrap();
        refresh(&mut history, root, true);
        let hits = reused(&mut history);
        assert!(hits.contains(&PathBuf::from("other")));
        assert!(hits.contains(&PathBuf::from("group/stable")));
        fs::remove_dir_all(&leaf).unwrap();
        refresh(&mut history, root, true);
        assert!(reused(&mut history).contains(&PathBuf::from("group/stable")));
        fs::create_dir(&leaf).unwrap();
        fs::write(leaf.join("replacement"), [4; 16384]).unwrap();
        refresh(&mut history, root, false);
        fs::rename(&leaf, root.join("moved")).unwrap();
        refresh(&mut history, root, true);
    }

    #[test]
    fn replacing_the_root_and_cancelling_a_refresh_cannot_reuse_old_totals() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("view");
        fs::create_dir_all(root.join("folder")).unwrap();
        fs::write(root.join("folder/old"), [1; 8192]).unwrap();
        let mut history = History::default();
        refresh(&mut history, &root, false);
        fs::rename(&root, temp.path().join("old-view")).unwrap();
        fs::create_dir_all(root.join("folder")).unwrap();
        fs::write(root.join("folder/new"), [2; 16384]).unwrap();
        let listing = list(&root, &AtomicBool::new(false)).unwrap();
        let result = history.refresh(&root, listing, &AtomicBool::new(true), true);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        let scan = refresh(&mut history, &root, true);
        assert_eq!(scan.largest[0].path, root.join("folder/new"));
    }

    #[test]
    fn reuse_with_internal_aliases_stops_at_unwatched_links() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("view");
        fs::create_dir_all(root.join("child")).unwrap();
        let file = root.join("child/file");
        fs::write(&file, [1; 8192]).unwrap();
        fs::hard_link(&file, root.join("alias")).unwrap();
        let mut history = History::default();
        let original = refresh(&mut history, &root, true);
        assert!(Arc::ptr_eq(&history.cached(&root).unwrap(), &original));
        assert!(history.cached(&root.join("child")).is_none());
        fs::write(root.join("alias"), [2; 16384]).unwrap();
        assert!(history.cached(&root).is_none());
        fs::hard_link(&file, temp.path().join("external")).unwrap();
        let mut other = History::default();
        let with_external = refresh(&mut other, &root, false);
        assert!(other.cached(&root).is_none());
        assert_eq!(with_external.largest[0].bytes, 16384);
    }

    #[test]
    fn deleting_one_hard_link_does_not_remove_the_surviving_allocation() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("file"), [1; 16384]).unwrap();
        fs::hard_link(a.join("file"), b.join("alias")).unwrap();
        let mut history = History::default();
        refresh(&mut history, root, true);
        fs::remove_dir_all(&a).unwrap();
        let current = refresh(&mut history, root, true);
        assert_eq!(current.largest[0].path, b.join("alias"));
    }
}
