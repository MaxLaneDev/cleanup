mod about;
mod access;
mod activity;
mod appearance;
mod categories;
mod map;
mod optics;
mod programs;
mod report;
mod review;

pub use about::show_about;

use crate::{
    Close, Next, Previous, Settings, apps,
    cleanup::{self, Category, Removal, Row, Selection},
    disk, i18n, native,
    native::Effect,
};
use gpui::{
    Context, Div, ElementId, FocusHandle, FontWeight, PathPromptOptions, PromptButton, PromptLevel,
    Role, SharedString, Stateful, Toggled, Window, WindowAppearance, div, prelude::*, px, rgb,
    rgba, uniform_list,
};
use objc2_foundation::{NSString, NSUserDefaults};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const LINE: u32 = 0x8791a333;
const HOVER: u32 = 0x8693a524;
const BLUE: u32 = 0x0068da;
const SELECTED: u32 = 0x2488ff24;
const WHITE: u32 = 0xffffff;

fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if value < 1000. || unit == "TB" {
            let places = usize::from(unit != "B" && value < 100.);
            let mut text = format!("{value:.places$} {}", i18n::tr(unit));
            if places > 0
                && i18n::russian()
                && let Some(dot) = text.find('.')
            {
                text.replace_range(dot..=dot, ",");
            }
            return text;
        }
        value /= 1000.;
    }
    unreachable!()
}

fn line() -> Div {
    div().flex().items_center().gap_3()
}

fn column() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

fn secondary(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .opacity(0.73)
        .truncate()
        .child(text.into())
}

fn label(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(text.into())
}

fn heading(title: impl Into<SharedString>, subtitle: impl Into<SharedString>) -> Div {
    column()
        .flex_1()
        .gap_1()
        .child(label(title).text_size(px(24.)).line_height(px(30.)))
        .child(secondary(subtitle))
}

fn control(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .focusable()
        .tab_stop(true)
        .flex()
        .items_center()
        .cursor_pointer()
        .rounded_lg()
        .focus_visible(|el| el.border_2().border_color(rgb(0x3497ff)))
        .active(|el| el.opacity(0.75))
}

fn button_shell(id: impl Into<ElementId>, name: &'static str) -> Stateful<Div> {
    control(id, name)
        .hover(|el| el.opacity(0.82))
        .rounded_full()
        .h(px(34.))
        .px_3()
        .flex_none()
        .justify_center()
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(13.))
}

fn button(id: impl Into<ElementId>, name: &'static str) -> Stateful<Div> {
    button_shell(id, name).child(name)
}

fn chevron(expanded: bool) -> Div {
    optics::arrow(
        if expanded {
            optics::Arrow::Down
        } else {
            optics::Arrow::Right
        },
        false,
    )
}

fn glass(highlight: u32, shade: u32) -> gpui::Background {
    gpui::linear_gradient(
        155.,
        gpui::linear_color_stop(rgba(highlight), 0.),
        gpui::linear_color_stop(rgba(shade), 1.),
    )
}

fn plain(id: impl Into<ElementId>, name: &'static str) -> Stateful<Div> {
    button_shell(id, name)
        .relative()
        .bg(rgba(0x90909727))
        .child(optics::capsule())
        .child(name)
}

fn primary(id: &'static str, name: &'static str, enabled: bool) -> Stateful<Div> {
    button_shell(id, name)
        .relative()
        .h(px(38.))
        .px_5()
        .text_size(px(14.))
        .text_color(rgb(WHITE))
        .when(enabled, |el| el.bg(rgb(BLUE)).child(optics::capsule()))
        .when(!enabled, |el| {
            el.bg(rgb(0x788494))
                .opacity(0.66)
                .cursor_default()
                .tab_stop(false)
        })
        .child(name)
}

