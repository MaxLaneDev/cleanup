use super::{Category, File, Row, Target, files::in_trash};
use crate::{apps, i18n::tr, parallel, system};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

pub fn categories(home: &Path, parallel: bool) -> (Vec<Category>, usize) {
    inspect_groups(home, system::scan(home, Path::new("/")), parallel)
}

fn inspect_groups(
    home: &Path,
    mut groups: Vec<system::Group>,
    parallel: bool,
) -> (Vec<Category>, usize) {
    // The first matching rule owns the path, regardless of worker scheduling.
    let mut seen = HashSet::new();
    for group in &mut groups {
        group.paths.retain(|p| seen.insert(p.clone()));
    }
    drop(seen);
    let results = parallel::map(parallel, groups, |group| {
        let mut skipped = 0;
        let had_paths = !group.paths.is_empty();
        let title = tr(group.title);
        let detail = tr(group.detail);
        let mut rows = Vec::new();
        for path in group.paths {
            let from_trash = group.id == "trash";
            if from_trash && !in_trash(home, &path) {
                skipped += 1;
                continue;
            }
            match File::inspect(path, from_trash) {
                Ok(file) => rows.push(Row {
                    label: title.into(),
                    target: Target::File(file),
                    checked: true,
                }),
                Err(_) => skipped += 1,
            }
        }
        if let Some(command) = group.command {
            rows.push(Row {
                label: format!("{title}: {detail}"),
                target: Target::Command(command),
                checked: true,
            });
        }
        let category = (!rows.is_empty() || system::cache_order(group.id).is_some()).then(|| {
            let unavailable = had_paths && rows.is_empty();
            rows.sort_by_key(|r| std::cmp::Reverse(r.bytes()));
            Category {
                id: group.id,
                title,
                detail: if unavailable {
                    tr("Could not read the cache. Check disk access and click Refresh.")
                } else {
                    detail
                },
                risky: group.risky,
                unavailable,
                bytes: rows.iter().map(Row::bytes).sum(),
                rows,
            }
        });
        (category, skipped)
    });
    let mut skipped = 0;
    let mut categories: Vec<_> = results
        .into_iter()
        .filter_map(|(category, count)| {
            skipped += count;
            category
        })
        .collect();
    categories.sort_by_cached_key(|c| {
        (
            system::cache_order(c.id).unwrap_or(if c.risky { 3 } else { 2 }),
            std::cmp::Reverse(c.bytes),
        )
    });
    (categories, skipped)
}

pub fn leftovers(folders: Vec<(PathBuf, String)>, parallel: bool) -> (Vec<Row>, usize) {
    let total = folders.len();
    let mut rows: Vec<_> = parallel::map(parallel, folders, |(path, id)| {
        File::inspect(path, false).ok().map(|file| Row {
            label: trf!("No app found with the identifier {}", id),
            target: Target::File(file),
            checked: false,
        })
    })
    .into_iter()
    .flatten()
    .collect();
    rows.sort_unstable_by_key(|r| std::cmp::Reverse(r.bytes()));
    let skipped = total - rows.len();
    (rows, skipped)
}

pub fn check_leftovers(candidates: &[(PathBuf, String)], rows: &[Row]) -> io::Result<()> {
    // An app can be reinstalled while the selection or macOS confirmation is open.
    for row in rows.iter().filter(|r| r.checked) {
        if !candidates
            .iter()
            .any(|(path, _)| Some(path.as_path()) == row.path())
        {
            return Err(io::Error::other(tr(
                "An app now owns this folder or its path has changed. Scan for leftovers again.",
            )));
        }
    }
    Ok(())
}

pub fn uninstall(
    home: &Path,
    app: &apps::AppInfo,
    parallel: bool,
) -> io::Result<(Vec<Row>, usize)> {
    let bundle = File::inspect(app.path.clone(), false)?;
    let mut rows = vec![Row {
        label: app.name.clone(),
        target: Target::File(bundle),
        checked: true,
    }];
    let mut skipped = 0;
    for result in parallel::map(parallel, apps::related(home, app), |path| {
        File::inspect(path, false)
    }) {
        match result {
            Ok(file) => rows.push(Row {
                label: tr("Related Data").into(),
                target: Target::File(file),
                checked: false,
            }),
            Err(_) => skipped += 1,
        }
    }
    rows[1..].sort_by_key(|r| std::cmp::Reverse(r.bytes()));
    Ok((rows, skipped))
}

