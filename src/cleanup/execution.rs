use super::{Removal, Row, Target, authorization};
use crate::parallel;
use rayon::prelude::*;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    Delete,
    Trash,
    Command,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failed(String),
    Cancelled,
    Skipped,
}

pub struct ResultItem {
    pub label: String,
    pub path: Option<PathBuf>,
    pub bytes: u64,
    pub operation: Operation,
    pub outcome: Outcome,
}

pub struct Report {
    pub items: Vec<ResultItem>,
}

enum Step {
    Local,
    Protected,
    Done(Outcome),
}

impl Step {
    fn plan(
        result: io::Result<Option<authorization::Action>>,
        actions: &mut Vec<authorization::Action>,
    ) -> Self {
        match result {
            Ok(Some(action)) => {
                actions.push(action);
                Self::Protected
            }
            Ok(None) => Self::Local,
            Err(error) => Self::Done(Outcome::Failed(error.to_string())),
        }
    }
}

// Commands and conflicting paths are barriers between batches.
fn independent_prefix(rows: &[Row], steps: &[Step], removal: Removal) -> usize {
    let mut count = 0;
    for (row, step) in rows.iter().zip(steps).take(parallel::LIMIT) {
        let Target::File(file) = &row.target else {
            break;
        };
        if !matches!(step, Step::Local)
            || rows[..count].iter().any(|other| {
                let Target::File(previous) = &other.target else {
                    unreachable!()
                };
                file.conflicts_with(previous, removal)
            })
        {
            break;
        }
        count += 1;
    }
    count.max(1)
}

fn run_local(
    home: &Path,
    rows: &[Row],
    removal: Removal,
    steps: &mut [Step],
    parallel: bool,
    mut fallback: Option<&mut Vec<authorization::Action>>,
) -> bool {
    let after_prompt = fallback.is_none();
    let pool = if parallel && rows.len() > 1 {
        parallel::pool()
    } else {
        None
    };
    let apply = |row: &Row| match &row.target {
        Target::Command(command) => command.run(),
        Target::File(file) => file.apply(home, removal, after_prompt),
    };
    let mut start = 0;
    while start < rows.len() {
        if !matches!(steps[start], Step::Local) {
            start += 1;
            continue;
        }
        let count = if pool.is_some() {
            independent_prefix(&rows[start..], &steps[start..], removal)
        } else {
            1
        };
        let batch = &rows[start..start + count];
        let mut results = [const { Ok(()) }; parallel::LIMIT];
        if count > 1
            && let Some(pool) = pool
        {
            pool.install(|| {
                batch
                    .par_iter()
                    .zip(&mut results[..count])
                    .for_each(|(row, result)| {
                        *result = objc2::rc::autoreleasepool(|_| apply(row));
                    });
            });
        } else {
            results[0] = apply(&batch[0]);
        }
        let mut cancelled = false;
        for ((row, step), result) in batch.iter().zip(&mut steps[start..]).zip(results) {
            *step = match result {
                Ok(()) => Step::Done(Outcome::Success),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    cancelled = true;
                    Step::Done(Outcome::Cancelled)
                }
                Err(error) => {
                    if error.kind() == io::ErrorKind::PermissionDenied
                        && let Target::File(file) = &row.target
                        && let Some(actions) = fallback.as_deref_mut()
                    {
                        Step::plan(file.prepare(home, removal, true), actions)
                    } else {
                        Step::Done(Outcome::Failed(error.to_string()))
                    }
                }
            };
        }
        if cancelled {
            return false;
        }
        start += count;
    }
    true
}

pub fn execute(home: &Path, rows: Vec<Row>, removal: Removal, parallel: bool) -> Report {
    execute_with(home, rows, removal, parallel, authorization::authorize)
}