fn check_control(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    checked: bool,
) -> Stateful<Div> {
    control(id, name)
        .role(Role::CheckBox)
        .hover(|el| el.bg(rgba(HOVER)))
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .child(
            line()
                .size(px(19.))
                .flex_none()
                .rounded(px(5.))
                .justify_center()
                .border_1()
                .border_color(rgba(if checked { 0x0068daff } else { 0x8190a3b0 }))
                .when(checked, |el| {
                    el.bg(rgb(BLUE)).text_color(rgb(WHITE)).child("✓")
                }),
        )
}

fn checkbox(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    checked: bool,
) -> Stateful<Div> {
    check_control(id, name, checked)
        .gap_3()
        .flex_1()
        .min_w_0()
        .px_3()
        .h_full()
}
fn footer() -> Div {
    line()
        .flex_none()
        .justify_between()
        .h(px(70.))
        .border_t_1()
        .border_color(rgba(LINE))
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    System,
    Leftovers,
    Apps,
    Map,
    Settings,
}

impl Page {
    const KEY: &str = "CleanupLastPage";

    fn load() -> Self {
        match NSUserDefaults::standardUserDefaults().integerForKey(&NSString::from_str(Self::KEY)) {
            1 => Self::Apps,
            2 => Self::Map,
            _ => Self::System,
        }
    }

    fn save(self) {
        let page = match self {
            Self::System => 0,
            Self::Apps => 1,
            Self::Map => 2,
            Self::Settings | Self::Leftovers => return,
        };
        NSUserDefaults::standardUserDefaults()
            .setInteger_forKey(page, &NSString::from_str(Self::KEY));
    }
}

struct Review {
    title: String,
    rows: Vec<Row>,
    skipped: usize,
}

pub struct Cleanup {
    focus: FocusHandle,
    home: PathBuf,
    page: Page,
    selection: Selection,
    removal: Removal,
    parallel: bool,
    categories: Vec<Category>,
    skipped: usize,
    apps: Vec<programs::Program>,
    app_version: usize,
    theme: Option<WindowAppearance>,
    backdrop: native::Backdrop,
    dark: bool,
    folder: PathBuf,
    map: map::Maps,
    largest: bool,
    review: Option<Review>,
    report: Option<report::ReportView>,
    access_check: access::FolderCheck,
    message: Option<String>,
    busy: Option<&'static str>,
    generation: usize,
    executing: bool,
}

