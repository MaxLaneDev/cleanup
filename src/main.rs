#[macro_use]
mod i18n;

mod apps;
mod cleanup;
mod disk;
mod native;
mod parallel;
mod system;
mod ui;

use crate::i18n::tr;
use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, actions, point, prelude::*, px, size,
};

actions!(cleanup, [Quit, Next, Previous, Close, Settings, About]);

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.set_window_appearance(native::theme());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", Close, None),
            KeyBinding::new("cmd-,", Settings, None),
            KeyBinding::new("tab", Next, None),
            KeyBinding::new("shift-tab", Previous, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &About, cx| ui::show_about(cx));
        cx.set_menus([Menu::new("Cleanup").items([
            MenuItem::action(tr("About Cleanup"), About),
            MenuItem::separator(),
            MenuItem::action(tr("Settings…"), Settings),
            MenuItem::action(tr("Close Window"), Close),
            MenuItem::action(tr("Quit Cleanup"), Quit),
        ])]);
        cx.on_window_closed(|cx, _| {
            if !cx
                .windows()
                .iter()
                .any(|w| w.downcast::<ui::Cleanup>().is_some())
            {
                cx.quit();
            }
        })
        .detach();
        let display_id = native::preferred_display(cx);
        let bounds = Bounds::centered(display_id, size(px(1000.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                display_id,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.), px(550.))),
                app_owns_titlebar_drag: true,
                window_background: WindowBackgroundAppearance::Blurred,
                titlebar: Some(TitlebarOptions {
                    title: Some("Cleanup".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(26.))),
                }),
                ..Default::default()
            },
            |window, cx| {
                native::track_display(window, cx);
                cx.new(|cx| ui::Cleanup::new(window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
