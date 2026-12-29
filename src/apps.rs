use std::fs::{self, File, ReadDir};
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use plist::{Dictionary, Value};

pub mod leftovers;

#[derive(Clone, Debug)]
pub struct AppInfo {
    pub name: String,
    pub bundle_id: String,
    pub path: PathBuf,
}

pub fn installed(home: &Path) -> Vec<AppInfo> {
    let mut apps = Vec::new();
    collect_apps(Path::new("/Applications"), &mut apps);
    if is_home(home) {
        collect_apps(&home.join("Applications"), &mut apps);
    }
    apps.sort_unstable_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
    apps.dedup_by(|a, b| a.path == b.path);
    apps
}

fn collect_apps(root: &Path, apps: &mut Vec<AppInfo>) {
    visit_apps(root, |path| {
        let Some(info) = bundle_info(&path) else {
            return;
        };
        let Some(id) = string(&info, "CFBundleIdentifier").filter(|id| removable_id(id)) else {
            return;
        };
        if string(&info, "CFBundlePackageType").is_some_and(|kind| kind != "APPL") {
            return;
        }
        let name = string(&info, "CFBundleDisplayName")
            .filter(|name| valid_name(name))
            .or_else(|| string(&info, "CFBundleName").filter(|name| valid_name(name)))
            .or_else(|| bundle_stem(&path))
            .unwrap_or(id)
            .to_owned();
        apps.push(AppInfo {
            name,
            bundle_id: id.to_owned(),
            path,
        });
    });
}

fn visit_apps(root: &Path, mut visit: impl FnMut(PathBuf)) {
    if !real_dir(root) {
        return;
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in entries(&dir) {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            if !is_app(&path) {
                if !matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("appex" | "bundle" | "framework" | "kext" | "plugin" | "prefPane")
                ) {
                    pending.push(path);
                }
                continue;
            }
            visit(path);
        }
    }
}

pub fn related(home: &Path, app: &AppInfo) -> Vec<PathBuf> {
    related_under(home, Path::new("/Library"), app, signed_groups)
}

fn related_under(
    home: &Path,
    system_library: &Path,
    app: &AppInfo,
    groups_for: impl FnOnce(&Path) -> Vec<String>,
) -> Vec<PathBuf> {
    let id = app.bundle_id.as_str();
    if !removable_id(id) || !is_app(&app.path) {
        return Vec::new();
    }
    let info = real_dir(&app.path)
        .then(|| bundle_info(&app.path))
        .flatten()
        .filter(|info| string(info, "CFBundleIdentifier") == Some(id));
    let aliases = [
        Some(app.name.as_str()).filter(|name| valid_name(name)),
        bundle_stem(&app.path),
        info.as_ref()
            .and_then(|info| string(info, "CFBundleName"))
            .filter(|name| valid_name(name)),
    ];
    let named = |name: &str| {
        aliases
            .iter()
            .flatten()
            .any(|alias| name.eq_ignore_ascii_case(alias))
    };
    let exact = |name: &str| name == id || named(name);
    let mut paths = Vec::new();
    let mut scan = |root: &Path, matches: &dyn Fn(&str, bool) -> bool| {
        if !root.starts_with(&app.path) && real_dir(root) {
            for entry in entries(root) {
                let filename = entry.file_name();
                let Some(name) = filename.to_str() else {
                    continue;
                };
                if is_app(Path::new(name)) {
                    continue;
                }
                if let Ok(kind) = entry.file_type()
                    && (kind.is_dir() || kind.is_file())
                    && matches(name, kind.is_dir())
                {
                    paths.push(entry.path());
                }
            }
        }
    };

    let user_library = is_home(home).then(|| home.join("Library"));
    if user_library.is_some() {
        scan(home, &|name, dir| {
            dir && name
                .strip_prefix('.')
                .is_some_and(|name| !shared_dot_dir(name) && exact(name))
        });
        for dir in [".config", ".cache", ".local/share", ".local/state"] {
            scan(&home.join(dir), &|name, _| {
                !(dir == ".config" && name.eq_ignore_ascii_case("autostart")) && exact(name)
            });
        }
    }

    let has_group_root = user_library
        .iter()
        .map(PathBuf::as_path)
        .chain([system_library])
        .any(|library| real_dir(&library.join("Group Containers")));
    let groups = if info.is_some() && has_group_root {
        groups_for(&app.path)
    } else {
        Vec::new()
    };

    for library in user_library
        .iter()
        .map(PathBuf::as_path)
        .chain([system_library])
    {
        scan(library, &|name, _| name == id);
        for dir in ["Application Support", "Caches", "WebKit"] {
            scan(&library.join(dir), &|name, _| exact(name));
        }
        scan(&library.join("Logs"), &|name, _| {
            !name.eq_ignore_ascii_case("DiagnosticReports")
                && (exact(name) || name.strip_suffix(".log").is_some_and(exact))
        });
        for dir in ["Application Scripts", "Containers", "PrivilegedHelperTools"] {
            scan(&library.join(dir), &|name, _| name == id);
        }
        scan(&library.join("Group Containers"), &|name, dir| {
            dir && (name == id || groups.iter().any(|group| group == name))
        });
        for (dir, suffix, directory) in [
            ("Preferences", ".plist", false),
            ("LaunchAgents", ".plist", false),
            ("LaunchDaemons", ".plist", false),
            ("Saved Application State", ".savedState", true),
            ("Cookies", ".binarycookies", false),
        ] {
            scan(&library.join(dir), &|name, is_dir| {
                is_dir == directory && name.strip_suffix(suffix) == Some(id)
            });
        }
        scan(&library.join("Preferences/ByHost"), &|name, dir| {
            !dir && name
                .strip_suffix(".plist")
                .and_then(|stem| stem.rsplit_once('.'))
                .is_some_and(|(bundle, host)| bundle == id && is_uuid(host))
        });
        scan(&library.join("HTTPStorages"), &|name, dir| {
            name == id || (!dir && name.strip_suffix(".binarycookies") == Some(id))
        });
    }
    paths.sort_unstable();
    paths.dedup();
    paths
}