impl Cleanup {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = std::env::home_dir().expect("Home directory unavailable");
        let effect = Effect::load();
        let mut backdrop = native::Backdrop::default();
        backdrop.apply(effect, window);
        cx.set_global(effect);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Changing folders removes the focused row along with the old listing.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        let mut this = Self {
            selection: Selection::new(),
            removal: native::removal(),
            parallel: native::parallel(),
            folder: home.clone(),
            home,
            focus,
            page: Page::load(),
            categories: Vec::new(),
            apps: Vec::new(),
            app_version: 0,
            theme: native::theme(),
            backdrop,
            dark: appearance::dark(window.appearance()),
            skipped: 0,
            map: map::Maps::default(),
            largest: false,
            review: None,
            report: None,
            access_check: access::FolderCheck::Idle,
            busy: None,
            message: None,
            generation: 0,
            executing: false,
        };
        match cleanup::load(&this.home) {
            Ok(selection) => this.selection = selection,
            Err(e) => this.message = Some(trf!("Could not load your selection: {}", e)),
        }
        this.refresh(cx);
        this
    }

    fn work<T: Send + 'static>(
        &mut self,
        status: &'static str,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> T + Send + 'static,
        finish: impl FnOnce(&mut Self, T) + 'static,
    ) {
        self.generation += 1;
        let generation = self.generation;
        self.busy = Some(status);
        let task = cx.background_spawn(async move { job() });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                if generation == this.generation {
                    this.busy = None;
                    finish(this, result);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn warning(&self) -> gpui::Rgba {
        rgb(if self.dark { 0xffc478 } else { 0x903d0c })
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.executing || self.page == page {
            return;
        }
        self.generation += 1;
        self.map.cancel();
        self.busy = None;
        self.review = None;
        self.message = None;
        self.report = None;
        self.page = page;
        page.save();
        match page {
            Page::System if self.categories.is_empty() => self.refresh(cx),
            Page::Leftovers => self.refresh(cx),
            Page::Apps if self.apps.is_empty() => self.refresh(cx),
            Page::Map => {
                self.sync_volumes();
                self.browse(cx);
            }
            _ => cx.notify(),
        }
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.review = None;
        let home = self.home.clone();
        let parallel = self.parallel;
        match self.page {
            Page::System => self.work(
                i18n::tr("Calculating file sizes…"),
                cx,
                move || cleanup::categories(&home, parallel),
                |this, (items, skipped)| {
                    this.categories = items;
                    this.skipped = skipped;
                },
            ),
            Page::Leftovers => self.work(
                i18n::tr("Looking for leftovers in Application Support…"),
                cx,
                move || {
                    apps::leftovers::find(&home).map(|paths| cleanup::leftovers(paths, parallel))
                },
                |this, result| match result {
                    Ok((rows, skipped)) => {
                        this.review = Some(Review {
                            title: i18n::tr("Possible App Leftovers").into(),
                            rows,
                            skipped,
                        });
                    }
                    Err(e) => {
                        this.message = Some(trf!("Could not check Application Support: {}", e))
                    }
                },
            ),
            Page::Apps => {
                self.app_version += 1;
                self.apps.clear();
                self.work(
                    i18n::tr("Finding apps…"),
                    cx,
                    move || apps::installed(&home),
                    |this, items| {
                        this.apps = items.into_iter().map(programs::Program::from).collect();
                    },
                );
            }
            Page::Map => self.scan(cx),
            Page::Settings => cx.notify(),
        }
    }
}

fn reveal(id: impl Into<ElementId>, path: &Path) -> Stateful<Div> {
    let path = path.to_path_buf();
    plain(id, i18n::tr("Show in Finder")).on_click(move |_, window, cx| {
        if let Err(e) = Command::new("/usr/bin/open").arg("-R").arg(&path).spawn() {
            let _ = window.prompt(
                PromptLevel::Warning,
                i18n::tr("Could not open Finder"),
                Some(&e.to_string()),
                &["OK"],
                cx,
            );
        }
    })
}

impl Render for Cleanup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.dark = appearance::dark(self.theme.unwrap_or_else(|| cx.window_appearance()));
        let body = if self.report.is_some() {
            self.report_view(cx)
        } else if let Some(message) = &self.message {
            self.message_view(message, cx)
        } else if let Some(review) = &self.review {
            self.review_view(review, cx)
        } else if self.page == Page::Map && !self.executing {
            self.map_view(window, cx)
        } else if let Some(status) = self.busy {
            activity::waiting(status)
        } else if self.page == Page::Apps {
            self.apps_view(cx)
        } else if self.page == Page::Settings {
            self.settings_view(cx)
        } else {
            self.system_view(cx)
        };
        column()
            .id("cleanup")
            .role(Role::Application)
            .aria_label("Cleanup")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Next, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &Previous, window, cx| window.focus_prev(cx)))
            .on_action(cx.listener(|_, _: &Close, window, _| window.remove_window()))
            .on_action(cx.listener(|this, _: &Settings, _, cx| this.navigate(Page::Settings, cx)))
            .when(
                self.page == Page::Map
                    && !self.executing
                    && self.message.is_none()
                    && self.report.is_none(),
                |el| el.on_key_down(cx.listener(Self::map_key)),
            )
            .size_full()
            .bg(cx.global::<Effect>().tint(self.dark))
            .text_color(rgb(if self.dark { 0xf6f7fc } else { 0x131b29 }))
            .text_size(px(14.))
            .line_height(px(19.))
            .child(self.nav(cx))
            .child(
                column()
                    .flex_1()
                    .mx_3()
                    .mb_3()
                    .px_5()
                    .rounded(px(22.))
                    .border_1()
                    .border_color(rgba(if self.dark { 0xffffff24 } else { 0x20202317 }))
                    .bg(rgba(if self.dark { 0x19191b9e } else { 0xffffffaa }))
                    .overflow_hidden()
                    .child(body),
            )
    }
}
