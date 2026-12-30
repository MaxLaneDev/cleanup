mod layout;
mod navigation;

use super::*;
use crate::i18n::tr;
use gpui::{AnyElement, Bounds, Pixels, ScrollStrategy, UniformListScrollHandle, canvas};
use layout::{TILE_INSET, TileLayout, tile_layout};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

struct Snapshot {
    folder: PathBuf,
    scan: Arc<disk::Scan>,
    total: u64,
    // Partial tiles change size while the list and its click targets stay in place.
    ranking: Vec<usize>,
    layout: std::cell::RefCell<Option<(f32, f32, TileLayout)>>,
}

impl Snapshot {
    fn new(folder: PathBuf, scan: Arc<disk::Scan>) -> Self {
        let total = scan.items.iter().map(|item| item.bytes).sum();
        Self {
            folder,
            scan,
            total,
            ranking: Vec::new(),
            layout: Default::default(),
        }
    }

    fn update_progress(&mut self, counts: &disk::Progress) -> bool {
        let items = &mut Arc::get_mut(&mut self.scan)
            .expect("exclusive preview")
            .items;
        let mut changed = self.ranking.is_empty() && self.total > 0;
        for item in items.iter_mut().filter(|item| item.is_dir) {
            let bytes = counts[&item.path].load(Ordering::Relaxed);
            if bytes != item.bytes {
                item.bytes = bytes;
                changed = true;
            }
        }
        if changed {
            self.total = items.iter().map(|item| item.bytes).sum();
            self.ranking.clear();
            self.ranking
                .extend((0..items.len()).filter(|&i| items[i].bytes > 0));
            self.ranking
                .sort_unstable_by_key(|&i| (std::cmp::Reverse(items[i].bytes), i));
            self.layout.get_mut().take();
        }
        changed
    }

    fn item_index(&self, rank: usize) -> usize {
        self.ranking.get(rank).copied().unwrap_or(rank)
    }

    fn layout(&self, width: f32, height: f32) -> std::cell::RefMut<'_, TileLayout> {
        std::cell::RefMut::map(self.layout.borrow_mut(), |cached| {
            if cached
                .as_ref()
                .is_some_and(|(w, h, _)| (*w, *h) != (width, height))
            {
                *cached = None;
            }
            &mut cached
                .get_or_insert_with(|| {
                    (
                        width,
                        height,
                        if self.ranking.is_empty() {
                            tile_layout(&self.scan.items, self.total, width, height)
                        } else {
                            let ranked = self.ranking.iter().map(|&ix| &self.scan.items[ix]);
                            tile_layout(ranked, self.total, width, height)
                        },
                    )
                })
                .2
        })
    }
}

fn map_preview(
    folder: &Path,
    home: &Path,
    listing: &disk::Listing,
    hint: Option<&disk::Scan>,
) -> Option<disk::Scan> {
    let mut preview = listing.preview()?;
    let saved = if hint.is_none() {
        disk::cache::load(home, folder)
    } else {
        None
    };
    if let Some(hint) = hint.or(saved.as_ref()) {
        // Old snapshots only rank the folders present in the live listing.
        let order: HashMap<_, _> = hint
            .items
            .iter()
            .filter(|item| item.is_dir)
            .enumerate()
            .map(|(i, item)| (&item.path, i))
            .collect();
        preview.items.sort_by_cached_key(|item| {
            (
                !item.is_dir,
                order.get(&item.path).copied().unwrap_or(usize::MAX),
            )
        });
    }
    Some(preview)
}

#[derive(Default)]
pub(super) struct Maps {
    nav: navigation::Navigation,
    cache: VecDeque<Snapshot>,
    history: Arc<Mutex<disk::History>>,
    preview: Option<Snapshot>,
    measured: bool,
    list_only: bool,
    cancelled: Arc<AtomicBool>,
    contents_scroll: UniformListScrollHandle,
}

impl Maps {
    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub(super) fn clear(&mut self) {
        self.cancel();
        self.preview = None;
        self.measured = false;
        self.cache.clear();
    }

