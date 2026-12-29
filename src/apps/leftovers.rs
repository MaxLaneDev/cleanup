use super::*;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;
use std::collections::{HashMap, HashSet};
use std::io;

// A plain folder name is not evidence that it once belonged to an application.
fn key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn app_id(id: &str) -> bool {
    let Some((domain, rest)) = id.split_once('.') else {
        return false;
    };
    rest.contains('.')
        && removable_id(id)
        && domain.bytes().all(|c| c.is_ascii_alphabetic())
        && !["group", "system", "apple"]
            .iter()
            .any(|d| domain.eq_ignore_ascii_case(d))
        && !id.to_ascii_lowercase().starts_with("com.tinyspeck.slack")
}

#[derive(Default)]
struct Owners {
    names: HashSet<String>,
    ids: HashSet<String>,
}

impl Owners {
    fn add(&mut self, root: &Path) {
        visit_apps(root, |path| {
            if let Some(name) = bundle_stem(&path) {
                self.names.insert(key(name));
            }
            let Some(info) = bundle_info(&path) else {
                return;
            };
            for field in ["CFBundleName", "CFBundleDisplayName", "CFBundleExecutable"] {
                if let Some(name) = string(&info, field) {
                    self.names.insert(key(name));
                }
            }
            if let Some(id) = string(&info, "CFBundleIdentifier") {
                self.ids.insert(id.to_ascii_lowercase());
            }
        });
    }

    fn protects(&self, id: &str) -> bool {
        let id = id.to_ascii_lowercase();
        // Helpers use sub-identifiers. Vendor directories can be shared by several apps.
        self.ids.iter().any(|known| {
            known == &id
                || known.strip_prefix(&id).is_some_and(|s| s.starts_with('.'))
                || id.strip_prefix(known).is_some_and(|s| s.starts_with('.'))
        })
    }
}

pub fn find(home: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    objc2::rc::autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        find_under(home, Path::new("/"), |id| {
            workspace
                .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))
                .is_some()
        })
    })
}

pub(crate) fn find_under(
    home: &Path,
    system: &Path,
    registered: impl Fn(&str) -> bool,
) -> io::Result<Vec<(PathBuf, String)>> {
    let mut owners = Owners::default();
    for root in [
        home.join("Applications"),
        system.join("Applications"),
        system.join("System/Applications"),
    ] {
        owners.add(&root);
    }
    let libraries = [home.join("Library"), system.join("Library")];
    let mut names = HashMap::new();
    for library in &libraries {
        for (dir, suffix) in [
            ("Preferences", ".plist"),
            ("Saved Application State", ".savedState"),
            ("HTTPStorages", ""),
        ] {
            let root = library.join(dir);
            if !real_dir(&root) {
                continue;
            }
            for entry in entries(&root) {
                let filename = entry.file_name();
                let Some(id) = filename
                    .to_str()
                    .and_then(|n| n.strip_suffix(suffix))
                    .filter(|id| app_id(id))
                else {
                    continue;
                };
                let name = key(id.rsplit('.').next().unwrap());
                if name.len() < 3 {
                    continue;
                }
                names
                    .entry(name)
                    .and_modify(|previous: &mut String| {
                        if !previous.eq_ignore_ascii_case(id) {
                            previous.clear();
                        }
                    })
                    .or_insert_with(|| id.to_owned());
            }
        }
    }
    let mut found = Vec::new();
    for library in &libraries {
        let root = library.join("Application Support");
        if !root.try_exists()? || !real_dir(&root) {
            continue;
        }
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let filename = entry.file_name();
            let Some(name) = filename.to_str().filter(|name| valid_name(name)) else {
                continue;
            };
            let alias = key(name);
            if owners.names.contains(&alias)
                || matches!(
                    alias.as_str(),
                    "cleanup"
                        | "slack"
                        | "apple"
                        | "google"
                        | "microsoft"
                        | "adobe"
                        | "mozilla"
                        | "crashreporter"
                        | "mobilesync"
                )
                || is_app(Path::new(name))
            {
                continue;
            }
            let id = if app_id(name) {
                name
            } else if let Some(trace) = names.get(&alias).filter(|n| !n.is_empty()) {
                trace.as_str()
            } else {
                continue;
            };
            if owners.protects(id)
                || registered(id)
                || libraries.iter().any(|library| {
                    ["LaunchAgents", "LaunchDaemons"]
                        .iter()
                        .any(|dir| library.join(dir).join(format!("{id}.plist")).exists())
                })
            {
                continue;
            }
            found.push((entry.path(), id.to_owned()));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn matches_only_unambiguous_unowned_support_folders_in_both_libraries() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("Home");
        let user = home.join("Library/Application Support");
        let shared = root.join("Library/Application Support");
        for name in [
            "net.example.old",
            "net.example.live",
            "net.example.live.agent",
            "org.external.app",
            "org.service.worker",
            "ShortName",
            "Personal",
            "Cleanup",
            "com.apple.any",
            "local.cleanup.desktop",
            "Ambiguous",
            "Slack",
            "com.tinyspeck.slackmacgap",
        ] {
            fs::create_dir_all(user.join(name)).unwrap();
        }
        fs::create_dir_all(shared.join("Gone App")).unwrap();
        fs::create_dir_all(home.join("Library/Preferences")).unwrap();
        for id in [
            "org.example.gone-app",
            "org.first.ambiguous",
            "org.second.ambiguous",
            "org.example.shortname",
            "org.test.slack",
        ] {
            fs::write(home.join(format!("Library/Preferences/{id}.plist")), b"").unwrap();
        }
        fs::create_dir_all(root.join("Library/LaunchDaemons")).unwrap();
        fs::write(
            root.join("Library/LaunchDaemons/org.service.worker.plist"),
            b"",
        )
        .unwrap();
        symlink(user.join("Personal"), user.join("net.example.link")).unwrap();
        let bundle = root.join("Applications/Utilities/Renamed.app/Contents");
        fs::create_dir_all(&bundle).unwrap();
        let mut info = Dictionary::new();
        info.insert(
            "CFBundleIdentifier".into(),
            Value::String("net.example.live".into()),
        );
        info.insert("CFBundleName".into(), Value::String("ShortName".into()));
        Value::Dictionary(info)
            .to_file_binary(bundle.join("Info.plist"))
            .unwrap();
        let found = find_under(&home, &root, |id| id == "org.external.app").unwrap();
        assert_eq!(
            found,
            [
                (user.join("net.example.old"), "net.example.old".into()),
                (shared.join("Gone App"), "org.example.gone-app".into())
            ]
        );
    }
}