fn entries(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir).into_iter().flat_map(ReadDir::flatten)
}

fn is_home(path: &Path) -> bool {
    path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|part| part == Component::ParentDir)
}

fn real_dir(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut prefix = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            return false;
        }
        prefix.push(component.as_os_str());
        if !fs::symlink_metadata(&prefix).is_ok_and(|meta| meta.is_dir()) {
            return false;
        }
    }
    true
}

fn is_app(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

fn bundle_stem(path: &Path) -> Option<&str> {
    path.file_stem()?.to_str().filter(|name| valid_name(name))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn valid_id(id: &str) -> bool {
    id.contains('.')
        && id.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn removable_id(id: &str) -> bool {
    valid_id(id)
        && !id.eq_ignore_ascii_case("local.cleanup.desktop")
        && !id
            .get(..10)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("com.apple."))
}

fn shared_dot_dir(name: &str) -> bool {
    [
        "cache", "config", "local", "ssh", "gnupg", "git", "aws", "azure", "kube", "docker",
        "cargo", "rustup", "npm", "Trash",
    ]
    .iter()
    .any(|shared| name.eq_ignore_ascii_case(shared))
}

fn is_uuid(name: &str) -> bool {
    name.len() == 36
        && name.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn string<'a>(dict: &'a Dictionary, key: &str) -> Option<&'a str> {
    dict.get(key)?.as_string()
}

fn bundle_info(bundle: &Path) -> Option<Dictionary> {
    const MAX_PLIST: u64 = 1024 * 1024;
    let contents = bundle.join("Contents");
    if !fs::symlink_metadata(&contents).ok()?.is_dir() {
        return None;
    }
    let path = contents.join("Info.plist");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PLIST {
        return None;
    }
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_PLIST + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 > MAX_PLIST {
        return None;
    }
    match Value::from_reader(Cursor::new(data)).ok()? {
        Value::Dictionary(dict) => Some(dict),
        _ => None,
    }
}

fn signed_groups(bundle: &Path) -> Vec<String> {
    let Ok(output) = Command::new("/usr/bin/codesign")
        .args(["-d", "--entitlements", "-"])
        .arg(bundle)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let Ok(Value::Dictionary(mut entitlements)) = Value::from_reader(Cursor::new(output.stdout))
    else {
        return Vec::new();
    };
    match entitlements.remove("com.apple.security.application-groups") {
        Some(Value::Array(groups)) => groups
            .into_iter()
            .filter_map(|group| match group {
                Value::String(id) if valid_id(&id) => Some(id),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn bundle(root: &Path, name: &str, id: &str) -> PathBuf {
        let path = root.join(name);
        let contents = path.join("Contents");
        fs::create_dir_all(&contents).unwrap();
        let mut info = Dictionary::new();
        info.insert("CFBundleIdentifier".into(), Value::String(id.into()));
        info.insert("CFBundleName".into(), Value::String("ShortName".into()));
        Value::Dictionary(info)
            .to_file_binary(contents.join("Info.plist"))
            .unwrap();
        path
    }

    fn file(root: &Path, name: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"data").unwrap();
    }

    #[test]
    fn lists_nested_apps_without_entering_bundles_or_following_links() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let applications = root.join("Applications");
        let app = bundle(&applications, "Suite/Foo.app", "net.example.foo");
        bundle(&app, "Contents/Helper.app", "net.example.helper");
        bundle(&applications, "Cleanup.app", "local.cleanup.desktop");
        bundle(&applications, "Finder.app", "com.apple.finder");
        bundle(&applications, "Invalid.app", "../escape");
        let other = bundle(&root, "Other/Other.app", "net.example.other");
        symlink(other.parent().unwrap(), applications.join("Linked")).unwrap();
        fs::create_dir_all(applications.join("LinkedInfo.app/Contents")).unwrap();
        fs::create_dir_all(applications.join("LinkedContents.app")).unwrap();
        symlink(
            other.join("Contents"),
            applications.join("LinkedContents.app/Contents"),
        )
        .unwrap();
        symlink(
            other.join("Contents/Info.plist"),
            applications.join("LinkedInfo.app/Contents/Info.plist"),
        )
        .unwrap();

        let mut apps = Vec::new();
        collect_apps(&applications, &mut apps);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].path, app);
        assert_eq!(apps[0].bundle_id, "net.example.foo");
        assert_eq!(apps[0].name, "ShortName");
    }

    #[test]
    fn finds_only_bounded_matches_in_managed_locations() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("User");
        let system = root.join("Library");
        let id = "net.example.foo";
        let app = AppInfo {
            name: "Display".into(),
            bundle_id: id.into(),
            path: bundle(&home, "Applications/Foo.app", id),
        };
        bundle(&home, "Applications/Foobar.app", "net.example.foobar");
        let expected = [
            ".foo",
            ".config/Display",
            "Library/Application Support/ShortName",
            "Library/Caches/net.example.foo",
            "Library/Containers/net.example.foo",
            "Library/Group Containers/TEAM.shared",
            "Library/HTTPStorages/net.example.foo.binarycookies",
            "Library/LaunchAgents/net.example.foo.plist",
            "Library/Preferences/ByHost/net.example.foo.12345678-1234-1234-1234-123456789abc.plist",
            "Library/Preferences/net.example.foo.plist",
            "Library/Saved Application State/net.example.foo.savedState",
        ];
        for path in expected {
            if path == ".foo"
                || path.ends_with(".savedState")
                || path.contains("/Group Containers/")
            {
                fs::create_dir_all(home.join(path)).unwrap();
            } else {
                file(&home, path);
            }
        }
        for path in [
            ".foobar/settings",
            "Display",
            "Documents/Foo",
            "Library/Application Support/Foo Bar/settings",
            "Library/Caches/net.example.foobar/item",
            "Library/Caches/net.example.foo.helper/item",
            "Library/Group Containers/OTHER.net.example.foo/item",
            "Library/Group Containers/TEAM.shared.other/item",
            "Library/LaunchAgents/net.example.foo.helper.plist",
            "Library/Preferences/ByHost/net.example.foo.helper.plist",
        ] {
            file(&home, path);
        }
        file(&system, "Application Support/Foo/settings");
        symlink(
            home.join("Documents"),
            home.join("Library/Application Support/Foo"),
        )
        .unwrap();
        symlink(&system, home.join("Library/Logs")).unwrap();

        let mut wanted: Vec<_> = expected.into_iter().map(|path| home.join(path)).collect();
        wanted.push(system.join("Application Support/Foo"));
        wanted.sort_unstable();
        assert_eq!(
            related_under(&home, &system, &app, |_| vec!["TEAM.shared".into()]),
            wanted
        );
    }

    #[test]
    fn rejects_traversal_and_never_offers_common_roots() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("User");
        let system = root.join("Library");
        file(&home, ".config/settings");
        file(&home, ".config/autostart/other.desktop");
        file(&home, ".ssh/config");
        file(&home, "Library/Keep/data");
        file(&home, "Library/Logs/DiagnosticReports/report.ips");
        let mut app = AppInfo {
            name: "../Keep".into(),
            bundle_id: "../Keep".into(),
            path: bundle(&home, "Applications/Config.app", "net.example.foo"),
        };
        let groups = |_: &Path| -> Vec<String> {
            panic!("should not read entitlements without a group root")
        };
        assert!(related_under(&home, &system, &app, groups).is_empty());
        app.bundle_id = "net.example.foo".into();
        assert!(related_under(&home, &system, &app, groups).is_empty());
        app.name = "DiagnosticReports".into();
        assert!(related_under(&home, &system, &app, groups).is_empty());
        app.name = "SSH".into();
        assert!(related_under(&home, &system, &app, groups).is_empty());
        app.name = "autostart".into();
        assert!(related_under(&home, &system, &app, groups).is_empty());

        file(&home, "Library/Caches/net.example.foo/item");
        let linked_home = root.join("LinkedHome");
        symlink(&home, &linked_home).unwrap();
        assert!(related_under(&linked_home, &system, &app, groups).is_empty());
        assert!(related_under(&home.join("../User"), &system, &app, groups).is_empty());
    }
}