    fn current(&self, folder: &Path) -> Option<&Snapshot> {
        self.preview
            .as_ref()
            .or_else(|| self.cache.front().filter(|_| self.measured))
            .filter(|entry| entry.folder == folder)
    }

    fn begin(&mut self, folder: &Path) -> Option<Arc<disk::Scan>> {
        self.cancel();
        self.cancelled = Arc::default();
        self.preview = None;
        self.measured = false;
        self.cache
            .iter()
            .find(|entry| entry.folder == folder)
            .map(|entry| entry.scan.clone())
    }

    fn show(&mut self, folder: PathBuf, scan: Arc<disk::Scan>) {
        self.preview = None;
        self.measured = true;
        let snapshot = self
            .cache
            .iter()
            .position(|entry| entry.folder == folder)
            .and_then(|i| self.cache.remove(i))
            .filter(|entry| Arc::ptr_eq(&entry.scan, &scan))
            .unwrap_or_else(|| Snapshot::new(folder, scan));
        self.cache.push_front(snapshot);
        self.trim();
    }

    fn remember_scan(&mut self, folder: PathBuf, result: disk::Scanned) -> Arc<disk::Scan> {
        self.show(folder, result.current.clone());
        // A prefetched child must not evict a recently visited parent.
        for (path, scan) in result.children {
            if let Some(entry) = self.cache.iter_mut().find(|entry| entry.folder == path) {
                *entry = Snapshot::new(path, scan);
            } else if self.cache.len() < 12 {
                self.cache.push_back(Snapshot::new(path, scan));
            }
        }
        self.trim();
        result.current
    }

    fn trim(&mut self) {
        let mut count = self.cache.iter().map(|s| s.scan.items.len()).sum::<usize>();
        while self.cache.len() > 1 && (self.cache.len() > 12 || count > 32_768) {
            count -= self.cache.pop_back().unwrap().scan.items.len();
        }
    }
}

const MAP_GAP: f32 = 16.;
const FOOTER_HEIGHT: f32 = 54.;

