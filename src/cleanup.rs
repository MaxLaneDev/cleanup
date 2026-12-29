mod authorization;
mod execution;
mod files;
mod preview;

pub use execution::{Operation, Outcome, Report, ResultItem, execute};
pub use files::File;
pub use preview::{categories, check_leftovers, disk_file, leftovers, uninstall};

use crate::system;
use std::{collections::BTreeSet, fs, io, io::Write, path::Path};

pub type Selection = BTreeSet<String>;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Trash,
    Delete,
}

#[derive(Clone)]
pub enum Target {
    File(File),
    Command(system::Command),
}

#[derive(Clone)]
pub struct Row {
    pub label: String,
    pub target: Target,
    pub checked: bool,
}

impl Row {
    pub fn path(&self) -> Option<&Path> {
        match &self.target {
            Target::File(f) => Some(&f.path),
            Target::Command(_) => None,
        }
    }

    pub fn bytes(&self) -> u64 {
        match &self.target {
            Target::File(f) => f.bytes,
            Target::Command(_) => 0,
        }
    }

    pub fn irreversible(&self, removal: Removal) -> bool {
        match &self.target {
            Target::File(f) => f.irreversible(removal),
            Target::Command(_) => true,
        }
    }
}

pub struct Category {
    pub id: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub risky: bool,
    pub unavailable: bool,
    pub bytes: u64,
    pub rows: Vec<Row>,
}

const PREFS: &str = "Library/Application Support/Cleanup/categories";

pub fn load(home: &Path) -> io::Result<Selection> {
    match fs::read_to_string(home.join(PREFS)) {
        Ok(data) => {
            let mut ids: Selection = data.lines().map(String::from).collect();
            // A saved launch or quit action never authorizes deletion.
            for id in [
                "start-docker",
                "quit-coresimulator",
                "quit-ios-simulator",
                "quit-simulator",
                "shutdown-simulators",
                "stop-drive-file-stream",
            ] {
                ids.remove(id);
            }
            for (legacy, replacements) in [
                (
                    "browser-caches",
                    &[
                        "safari-cache",
                        "firefox-cache",
                        "arc-cache",
                        "edge-cache",
                        "brave-cache",
                        "webkit-cache",
                    ][..],
                ),
                (
                    "js-package-caches",
                    &["npm-cache", "pnpm-cache", "yarn-cache", "bun-cache"],
                ),
                (
                    "python-tool-caches",
                    &["pip-cache", "uv-cache", "poetry-cache"],
                ),
                (
                    "compiler-caches",
                    &[
                        "pod-cache",
                        "swiftpm-cache",
                        "go-mod-cache",
                        "go-build-cache",
                        "cargo-cache",
                        "sccache-cache",
                        "zig-cache",
                    ],
                ),
                ("chat-app-caches", &["discord-cache"]),
            ] {
                if ids.remove(legacy) {
                    ids.extend(replacements.iter().copied().map(String::from));
                }
            }
            Ok(ids)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Selection::new()),
        Err(e) => Err(e),
    }
}

pub fn save(home: &Path, ids: &Selection) -> io::Result<()> {
    let path = home.join(PREFS);
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    for id in ids {
        writeln!(file, "{id}")?;
    }
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_survives_restart_and_can_be_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let ids = Selection::from(["logs".into(), "cache".into()]);
        save(home, &ids).unwrap();
        assert_eq!(load(home).unwrap(), ids);
        save(home, &Selection::new()).unwrap();
        assert!(load(home).unwrap().is_empty());
    }

    #[test]
    fn old_setup_actions_never_enable_destructive_cleanup() {
        let home = tempfile::tempdir().unwrap();
        let mut selected = Selection::from([
            "start-docker".into(),
            "quit-coresimulator".into(),
            "quit-ios-simulator".into(),
            "quit-simulator".into(),
            "shutdown-simulators".into(),
            "stop-drive-file-stream".into(),
        ]);
        save(home.path(), &selected).unwrap();
        assert!(load(home.path()).unwrap().is_empty());

        let cleanup = Selection::from([
            "docker-prune".into(),
            "erase-simulators".into(),
            "drivefs-cache".into(),
        ]);
        selected.extend(cleanup.iter().cloned());
        save(home.path(), &selected).unwrap();
        assert_eq!(load(home.path()).unwrap(), cleanup);
    }

    #[test]
    fn splitting_a_saved_preset_never_enables_new_browsers_or_commands() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let old = Selection::from([
            "browser-caches".into(),
            "js-package-caches".into(),
            "python-tool-caches".into(),
            "compiler-caches".into(),
            "chat-app-caches".into(),
            "user-logs".into(),
        ]);
        save(home, &old).unwrap();
        let mut selected = load(home).unwrap();
        for id in [
            "safari-cache",
            "firefox-cache",
            "arc-cache",
            "edge-cache",
            "brave-cache",
            "npm-cache",
            "pnpm-cache",
            "bun-cache",
            "yarn-cache",
            "pip-cache",
            "uv-cache",
            "poetry-cache",
            "pod-cache",
            "cargo-cache",
            "swiftpm-cache",
            "go-mod-cache",
            "discord-cache",
            "user-logs",
        ] {
            assert!(selected.contains(id), "{id}");
        }
        assert!(!selected.contains("yandex-cache"));
        assert!(!selected.contains("chrome-app-cache"));
        assert!(!selected.iter().any(|id| id.ends_with("-command")));
        selected.remove("pip-cache");
        selected.remove("pnpm-cache");
        selected.remove("safari-cache");
        save(home, &selected).unwrap();
        assert_eq!(load(home).unwrap(), selected);
    }
}
