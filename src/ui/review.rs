use super::*;
use crate::i18n::tr;

#[derive(Default)]
struct Actions {
    trash: usize,
    delete: usize,
    commands: usize,
    erase_simulators: bool,
}

impl Actions {
    fn selected(rows: &[Row], mode: Removal) -> Self {
        let mut actions = Self::default();
        for row in rows.iter().filter(|row| row.checked) {
            if let cleanup::Target::Command(command) = &row.target {
                actions.commands += 1;
                actions.erase_simulators |=
                    matches!(command, crate::system::Command::EraseSimulators);
            } else if row.irreversible(mode) {
                actions.delete += 1;
            } else {
                actions.trash += 1;
            }
        }
        actions
    }

    fn count(&self) -> usize {
        self.trash + self.delete + self.commands
    }

    fn labels(&self) -> (&'static str, &'static str) {
        if self.commands > 0 || (self.trash > 0 && self.delete > 0) {
            (tr("Run Actions…"), tr("Run Actions"))
        } else if self.delete > 0 {
            (tr("Delete Permanently…"), tr("Delete Permanently"))
        } else {
            (tr("Move to Trash…"), tr("Move to Trash"))
        }
    }

    fn summary(&self) -> String {
        let mut lines = Vec::new();
        if self.delete > 0 {
            lines.push(trf!(
                "Delete Permanently: {}. These items will skip the Trash. This can't be undone.",
                self.delete
            ));
        }
        if self.trash > 0 {
            lines.push(trf!(
                "Move to Trash: {}. To free disk space, empty the Trash.",
                self.trash
            ));
        }
        if self.commands > 0 {
            lines.push(trf!(
                "Commands to run: {}. They can't be undone.",
                self.commands
            ));
        }
        if self.erase_simulators {
            lines.push(
                tr("All simulators will stop. Their apps and data will be permanently erased.")
                    .into(),
            );
        }
        lines.join("\n")
    }
}

