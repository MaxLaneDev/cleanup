use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use glob::{MatchOptions, Pattern};

mod caches;
mod commands;
mod docker;

pub use commands::Command;

use commands::COMMANDS;

pub struct Group {
    pub id: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub risky: bool,
    pub paths: Vec<PathBuf>,
    pub command: Option<Command>,
}

type Label = (&'static str, &'static str, &'static str);

pub fn scan(home: &Path, system: &Path) -> Vec<Group> {
    let mut groups = scan_files(home, system);
    for &(command, (id, title, detail)) in COMMANDS {
        // Never turn a saved file selection into an irreversible CLI operation.
        if let Some(cache) = id.strip_suffix("-command")
            && groups.iter().any(|g| g.id == cache)
        {
            continue;
        }
        if command.is_available() {
            groups.push(Group {
                id,
                title,
                detail,
                risky: true,
                paths: Vec::new(),
                command: Some(command),
            });
        }
    }
    caches::add_installed(home, system, &mut groups);
    groups
}

pub fn cache_order(id: &str) -> Option<u8> {
    if caches::BROWSERS.iter().any(|(label, _, _)| label.0 == id) {
        Some(0)
    } else if caches::TOOLS.iter().any(|(label, _, _)| label.0 == id) {
        Some(1)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Any,
    Dir,
    File,
}

fn directory(path: &Path) -> Option<Metadata> {
    let mut prefix = PathBuf::new();
    let mut components = path.components();
    if components.next() != Some(Component::RootDir) {
        return None;
    }
    prefix.push("/");
    let mut meta = fs::symlink_metadata(&prefix).ok()?;
    for component in components {
        let Component::Normal(name) = component else {
            return None;
        };
        prefix.push(name);
        meta = fs::symlink_metadata(&prefix).ok()?;
        if !meta.is_dir() {
            return None;
        }
    }
    Some(meta)
}

fn collect(current: &Path, rule: &Path, kind: Kind, paths: &mut Vec<PathBuf>) {
    let Some(name) = rule.iter().next() else {
        if fs::symlink_metadata(current).is_ok_and(|meta| match kind {
            Kind::Any => meta.is_dir() || meta.is_file(),
            Kind::Dir => meta.is_dir(),
            Kind::File => meta.is_file(),
        }) {
            paths.push(current.to_path_buf());
        }
        return;
    };
    if !fs::symlink_metadata(current).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    let tail = rule.strip_prefix(name).expect("first rule component");
    let pattern = name.to_str().expect("static rule component");
    if !pattern.contains(['*', '?', '[']) {
        collect(&current.join(name), tail, kind, paths);
        return;
    }
    let pattern = Pattern::new(pattern).expect("static glob");
    let options = MatchOptions {
        require_literal_leading_dot: true,
        ..MatchOptions::new()
    };
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let matches = if pattern.as_str() == "*" {
            !name.as_encoded_bytes().starts_with(b".")
        } else {
            pattern.matches_with(&name.to_string_lossy(), options)
        };
        if matches {
            collect(&entry.path(), tail, kind, paths);
        }
    }
}

fn add_paths(
    groups: &mut Vec<Group>,
    (id, title, detail): Label,
    risky: bool,
    mut paths: Vec<PathBuf>,
) {
    if !paths.is_empty() {
        paths.sort_unstable();
        paths.dedup();
        groups.push(Group {
            id,
            title,
            detail,
            risky,
            paths,
            command: None,
        });
    }
}

fn scan_files(home: &Path, system: &Path) -> Vec<Group> {
    use Kind::{Any, Dir, File};

    let mut groups = Vec::new();
    let system_is_directory = directory(system).is_some();
    if system_is_directory {
        let mut system_group = |label: Label, rules: &[(&str, Kind)]| {
            let mut paths = Vec::new();
            for &(rule, kind) in rules {
                collect(system, Path::new(rule), kind, &mut paths);
            }
            if label.0 == "system-caches" {
                paths.retain(|path| !caches::slack_cache(path));
            }
            add_paths(&mut groups, label, true, paths);
        };
        system_group(
            (
                "system-caches",
                "System Caches",
                "Visible contents of /Library/Caches and /System/Library/Caches. macOS protects some files.",
            ),
            &[("Library/Caches/*", Any), ("System/Library/Caches/*", Any)],
        );
        system_group(
            (
                "system-temp",
                "macOS Temporary Files",
                "Files matching /private/var/folders/bh/*/*/*/*. Apps may be using these files.",
            ),
            &[("private/var/folders/bh/*/*/*/*", Any)],
        );
        system_group(
            (
                "system-logs",
                "System Logs",
                "ASL, DiagnosticReports, CreativeCloud, and Adobe logs. Administrator privileges may be required.",
            ),
            &[
                ("private/var/log/asl/*.asl", Any),
                ("Library/Logs/DiagnosticReports/*", Any),
                ("Library/Logs/CreativeCloud/*", Any),
                ("Library/Logs/Adobe/*", Any),
                ("Library/Logs/adobegc.log", File),
            ],
        );
    }

    let Some(home_meta) = directory(home).filter(|_| home.parent().is_some()) else {
        return groups;
    };
    let mut cache_claims = Vec::new();
    let mut home_group = |label: Label, risky, rules: &[(&str, Kind)]| {
        let mut paths = Vec::new();
        for &(rule, kind) in rules {
            let path = Path::new(rule);
            if path.starts_with("Library/Caches") && !rule.contains(['*', '?', '[']) {
                cache_claims.push(home.join(path));
            }
            collect(home, path, kind, &mut paths);
        }
        add_paths(&mut groups, label, risky, paths);
    };
    for &(label, _, rules) in caches::BROWSERS {
        home_group(label, label.0 == "chrome-app-cache", rules);
    }
    for &(label, _, rules) in caches::TOOLS {
        home_group(label, false, rules);
    }
    home_group(
        (
            "user-logs",
            "App Logs",
            "User logs for Mail, CoreSimulator, JetBrains, Cacher, and Kite.",
        ),
        false,
        &[
            (
                "Library/Containers/com.apple.mail/Data/Library/Logs/Mail/*",
                Any,
            ),
            ("Library/Logs/CoreSimulator/*", Any),
            ("Library/Logs/JetBrains/*", Dir),
            (".cacher/logs", Any),
            (".kite/logs", Any),
        ],
    );
    home_group(
        (
            "adobe-media-cache",
            "Adobe Media Cache",
            "Contents of Adobe/Common/Media Cache Files.",
        ),
        false,
        &[(
            "Library/Application Support/Adobe/Common/Media Cache Files/*",
            Any,
        )],
    );
    for &(label, rules) in caches::GROUPS {
        home_group(label, false, rules);
    }
    home_group(
        (
            "ios-apps",
            "iOS App Packages",
            "Copies of apps from iTunes Media/Mobile Applications. Some apps may no longer be available to download.",
        ),
        true,
        &[("Music/iTunes/iTunes Media/Mobile Applications/*", Any)],
    );
    home_group(
        (
            "ios-backups",
            "iOS Backups",
            "Contents of MobileSync/Backup. Check that you have other backups before deleting these.",
        ),
        true,
        &[("Library/Application Support/MobileSync/Backup/*", Any)],
    );
    home_group(
        (
            "xcode-derived-data",
            "Xcode Build Cache",
            "Contents of Xcode/DerivedData. Xcode will rebuild your projects.",
        ),
        false,
        &[("Library/Developer/Xcode/DerivedData/*", Any)],
    );
    home_group(
        (
            "xcode-archives",
            "Xcode Archives",
            "Contents of Xcode/Archives. Deleting archives also deletes their debug symbols.",
        ),
        true,
        &[("Library/Developer/Xcode/Archives/*", Any)],
    );
    home_group(
        (
            "xcode-device-logs",
            "Xcode Device Logs",
            "Contents of Xcode/iOS Device Logs.",
        ),
        false,
        &[("Library/Developer/Xcode/iOS Device Logs/*", Any)],
    );
    home_group(
        (
            "dropbox-cache",
            "Dropbox Cache",
            "Contents of ~/Dropbox/.dropbox.cache. The cache may contain local copies of files.",
        ),
        true,
        &[("Dropbox/.dropbox.cache/*", Any)],
    );
    home_group(
        (
            "drivefs-cache",
            "Google Drive Cache",
            "Quits Google Drive before cleaning. You may lose offline copies and unsynced changes.",
        ),
        true,
        &[
            (
                "Library/Application Support/Google/DriveFS/*/content_cache",
                Dir,
            ),
            (
                "Library/Application Support/Google/DriveFS/.*/content_cache",
                Dir,
            ),
        ],
    );
    home_group(
        (
            "steam-cache",
            "Steam Cache",
            "appcache, depotcache, logs, steamapps/shadercache, and steamapps/temp.",
        ),
        false,
        &[
            ("Library/Application Support/Steam/appcache", Any),
            ("Library/Application Support/Steam/depotcache", Any),
            ("Library/Application Support/Steam/logs", Any),
            (
                "Library/Application Support/Steam/steamapps/shadercache",
                Any,
            ),
            ("Library/Application Support/Steam/steamapps/temp", Any),
        ],
    );
    home_group(
        (
            "steam-download",
            "Steam Downloads",
            "Contents of steamapps/download. Incomplete downloads will need to start over.",
        ),
        true,
        &[("Library/Application Support/Steam/steamapps/download", Any)],
    );
    home_group(
        (
            "minecraft-cache",
            "Minecraft Cache",
            "logs, crash-reports, webcache, webcache2, *.log, launcher_cef_log.txt, and .mixin.out. Your worlds are kept.",
        ),
        false,
        &[
            ("Library/Application Support/minecraft/logs", Any),
            ("Library/Application Support/minecraft/crash-reports", Any),
            ("Library/Application Support/minecraft/webcache", Any),
            ("Library/Application Support/minecraft/webcache2", Any),
            ("Library/Application Support/minecraft/*.log", Any),
            (
                "Library/Application Support/minecraft/launcher_cef_log.txt",
                Any,
            ),
            ("Library/Application Support/minecraft/.mixin.out", Dir),
        ],
    );
    home_group(
        (
            "lunar-cache",
            "Lunar Client Cache",
            "game-cache, launcher-cache, logs, and log files in offline/* and offline/files/*.",
        ),
        false,
        &[
            (".lunarclient/game-cache", Any),
            (".lunarclient/launcher-cache", Any),
            (".lunarclient/logs", Any),
            (".lunarclient/offline/*/logs", Any),
            (".lunarclient/offline/files/*/logs", Any),
        ],
    );
    home_group(
        (
            "shell-history",
            "Bash and Zsh History",
            "~/.bash_history and ~/.zhistory. Deletes your saved command history.",
        ),
        true,
        &[(".bash_history", File), (".zhistory", File)],
    );
    home_group(
        (
            "android-cache",
            "Android Cache",
            "~/.android/cache. Keeps settings and emulators.",
        ),
        false,
        &[(".android/cache", Any)],
    );
    home_group(
        (
            "teams-reset",
            "Microsoft Teams Caches",
            "Teams caches. Keeps your session and local storage.",
        ),
        true,
        &[
            ("Library/Caches/com.microsoft.teams2", Dir),
            ("Library/Application Support/Microsoft/Teams/Cache", Dir),
            (
                "Library/Application Support/Microsoft/Teams/Code Cache",
                Dir,
            ),
            ("Library/Application Support/Microsoft/Teams/gpucache", Dir),
            ("Library/Application Support/Microsoft Teams/Cache", Dir),
        ],
    );
    // The script's -d guard misses a normal wget-log; rm -f never removes a directory.
    if fs::symlink_metadata(home.join("wget-log")).is_ok_and(|meta| meta.is_file() || meta.is_dir())
    {
        home_group(
            (
                "wget-state",
                "Wget Log and Data",
                "~/wget-log and ~/.wget-hsts. Wget will lose its saved HTTPS rules.",
            ),
            true,
            &[("wget-log", File), (".wget-hsts", File)],
        );
    }

    add_paths(
        &mut groups,
        (
            "user-caches",
            "User Caches",
            "Visible contents of ~/Library/Caches not listed separately.",
        ),
        false,
        caches::remaining(home, cache_claims),
    );
    let mut trash = Vec::new();
    collect(home, Path::new(".Trash/*"), Any, &mut trash);
    if system_is_directory {
        let mounted = format!("Volumes/*/.Trashes/{}/*", home_meta.uid());
        collect(system, Path::new(&mounted), Any, &mut trash);
    }
    add_paths(
        &mut groups,
        (
            "trash",
            "Empty Trash",
            "Permanently deletes the listed items from ~/.Trash and your Trash on mounted volumes.",
        ),
        true,
        trash,
    );
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use tempfile::TempDir;

    fn tree() -> (TempDir, PathBuf, PathBuf) {
        let temp = TempDir::new().unwrap();
        let home = temp.path().canonicalize().unwrap().join("home");
        let system = home.with_file_name("system");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&system).unwrap();
        (temp, home, system)
    }

    fn file(root: &Path, name: &str) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"sample").unwrap();
        path
    }

    fn group<'a>(groups: &'a [Group], id: &str) -> Option<&'a Group> {
        groups.iter().find(|g| g.id == id)
    }

    #[test]
    fn system_globs_and_cache_groups_match_only_intended_entries() {
        let (_temp, home, system) = tree();
        let asl = file(&system, "private/var/log/asl/1.asl");
        file(&system, "private/var/log/asl/.hidden.asl");
        file(&system, "private/var/log/asl/wrong.log");
        let tmp = file(&system, "private/var/folders/bh/account/0/T/item");
        file(&system, "private/var/folders/xx/account/0/T/other");
        let user_cache = file(&home, "Library/Caches/Browser");
        file(&home, "Library/Caches/.hidden");
        file(&home, "Library/Caches/Homebrew/download");
        let groups = scan_files(&home, &system);
        assert_eq!(group(&groups, "system-logs").unwrap().paths, [asl]);
        assert_eq!(group(&groups, "system-temp").unwrap().paths, [tmp]);
        assert_eq!(group(&groups, "user-caches").unwrap().paths, [user_cache]);
        assert_eq!(
            group(&groups, "homebrew-cache-files").unwrap().paths,
            [home.join("Library/Caches/Homebrew")]
        );
    }

    #[test]
    fn drivefs_matches_only_real_account_cache_directories() {
        let (_temp, home, system) = tree();
        let drive = home.join("Library/Application Support/Google/DriveFS");
        assert!(group(&scan_files(&home, &system), "drivefs-cache").is_none());
        let ordinary = drive.join("8user/content_cache");
        let punctuation = drive.join("-user/content_cache");
        let hidden = drive.join(".account/content_cache");
        for path in [&ordinary, &punctuation, &hidden] {
            fs::create_dir_all(path).unwrap();
        }
        file(&drive, "account-b/metadata/state.db");
        file(&drive, "account-c/content_cache");
        file(&drive, "4user/content_cache_backup/block");
        file(&drive, "not-direct/deeper/content_cache/block");
        file(&system, "outside/content_cache/block");
        symlink(system.join("outside"), drive.join("5link")).unwrap();
        fs::create_dir(drive.join("link-leaf")).unwrap();
        symlink(&ordinary, drive.join("link-leaf/content_cache")).unwrap();
        let groups = scan_files(&home, &system);
        let google = group(&groups, "drivefs-cache").unwrap();
        assert!(google.risky);
        assert_eq!(google.paths, [punctuation, hidden, ordinary]);
    }

    #[test]
    fn named_caches_partition_generic_children_and_preserve_profile_data() {
        let (_temp, home, system) = tree();
        let chrome = "Library/Application Support/Google/Chrome";
        let teams = "Library/Application Support/Microsoft/Teams";
        let chrome_cache = home.join("Library/Caches/Google/Chrome");
        let profile_cache = home.join(format!("{chrome}/Profile 1/Code Cache"));
        let teams_cache = home.join(format!("{teams}/Cache"));
        let poetry_cache = home.join("Library/Caches/pypoetry/artifacts");
        let jetbrains_cache = home.join("Library/Caches/JetBrains/Idea/index");
        let general = file(&home, "Library/Caches/Google/ChromeBackup");
        for path in [
            &chrome_cache,
            &profile_cache,
            &teams_cache,
            &poetry_cache,
            &jetbrains_cache,
        ] {
            fs::create_dir_all(path).unwrap();
        }
        let protected = [
            file(&home, &format!("{chrome}/Profile 1/Preferences")),
            file(&home, &format!("{chrome}/Default/Application Cache/data")),
            file(
                &home,
                &format!("{chrome}/Default/Service Worker/CacheStorage/asset"),
            ),
            file(&home, &format!("{chrome}/Default/Network/Cookies")),
            file(&home, &format!("{chrome}/Profile-backup/Code Cache/data")),
            file(&home, &format!("{teams}/IndexedDB/state")),
            file(&home, "Library/Caches/pypoetry/virtualenvs/env/pyvenv.cfg"),
            file(&home, "Library/Caches/JetBrains/Idea/LocalHistory/changes"),
            file(&home, "Library/Caches/com.spotify.client/offline"),
            file(&home, "Library/Caches/BraveSoftware/Brave-Browser"),
        ];
        symlink(&chrome_cache, home.join("Library/Caches/com.apple.Safari")).unwrap();
        symlink(
            home.join(chrome).join("Profile 1"),
            home.join(chrome).join("Profile 2"),
        )
        .unwrap();
        symlink(&general, home.join(".bash_history")).unwrap();

        let groups = scan_files(&home, &system);
        assert_eq!(group(&groups, "user-caches").unwrap().paths, [general]);
        assert_eq!(
            group(&groups, "chrome-app-cache").unwrap().paths,
            [profile_cache, chrome_cache],
        );
        assert_eq!(group(&groups, "teams-reset").unwrap().paths, [teams_cache]);
        assert_eq!(
            group(&groups, "poetry-cache").unwrap().paths,
            [poetry_cache],
        );
        assert_eq!(
            group(&groups, "editor-caches").unwrap().paths,
            [jetbrains_cache],
        );
        assert!(group(&groups, "safari-cache").is_none());
        assert!(group(&groups, "shell-history").is_none());
        let mut paths: Vec<_> = groups.iter().flat_map(|group| &group.paths).collect();
        paths.sort_unstable();
        assert!(paths.windows(2).all(|pair| !pair[1].starts_with(pair[0])));
        assert!(
            protected
                .iter()
                .all(|path| !paths.iter().any(|root| path.starts_with(root)))
        );
    }

    #[test]
    fn installed_tools_and_browsers_can_be_selected_before_their_first_cache() {
        let (_temp, home, system) = tree();
        fs::create_dir_all(home.join("Applications/Firefox.app")).unwrap();
        fs::create_dir_all(system.join("Applications/Safari.app")).unwrap();
        for binary in [
            file(&system, "usr/bin/pip3"),
            file(&home, ".deno/bin/deno"),
            file(&home, ".cargo/bin/rustup"),
        ] {
            fs::set_permissions(binary, fs::Permissions::from_mode(0o755)).unwrap();
        }
        file(&home, ".local/bin/poetry");
        let mut groups = scan_files(&home, &system);
        caches::add_installed(&home, &system, &mut groups);
        for id in [
            "safari-cache",
            "firefox-cache",
            "pip-cache",
            "deno-cache",
            "rustup-cache",
        ] {
            let item = group(&groups, id).unwrap();
            assert!(item.paths.is_empty() && item.command.is_none());
        }
        assert!(group(&groups, "poetry-cache").is_none());
        assert!(group(&groups, "edge-cache").is_none());
    }

    #[test]
    fn browser_and_package_caches_have_disjoint_targets() {
        let (_temp, home, system) = tree();
        let cases = [
            ("safari-cache", "Library/Caches/com.apple.Safari"),
            ("firefox-cache", "Library/Caches/Firefox"),
            (
                "arc-cache",
                "Library/Application Support/Arc/User Data/Default/GPUCache",
            ),
            ("brave-cache", "Library/Caches/BraveSoftware/Brave-Browser"),
            ("edge-cache", "Library/Caches/com.microsoft.edgemac"),
            ("chrome-app-cache", "Library/Caches/Google/Chrome"),
            (
                "yandex-cache",
                "Library/Application Support/Yandex/YandexBrowser/Profile 1/Code Cache",
            ),
            ("chromium-cache", "Library/Caches/Chromium"),
            ("opera-cache", "Library/Caches/com.operasoftware.Opera"),
            ("vivaldi-cache", "Library/Caches/Vivaldi"),
            ("zen-cache", "Library/Caches/zen"),
            ("webkit-cache", "Library/Caches/com.apple.WebKit.Networking"),
            ("npm-cache", ".npm/_cacache"),
            ("yarn-cache", "Library/Caches/Yarn"),
            ("pnpm-cache", "Library/pnpm/store"),
            ("bun-cache", ".bun/install/cache"),
            ("uv-cache", ".cache/uv"),
            ("pip-cache", "Library/Caches/pip"),
            ("poetry-cache", "Library/Caches/pypoetry/cache"),
            ("pod-cache", "Library/Caches/CocoaPods"),
            ("cargo-cache", ".cargo/registry/cache"),
            ("swiftpm-cache", "Library/Caches/org.swift.swiftpm"),
            ("go-mod-cache", "go/pkg/mod/cache"),
            ("go-build-cache", "Library/Caches/go-build"),
            ("composer-cache", "Library/Caches/composer"),
            ("discord-cache", "Library/Caches/com.hnc.Discord"),
        ];
        for (_, path) in cases {
            fs::create_dir_all(home.join(path)).unwrap();
        }
        let groups = scan(&home, &system);
        for (id, path) in cases {
            let item = group(&groups, id).unwrap();
            assert_eq!(item.paths, [home.join(path)], "{id}");
            assert!(item.command.is_none());
        }
        assert!(group(&groups, "user-caches").is_none());
        assert!(!groups.iter().any(|g| g.id.ends_with("-cache-command")));
    }

    #[test]
    fn developer_downloads_and_build_caches_preserve_installs_and_state() {
        let (_temp, home, system) = tree();
        let cases: [(&str, &[&str]); 3] = [
            (
                "deno-cache",
                &[
                    "Library/Caches/deno/gen",
                    "Library/Caches/deno/npm",
                    "Library/Caches/deno/remote",
                ],
            ),
            (
                "ccache-cache",
                &[".cache/ccache/a", ".ccache/f", "Library/Caches/ccache/0"],
            ),
            ("rustup-cache", &[".rustup/downloads"]),
        ];
        for (_, rules) in cases {
            for rule in rules {
                file(&home, &format!("{rule}/payload"));
            }
        }
        let protected = [
            file(&home, "Library/Caches/deno/location_data/kv.sqlite3"),
            file(&home, "Library/Caches/deno/remote-old/item"),
            file(&home, "Library/Caches/ccache/ccache.conf"),
            file(&home, "Library/Caches/ccache/tmp/active-job"),
            file(&home, "Library/Caches/ccache/aa/payload"),
            file(&home, ".ccache/ccache.conf"),
            file(&home, ".rustup/settings.toml"),
            file(&home, ".rustup/toolchains/stable/bin/rustc"),
        ];
        symlink(
            home.join(".rustup/toolchains"),
            home.join("Library/Caches/ccache/b"),
        )
        .unwrap();

        let groups = scan_files(&home, &system);
        for (id, rules) in cases {
            let item = group(&groups, id).unwrap();
            let expected: Vec<_> = rules.iter().map(|rule| home.join(rule)).collect();
            assert_eq!(item.paths, expected);
            assert!(item.command.is_none() && !item.risky);
        }
        assert!(group(&groups, "user-caches").is_none());
        assert!(protected.iter().all(|path| {
            !groups
                .iter()
                .flat_map(|group| &group.paths)
                .any(|root| path.starts_with(root))
        }));
    }

    #[test]
    fn archives_backups_and_wget_state_are_opt_in() {
        let (_temp, home, system) = tree();
        let archive = file(
            &home,
            "Library/Developer/Xcode/Archives/build.xcarchive/Info.plist",
        );
        let backup = file(
            &home,
            "Library/Application Support/MobileSync/Backup/device/Manifest.db",
        );
        let hsts = file(&home, ".wget-hsts");
        let groups = scan_files(&home, &system);
        for (id, path) in [("xcode-archives", archive), ("ios-backups", backup)] {
            let group = group(&groups, id).unwrap();
            assert!(group.risky);
            assert_eq!(group.paths, [path.parent().unwrap().to_path_buf()]);
        }
        assert!(group(&groups, "wget-state").is_none());
        let wget_log = file(&home, "wget-log");
        let groups = scan_files(&home, &system);
        let wget = group(&groups, "wget-state").unwrap();
        assert!(wget.risky);
        assert_eq!(wget.paths, [hsts, wget_log]);
    }

    #[test]
    fn trash_contains_snapshot_entries_from_own_buckets_only() {
        let (_temp, home, system) = tree();
        let uid = fs::metadata(&home).unwrap().uid();
        let local = file(&home, ".Trash/local");
        let mounted = file(&system, &format!("Volumes/Disk/.Trashes/{uid}/item"));
        file(
            &system,
            &format!("Volumes/Disk/.Trashes/{}/foreign", uid ^ 1),
        );
        let hidden = file(&home, ".Trash/.hidden");
        symlink(hidden, home.join(".Trash/link")).unwrap();
        symlink(system.join("Volumes/Disk"), system.join("Volumes/Alias")).unwrap();
        let groups = scan_files(&home, &system);
        let trash = group(&groups, "trash").unwrap();
        assert!(trash.risky && trash.command.is_none());
        assert_eq!(trash.paths, [local, mounted]);
    }
}
