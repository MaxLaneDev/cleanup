use super::*;
use crate::i18n::tr;
use gpui::{AsyncWindowContext, Image, img};
use objc2::rc::Retained;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use std::{
    cell::OnceCell,
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Program {
    info: apps::AppInfo,
    icon: OnceCell<Option<Arc<Image>>>,
    expanded: bool,
    selected: bool,
    files: Files,
}

const FINDING_FILES: &str = "Finding related files…";

enum Files {
    Unknown,
    Loading,
    Failed(String),
    Ready { rows: Vec<Row>, skipped: usize },
}

impl From<apps::AppInfo> for Program {
    fn from(info: apps::AppInfo) -> Self {
        Self {
            info,
            icon: OnceCell::new(),
            expanded: false,
            selected: false,
            files: Files::Unknown,
        }
    }
}

impl Program {
    fn select(&mut self, selected: bool) {
        self.selected = selected;
        if !selected && let Files::Ready { rows, .. } = &mut self.files {
            for row in &mut rows[1..] {
                row.checked = false;
            }
        }
    }

    fn detail(&self, ix: usize) -> Div {
        let text = match &self.files {
            Files::Unknown => self.info.path.display().to_string(),
            Files::Loading => {
                return activity::inline(("app-files-progress", ix), tr(FINDING_FILES));
            }
            Files::Failed(error) => trf!("Couldn't check for related files: {}", error),
            Files::Ready { rows, skipped } => {
                let mut text = trf!(
                    "{}  ·  Related items: {}",
                    self.info.bundle_id,
                    rows.len() - 1
                );
                if *skipped > 0 {
                    text.push_str(&trf!("  ·  Skipped: {}", skipped));
                }
                text
            }
        };
        secondary(text)
    }
}

// A shared container can appear under more than one app. Only submit it once.
fn chosen(programs: &[Program]) -> impl Iterator<Item = &Row> {
    let mut seen = HashSet::new();
    programs
        .iter()
        .filter(|app| app.selected)
        .flat_map(|app| match &app.files {
            Files::Ready { rows, .. } => rows.as_slice(),
            _ => &[],
        })
        .filter(move |r| r.checked && seen.insert(r.path()))
}

#[derive(Default)]
pub(super) struct RunningApps(Vec<(String, Retained<NSRunningApplication>)>);

impl RunningApps {
    pub(super) fn selected(programs: &[Program]) -> Self {
        let mut running = Vec::new();
        for app in programs.iter().filter(|app| app.selected) {
            let id = NSString::from_str(&app.info.bundle_id);
            let instances = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
            for instance in instances.iter() {
                // A second installation can have the same identifier. Never quit that copy.
                let path = instance.bundleURL().and_then(|url| url.to_file_path());
                if !instance.isTerminated() && path.as_ref() == Some(&app.info.path) {
                    running.push((app.info.name.clone(), instance));
                }
            }
        }
        Self(running)
    }

    pub(super) fn for_system(simulators: bool, drive: bool) -> Self {
        let mut running = Vec::new();
        let mut include = |id: &str, name: &str| {
            let instances = NSRunningApplication::runningApplicationsWithBundleIdentifier(
                &NSString::from_str(id),
            );
            for instance in instances.iter().filter(|app| !app.isTerminated()) {
                running.push((name.to_owned(), instance));
            }
        };
        if simulators {
            include("com.apple.iphonesimulator", "Simulator");
            include(
                "com.apple.CoreSimulator.CoreSimulatorService",
                "CoreSimulator",
            );
        }
        if drive {
            include("com.google.drivefs", "Google Drive");
        }
        Self(running)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn names(&self) -> String {
        let mut names: Vec<_> = self.0.iter().map(|(name, _)| name.as_str()).collect();
        names.dedup();
        names.join(", ")
    }

    async fn wait(&mut self, timeout: Duration, cx: &AsyncWindowContext) {
        let deadline = Instant::now() + timeout;
        loop {
            self.0.retain(|(_, app)| !app.isTerminated());
            if self.is_empty() || Instant::now() >= deadline {
                return;
            }
            // AppKit updates isTerminated only when the main run loop advances.
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
    }

    pub(super) async fn close(mut self, cx: &mut AsyncWindowContext) -> bool {
        for (_, app) in &self.0 {
            app.terminate();
        }
        self.wait(Duration::from_secs(10), cx).await;
        if self.is_empty() {
            return true;
        }

        let Ok(answer) = cx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                tr("Force Quit?"),
                Some(&trf!(
                    "These apps didn't quit: {}. Unsaved changes may be lost. If you cancel, Cleanup won't remove anything.",
                    self.names()
                )),
                &[
                    PromptButton::cancel(tr("Cancel")),
                    PromptButton::new(tr("Force Quit")),
                ],
                cx,
            )
        }) else {
            return false;
        };
        if !matches!(answer.await, Ok(1)) {
            return false;
        }
        for (_, app) in &self.0 {
            if !app.isTerminated() {
                app.forceTerminate();
            }
        }
        self.wait(Duration::from_secs(3), cx).await;
        true
    }
}

