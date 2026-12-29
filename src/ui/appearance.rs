use super::*;
use crate::i18n::tr;
use gpui::{MouseButton, WindowAppearance, WindowControlArea};

const MODES: [(&str, Option<WindowAppearance>); 3] = [
    ("System Default", None),
    ("Light", Some(WindowAppearance::Light)),
    ("Dark", Some(WindowAppearance::Dark)),
];

pub(super) fn dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

fn drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .h_full()
        .items_center()
        .flex_1()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
}

fn choice(key: &'static str, selected: bool) -> Stateful<Div> {
    let name = tr(key);
    button_shell(key, name)
        .role(Role::RadioButton)
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .relative()
        .min_w(px(112.))
        .when(selected, |el| {
            el.bg(rgb(BLUE))
                .text_color(rgb(WHITE))
                .child(optics::capsule())
        })
        .child(name)
}

fn setting<const N: usize>(title: &'static str, options: [Stateful<Div>; N]) -> Div {
    line()
        .flex_none()
        .justify_between()
        .child(label(title))
        .child(
            line()
                .gap_1()
                .rounded_full()
                .p_1()
                .bg(rgba(0x8383881f))
                .children(options),
        )
}
impl Cleanup {
    pub(super) fn nav(&self, cx: &mut Context<Self>) -> Div {
        let pages = [
            (Page::System, "Clean Up"),
            (Page::Apps, "Apps"),
            (Page::Map, "Disk Map"),
        ];
        let active = rgba(if self.dark { 0xffffff24 } else { 0xffffffc0 });
        let segment = line()
            .gap_1()
            .rounded_full()
            .p_1()
            .bg(rgba(0x68768925))
            .border_1()
            .border_color(rgba(0xffffff29))
            .children(pages.map(|(page, key)| {
                let name = tr(key);
                button_shell(key, name)
                    .relative()
                    .h(px(32.))
                    .px_4()
                    .when(
                        self.page == page || (self.page == Page::Leftovers && page == Page::Apps),
                        |el| {
                            el.bg(active)
                                .child(optics::capsule())
                                .font_weight(FontWeight::SEMIBOLD)
                        },
                    )
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)))
            }));
        line()
            .h(px(66.))
            .flex_none()
            .px_4()
            .gap_2()
            .child(
                drag_area("title")
                    .child(div().w(px(80.)).flex_none())
                    .child(label("Cleanup").text_size(px(16.))),
            )
            .child(segment)
            .child(
                line()
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .justify_end()
                    .child(drag_area("right-drag"))
                    .when(
                        self.review.is_none()
                            && self.busy.is_none()
                            && self.message.is_none()
                            && self.report.is_none()
                            && self.page != Page::Settings,
                        |el| {
                            el.child(
                                plain("refresh", tr("Refresh"))
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                            )
                        },
                    )
                    .child(
                        plain("settings", tr("Settings"))
                            .when(self.page == Page::Settings, |el| el.bg(active))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.navigate(Page::Settings, cx)),
                            ),
                    ),
            )
    }

    pub(super) fn settings_view(&self, cx: &mut Context<Self>) -> Div {
        let current = *cx.global::<Effect>();
        let themes = MODES.map(|(name, mode)| {
            choice(name, self.theme == mode).on_click(cx.listener(move |this, _, _, cx| {
                this.theme = mode;
                native::save_theme(mode);
                cx.set_window_appearance(mode);
                cx.notify();
            }))
        });
        let removal = [
            ("Move to Trash", Removal::Trash),
            ("Delete Permanently", Removal::Delete),
        ]
        .map(|(name, mode)| {
            choice(name, self.removal == mode).on_click(cx.listener(move |this, _, _, cx| {
                this.removal = mode;
                native::save_removal(mode);
                cx.notify();
            }))
        });
        let parallel = [("Off", false), ("On", true)].map(|(name, enabled)| {
            choice(name, self.parallel == enabled).on_click(cx.listener(move |this, _, _, cx| {
                this.parallel = enabled;
                native::save_parallel(enabled);
                cx.notify();
            }))
        });
        let effects = [
            ("Glass", Effect::Glass),
            ("Blur", Effect::Blur),
            ("None", Effect::Solid),
        ]
        .map(|(name, effect)| {
            choice(name, current == effect).on_click(cx.listener(move |this, _, window, cx| {
                if current != effect {
                    this.backdrop.apply(effect, window);
                    effect.save();
                    cx.set_global(effect);
                    cx.notify();
                }
            }))
        });
        column().flex_1().child(
            column()
                .id("settings-scroll")
                .flex_1()
                .overflow_y_scroll()
                .py_4()
                .gap_2()
                .child(line().justify_between().flex_none()
                    .child(label(tr("Appearance")).text_size(px(24.)).line_height(px(30.)))
                    .child(plain("about", tr("About Cleanup")).on_click(|_, _, cx| show_about(cx))))
                .child(setting(tr("Theme"), themes))
                .child(setting(tr("Effect"), effects))
                .child(setting(tr("File and App Removal"), removal).mt_2())
                .child(secondary(if self.removal == Removal::Delete {
                    tr("Once you confirm, Cleanup permanently deletes the selected items. This can’t be undone.")
                } else {
                    tr("You can restore files from the Trash. Running commands and emptying the Trash can’t be undone.")
                }).flex_none().whitespace_normal().when(self.removal == Removal::Delete, |el| {
                    el.text_color(self.warning()).opacity(1.)
                }))
                .child(setting(tr("Parallel Processing"), parallel).mt_2())
                .child(secondary(tr("Uses up to four threads for the disk map, scanning, and cleaning up files that can be handled independently.")).flex_none().whitespace_normal())
                .child(self.access_settings(cx).mt_3())
        )
    }
}
