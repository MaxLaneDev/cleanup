use super::*;
use crate::i18n::tr;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use std::{fs, io};

const PRIVACY: &str = "System Settings → Privacy & Security";
const FILES_AND_FOLDERS: &str = "Files & Folders";
const FULL_DISK: &str = "Full Disk Access";
const CHECKING_FOLDER: &str = "Checking access…";

#[derive(Default)]
pub(super) enum FolderCheck {
    #[default]
    Idle,
    Choosing,
    Reading(PathBuf),
}

fn settings_button(id: &'static str, pane: &'static str, title: &'static str) -> Stateful<Div> {
    plain(id, tr("Open System Settings"))
        .aria_label(title)
        .on_click(move |_, window, cx| {
            let address = NSString::from_str(&format!(
                "x-apple.systempreferences:com.apple.preference.security?{pane}"
            ));
            let opened = NSURL::URLWithString(&address)
                .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url));
            if !opened {
                let _ = window.prompt(
                    PromptLevel::Warning,
                    tr("Couldn’t open System Settings"),
                    Some(&trf!("Open {} → {}.", tr(PRIVACY), title)),
                    &[tr("OK")],
                    cx,
                );
            }
        })
}

fn access_row(title: &'static str, detail: Option<&'static str>, action: impl IntoElement) -> Div {
    line()
        .flex_none()
        .py_2()
        .border_b_1()
        .border_color(rgba(LINE))
        .child(
            column()
                .flex_1()
                .gap_1()
                .child(label(title))
                .children(detail.map(|text| secondary(text).whitespace_normal())),
        )
        .child(action)
}

fn read_folder(path: &Path) -> io::Result<()> {
    // Read one entry at most so an enumeration error isn't mistaken for access.
    fs::read_dir(path)?.next().transpose().map(|_| ())
}

fn folder_result(result: io::Result<()>) -> (PromptLevel, String) {
    match result {
        Ok(()) => (
            PromptLevel::Info,
            tr("Cleanup could read the list of files in this folder.").into(),
        ),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => (
            PromptLevel::Warning,
            trf!(
                "Permission denied. Check {} in System Settings.",
                tr(FILES_AND_FOLDERS)
            ),
        ),
        Err(error) => (
            PromptLevel::Warning,
            trf!("Couldn’t read the folder: {}", error),
        ),
    }
}

fn folder_button(id: &'static str, title: &'static str, enabled: bool) -> Stateful<Div> {
    plain(id, title).when(!enabled, |el| {
        el.opacity(0.5).cursor_default().tab_stop(false)
    })
}

impl Cleanup {
    fn check_access_folder(
        &mut self,
        path: PathBuf,
        name: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.access_check, FolderCheck::Idle) {
            return;
        }
        self.access_check = FolderCheck::Reading(path.clone());
        cx.notify();
        let task = cx.background_spawn(async move { read_folder(&path) });
        cx.spawn_in(window, async move |entity, cx| {
            let (level, detail) = folder_result(task.await);
            let _ = entity.update_in(cx, |this, window, cx| {
                this.access_check = FolderCheck::Idle;
                cx.notify();
                let _ = window.prompt(level, name, Some(&detail), &[tr("OK")], cx);
            });
        })
        .detach();
    }

    fn choose_access_folder(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !matches!(self.access_check, FolderCheck::Idle) {
            return;
        }
        self.access_check = FolderCheck::Choosing;
        cx.notify();
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Choose a folder to check access").into()),
        });
        cx.spawn_in(window, async move |entity, cx| {
            let answer = answer.await;
            let _ = entity.update_in(cx, |this, window, cx| {
                this.access_check = FolderCheck::Idle;
                cx.notify();
                match answer {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            this.check_access_folder(path, tr("Selected Folder"), window, cx);
                        }
                    }
                    Ok(Err(error)) => {
                        let _ = window.prompt(
                            PromptLevel::Warning,
                            tr("Couldn’t choose a folder"),
                            Some(&error.to_string()),
                            &[tr("OK")],
                            cx,
                        );
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    pub(super) fn access_settings(&self, cx: &mut Context<Self>) -> Div {
        let folders = [
            ("Desktop", tr("Desktop")),
            ("Documents", tr("Documents")),
            ("Downloads", tr("Downloads")),
        ];
        let idle = matches!(self.access_check, FolderCheck::Idle);
        let current = match &self.access_check {
            FolderCheck::Reading(path) => path
                .strip_prefix(&self.home)
                .ok()
                .and_then(|path| folders.iter().find(|(folder, _)| path == Path::new(folder)))
                .map(|&(folder, _)| folder),
            _ => None,
        };
        let picker = match &self.access_check {
            FolderCheck::Choosing => secondary(tr("Opening folder picker…")).into_any_element(),
            FolderCheck::Reading(_) if current.is_none() => {
                activity::inline("chosen-folder-progress", tr(CHECKING_FOLDER)).into_any_element()
            }
            _ => folder_button("choose-access-folder", tr("Choose Folder…"), idle)
                .when(idle, |el| {
                    el.on_click(
                        cx.listener(|this, _, window, cx| this.choose_access_folder(window, cx)),
                    )
                })
                .into_any_element(),
        };
        column()
            .flex_none()
            .child(
                label(tr("Disk Access"))
                    .text_size(px(24.))
                    .line_height(px(30.)),
            )
            .child(secondary(tr(PRIVACY)).whitespace_normal())
            .child(access_row(
                tr(FULL_DISK),
                Some(tr(
                    "Click + and add Cleanup.app. If macOS asks, reopen Cleanup.",
                )),
                settings_button("full-disk-access", "Privacy_AllFiles", tr(FULL_DISK)),
            ))
            .child(access_row(
                tr(FILES_AND_FOLDERS),
                Some(tr("Change which folders Cleanup can access.")),
                settings_button(
                    "files-and-folders",
                    "Privacy_FilesAndFolders",
                    tr(FILES_AND_FOLDERS),
                ),
            ))
            .child(
                secondary(tr(
                    "The check reads the file list without saving it. macOS may ask for access.",
                ))
                .pt_3()
                .whitespace_normal(),
            )
            .children(folders.map(|(folder, name)| {
                let action = if current == Some(folder) {
                    activity::inline("home-folder-progress", tr(CHECKING_FOLDER)).into_any_element()
                } else {
                    folder_button(folder, tr("Check"), idle)
                        .aria_label(trf!("Check access to the “{}” folder", name))
                        .when(idle, |el| {
                            el.on_click(cx.listener(move |this, _, window, cx| {
                                this.check_access_folder(this.home.join(folder), name, window, cx);
                            }))
                        })
                        .into_any_element()
                };
                access_row(name, None, action)
            }))
            .child(access_row(
                tr("External Disk or Network Folder"),
                Some(tr("Only the selected folder is checked.")),
                picker,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_folder_is_readable_but_a_file_is_not_a_folder() {
        let folder = tempfile::tempdir().unwrap();
        assert!(read_folder(folder.path()).is_ok());

        let file = tempfile::NamedTempFile::new_in(folder.path()).unwrap();
        assert!(read_folder(file.path()).is_err());
    }
}
