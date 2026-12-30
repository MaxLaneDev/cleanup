use super::*;
use crate::i18n::tr;
use gpui::{
    App, Bounds, Image, KeyDownEvent, TitlebarOptions, WindowBounds, WindowOptions, img, point,
    size,
};
use std::sync::Arc;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

struct AboutPanel {
    focus: FocusHandle,
    license_focus: FocusHandle,
    icon: Option<Arc<Image>>,
    license: PathBuf,
    backdrop: native::Backdrop,
}

pub fn show_about(cx: &mut App) {
    if let Some(panel) = cx.windows().iter().find_map(|w| w.downcast::<AboutPanel>()) {
        let _ = panel.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let display_id = native::preferred_display(cx);
    let bounds = Bounds::centered(display_id, size(px(300.), px(350.)), cx);
    cx.open_window(
        WindowOptions {
            display_id,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(tr("About Cleanup").into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(15.), px(16.))),
            }),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| AboutPanel::new(window, cx)),
    )
    .detach_and_log_err(cx);
}

impl AboutPanel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let resources = std::env::current_exe().ok().and_then(|exe| {
            let dir = exe.parent()?;
            dir.ends_with("Contents/MacOS")
                .then(|| dir.with_file_name("Resources"))
        });
        let (icon, license) = if let Some(dir) = resources {
            (dir.join("Cleanup.icns"), dir.join("LICENSE.txt"))
        } else {
            let project = if cfg!(debug_assertions) {
                Path::new(env!("CARGO_MANIFEST_DIR"))
            } else {
                Path::new(".")
            };
            (
                project.join("packaging/Cleanup.icns"),
                project.join("LICENSE"),
            )
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut backdrop = native::Backdrop::default();
        backdrop.apply(*cx.global::<Effect>(), window);
        cx.observe_global_in::<Effect>(window, |this, window, cx| {
            this.backdrop.apply(*cx.global::<Effect>(), window);
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self {
            focus,
            license_focus: cx.focus_handle(),
            icon: native::cleanup_icon(&icon),
            license,
            backdrop,
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => window.remove_window(),
            "enter" | "return" | "space" if self.license_focus.is_focused(window) => {
                cx.open_with_system(&self.license)
            }
            "enter" | "return" | "space" => cx.open_url(REPOSITORY),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for AboutPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = appearance::dark(cx.window_appearance());
        let link = |id: &'static str, text: &'static str| {
            control(id, text)
                .role(Role::Link)
                .px_2()
                .h(px(22.))
                .text_color(rgb(if dark { 0x78baff } else { 0x0059bb }))
                .hover(|el| el.underline())
                .child(text)
        };
        column()
            .id("about-cleanup")
            .role(Role::Dialog)
            .aria_label(tr("About Cleanup"))
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Close, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &Next, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &Previous, window, cx| window.focus_prev(cx)))
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .pt_4()
            .bg(cx.global::<Effect>().tint(dark))
            .text_color(rgb(if dark { 0xf6f7fc } else { 0x131b29 }))
            .text_size(px(14.))
            .line_height(px(18.))
            .when_some(self.icon.clone(), |el, icon| {
                el.child(img(icon).size(px(80.)))
            })
            .child(label("Cleanup").text_size(px(24.)).line_height(px(29.)))
            .child(
                secondary(env!("CARGO_PKG_VERSION"))
                    .text_size(px(18.))
                    .line_height(px(22.)),
            )
            .child(
                link("repository", REPOSITORY.trim_start_matches("https://"))
                    .aria_label(tr("Cleanup on GitHub"))
                    .underline()
                    .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
            )
            .child(secondary(concat!("© 2026 ", env!("CARGO_PKG_AUTHORS"))))
            .child(
                link("license", concat!(env!("CARGO_PKG_LICENSE"), " License"))
                    .track_focus(&self.license_focus)
                    .on_click(cx.listener(|this, _, _, cx| cx.open_with_system(&this.license))),
            )
    }
}
