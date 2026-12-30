use super::*;
use crate::native::{DATA, Volume};
use gpui::KeyDownEvent;

#[derive(Clone, Copy)]
pub(super) enum Menu {
    Disks,
    Ancestors,
}

#[derive(Default)]
pub(super) struct Navigation {
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    volumes: Vec<Volume>,
    pub(super) menu: Option<Menu>,
    pub(super) error: Option<String>,
}

impl Navigation {
    fn visit(&mut self, current: &mut PathBuf, path: PathBuf) -> bool {
        if *current == path {
            return false;
        }
        self.back.push(std::mem::replace(current, path));
        self.forward.clear();
        true
    }

    fn step(&mut self, current: &mut PathBuf, forward: bool) -> bool {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        let Some(next) = from.pop() else { return false };
        to.push(std::mem::replace(current, next));
        true
    }

    fn volume(&self, path: &Path) -> &Volume {
        self.volumes
            .iter()
            .filter(|disk| path.starts_with(&disk.root))
            .max_by_key(|disk| disk.root.as_os_str().len())
            .unwrap_or(&self.volumes[0])
    }

    fn parent<'a>(&'a self, path: &'a Path) -> Option<&'a Path> {
        let root = &self.volume(path).root;
        if path == root {
            return None;
        }
        path.parent().map(|p| {
            if p == Path::new("/") {
                root.as_path()
            } else {
                p
            }
        })
    }

    fn trail<'a>(&'a self, path: &'a Path) -> Vec<&'a Path> {
        let root = &self.volume(path).root;
        let mut trail: Vec<_> = path
            .ancestors()
            .take_while(|p| *p != root && *p != Path::new("/"))
            .collect();
        trail.reverse();
        trail
    }
}

impl Maps {
    fn update_volumes(&mut self, volumes: Vec<Volume>, current: &mut PathBuf, home: &Path) -> bool {
        let mut disconnected = false;
        for disk in &self.nav.volumes {
            if volumes.iter().any(|v| v.root == disk.root) {
                continue;
            }
            self.cache
                .retain(|entry| !entry.folder.starts_with(&disk.root));
            self.nav.back.retain(|p| !p.starts_with(&disk.root));
            self.nav.forward.retain(|p| !p.starts_with(&disk.root));
            if current.starts_with(&disk.root) {
                *current = self.nav.back.pop().unwrap_or_else(|| home.to_owned());
                disconnected = true;
            }
        }
        self.nav.volumes = volumes;
        disconnected
    }
}

impl Cleanup {
    pub(in crate::ui) fn sync_volumes(&mut self) -> bool {
        self.map
            .update_volumes(native::volumes(), &mut self.folder, &self.home)
    }