const PALETTE: [u32; 10] = [
    0x116c67, 0x275782, 0x7055a1, 0x276d8c, 0x93602f, 0x4f668e, 0x477355, 0x82556e, 0x226051,
    0x435078,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_after_a_subtree_moves_to_trash_never_shows_old_paths_or_sizes() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("view");
        let removed = root.join("removed");
        let kept = root.join("kept");
        let trash = home.path().join("trash");
        std::fs::create_dir_all(&removed).unwrap();
        std::fs::create_dir(&kept).unwrap();
        std::fs::create_dir(&trash).unwrap();
        std::fs::write(removed.join("big"), [1; 65_536]).unwrap();
        std::fs::write(kept.join("small"), [2; 8192]).unwrap();

        let mut session = Maps::default();
        let listing = disk::list(&root, &session.cancelled).unwrap();
        let result = session
            .history
            .lock()
            .unwrap()
            .refresh(&root, listing, &session.cancelled, false)
            .unwrap();
        let old = session.remember_scan(root.clone(), result);
        disk::cache::save(home.path(), &root, &old, &session.cancelled);
        assert!(disk::cache::load(home.path(), &root).is_some());
        std::fs::rename(&removed, trash.join("removed")).unwrap();

        // Both re-entering the map and opening a new session must start from live paths.
        for maps in [&mut session, &mut Maps::default()] {
            let hint = maps.begin(&root);
            assert!(maps.current(&root).is_none());
            let listing = disk::list(&root, &maps.cancelled).unwrap();
            let preview = map_preview(&root, home.path(), &listing, hint.as_deref()).unwrap();
            assert_eq!(preview.items.len(), 1);
            assert_eq!(preview.items[0].path, kept);
            assert_eq!(preview.items[0].bytes, 0);
            assert!(preview.largest.is_empty());

            let result = maps
                .history
                .lock()
                .unwrap()
                .refresh(&root, listing, &maps.cancelled, false)
                .unwrap();
            let current = maps.remember_scan(root.clone(), result);
            assert_eq!(current, disk::scan(&root).unwrap());
            assert!(current.items[0].bytes < old.items.iter().map(|item| item.bytes).sum::<u64>());
            assert_eq!(current.largest[0].path, kept.join("small"));
        }
        assert!(trash.join("removed/big").is_file());
    }

    fn items(weights: &[u64]) -> Vec<disk::Item> {
        weights
            .iter()
            .map(|&bytes| disk::Item {
                bytes,
                path: PathBuf::new(),
                is_dir: false,
            })
            .collect()
    }

    fn assert_geometry(items: &[disk::Item], width: f32, height: f32, layout: &TileLayout) {
        let total = items.iter().map(|item| item.bytes).sum::<u64>() as f32;
        let rects = &layout.rectangles;
        for (i, &(ix, x, y, w, h)) in rects.iter().enumerate() {
            assert!(w - 2. * TILE_INSET >= 64. && h - 2. * TILE_INSET >= 44.);
            assert!(x >= 0. && y >= 0. && x + w <= width + 0.001 && y + h <= height + 0.001);
            let bytes = if ix == layout.individual {
                layout.other_bytes
            } else {
                items[ix].bytes
            };
            assert!((w * h / (width * height) - bytes as f32 / total).abs() < 0.00001);
            for &(other_ix, ox, oy, ow, oh) in &rects[..i] {
                assert_ne!(ix, other_ix);
                let overlap_x = (x + w).min(ox + ow) - x.max(ox);
                let overlap_y = (y + h).min(oy + oh) - y.max(oy);
                assert!(overlap_x <= 0.001 || overlap_y <= 0.001);
            }
        }
    }

    #[test]
    fn partial_tiles_rerank_without_moving_rows_or_reusing_stale_geometry() {
        let mut scan = disk::Scan {
            items: items(&[0, 0]),
            largest: Vec::new(),
            skipped: 0,
        };
        for (i, item) in scan.items.iter_mut().enumerate() {
            item.is_dir = true;
            item.path = i.to_string().into();
        }
        let mut view = Snapshot::new("/".into(), Arc::new(scan));
        let counts = disk::Progress::from([("0".into(), 0.into()), ("1".into(), 100.into())]);
        assert!(view.update_progress(&counts));
        assert_eq!(view.item_index(0), 1);
        assert_eq!(view.layout(600., 380.).individual, 1);
        counts[Path::new("0")].store(200, Ordering::Relaxed);
        assert!(view.update_progress(&counts));
        assert_eq!(view.item_index(0), 0);
        assert_eq!(view.total, 300);
        assert_eq!(view.layout(600., 380.).individual, 2);
        assert_eq!(view.scan.items[1].path, Path::new("1"));
        assert!(!view.update_progress(&counts));
    }

    #[test]
    fn repeated_frames_and_resize_keep_the_same_scan_but_fit_the_new_bounds() {
        let scan = Arc::new(disk::Scan {
            items: items(&[400, 200, 150, 100, 50, 25, 10]),
            largest: Vec::new(),
            skipped: 0,
        });
        let snapshot = Snapshot::new(PathBuf::from("/view"), scan);
        for (width, height) in [(640., 450.), (640., 450.), (210., 185.), (640., 450.)] {
            let layout = snapshot.layout(width, height);
            assert_geometry(&snapshot.scan.items, width, height, &layout);
            assert_eq!(
                layout.rectangles,
                tile_layout(&snapshot.scan.items, snapshot.total, width, height).rectangles
            );
        }
    }

    #[test]
    fn tile_size_excludes_the_gutter_on_both_axes() {
        let entries = items(&[1]);
        for (width, height) in [(65., 100.), (100., 45.)] {
            assert!(
                tile_layout(&entries, 1, width, height)
                    .rectangles
                    .is_empty()
            );
        }
        let layout = tile_layout(&entries, 1, 66., 46.);
        assert_eq!(layout.rectangles, [(0, 0., 0., 66., 46.)]);
        assert_geometry(&entries, 66., 46., &layout);
    }

    #[test]
    fn tiny_tail_is_hidden_without_inflating_the_dominant_tile() {
        let entries = items(&[1000, 1, 1, 0]);
        for (width, height) in [(400., 210.), (210., 400.)] {
            let layout = tile_layout(&entries, 1002, width, height);
            assert_eq!(layout.individual, 1);
            assert_eq!(layout.other_bytes, 2);
            assert_eq!(layout.rectangles.len(), 1);
            assert_eq!(layout.rectangles[0].0, 0);
            assert_geometry(&entries, width, height, &layout);
        }
    }

    #[test]
    fn resizing_gives_more_entries_their_own_tile_without_losing_the_tail() {
        let entries = items(&[10; 64]);
        let small = tile_layout(&entries, 640, 400., 260.);
        let large = tile_layout(&entries, 640, 1000., 800.);
        assert!(large.individual > small.individual);
        for (layout, width, height) in [(&small, 400., 260.), (&large, 1000., 800.)] {
            assert_eq!(layout.other_bytes, 640 - layout.individual as u64 * 10);
            assert_eq!(layout.rectangles.len(), layout.individual + 1);
            assert!(
                layout
                    .rectangles
                    .iter()
                    .any(|rect| rect.0 == layout.individual)
            );
            assert_geometry(&entries, width, height, layout);
        }
    }
}
fn map_tab(name: &'static str, selected: bool) -> Stateful<Div> {
    button_shell(name, name)
        .role(Role::RadioButton)
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .relative()
        .when(selected, |el| {
            el.bg(rgba(SELECTED))
                .child(optics::capsule())
                .font_weight(FontWeight::SEMIBOLD)
        })
        .child(name)
}