pub(super) fn execute_with(
    home: &Path,
    mut rows: Vec<Row>,
    removal: Removal,
    parallel: bool,
    authorize: impl FnOnce(&[authorization::Action]) -> io::Result<Vec<io::Result<()>>>,
) -> Report {
    rows.retain(|row| row.checked);
    let mut actions = Vec::new();
    let prepared = parallel::map(parallel && rows.len() > 1, &rows, |row| match &row.target {
        Target::File(file) => file.prepare(home, removal, false),
        Target::Command(command) => Ok(command.admin().map(authorization::Action::command)),
    });
    let mut steps: Vec<_> = prepared
        .into_iter()
        .map(|action| Step::plan(action, &mut actions))
        .collect();

    // Ask before touching local files if protected work is known. Otherwise only
    // actual permission failures can trigger the one request for this batch.
    let prompt_first = !actions.is_empty();
    let proceed = prompt_first
        || run_local(
            home,
            &rows,
            removal,
            &mut steps,
            parallel,
            Some(&mut actions),
        );
    if proceed && !actions.is_empty() {
        let protected = steps.iter_mut().filter(|s| matches!(s, Step::Protected));
        match authorize(&actions) {
            Ok(results) => {
                for (step, result) in protected.zip(results) {
                    *step = Step::Done(match result {
                        Ok(()) => Outcome::Success,
                        Err(error) => Outcome::Failed(error.to_string()),
                    });
                }
                if prompt_first {
                    run_local(home, &rows, removal, &mut steps, parallel, None);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                if let Some(first) = protected.into_iter().next() {
                    *first = Step::Done(Outcome::Cancelled);
                }
            }
            Err(error) => {
                for step in protected {
                    *step = Step::Done(Outcome::Failed(error.to_string()));
                }
            }
        }
    }

    let items = rows
        .into_iter()
        .zip(steps)
        .map(|(row, step)| {
            let operation = match &row.target {
                Target::Command(_) => Operation::Command,
                Target::File(_) if row.irreversible(removal) => Operation::Delete,
                Target::File(_) => Operation::Trash,
            };
            let bytes = row.bytes();
            let path = match row.target {
                Target::Command(_) => None,
                Target::File(file) => Some(file.path),
            };
            let outcome = match step {
                Step::Done(outcome) => outcome,
                Step::Local | Step::Protected => Outcome::Skipped,
            };
            ResultItem {
                label: row.label,
                path,
                bytes,
                operation,
                outcome,
            }
        })
        .collect();
    Report { items }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cleanup::{File, disk_file},
        system,
    };
    use std::{
        fs,
        os::unix::fs::{MetadataExt, symlink},
    };

    #[test]
    fn only_selected_trash_items_are_erased_and_links_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let selected = home.join(".Trash/selected");
        fs::create_dir_all(&selected).unwrap();
        let sibling = home.join(".Trash/keep");
        let outside = home.join("outside");
        for path in [&sibling, &outside, &selected.join("data")] {
            fs::write(path, [1; 8192]).unwrap();
        }
        symlink(&outside, selected.join("link")).unwrap();
        let file = File::inspect(selected.clone(), true).unwrap();
        assert!(file.bytes >= fs::metadata(selected.join("data")).unwrap().blocks() * 512);
        let rows = vec![
            Row {
                label: String::new(),
                target: Target::File(file),
                checked: true,
            },
            Row {
                label: String::new(),
                target: Target::File(File::inspect(sibling.clone(), true).unwrap()),
                checked: false,
            },
        ];
        execute(&home, rows, Removal::Trash, false);
        assert!(!selected.exists());
        assert!(sibling.exists());
        assert!(
            File::inspect(outside.clone(), true)
                .unwrap()
                .prepare(&home, Removal::Delete, false)
                .is_err()
        );
        assert!(outside.exists());
    }

    #[test]
    fn permanent_deletion_matches_preview_and_protects_unchecked_neighbours() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let bundle = home.join("Demo.app");
        let keep = home.join("keep");
        let disk = home.join("disk");
        fs::create_dir(&bundle).unwrap();
        fs::write(bundle.join("payload"), [3; 8192]).unwrap();
        fs::write(&keep, b"protected").unwrap();
        fs::write(&disk, [4; 4096]).unwrap();
        symlink(&keep, bundle.join("alias")).unwrap();
        let mut unchecked = disk_file(keep.clone()).unwrap();
        unchecked.checked = false;
        let rows = vec![
            Row {
                label: "Demo".into(),
                target: Target::File(File::inspect(bundle.clone(), false).unwrap()),
                checked: true,
            },
            disk_file(disk.clone()).unwrap(),
            unchecked,
        ];
        assert!(!rows[0].irreversible(Removal::Trash));
        assert!(rows[0].irreversible(Removal::Delete));
        let preview: Vec<_> = rows
            .iter()
            .filter(|r| r.checked)
            .map(|r| r.path().unwrap())
            .collect();
        assert_eq!(preview, [bundle.as_path(), disk.as_path()]);
        let expected = [
            &bundle,
            &bundle.join("payload"),
            &bundle.join("alias"),
            &disk,
        ]
        .iter()
        .map(|p| p.symlink_metadata().unwrap().blocks() * 512)
        .sum::<u64>();
        assert_eq!(
            rows.iter()
                .filter(|r| r.checked)
                .map(Row::bytes)
                .sum::<u64>(),
            expected
        );
        let report = execute(&home, rows, Removal::Delete, false);
        assert_eq!(report.items.len(), 2);
        assert!(report.items.iter().all(
            |item| item.outcome == Outcome::Success && item.operation == Operation::Delete
        ));
        assert_eq!(
            report.items.iter().map(|item| item.bytes).sum::<u64>(),
            expected
        );
        assert!(!bundle.exists() && !disk.exists());
        assert_eq!(fs::read(keep).unwrap(), b"protected");
    }

    #[test]
    fn both_modes_report_the_original_order_across_batches_and_skip_replaced_files() {
        for parallel in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let home = temp.path().canonicalize().unwrap();
            let paths =
                ["z", "a", "m", "b", "stale", "y", "x", "c", "k", "e"].map(|name| home.join(name));
            let rows = paths
                .iter()
                .map(|path| {
                    fs::write(path, b"old").unwrap();
                    disk_file(path.clone()).unwrap()
                })
                .collect();
            fs::rename(&paths[4], home.join("moved")).unwrap();
            fs::write(&paths[4], b"replacement").unwrap();
            let report = execute_with(&home, rows, Removal::Delete, parallel, |_| {
                panic!("unexpected authorization")
            });
            assert!(
                report
                    .items
                    .iter()
                    .map(|i| i.path.as_ref().unwrap())
                    .eq(&paths)
            );
            for (i, item) in report.items.iter().enumerate() {
                if i == 4 {
                    assert!(matches!(item.outcome, Outcome::Failed(_)));
                    assert_eq!(fs::read(&paths[i]).unwrap(), b"replacement");
                } else {
                    assert_eq!(item.outcome, Outcome::Success);
                    assert!(!paths[i].exists());
                }
            }
        }
    }

    #[test]
    fn incompatible_targets_never_run_in_the_same_batch() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let parent = home.join("top");
        let file = parent.join("Cache");
        let link = home.join("hardlink");
        let similar = home.join("cache");
        fs::create_dir(&parent).unwrap();
        fs::write(&file, b"data").unwrap();
        fs::hard_link(&file, &link).unwrap();
        fs::write(&similar, b"other").unwrap();
        let rows = [file, link, similar, parent].map(|path| Row {
            label: String::new(),
            target: Target::File(File::inspect(path, false).unwrap()),
            checked: true,
        });
        let pair = |i: usize, j: usize, mode| {
            independent_prefix(
                &[rows[i].clone(), rows[j].clone()],
                &[Step::Local, Step::Local],
                mode,
            )
        };
        assert_eq!(pair(0, 1, Removal::Delete), 1);
        assert_eq!(pair(0, 2, Removal::Trash), 1);
        assert_eq!(pair(0, 2, Removal::Delete), 2);
        assert_eq!(pair(0, 3, Removal::Delete), 1);
        assert_eq!(pair(3, 0, Removal::Delete), 1);
    }

    #[test]
    fn cancellation_of_one_request_for_protected_files_and_commands_stops_local_work() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let locked = home.join("locked");
        fs::create_dir(&locked).unwrap();
        let paths = [home.join("local"), locked.join("a"), locked.join("b")];
        let mut rows: Vec<_> = paths
            .iter()
            .map(|path| {
                fs::write(path, "keep").unwrap();
                disk_file(path.clone()).unwrap()
            })
            .collect();
        for command in [
            system::Command::FlushDns,
            system::Command::ReloadMdns,
            system::Command::Purge,
        ] {
            rows.push(Row {
                label: format!("{command:?}"),
                target: Target::Command(command),
                checked: true,
            });
        }
        let mut unchecked = rows.last().unwrap().clone();
        unchecked.checked = false;
        rows.push(unchecked);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        let mut requested = 0;
        let report = execute_with(&home, rows, Removal::Delete, true, |actions| {
            requested = actions.len();
            Err(io::Error::from(io::ErrorKind::Interrupted))
        });
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            requested,
            if unsafe { libc::geteuid() } == 0 {
                3
            } else {
                5
            }
        );
        assert_eq!(report.items.len(), 6);
        assert_eq!(
            report
                .items
                .iter()
                .filter(|i| i.outcome == Outcome::Cancelled)
                .count(),
            1
        );
        assert_eq!(
            report
                .items
                .iter()
                .filter(|i| i.outcome == Outcome::Skipped)
                .count(),
            5
        );
        assert!(paths.iter().all(|p| p.exists()));
    }

    #[test]
    fn protected_results_stay_with_their_own_rows_and_local_failures_are_not_retried() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let first = home.join("first");
        let second = home.join("second");
        fs::write(&first, "first").unwrap();
        fs::write(&second, "second").unwrap();
        let command = |cmd| Row {
            label: String::new(),
            target: Target::Command(cmd),
            checked: true,
        };
        let rows = vec![
            command(system::Command::FlushDns),
            disk_file(first.clone()).unwrap(),
            command(system::Command::Purge),
            disk_file(second.clone()).unwrap(),
        ];
        let report = execute_with(&home, rows, Removal::Delete, true, |actions| {
            assert_eq!(actions.len(), 2);
            fs::write(&second, "modified during prompt").unwrap();
            Ok(vec![Err(io::Error::other("denied")), Ok(())])
        });
        assert_eq!(report.items[0].outcome, Outcome::Failed("denied".into()));
        assert_eq!(report.items[1].outcome, Outcome::Success);
        assert_eq!(report.items[2].outcome, Outcome::Success);
        assert!(matches!(report.items[3].outcome, Outcome::Failed(_)));
        assert!(!first.exists());
        assert_eq!(fs::read(second).unwrap(), b"modified during prompt");
    }
}