    pub(super) fn visit(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = if path == Path::new("/") {
            DATA.into()
        } else {
            path
        };
        if self.map.nav.visit(&mut self.folder, path) || self.map.nav.error.is_some() {
            self.browse(cx);
        } else {
            self.map.nav.menu = None;
            cx.notify();
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.map.nav.step(&mut self.folder, forward) {
            self.browse(cx);
        }
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.map.nav.parent(&self.folder) {
            self.visit(parent.to_owned(), cx);
        }
    }

    pub(in crate::ui) fn map_key(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.key == "escape" {
            self.map.nav.menu = None;
            self.review = None;
            cx.notify();
        } else if key.modifiers.platform && self.review.is_none() {
            match key.key.as_str() {
                "[" => self.step(false, cx),
                "]" => self.step(true, cx),
                "up" => self.up(cx),
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
    }

    pub(super) fn map_controls(&self, cx: &mut Context<Self>) -> Div {
        let nav = &self.map.nav;
        let disk = nav.volume(&self.folder);
        let arrow = |id, name: &'static str, direction, enabled: bool| {
            button_shell(id, name)
                .relative()
                .size(px(30.))
                .px_0()
                .when(enabled, |el| el.bg(rgba(HOVER)).child(optics::capsule()))
                .child(optics::arrow(direction, true))
                .when(!enabled, |el| {
                    el.opacity(0.35).tab_stop(false).cursor_default()
                })
        };
        let mut path = line()
            .gap_1()
            .min_w_0()
            .child(
                arrow(
                    "go-back",
                    tr("Back"),
                    optics::Arrow::Left,
                    !nav.back.is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                arrow(
                    "go-forward",
                    tr("Forward"),
                    optics::Arrow::Right,
                    !nav.forward.is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(
                arrow(
                    "go-up",
                    tr("Up One Level"),
                    optics::Arrow::Up,
                    nav.parent(&self.folder).is_some(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.up(cx))),
            );
        let trail = nav.trail(&self.folder);
        let separator = || chevron(false).opacity(0.55);
        let crumb = |index, name: String, target: &Path, cx: &mut Context<Self>| {
            let dest = target.to_owned();
            let current = target == self.folder;
            control(("crumb", index), name.clone())
                .h(px(30.))
                .min_w_0()
                .max_w(px(174.))
                .px_2()
                .hover(|el| el.bg(rgba(HOVER)))
                .when(current, |el| {
                    el.font_weight(FontWeight::SEMIBOLD)
                        .tab_stop(false)
                        .cursor_default()
                })
                .when(!current, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| this.visit(dest.clone(), cx)))
                })
                .child(div().truncate().text_ellipsis_middle().child(name))
        };
        path = path.child(crumb(0usize, disk.name.clone(), &disk.root, cx));
        let skip = trail.len().saturating_sub(3);
        if skip > 0 {
            path = path.child(separator()).child(
                button("ancestors", "…")
                    .aria_label(tr("All Folders in Path"))
                    .px_2()
                    .h(px(30.))
                    .bg(rgba(HOVER))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.map.nav.menu = Some(Menu::Ancestors);
                        cx.notify();
                    })),
            );
        }
        for (i, dir) in trail.iter().enumerate().skip(skip) {
            path = path
                .child(separator())
                .child(crumb(i + 1, filename(dir), dir, cx));
        }
        column()
            .h(px(98.))
            .flex_none()
            .justify_center()
            .gap_2()
            .child(
                line()
                    .child(
                        label(tr("Disk Map"))
                            .text_size(px(23.))
                            .line_height(px(30.))
                            .flex_1(),
                    )
                    .child(
                        line()
                            .gap_1()
                            .p_1()
                            .rounded_full()
                            .bg(rgba(HOVER))
                            .children([(tr("Map"), false), (tr("List"), true)].map(
                                |(name, list)| {
                                    map_tab(name, self.map.list_only == list)
                                        .h(px(30.))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.map.list_only = list;
                                            cx.notify();
                                        }))
                                },
                            )),
                    )
                    .child(
                        plain("disks", tr("Drives"))
                            .gap_1()
                            .child(chevron(true))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.sync_volumes() {
                                    this.scan(cx);
                                }
                                this.map.nav.menu = Some(Menu::Disks);
                                cx.notify();
                            })),
                    )
                    .child(
                        plain("home", tr("Home")).on_click(
                            cx.listener(|this, _, _, cx| this.visit(this.home.clone(), cx)),
                        ),
                    )
                    .child(
                        plain("choose", tr("Folder…"))
                            .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx))),
                    ),
            )
            .child(path)
    }

    pub(super) fn map_menu(&self, menu: Menu, cx: &mut Context<Self>) -> Div {
        let nav = &self.map.nav;
        let disk = nav.volume(&self.folder);
        let disks = matches!(menu, Menu::Disks);
        let mut list = column()
            .id("locations")
            .occlude()
            .absolute()
            .w(px(288.))
            .p_1()
            .max_h(px(280.))
            .overflow_y_scroll()
            .rounded_xl()
            .shadow_lg()
            .border_1()
            .border_color(rgba(LINE))
            .bg(rgb(if self.dark { 0x252c39 } else { 0xf8faff }))
            .when(disks, |el| el.right_0().top(px(53.)))
            .when(!disks, |el| el.left(px(144.)).top(px(89.)));
        let entry = |ix: usize, title: String, root: &Path| {
            let dest = root.to_owned();
            let active = if disks {
                root == disk.root
            } else {
                root == self.folder
            };
            control(("place", ix), title.clone())
                .w_full()
                .h(px(36.))
                .flex_none()
                .gap_2()
                .px_2()
                .hover(|el| el.bg(rgba(HOVER)))
                .child(div().w(px(16.)).child(if active { "✓" } else { "" }))
                .child(div().truncate().text_ellipsis_middle().child(title))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.largest = false;
                    this.visit(dest.clone(), cx);
                }))
        };
        if disks {
            for (ix, v) in nav.volumes.iter().enumerate() {
                list = list.child(entry(ix, v.name.clone(), &v.root));
            }
        } else {
            for (ix, dir) in nav.trail(&self.folder).into_iter().rev().enumerate() {
                list = list.child(entry(ix, filename(dir), dir));
            }
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("dismiss-menu")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.map.nav.menu = None;
                        cx.notify();
                    })),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disks() -> Vec<Volume> {
        [DATA, "/Volumes/Backup", "/Volumes/Backup 2"]
            .map(|root| Volume {
                root: root.into(),
                name: filename(Path::new(root)),
            })
            .into()
    }

    #[test]
    fn history_retraces_jumps_and_drops_the_old_branch() {
        let mut nav = Navigation::default();
        let mut path = PathBuf::from("/Users/me");
        assert!(nav.visit(&mut path, "/Users/me/a/b".into()));
        assert!(!nav.visit(&mut path, "/Users/me/a/b".into()));
        nav.visit(&mut path, "/Volumes/Backup".into());
        assert!(nav.step(&mut path, false));
        assert_eq!(path, Path::new("/Users/me/a/b"));
        assert!(!nav.visit(&mut path, "/Users/me/a/b".into()));
        assert!(nav.step(&mut path, true));
        assert_eq!(path, Path::new("/Volumes/Backup"));
        assert!(nav.step(&mut path, false));
        nav.visit(&mut path, "/Users/me/a".into());
        assert!(!nav.step(&mut path, true));
        assert!(nav.step(&mut path, false));
        assert!(nav.step(&mut path, false));
        assert_eq!(path, Path::new("/Users/me"));
        assert!(!nav.step(&mut path, false));
    }

    #[test]
    fn paths_stop_at_the_selected_disk_without_showing_mount_directories() {
        let nav = Navigation {
            volumes: disks(),
            ..Default::default()
        };
        for root in [DATA, "/Volumes/Backup"] {
            let folder = Path::new(root).join("a/b");
            assert_eq!(
                nav.trail(&folder),
                [folder.parent().unwrap(), folder.as_path()]
            );
            assert_eq!(nav.parent(Path::new(root)), None);
        }
        assert_eq!(nav.parent(Path::new("/Users")), Some(Path::new(DATA)));
        assert_eq!(
            nav.trail(Path::new("/Users/me")),
            [Path::new("/Users"), Path::new("/Users/me")]
        );
    }

    #[test]
    fn ejection_discards_missing_disk_but_keeps_similarly_named_drive() {
        let mut maps = Maps::default();
        let home = Path::new("/Users/me");
        let mut current = home.to_owned();
        maps.update_volumes(disks(), &mut current, home);
        maps.nav.visit(&mut current, "/Volumes/Backup 2".into());
        maps.nav.visit(&mut current, "/Volumes/Backup".into());
        maps.nav.visit(&mut current, "/Volumes/Backup/books".into());
        let mut remaining = disks();
        remaining.remove(1);
        assert!(maps.update_volumes(remaining, &mut current, home));
        assert_eq!(current, Path::new("/Volumes/Backup 2"));
        assert!(maps.nav.step(&mut current, false));
        assert_eq!(current, home);
    }
}