impl Cleanup {
    pub(super) fn app_batch(&self) -> Review {
        let names = self
            .apps
            .iter()
            .filter(|a| a.selected)
            .map(|a| a.info.name.as_str())
            .collect::<Vec<_>>();
        Review {
            title: trf!("Remove these apps: {}?", names.join(", ")),
            rows: chosen(&self.apps).cloned().collect(),
            skipped: 0,
        }
    }

    fn inspect_app(&mut self, ix: usize, toggle: bool, cx: &mut Context<Self>) {
        let app = &mut self.apps[ix];
        if toggle {
            app.select(!app.selected);
            app.expanded = app.selected;
        } else {
            app.expanded = !app.expanded;
        }
        cx.notify();
        if !app.expanded || !matches!(app.files, Files::Unknown | Files::Failed(_)) {
            return;
        }
        app.files = Files::Loading;
        let info = app.info.clone();
        let home = self.home.clone();
        let version = self.app_version;
        let parallel = self.parallel;
        let task = cx.background_spawn(async move { cleanup::uninstall(&home, &info, parallel) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                if version != this.app_version {
                    return;
                }
                let app = &mut this.apps[ix];
                app.files = match result {
                    Ok((rows, skipped)) => Files::Ready { rows, skipped },
                    Err(e) => {
                        app.selected = false;
                        Files::Failed(e.to_string())
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn app_row(&self, ix: usize, cx: &mut Context<Self>) -> Div {
        let app = &self.apps[ix];
        let name = &app.info.name;
        let icon = app.icon.get_or_init(|| native::app_icon(&app.info.path));
        let mut row = line()
            .w_full()
            .h(px(58.))
            .gap_1()
            .rounded_xl()
            .when(app.selected, |el| el.bg(rgba(SELECTED)))
            .child(
                check_control(("pick-app", ix), trf!("Select {}", name), app.selected)
                    .w(px(42.))
                    .h_full()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, _, cx| this.inspect_app(ix, true, cx))),
            );
        let mut expand = control(
            ("expand-app", ix),
            if app.expanded {
                trf!("Collapse {}", name)
            } else {
                trf!("Expand {}", name)
            },
        )
        .min_w_0()
        .flex_1()
        .h_full()
        .gap_3()
        .pr_3()
        .hover(|el| el.bg(rgba(HOVER)))
        .child(
            div()
                .size(px(38.))
                .flex_none()
                .when_some(icon.clone(), |el, image| el.child(img(image).size_full())),
        )
        .child(
            column()
                .flex_1()
                .gap_1()
                .child(label(name.clone()))
                .child(app.detail(ix)),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.inspect_app(ix, false, cx)));
        if let Files::Ready { rows, .. } = &app.files {
            expand = expand.child(label(size(rows[0].bytes())));
            if app.expanded && rows.len() > 1 {
                let all = rows[1..].iter().all(|row| row.checked);
                row = row.child(expand.child(chevron(true))).child(
                    plain(
                        ("app-data", ix),
                        if all {
                            tr("Deselect Data")
                        } else {
                            tr("Select All Data")
                        },
                    )
                    .mr_2()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let app = &mut this.apps[ix];
                        if let Files::Ready { rows, .. } = &mut app.files {
                            for row in &mut rows[1..] {
                                row.checked = !all;
                            }
                            if !all {
                                app.selected = true;
                            }
                        }
                        cx.notify();
                    })),
                );
                return row;
            }
        }
        row.child(expand.child(chevron(app.expanded)))
    }

    fn data_row(&self, ix: usize, file: usize, cx: &mut Context<Self>) -> Div {
        let Files::Ready { rows, .. } = &self.apps[ix].files else {
            unreachable!()
        };
        let row = &rows[file];
        let path = row.path().unwrap();
        let name = path
            .strip_prefix(&self.home)
            .map(|p| format!("~/{}", p.display()))
            .unwrap_or_else(|_| path.display().to_string());
        line()
            .w_full()
            .h(px(58.))
            .pl_10()
            .pr_2()
            .gap_2()
            .child(
                checkbox(format!("file-{ix}-{file}"), name.clone(), row.checked)
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(label(
                                path.file_name().unwrap().to_string_lossy().into_owned(),
                            ))
                            .child(secondary(name).text_ellipsis_middle()),
                    )
                    .child(label(size(row.bytes())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let app = &mut this.apps[ix];
                        if let Files::Ready { rows, .. } = &mut app.files {
                            rows[file].checked = !rows[file].checked;
                            if rows[file].checked {
                                app.selected = true;
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(reveal(format!("reveal-{ix}-{file}"), path))
    }

    pub(super) fn apps_view(&self, cx: &mut Context<Self>) -> Div {
        let mut visible = Vec::with_capacity(self.apps.len());
        let mut count = 0;
        let mut pending = false;
        for (ix, app) in self.apps.iter().enumerate() {
            visible.push((ix, 0));
            if app.selected {
                count += 1;
                pending |= !matches!(app.files, Files::Ready { .. });
            }
            if app.expanded
                && let Files::Ready { rows, .. } = &app.files
            {
                visible.extend((1..rows.len()).map(|file| (ix, file)));
            }
        }
        let (files, bytes) =
            chosen(&self.apps).fold((0usize, 0u64), |(n, b), row| (n + 1, b + row.bytes()));
        let enabled = count > 0 && !pending;
        let list = uniform_list(
            "apps",
            visible.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let (ix, file) = visible[index];
                        if file == 0 {
                            this.app_row(ix, cx)
                        } else {
                            this.data_row(ix, file, cx)
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();
        column()
            .flex_1()
            .child(
                line()
                    .h(px(92.))
                    .flex_none()
                    .child(heading(
                        tr("Apps"),
                        tr("Expand an app to see its data. Selecting data also selects the app."),
                    ))
                    .child(secondary(trf!("Found: {}", self.apps.len())))
                    .child(plain("leftovers", tr("App Leftovers…")).on_click(
                        cx.listener(|this, _, _, cx| this.navigate(Page::Leftovers, cx)),
                    )),
            )
            .child(list)
            .child(
                footer()
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(if pending {
                                activity::inline("selected-apps-progress", tr(FINDING_FILES))
                            } else {
                                label(trf!(
                                    "Apps: {}  ·  Data items: {}  ·  {}",
                                    count,
                                    files.saturating_sub(count),
                                    size(bytes)
                                ))
                            })
                            .child(
                                secondary(if self.removal == Removal::Delete {
                                    tr("Selected apps and data will be deleted permanently.")
                                } else {
                                    tr("Check shared folders. Other apps may use them.")
                                })
                                .when(self.removal == Removal::Delete, |el| {
                                    el.text_color(self.warning()).opacity(1.)
                                }),
                            ),
                    )
                    .when(count > 0, |el| {
                        el.child(
                            button("clear-apps", tr("Deselect All")).on_click(cx.listener(
                                |this, _, _, cx| {
                                    for app in &mut this.apps {
                                        app.select(false);
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(
                        primary(
                            "remove-apps",
                            if self.removal == Removal::Delete {
                                tr("Delete Permanently…")
                            } else {
                                tr("Move to Trash…")
                            },
                            enabled,
                        )
                        .when(enabled, |el| {
                            el.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)))
                        }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_has_only_checked_apps_and_deduplicates_shared_data() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let shared = root.join("shared");
        std::fs::write(&shared, b"shared").unwrap();
        let mut apps = ["One", "Two", "Three"].map(|name| {
            let path = root.join(name);
            std::fs::write(&path, name).unwrap();
            let mut app = Program::from(apps::AppInfo {
                name: name.into(),
                path: path.clone(),
                bundle_id: format!("test.{name}"),
            });
            app.files = Files::Ready {
                rows: vec![
                    cleanup::disk_file(path).unwrap(),
                    cleanup::disk_file(shared.clone()).unwrap(),
                ],
                skipped: 0,
            };
            app.selected = true;
            app
        });
        apps[2].select(false);
        let paths = chosen(&apps)
            .map(|r| r.path().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, [root.join("One"), shared, root.join("Two")]);
        apps[0].select(false);
        apps[1].select(false);
        apps[0].select(true);
        assert_eq!(
            chosen(&apps).map(Row::path).collect::<Vec<_>>(),
            [Some(root.join("One").as_path())]
        );
    }
}
