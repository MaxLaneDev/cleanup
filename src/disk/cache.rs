use super::{Item, LARGEST_COUNT, Scan};
use std::ffi::{CStr, OsStr};
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Relaxed},
};
use std::time::{Duration, SystemTime};

const MAGIC: [u8; 8] = *b"CLNDMAP\0";
const VERSION: [u8; 2] = 1u16.to_le_bytes();
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 32_768;
const MAX_PATH: usize = 4096;
const HEADER_BYTES: u64 = 8 + 2 + 2 + 8 + 8;
const COUNTS_BYTES: u64 = 4 + 4 + 8;
const ITEM_BYTES: u64 = 2 + 1 + 8;
const DIR_FLAGS: i32 = libc::O_DIRECTORY | libc::O_NOFOLLOW;
const SLOTS: [&CStr; 8] = [
    c"snapshot-0",
    c"snapshot-1",
    c"snapshot-2",
    c"snapshot-3",
    c"snapshot-4",
    c"snapshot-5",
    c"snapshot-6",
    c"snapshot-7",
];
const PENDING: [&CStr; 8] = [
    c".pending-0",
    c".pending-1",
    c".pending-2",
    c".pending-3",
    c".pending-4",
    c".pending-5",
    c".pending-6",
    c".pending-7",
];

type Identity = (u64, u64);

pub fn load(home: &Path, root: &Path) -> Option<Scan> {
    let (path, id) = identify(root)?;
    let dir = cache_dir(home, false).ok()?;
    let mut scratch = [0; MAX_PATH];
    for name in SLOTS {
        let Ok((mut reader, metadata)) = slot(&dir, name) else {
            continue;
        };
        if metadata.len() > MAX_BYTES
            || !fresh(metadata.modified().ok(), SystemTime::now())
            || header(&mut reader, &mut scratch, path) != Some(id)
        {
            continue;
        }
        let len = metadata
            .len()
            .checked_sub(HEADER_BYTES + path.len() as u64)?;
        let scan = decode(&mut reader, len, root, &mut scratch)?;
        return (identify(root)?.1 == id).then_some(scan);
    }
    None
}

pub fn save(home: &Path, root: &Path, scan: &Scan, cancelled: &AtomicBool) {
    if cancelled.load(Acquire) || scan.items.len() > MAX_ITEMS || scan.largest.len() > LARGEST_COUNT
    {
        return;
    }
    let Some((path, id)) = identify(root) else {
        return;
    };
    let Ok(dir) = cache_dir(home, true) else {
        return;
    };
    // A clear that wins the lock after cancellation must not be followed by this save.
    if !lock(&dir) || cancelled.load(Acquire) {
        return;
    }
    let Some(target) = save_slot(&dir, path) else {
        return;
    };
    let Some((pending, file)) = staging(&dir) else {
        return;
    };
    let mut writer = BufWriter::new(file);
    let written = encode(&mut writer, path, id, scan, cancelled).is_ok() && writer.flush().is_ok();
    // Do not retry buffered I/O on drop after cancellation or a failed write.
    drop(writer.into_parts());
    if !written || identify(root).map(|(_, current)| current) != Some(id) || cancelled.load(Acquire)
        // SAFETY: both names are relative to the live cache directory descriptor.
        || unsafe { libc::renameat(dir.as_raw_fd(), pending.as_ptr(), dir.as_raw_fd(), target.as_ptr()) } != 0
    {
        unlink(&dir, pending);
    }
}

pub fn clear(home: &Path) {
    let Ok(dir) = cache_dir(home, false) else {
        return;
    };
    if !lock(&dir) {
        return;
    }
    for name in SLOTS.into_iter().chain(PENDING) {
        if slot(&dir, name).is_ok() {
            unlink(&dir, name);
        }
    }
}

fn identify(root: &Path) -> Option<(&[u8], Identity)> {
    let path = root.as_os_str().as_bytes();
    let relative = path.strip_prefix(b"/")?;
    if path.len() > MAX_PATH || (!relative.is_empty() && !valid_relative(relative, false)) {
        return None;
    }
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(DIR_FLAGS)
        .open(root)
        .ok()?;
    // SAFETY: the live directory fd anchors the search-permission check.
    if unsafe { libc::faccessat(dir.as_raw_fd(), c".".as_ptr(), libc::X_OK, libc::AT_EACCESS) } != 0
    {
        return None;
    }
    let metadata = dir.metadata().ok()?;
    Some((path, (metadata.dev(), metadata.ino())))
}

fn private(metadata: &Metadata) -> bool {
    // SAFETY: geteuid has no preconditions.
    metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o077 == 0
}

