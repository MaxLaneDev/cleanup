use super::{Removal, authorization};
use crate::i18n::tr;
use objc2_foundation::{NSFileManager, NSURL};
use std::{
    collections::HashSet,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    device: u64,
    inode: u64,
    changed: (i64, i64),
}

impl From<&fs::Metadata> for Stamp {
    fn from(m: &fs::Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
            changed: (m.ctime(), m.ctime_nsec()),
        }
    }
}

#[derive(Clone)]
pub struct File {
    pub path: PathBuf,
    pub bytes: u64,
    stamp: Stamp,
    from_trash: bool,
}

pub(super) fn checked_metadata(path: &Path) -> io::Result<fs::Metadata> {
    if !path.is_absolute() || path.parent().is_none() || path.canonicalize()? != path {
        return Err(io::Error::other(tr("Unsafe path or link")));
    }
    let m = path.symlink_metadata()?;
    if !m.is_file() && !m.is_dir() {
        return Err(io::Error::other(tr("Not a file or folder")));
    }
    Ok(m)
}

fn measure(
    path: &Path,
    m: &fs::Metadata,
    seen: &mut HashSet<u64>,
    mut needs_admin: Option<&mut bool>,
) -> io::Result<u64> {
    if !m.is_dir() && m.nlink() > 1 && !seen.insert(m.ino()) {
        return Ok(0);
    }
    let mut bytes = m.blocks() * 512;
    if m.is_dir() {
        let mut entries = fs::read_dir(path)?.peekable();
        if let Some(needed) = needs_admin.as_deref_mut()
            && !*needed
            && entries.peek().is_some()
        {
            *needed = authorization::needs_write_access(path)?;
        }
        for entry in entries {
            let entry = entry?;
            let child = entry.metadata()?;
            if child.dev() != m.dev() {
                return Err(io::Error::other(tr(
                    "Another volume is mounted inside this folder",
                )));
            }
            bytes += measure(&entry.path(), &child, seen, needs_admin.as_deref_mut())?;
        }
    }
    Ok(bytes)
}

pub(super) fn in_trash(home: &Path, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent == home.join(".Trash") {
        return true;
    }
    let Ok(volume) = parent.strip_prefix("/Volumes") else {
        return false;
    };
    let mut parts = volume.iter();
    parts.next().is_some()
        && parts.next() == Some(".Trashes".as_ref())
        && home
            .metadata()
            .is_ok_and(|m| parts.next() == Some(m.uid().to_string().as_ref()))
        && parts.next().is_none()
}

impl File {
    pub(super) fn inspect(path: PathBuf, from_trash: bool) -> io::Result<Self> {
        let meta = checked_metadata(&path)?;
        let bytes = measure(&path, &meta, &mut HashSet::new(), None)?;
        Ok(Self::from_metadata(path, &meta, bytes, from_trash))
    }

    pub(super) fn inspect_regular(path: PathBuf) -> io::Result<Self> {
        let meta = checked_metadata(&path)?;
        if !meta.is_file() {
            return Err(io::Error::other(tr("Choose a regular file")));
        }
        Ok(Self::from_metadata(path, &meta, meta.blocks() * 512, false))
    }

    fn from_metadata(path: PathBuf, meta: &fs::Metadata, bytes: u64, from_trash: bool) -> Self {
        Self {
            path,
            bytes,
            stamp: meta.into(),
            from_trash,
        }
    }

    pub(super) fn irreversible(&self, removal: Removal) -> bool {
        self.from_trash || removal == Removal::Delete
    }

    // A hard-link removal changes the other link's stamp; equal Trash names
    // may compete for the same destination.
    pub(super) fn conflicts_with(&self, other: &Self, removal: Removal) -> bool {
        self.path.starts_with(&other.path)
            || other.path.starts_with(&self.path)
            || (self.stamp.device, self.stamp.inode) == (other.stamp.device, other.stamp.inode)
            || (removal == Removal::Trash
                && (self.from_trash != other.from_trash
                    || self
                        .path
                        .file_name()
                        .unwrap()
                        .eq_ignore_ascii_case(other.path.file_name().unwrap())))
    }

    fn validate(&self, home: &Path) -> io::Result<fs::Metadata> {
        let meta = checked_metadata(&self.path)?;
        if self.stamp != Stamp::from(&meta)
            || home.starts_with(&self.path)
            || (self.from_trash && !in_trash(home, &self.path))
        {
            return Err(io::Error::other(tr(
                "The item has changed or is protected. Scan again.",
            )));
        }
        Ok(meta)
    }

    pub(super) fn prepare(
        &self,
        home: &Path,
        removal: Removal,
        denied: bool,
    ) -> io::Result<Option<authorization::Action>> {
        let path = self.path.as_path();
        let meta = self.validate(home)?;
        let trash = !self.irreversible(removal);
        let mut needs_admin = denied || authorization::needs_write_access(path.parent().unwrap())?;
        // Never start removing a bundle if a protected subtree needs approval first.
        if !trash
            && measure(path, &meta, &mut HashSet::new(), Some(&mut needs_admin))? != self.bytes
        {
            return Err(io::Error::other(tr("The size has changed. Scan again.")));
        }
        if needs_admin {
            return authorization::Action::file(home, path, &self.validate(home)?, trash).map(Some);
        }
        Ok(None)
    }

    pub(super) fn apply(
        &self,
        home: &Path,
        removal: Removal,
        after_prompt: bool,
    ) -> io::Result<()> {
        let path = self.path.as_path();
        let meta = self.validate(home)?;
        if !self.irreversible(removal) {
            let url = NSURL::from_file_path(path)
                .filter(|url| url.to_file_path().as_deref() == Some(path))
                .ok_or_else(|| io::Error::other(tr("macOS can't represent this path")))?;
            return NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&url, None)
                .map_err(|error| {
                    let kind = if authorization::permission_denied(&error) {
                        io::ErrorKind::PermissionDenied
                    } else {
                        io::ErrorKind::Other
                    };
                    io::Error::new(kind, error.to_string())
                });
        }

        if meta.is_dir() {
            if after_prompt && measure(path, &meta, &mut HashSet::new(), None)? != self.bytes {
                return Err(io::Error::other(tr(
                    "The contents have changed. Scan again.",
                )));
            }
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn permanent_deletion_rejects_changed_directory_contents() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let folder = home.join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("data"), b"").unwrap();
        let inspected = File::inspect(folder.clone(), false).unwrap();
        fs::write(folder.join("data"), [1; 8192]).unwrap();
        assert!(inspected.prepare(&home, Removal::Delete, false).is_err());
        assert!(folder.join("data").exists());
    }

    #[test]
    fn refuses_swapped_files_and_parent_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let path = home.join(".Trash/file");
        fs::create_dir(home.join(".Trash")).unwrap();
        fs::write(&path, b"old").unwrap();
        let old = File::inspect(path.clone(), true).unwrap();
        fs::rename(&path, home.join("moved")).unwrap();
        fs::write(&path, b"new").unwrap();
        assert!(old.prepare(&home, Removal::Delete, false).is_err());
        let replacement = File::inspect(path.clone(), true).unwrap();
        fs::rename(home.join(".Trash"), home.join("protected")).unwrap();
        symlink(home.join("protected"), home.join(".Trash")).unwrap();
        assert!(replacement.prepare(&home, Removal::Trash, false).is_err());
        assert_eq!(fs::read(path).unwrap(), b"new");
    }
}