fn drive_cache_selected(rows: &[Row], home: &Path) -> bool {
    let drive = home.join("Library/Application Support/Google/DriveFS");
    rows.iter().filter(|row| row.checked).any(|row| {
        row.path().is_some_and(|path| {
            path.ends_with("content_cache") && path.parent().and_then(Path::parent) == Some(&drive)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_checked_targets_require_closing_apps_and_warn_about_erasing_devices() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let account = home.join("Library/Application Support/Google/DriveFS/account");
        std::fs::create_dir_all(&account).unwrap();
        let cache = account.join("content_cache");
        let other = home.join("content_cache");
        std::fs::write(&cache, b"cache").unwrap();
        std::fs::write(&other, b"unrelated").unwrap();
        let mut rows = [
            cleanup::disk_file(cache).unwrap(),
            Row {
                label: "Simulators".into(),
                target: cleanup::Target::Command(crate::system::Command::EraseSimulators),
                checked: false,
            },
            cleanup::disk_file(other).unwrap(),
        ];
        rows[0].checked = false;
        rows[2].checked = true;
        assert!(!drive_cache_selected(&rows, &home));
        assert_eq!(Actions::selected(&rows, Removal::Trash).commands, 0);
        rows[0].checked = true;
        assert!(drive_cache_selected(&rows, &home));
        rows[1].checked = true;
        let actions = Actions::selected(&rows, Removal::Trash);
        assert!(actions.summary().lines().any(|line| {
            line == tr("All simulators will stop. Their apps and data will be permanently erased.")
        }));
        assert_eq!(actions.commands, 1);
    }
}

impl Cleanup {
    pub(super) fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let batch = (self.page == Page::Apps).then(|| self.app_batch());
        let Some(review) = batch.as_ref().or(self.review.as_ref()) else {
            return;
        };
        let removal = self.removal;
        let parallel = self.parallel;
        let actions = Actions::selected(&review.rows, removal);
        if actions.count() == 0 || self.executing {
            return;
        }
        let drive = self.page == Page::System && drive_cache_selected(&review.rows, &self.home);
        let simulators = actions.erase_simulators;
        let running_apps = move |this: &Self| match this.page {
            Page::Apps => programs::RunningApps::selected(&this.apps),
            Page::System => programs::RunningApps::for_system(simulators, drive),
            _ => programs::RunningApps::default(),
        };
        let running = running_apps(self);
        let mut detail = actions.summary();
        let mut accept = actions.labels().1;
        if !running.is_empty() {
            detail = trf!(
                "Quit these apps before removing items: {}? Save changes in open documents.\n\n{}",
                running.names(),
                detail
            );
            accept = match removal {
                _ if actions.commands > 0 => tr("Quit and Run Actions"),
                Removal::Delete => tr("Quit and Delete Permanently"),
                Removal::Trash => tr("Quit and Move to Trash"),
            };
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &review.title,
            Some(&detail),
            &[
                PromptButton::cancel(tr("Cancel")),
                PromptButton::new(accept),
            ],
            cx,
        );
        self.executing = true;
        cx.spawn_in(window, async move |entity, cx| {
            let mut confirmed = matches!(answer.await, Ok(1));
            if confirmed && !running.is_empty() {
                if entity
                    .update(cx, |this, cx| {
                        this.busy = Some(tr("Quitting apps…"));
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
                confirmed = running.close(cx).await;
            }
            let _ = entity.update(cx, |this, cx| {
                this.busy = None;
                if !confirmed {
                    this.executing = false;
                    cx.notify();
                    return;
                }
                let still_running = running_apps(this);
                if !still_running.is_empty() {
                    this.executing = false;
                    this.message = Some(trf!(
                        "These apps are still running: {}. Nothing was removed. Quit the apps and try again.",
                        still_running.names()
                    ));
                    cx.notify();
                    return;
                }
                let rows = batch.or_else(|| this.review.take()).unwrap().rows;
                let home = this.home.clone();
                let leftovers = this.page == Page::Leftovers;
                this.map.clear();
                this.work(
                    tr("Running selected actions…"),
                    cx,
                    move || {
                        if leftovers {
                            cleanup::check_leftovers(&apps::leftovers::find(&home)?, &rows)?;
                        }
                        let report = cleanup::execute(&home, rows, removal, parallel);
                        disk::cache::clear(&home);
                        Ok::<_, std::io::Error>(report)
                    },
                    |this, result| {
                        this.executing = false;
                        match result {
                            Ok(report) => {
                                this.report = Some(report::ReportView::new(report));
                                this.categories.clear();
                                this.app_version += 1;
                                this.apps.clear();
                            }
                            Err(e) => this.message = Some(e.to_string()),
                        }
                    },
                );
            });
        })
        .detach();
    }

    pub(super) fn review_view(&self, review: &Review, cx: &mut Context<Self>) -> Div {
        let bytes = review
            .rows
            .iter()
            .filter(|r| r.checked)
            .map(Row::bytes)
            .sum();
        let actions = Actions::selected(&review.rows, self.removal);
        let irreversible = actions.commands + actions.delete > 0;
        let count = actions.count();
        let all = count == review.rows.len();
        let subtitle = match self.page {
            Page::Apps | Page::Settings => unreachable!(),
            Page::System => {
                tr("Deselect items you want to keep. This won't change your saved categories.")
            }
            Page::Leftovers => tr(
                "These folders may contain projects and profiles. Check their contents in Finder.",
            ),
            Page::Map => tr("Check the full path of the selected file."),
        };
        let total = review.rows.len();
        column()
            .flex_1()
            .child(
                line()
                    .h(px(96.))
                    .flex_none()
                    .child(heading(review.title.clone(), subtitle))
                    .child(
                        plain("back", tr("Back")).on_click(cx.listener(|this, _, _, cx| {
                            if this.page == Page::Leftovers {
                                this.navigate(Page::Apps, cx);
                            } else if !this.executing {
                                this.review = None;
                                cx.notify();
                            }
                        })),
                    ),
            )
            .child(
                line()
                    .justify_between()
                    .pb_2()
                    .flex_none()
                    .child(secondary(trf!(
                        "Items: {}     Skipped: {}",
                        total,
                        review.skipped
                    )))
                    .when(total > 1 && self.page != Page::Leftovers, |el| {
                        el.child(
                            button(
                                "toggle-all",
                                if all {
                                    tr("Deselect All")
                                } else {
                                    tr("Select All")
                                },
                            )
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if this.executing {
                                        return;
                                    }
                                    for row in &mut this.review.as_mut().unwrap().rows {
                                        row.checked = !all;
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .when(self.page == Page::Leftovers && total == 0, |el| {
                el.child(activity::centered(
                    column()
                        .child(label(tr("No matching folders found")))
                        .child(secondary(if review.skipped == 0 {
                            tr("Checked the Application Support folders.")
                        } else {
                            tr("Some folders couldn't be read.")
                        })),
                ))
            })
            .when(self.page == Page::Map, |el| {
                el.child(
                    div()
                        .pb_3()
                        .opacity(0.75)
                        .child(review.rows[0].path().unwrap().display().to_string()),
                )
            })
            .child(
                uniform_list(
                    "review-rows",
                    total,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        let review = this.review.as_ref().unwrap();
                        range
                            .map(|ix| {
                                let row = &review.rows[ix];
                                let path = row.path().map(|p| p.display().to_string());
                                let name = path.clone().unwrap_or_else(|| row.label.clone());
                                let detail = if row.irreversible(this.removal) {
                                    trf!("Can't be undone · {}", row.label)
                                } else {
                                    row.label.clone()
                                };
                                line()
                                    .w_full()
                                    .h(px(64.))
                                    .border_b_1()
                                    .border_color(rgba(LINE))
                                    .child(
                                        checkbox(("review", ix), name.clone(), row.checked)
                                            .child(
                                                column()
                                                    .flex_1()
                                                    .gap_1()
                                                    .child(label(name).text_ellipsis_middle())
                                                    .child(secondary(detail).when(
                                                        row.irreversible(this.removal),
                                                        |el| {
                                                            el.text_color(this.warning())
                                                                .opacity(1.)
                                                        },
                                                    )),
                                            )
                                            .when(path.is_some(), |el| {
                                                el.child(label(size(row.bytes())))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.executing {
                                                    return;
                                                }
                                                let row =
                                                    &mut this.review.as_mut().unwrap().rows[ix];
                                                row.checked = !row.checked;
                                                cx.notify();
                                            })),
                                    )
                                    .when_some(row.path(), |el, path| {
                                        el.child(reveal(("finder", ix), path))
                                    })
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
            .child(
                footer()
                    .child(
                        column()
                            .gap_1()
                            .child(label(trf!("Selected: {}  ·  {}", count, size(bytes))))
                            .child(
                                secondary(if count == 0 {
                                    tr("Select items to clean up.")
                                } else if actions.commands > 0 {
                                    tr("Some actions can't be undone. The size shown excludes commands.")
                                } else if actions.delete > 0 {
                                    tr("Permanent deletion can't be undone.")
                                } else {
                                    tr("To free disk space, empty the Trash.")
                                })
                                .when(irreversible, |el| el.text_color(self.warning()).opacity(1.)),
                            ),
                    )
                    .child(
                        primary(
                            "confirm",
                            if count == 0 {
                                tr("Confirm…")
                            } else {
                                actions.labels().0
                            },
                            count > 0,
                        )
                        .when(count > 0, |el| {
                            el.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)))
                        }),
                    ),
            )
    }
}