pub fn disk_file(path: PathBuf) -> io::Result<Row> {
    let file = File::inspect_regular(path)?;
    Ok(Row {
        label: tr("File from Disk Map").into(),
        target: Target::File(file),
        checked: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cleanup::{Outcome, Removal, execute, execution::execute_with};
    use std::{collections::BTreeSet, fs, os::unix::fs::MetadataExt};

    #[test]
    fn inaccessible_caches_remain_selectable_but_have_no_deletion_targets() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("home");
        let system = root.join("system");
        let safari = home.join("Library/Caches/com.apple.Safari");
        let pip = home.join(".cache/pip");
        fs::create_dir_all(&safari).unwrap();
        fs::create_dir_all(&pip).unwrap();
        fs::create_dir_all(system.join("Applications/Firefox.app")).unwrap();
        let groups = system::scan(&home, &system);
        fs::remove_dir(&safari).unwrap();
        fs::remove_dir(&pip).unwrap();
        let (categories, skipped) = inspect_groups(&home, groups, false);
        assert_eq!(skipped, 2);
        for id in ["safari-cache", "pip-cache", "firefox-cache"] {
            let category = categories.iter().find(|c| c.id == id).unwrap();
            assert!(category.rows.is_empty());
            assert_eq!(category.unavailable, id != "firefox-cache");
        }
    }

    #[test]
    fn cache_preview_and_removal_leave_other_tools_profiles_and_slack_intact() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("home");
        let system = root.join("system");
        let selected = [
            ".npm/_cacache",
            "Go/pkg/mod/cache",
            ".cache/uv",
            "Library/Caches/uv",
            "Library/Caches/Yandex/YandexBrowser",
            "Library/Application Support/Yandex/YandexBrowser/Default/GPUCache",
            "Library/Application Support/discord/Code Cache",
            "Library/Caches/Other",
        ]
        .map(|p| home.join(p));
        let protected = [
            "Library/pnpm/store",
            ".cache/pip",
            "Library/Caches/pypoetry/artifacts",
            "Library/Caches/pypoetry/virtualenvs/env",
            "Library/Caches/Google/Chrome",
            "Library/Caches/com.apple.Safari",
            "Library/Caches/com.tinyspeck.slackmacgap",
            "Library/Caches/com.tinyspeck.slackmacgap.ShipIt",
            "Library/Caches/Slack",
            "Library/Application Support/Slack/Cache",
            "Library/Application Support/discord/Local Storage",
            "Library/Application Support/Yandex/YandexBrowser/Default/Network",
        ]
        .map(|p| home.join(p));
        let system_slack = system.join("Library/Caches/com.tinyspeck.slackmacgap");
        for path in selected.iter().chain(&protected).chain([&system_slack]) {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("data"), [1; 4096]).unwrap();
        }
        let (categories, skipped) = inspect_groups(&home, system::scan(&home, &system), true);
        assert_eq!(skipped, 0);
        let ids = [
            "npm-cache",
            "go-mod-cache",
            "uv-cache",
            "yandex-cache",
            "discord-cache",
            "user-caches",
            "system-caches",
        ];
        let rows: Vec<_> = categories
            .into_iter()
            .filter(|c| ids.contains(&c.id))
            .flat_map(|c| c.rows)
            .collect();
        let preview: BTreeSet<_> = rows.iter().map(|r| r.path().unwrap()).collect();
        assert_eq!(preview, selected.iter().map(|p| p.as_path()).collect());
        let bytes = selected
            .iter()
            .flat_map(|p| [p.clone(), p.join("data")])
            .map(|p| p.metadata().unwrap().blocks() * 512)
            .sum::<u64>();
        assert_eq!(rows.iter().map(Row::bytes).sum::<u64>(), bytes);
        let report = execute_with(&home, rows, Removal::Delete, true, |_| {
            panic!("unexpected authorization")
        });
        assert_eq!(report.items.len(), selected.len());
        assert!(
            report
                .items
                .iter()
                .all(|item| item.outcome == Outcome::Success)
        );
        assert_eq!(
            report.items.iter().map(|item| item.bytes).sum::<u64>(),
            bytes
        );
        assert!(selected.iter().all(|p| !p.exists()));
        for path in protected.iter().chain([&system_slack]) {
            assert_eq!(fs::read(path.join("data")).unwrap(), [1; 4096]);
        }
    }

    #[test]
    fn leftovers_require_individual_consent_and_a_still_missing_owner() {
        let temp = tempfile::tempdir().unwrap();
        let system = temp.path().canonicalize().unwrap();
        let home = system.join("home");
        let find = || apps::leftovers::find_under(&home, &system, |_| false).unwrap();
        let support = home.join("Library/Application Support");
        let removed = support.join("test.cleanup.orphan-one");
        let kept = support.join("test.cleanup.orphan-two");
        for path in [&removed, &kept] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("profile"), b"keep unless selected").unwrap();
        }
        let (mut rows, _) = leftovers(find(), true);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| !r.checked));
        rows.iter_mut()
            .find(|r| r.path() == Some(&removed))
            .unwrap()
            .checked = true;
        check_leftovers(&find(), &rows).unwrap();
        let report = execute(&home, rows, Removal::Delete, true);
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].outcome, Outcome::Success);
        assert!(!removed.exists());
        assert!(kept.join("profile").is_file());

        let (mut rows, _) = leftovers(find(), false);
        rows.iter_mut()
            .find(|r| r.path() == Some(&kept))
            .unwrap()
            .checked = true;
        let contents = home.join("Applications/Reinstalled.app/Contents");
        fs::create_dir_all(&contents).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert(
            "CFBundleIdentifier".into(),
            "test.cleanup.orphan-two".into(),
        );
        plist::Value::Dictionary(info)
            .to_file_binary(contents.join("Info.plist"))
            .unwrap();
        assert!(check_leftovers(&find(), &rows).is_err());
        assert!(kept.join("profile").is_file());
    }
}