fn entry_details(item: &disk::Item) -> Div {
    if item.is_dir {
        line()
            .gap_1()
            .child(secondary(tr("Open Folder")))
            .child(chevron(false))
    } else {
        secondary(item.path.parent().unwrap().display().to_string()).text_ellipsis_start()
    }
}

fn list_columns(item: &disk::Item, total: u64) -> Div {
    line()
        .gap_2()
        .flex_none()
        .child(
            line()
                .w(px(90.))
                .gap_1()
                .child(secondary(if item.is_dir {
                    tr("Folder")
                } else {
                    tr("File")
                }))
                .when(item.is_dir, |el| el.child(chevron(false))),
        )
        .when(total > 0, |row| {
            row.child(
                div()
                    .w(px(144.))
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgba(LINE))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(gpui::relative(item.bytes as f32 / total as f32))
                            .bg(rgb(0x3497ff)),
                    ),
            )
        })
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Cleanup {
    pub(super) fn browse(&mut self, cx: &mut Context<Self>) {
        self.map.cancel();
        self.map.nav.menu = None;
        self.map.nav.error = None;
        let history = self.map.history.clone();
        let folder = self.folder.clone();
        self.generation += 1;
        let generation = self.generation;
        self.busy = Some(tr("Checking for changes…"));
        cx.notify();
        let task = cx.background_spawn(async move { history.lock().unwrap().cached(&folder) });
        cx.spawn(async move |entity, cx| {
            let cached = task.await;
            let _ = entity.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                if let Some(scan) = cached {
                    this.busy = None;
                    this.map.contents_scroll = UniformListScrollHandle::new();
                    this.map.show(this.folder.clone(), scan);
                    cx.notify();
                } else {
                    this.scan(cx);
                }
            });
        })
        .detach();
    }

    fn show_preview(
        &mut self,
        mut preview: Snapshot,
        counts: Arc<disk::Progress>,
        cx: &mut Context<Self>,
    ) {
        preview.update_progress(&counts);
        self.map.preview = Some(preview);
        cx.notify();
        let generation = self.generation;
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                let active = entity.update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    let Some(view) = &mut this.map.preview else {
                        return false;
                    };
                    if view.update_progress(&counts) {
                        cx.notify();
                    }
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn scan(&mut self, cx: &mut Context<Self>) {
        self.sync_volumes();
        self.map.nav.menu = None;
        self.map.nav.error = None;
        self.map.contents_scroll = UniformListScrollHandle::new();
        let hint = self.map.begin(&self.folder);
        let cancelled = self.map.cancelled.clone();
        let home = self.home.clone();
        let folder = self.folder.clone();
        let parallel = self.parallel;
        self.generation += 1;
        let generation = self.generation;
        self.busy = Some(tr("Calculating disk usage…"));
        cx.notify();
        let history = self.map.history.clone();
        let first = cx.background_spawn(async move {
            let mut listing = disk::list(&folder, &cancelled)?;
            let preview = map_preview(&folder, &home, &listing, hint.as_deref()).map(|scan| {
                (
                    Snapshot::new(folder.clone(), Arc::new(scan)),
                    listing.track(),
                )
            });
            let measure = move || {
                let result = history
                    .lock()
                    .unwrap()
                    .refresh(&folder, listing, &cancelled, parallel)?;
                Ok((result, home, folder, cancelled))
            };
            Ok::<_, std::io::Error>((preview, measure))
        });
        cx.spawn(async move |entity, cx| {
            let result = match first.await {
                Ok((preview, measure)) => {
                    let task = cx.background_spawn(async move { measure() });
                    if let Some((preview, counts)) = preview {
                        let _ = entity.update(cx, |this, cx| {
                            if this.generation == generation
                                && !this.map.cancelled.load(Ordering::Acquire)
                            {
                                this.show_preview(preview, counts, cx);
                            }
                        });
                    }
                    task.await
                }
                Err(e) => Err(e),
            };
            let _ = entity.update(cx, |this, cx| {
                if this.generation != generation || this.map.cancelled.load(Ordering::Acquire) {
                    return;
                }
                this.generation += 1;
                this.busy = None;
                this.map.preview = None;
                match result {
                    Ok((result, home, folder, cancelled)) => {
                        let scan = this.map.remember_scan(folder.clone(), result);
                        cx.background_spawn(async move {
                            disk::cache::save(&home, &folder, &scan, &cancelled);
                        })
                        .detach();
                    }
                    Err(e) => {
                        this.map.cache.retain(|entry| entry.folder != this.folder);
                        this.map.nav.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Open").into()),
        });
        cx.spawn(async move |entity, cx| {
            let answer = answer.await;
            let _ = entity.update(cx, |this, cx| {
                if this.page != Page::Map || this.executing {
                    return;
                }
                match answer {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            this.visit(path, cx);
                        }
                    }
                    Ok(Err(e)) => {
                        this.message = Some(e.to_string());
                        cx.notify();
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn open_item(&mut self, ix: usize, largest: bool, generation: usize, cx: &mut Context<Self>) {
        if self.generation != generation {
            return;
        }
        let Some(snapshot) = self.map.current(&self.folder) else {
            return;
        };
        let scan = &snapshot.scan;
        let item = if largest {
            &scan.largest[ix]
        } else {
            &scan.items[ix]
        };
        if item.is_dir {
            self.visit(item.path.clone(), cx);
            return;
        }
        if self.busy.is_some() {
            return;
        }
        match cleanup::disk_file(item.path.clone()) {
            Ok(row) => {
                self.review = Some(Review {
                    title: filename(&item.path),
                    rows: vec![row],
                    skipped: 0,
                })
            }
            Err(e) => self.message = Some(format!("{}: {e}", item.path.display())),
        }
        cx.notify();
    }

    fn tiles(&self, snapshot: &Snapshot, layout: &TileLayout, cx: &mut Context<Self>) -> Div {
        let mut tiles = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden();
        if layout.rectangles.is_empty() {
            return tiles
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(HOVER))
                .rounded_lg()
                .child(secondary(if snapshot.total == 0 {
                    tr("No disk usage data")
                } else {
                    tr("See the Contents tab")
                }));
        }
        let generation = self.generation;
        for &(ix, x, y, w, h) in &layout.rectangles {
            let other = ix == layout.individual;
            let ix = snapshot.item_index(ix);
            let (name, bytes, color) = if other {
                (tr("Other").into(), layout.other_bytes, 0x525b69)
            } else {
                let item = &snapshot.scan.items[ix];
                (
                    filename(&item.path),
                    item.bytes,
                    PALETTE[ix % PALETTE.len()],
                )
            };
            let amount = size(bytes);
            let title = if other {
                trf!("{}, {}. Show in List", name, amount)
            } else {
                format!("{name}, {amount}")
            };
            let id = (if other { "other-tiles" } else { "tile" }, ix);
            let tile = control(id, title)
                .absolute()
                .left(px(x + TILE_INSET))
                .top(px(y + TILE_INSET))
                .w(px(w - 2. * TILE_INSET))
                .h(px(h - 2. * TILE_INSET))
                .bg(glass((color << 8) | 0xdc, (color << 8) | 0xff))
                .border_1()
                .border_color(rgba(0xffffff36))
                .text_color(rgb(WHITE))
                .overflow_hidden()
                .hover(|el| el.border_color(rgb(WHITE)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.generation != generation {
                        return;
                    }
                    if other {
                        this.largest = false;
                        this.map
                            .contents_scroll
                            .scroll_to_item(ix, ScrollStrategy::Top);
                        cx.notify();
                    } else {
                        this.open_item(ix, false, generation, cx);
                    }
                }))
                .child(
                    column()
                        .w_full()
                        .px_2()
                        .gap_1()
                        .child(label(name).text_size(px(if w > 180. && h > 100. {
                            18.
                        } else {
                            13.
                        })))
                        .when(h > 48., |el| {
                            el.child(div().text_size(px(13.)).truncate().child(amount))
                        }),
                );
            tiles = tiles.child(tile);
        }
        tiles
    }

    pub(super) fn map_view(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let body = if let Some(error) = &self.map.nav.error {
            activity::centered(
                column()
                    .child(label(tr("Could not open folder")).text_color(self.warning()))
                    .child(secondary(error.clone()).whitespace_normal().text_center()),
            )
        } else if self.map.current(&self.folder).is_some() {
            let list_width = (f32::from(window.viewport_size().width) * 0.39).clamp(335., 540.);
            let contents = cx.processor(move |this, size: gpui::Size<Pixels>, _, cx| {
                this.map_contents(size, list_width, cx)
            });
            column().flex_1().child(
                canvas(
                    move |bounds: Bounds<Pixels>, window, cx| {
                        let mut body = contents(bounds.size, window, cx).into_any_element();
                        body.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                        body
                    },
                    |_, mut body: AnyElement, window, cx| body.paint(window, cx),
                )
                .flex_1()
                .min_h_0()
                .min_w_0(),
            )
        } else if let Some(status) = self.busy {
            activity::waiting(status)
        } else {
            activity::centered(
                column().child(label(tr("Choose a Folder"))).child(
                    secondary(tr("See what takes up space in this folder."))
                        .whitespace_normal()
                        .text_center(),
                ),
            )
        };
        column()
            .flex_1()
            .relative()
            .child(self.map_controls(cx))
            .child(body)
            .when_some(self.map.nav.menu, |el, menu| {
                el.child(self.map_menu(menu, cx))
            })
    }

    fn map_contents(
        &self,
        bounds: gpui::Size<Pixels>,
        list_width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut body = column().w(bounds.width).h(bounds.height);
        let snapshot = self.map.current(&self.folder).unwrap();
        let scan = &snapshot.scan;
        let largest = self.largest;
        let entries = if largest { &scan.largest } else { &scan.items };
        let count = entries.len();
        let width = f32::from(bounds.width);
        let list_width = list_width.min(width);
        let list_only = self.map.list_only;
        let preview = self.map.preview.is_some();
        let total = snapshot.total;
        let mut without_tile = 0;
        let mut main = line().flex_1().min_h_0().gap(px(MAP_GAP));
        if !list_only {
            main = main.child(if preview && total == 0 {
                activity::waiting(tr("Calculating disk usage…"))
            } else {
                let tiles = snapshot.layout(
                    width - MAP_GAP - list_width,
                    f32::from(bounds.height) - FOOTER_HEIGHT,
                );
                without_tile = scan.items.len() - tiles.individual;
                self.tiles(snapshot, &tiles, cx)
            });
        }
        let tabs = line().gap_1().flex_none().children(
            [(tr("Contents"), false), (tr("Large Files"), true)].map(|(name, mode)| {
                map_tab(name, mode == largest)
                    .when(!list_only, |tab| tab.flex_1())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.largest = mode;
                        cx.notify();
                    }))
            }),
        );
        let mut side = column()
            .w(px(if list_only { width } else { list_width }))
            .flex_none()
            .h_full()
            .gap_2()
            .child(tabs);
        if count == 0 {
            side = side.child(secondary(if preview {
                tr("Large files will appear when the scan finishes.")
            } else {
                tr("No files available")
            }));
        } else {
            let generation = self.generation;
            let id = (if largest { "largest" } else { "contents" }, generation);
            side = side.child(
                uniform_list(
                    id,
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        if generation != this.generation {
                            return Vec::new();
                        }
                        let scan = &this.map.current(&this.folder).unwrap().scan;
                        let entries = if largest { &scan.largest } else { &scan.items };
                        range
                            .map(|ix| {
                                let item = &entries[ix];
                                let name = filename(&item.path);
                                let compact = list_only && !largest;
                                let amount = if preview && item.bytes == 0 {
                                    "…".into()
                                } else if preview && item.is_dir {
                                    format!("≥ {}", size(item.bytes))
                                } else {
                                    size(item.bytes)
                                };
                                control(("disk-row", ix), item.path.display().to_string())
                                    .hover(|el| el.bg(rgba(HOVER)))
                                    .h(px(if compact { 42. } else { 58. }))
                                    .w_full()
                                    .gap_2()
                                    .px_2()
                                    .border_b_1()
                                    .border_color(rgba(LINE))
                                    .child(
                                        column()
                                            .flex_1()
                                            .gap_1()
                                            .child(label(name).text_ellipsis_middle())
                                            .when(!compact, |el| el.child(entry_details(item))),
                                    )
                                    .when(compact, |row| {
                                        row.child(list_columns(
                                            item,
                                            if preview { 0 } else { total },
                                        ))
                                    })
                                    .child(
                                        label(amount)
                                            .when(compact, |el| el.w(px(96.)).text_right()),
                                    )
                                    .when(
                                        largest && item.path.parent() != Some(&this.folder),
                                        |el| {
                                            let parent = item.path.parent().unwrap().to_owned();
                                            el.child(
                                                plain(("parent", ix), tr("Go to Folder")).on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.largest = false;
                                                        this.visit(parent.clone(), cx);
                                                    }),
                                                ),
                                            )
                                        },
                                    )
                                    .when(item.is_dir || this.busy.is_none(), |row| {
                                        row.on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_item(ix, largest, generation, cx)
                                        }))
                                    })
                                    .when(!item.is_dir && this.busy.is_some(), |row| {
                                        row.opacity(0.7).cursor_default().tab_stop(false)
                                    })
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .when(!largest, |list| {
                    list.track_scroll(&self.map.contents_scroll)
                })
                .flex_1()
                .min_h_0(),
            );
        }
        body = body.child(main.child(side));
        body.child(
            line()
                .flex_none()
                .h(px(FOOTER_HEIGHT))
                .justify_between()
                .child(label(if preview && total > 0 {
                    trf!("Counted: {}", size(total))
                } else if preview {
                    trf!("Items: {}", scan.items.len())
                } else {
                    trf!("Used: {}", size(total))
                }))
                .child(if preview && !list_only && total == 0 {
                    secondary(tr("You can open folders while the scan runs."))
                } else if preview {
                    activity::inline("measuring-folders", tr("Calculating folder sizes…"))
                } else if list_only {
                    secondary(trf!("Items in list: {}", count))
                } else if without_tile == 0 {
                    secondary(tr("Click a folder to open it or a file to review it."))
                } else {
                    secondary(trf!("Too small to show: {}. See Contents.", without_tile))
                })
                .child(secondary(trf!("Skipped: {}", scan.skipped))),
        )
    }
}