fn cache_dir(home: &Path, create: bool) -> io::Result<File> {
    // Anchor each lookup so a symlink or a renamed parent cannot redirect the cache write.
    let mut dir = OpenOptions::new()
        .read(true)
        .custom_flags(DIR_FLAGS)
        .open(home)?;
    for name in [c"Library", c"Caches", c"Cleanup", c"DiskMap"] {
        dir = match open_at(&dir, name, DIR_FLAGS) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                // SAFETY: the name is a single component and dir is open.
                if unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::AlreadyExists {
                        return Err(error);
                    }
                }
                open_at(&dir, name, DIR_FLAGS)?
            }
            opened => opened?,
        };
    }
    if !private(&dir.metadata()?) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(dir)
}

fn open_at(dir: &File, name: &CStr, flags: i32) -> io::Result<File> {
    // SAFETY: dir remains open and name is NUL-terminated. Supply mode for O_CREAT.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600 as libc::c_int,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned a new owned descriptor.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn lock(dir: &File) -> bool {
    loop {
        // SAFETY: the live directory descriptor releases the cross-process lock on drop.
        if unsafe { libc::flock(dir.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return true;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}

fn unlink(dir: &File, name: &CStr) {
    // SAFETY: dir remains open and unlinkat does not follow the leaf.
    unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) };
}

fn slot(dir: &File, name: &CStr) -> io::Result<(BufReader<File>, Metadata)> {
    let file = open_at(dir, name, libc::O_RDONLY | libc::O_NONBLOCK)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || !private(&metadata) || metadata.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut reader = BufReader::new(file);
    let mut magic = [0; MAGIC.len()];
    reader.read_exact(&mut magic)?;
    if magic != MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((reader, metadata))
}

fn staging(dir: &File) -> Option<(&'static CStr, File)> {
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL;
    for name in PENDING {
        let file = match open_at(dir, name, flags) {
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists && slot(dir, name).is_ok() =>
            {
                unlink(dir, name);
                open_at(dir, name, flags)
            }
            result => result,
        };
        if let Ok(mut file) = file {
            // Mark it before buffering so a crashed writer's staging file can be reclaimed.
            if file.write_all(&MAGIC).is_ok() {
                return Some((name, file));
            }
            unlink(dir, name);
            return None;
        }
    }
    None
}

fn save_slot(dir: &File, path: &[u8]) -> Option<&'static CStr> {
    let mut empty = None;
    let mut oldest = None;
    let mut scratch = [0; MAX_PATH];
    for name in SLOTS {
        match slot(dir, name) {
            Ok((mut reader, metadata)) => {
                if header(&mut reader, &mut scratch, path).is_some() {
                    return Some(name);
                }
                let modified = metadata.modified().ok();
                if oldest.is_none_or(|(time, _)| modified < time) {
                    oldest = Some((modified, name));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                empty.get_or_insert(name);
            }
            Err(_) => {}
        }
    }
    empty.or_else(|| oldest.map(|(_, name)| name))
}

fn fresh(modified: Option<SystemTime>, now: SystemTime) -> bool {
    modified
        .and_then(|time| now.duration_since(time).ok())
        .is_some_and(|age| age <= MAX_AGE)
}

fn header(reader: &mut impl Read, scratch: &mut [u8; MAX_PATH], path: &[u8]) -> Option<Identity> {
    if read_bytes::<2>(reader)? != VERSION
        || u16::from_le_bytes(read_bytes(reader)?) as usize != path.len()
    {
        return None;
    }
    let id = (
        u64::from_le_bytes(read_bytes(reader)?),
        u64::from_le_bytes(read_bytes(reader)?),
    );
    let stored = &mut scratch[..path.len()];
    reader.read_exact(stored).ok()?;
    (&*stored == path).then_some(id)
}

fn read_bytes<const N: usize>(reader: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn valid_relative(path: &[u8], direct: bool) -> bool {
    (!direct || !path.contains(&b'/'))
        && path
            .split(|&byte| byte == b'/')
            .all(|part| !part.is_empty() && part != b"." && part != b".." && !part.contains(&0))
}

fn decode(
    reader: &mut impl Read,
    mut left: u64,
    root: &Path,
    scratch: &mut [u8; MAX_PATH],
) -> Option<Scan> {
    left = left.checked_sub(COUNTS_BYTES)?;
    let items = u32::from_le_bytes(read_bytes(reader)?) as usize;
    let largest = u32::from_le_bytes(read_bytes(reader)?) as usize;
    let skipped = usize::try_from(u64::from_le_bytes(read_bytes(reader)?)).ok()?;
    if items > MAX_ITEMS
        || largest > LARGEST_COUNT
        || (items + largest) as u64 * (ITEM_BYTES + 1) > left
    {
        return None;
    }
    let items = read_items(reader, &mut left, root, scratch, items, true)?;
    let largest = read_items(reader, &mut left, root, scratch, largest, false)?;
    (left == 0 && reader.read(&mut scratch[..1]).ok()? == 0).then_some(Scan {
        items,
        largest,
        skipped,
    })
}

fn read_items(
    reader: &mut impl Read,
    left: &mut u64,
    root: &Path,
    scratch: &mut [u8; MAX_PATH],
    count: usize,
    direct: bool,
) -> Option<Vec<Item>> {
    let mut items = Vec::new();
    let mut last = u64::MAX;
    let mut total = 0u64;
    for _ in 0..count {
        let len = u16::from_le_bytes(read_bytes(reader)?) as usize;
        *left = left.checked_sub(ITEM_BYTES + len as u64)?;
        let flags = read_bytes::<1>(reader)?[0];
        let bytes = u64::from_le_bytes(read_bytes(reader)?);
        if flags > u8::from(direct) || bytes > last {
            return None;
        }
        if direct {
            total = total.checked_add(bytes)?;
        }
        last = bytes;
        let path = scratch.get_mut(..len)?;
        reader.read_exact(path).ok()?;
        if !valid_relative(path, direct) {
            return None;
        }
        items.push(Item {
            path: root.join(OsStr::from_bytes(path)),
            bytes,
            is_dir: flags != 0,
        });
    }
    Some(items)
}

fn encode(
    writer: &mut impl Write,
    path: &[u8],
    (dev, ino): Identity,
    scan: &Scan,
    cancelled: &AtomicBool,
) -> io::Result<()> {
    writer.write_all(&VERSION)?;
    writer.write_all(&(path.len() as u16).to_le_bytes())?;
    writer.write_all(&dev.to_le_bytes())?;
    writer.write_all(&ino.to_le_bytes())?;
    writer.write_all(path)?;
    writer.write_all(&(scan.items.len() as u32).to_le_bytes())?;
    writer.write_all(&(scan.largest.len() as u32).to_le_bytes())?;
    writer.write_all(&(scan.skipped as u64).to_le_bytes())?;
    let mut left = MAX_BYTES - HEADER_BYTES - path.len() as u64 - COUNTS_BYTES;
    for (items, direct) in [(&scan.items, true), (&scan.largest, false)] {
        for item in items {
            if cancelled.load(Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let rel = item
                .path
                .as_os_str()
                .as_bytes()
                .strip_prefix(path)
                .and_then(|tail| {
                    if path == b"/" {
                        Some(tail)
                    } else {
                        tail.strip_prefix(b"/")
                    }
                })
                .filter(|tail| tail.len() <= MAX_PATH && valid_relative(tail, direct))
                .ok_or(io::ErrorKind::InvalidData)?;
            left = left
                .checked_sub(ITEM_BYTES + rel.len() as u64)
                .ok_or(io::ErrorKind::InvalidData)?;
            writer.write_all(&(rel.len() as u16).to_le_bytes())?;
            writer.write_all(&[u8::from(item.is_dir)])?;
            writer.write_all(&item.bytes.to_le_bytes())?;
            writer.write_all(rel)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, FileTimes};
    use std::os::unix::fs::symlink;

    fn root(home: &Path) -> std::path::PathBuf {
        let root = home.join("scanned");
        fs::create_dir(&root).unwrap();
        root
    }

    fn snapshot(root: &Path) -> Scan {
        let child = root.join(OsStr::from_bytes(b"non-utf8-\xff"));
        Scan {
            items: vec![Item {
                path: child.clone(),
                bytes: 42,
                is_dir: true,
            }],
            largest: vec![Item {
                path: child.join("large"),
                bytes: 30,
                is_dir: false,
            }],
            skipped: 3,
        }
    }

    fn destination(home: &Path) -> std::path::PathBuf {
        home.join("Library/Caches/Cleanup/DiskMap/snapshot-0")
    }

    #[test]
    fn roundtrips_paths_sizes_and_skips_and_rejects_another_spelling() {
        let home = tempfile::tempdir().unwrap();
        let root = root(home.path());
        let scan = snapshot(&root);
        save(home.path(), &root, &scan, &AtomicBool::new(false));
        let loaded = load(home.path(), &root).unwrap();
        assert_eq!(loaded.skipped, 3);
        assert_eq!(loaded.items[0].path, scan.items[0].path);
        assert_eq!(loaded.items[0].bytes, 42);
        assert!(loaded.items[0].is_dir);
        assert_eq!(loaded.largest[0].path, scan.largest[0].path);
        assert_eq!(loaded.largest[0].bytes, 30);
        assert!(!loaded.largest[0].is_dir);
        let alias = home.path().join("alias");
        symlink(home.path(), &alias).unwrap();
        assert!(load(home.path(), &alias.join("scanned")).is_none());
    }

    #[test]
    fn a_replaced_root_and_an_expired_snapshot_are_misses() {
        let home = tempfile::tempdir().unwrap();
        let root = root(home.path());
        let scan = snapshot(&root);
        let live = AtomicBool::new(false);
        save(home.path(), &root, &scan, &live);
        fs::rename(&root, home.path().join("old-root")).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(load(home.path(), &root).is_none());
        save(home.path(), &root, &scan, &live);
        File::open(destination(home.path()))
            .unwrap()
            .set_times(
                FileTimes::new()
                    .set_modified(SystemTime::now() - MAX_AGE - Duration::from_secs(60)),
            )
            .unwrap();
        assert!(load(home.path(), &root).is_none());
    }

    #[test]
    fn rejects_traversal_absolute_paths_nested_direct_entries_and_excess_counts() {
        let home = tempfile::tempdir().unwrap();
        let root = root(home.path());
        let scan = snapshot(&root);
        let (path, id) = identify(&root).unwrap();
        let mut valid = MAGIC.to_vec();
        let live = AtomicBool::new(false);
        save(home.path(), &root, &scan, &live);
        encode(&mut valid, path, id, &scan, &live).unwrap();
        let counts = HEADER_BYTES as usize + path.len();
        let item = counts + COUNTS_BYTES as usize;
        let destination = destination(home.path());
        for invalid in [b"../x", b"/abs", b"a/bb"] {
            let mut data = valid[..item + ITEM_BYTES as usize].to_vec();
            data[item..item + 2].copy_from_slice(&(invalid.len() as u16).to_le_bytes());
            data.extend(invalid);
            data.extend(&valid[item + ITEM_BYTES as usize + b"non-utf8-\xff".len()..]);
            fs::write(&destination, data).unwrap();
            assert!(load(home.path(), &root).is_none());
        }
        valid[counts..counts + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        fs::write(&destination, valid).unwrap();
        assert!(load(home.path(), &root).is_none());
        OpenOptions::new()
            .write(true)
            .open(destination)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(load(home.path(), &root).is_none());
    }

    #[test]
    fn keeps_only_the_most_recent_folders() {
        let home = tempfile::tempdir().unwrap();
        let live = AtomicBool::new(false);
        let mut roots = Vec::new();
        let now = SystemTime::now();
        for index in 0..=SLOTS.len() {
            let root = home.path().join(index.to_string());
            fs::create_dir(&root).unwrap();
            save(home.path(), &root, &snapshot(&root), &live);
            roots.push(root);
            if index < SLOTS.len() {
                let name = OsStr::from_bytes(SLOTS[index].to_bytes());
                let file = File::open(destination(home.path()).with_file_name(name)).unwrap();
                file.set_times(
                    FileTimes::new()
                        .set_modified(now - Duration::from_secs((SLOTS.len() - index) as u64)),
                )
                .unwrap();
            }
        }
        assert!(load(home.path(), &roots[0]).is_none());
        assert!(
            roots[1..]
                .iter()
                .all(|root| load(home.path(), root).is_some())
        );
    }

    #[test]
    fn does_not_follow_a_symlink_in_the_cache_directory_path() {
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = root(home.path());
        let live = AtomicBool::new(false);
        let mut scan = snapshot(&root);
        save(outside.path(), &root, &scan, &live);
        fs::create_dir(home.path().join("Library")).unwrap();
        symlink(
            outside.path().join("Library/Caches"),
            home.path().join("Library/Caches"),
        )
        .unwrap();
        assert!(load(home.path(), &root).is_none());
        scan.skipped = 99;
        save(home.path(), &root, &scan, &live);
        clear(home.path());
        assert_eq!(load(outside.path(), &root).unwrap().skipped, 3);
    }

    #[test]
    fn cancellation_keeps_the_old_snapshot_and_clear_leaves_foreign_entries() {
        let home = tempfile::tempdir().unwrap();
        let root = root(home.path());
        let mut scan = snapshot(&root);
        save(home.path(), &root, &scan, &AtomicBool::new(false));
        scan.skipped = 99;
        save(home.path(), &root, &scan, &AtomicBool::new(true));
        assert_eq!(load(home.path(), &root).unwrap().skipped, 3);

        let dir = destination(home.path());
        let foreign = home.path().join("foreign");
        let link = dir.with_file_name("snapshot-1");
        let arbitrary = dir.with_file_name("snapshot-2");
        fs::write(&foreign, b"leave me").unwrap();
        symlink(&foreign, &link).unwrap();
        fs::write(&arbitrary, b"leave me too").unwrap();
        clear(home.path());
        assert!(load(home.path(), &root).is_none());
        assert_eq!(fs::read_link(link).unwrap(), foreign);
        assert_eq!(fs::read(&foreign).unwrap(), b"leave me");
        assert_eq!(fs::read(arbitrary).unwrap(), b"leave me too");
    }
}
