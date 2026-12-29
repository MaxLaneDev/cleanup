use super::*;
use gpui::{Animation, AnimationExt, bounce, ease_in_out, relative};
use std::time::Duration;

const SEGMENT_WIDTH: f32 = 0.30;

fn sweep_offset(phase: f32) -> f32 {
    (1. - SEGMENT_WIDTH) * bounce(ease_in_out)(phase)
}

fn track(id: impl Into<ElementId>, status: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::ProgressIndicator)
        .aria_label(status)
        .relative()
        .h(px(5.))
        .flex_none()
        .rounded_full()
        .bg(rgba(LINE))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(SEGMENT_WIDTH))
                .rounded_full()
                .bg(glass(0x3497ffff, 0x0068daff))
                .with_animation(
                    "sweep",
                    Animation::new(Duration::from_millis(2150)).repeat_synced(),
                    |segment, phase| segment.left(relative(sweep_offset(phase))),
                ),
        )
}

pub(super) fn inline(id: impl Into<ElementId>, status: &'static str) -> Div {
    line()
        .gap_2()
        .child(track(id, status).w(px(56.)))
        .child(secondary(status).min_w_0())
}

pub(super) fn centered(card: Div) -> Div {
    column()
        .flex_1()
        .px_4()
        .items_center()
        .justify_center()
        .child(
            card.w_full()
                .max_w(px(344.))
                .items_center()
                .gap_3()
                .rounded(px(18.))
                .border_1()
                .border_color(rgba(LINE))
                .bg(rgba(0x8791a30e))
                .px_6()
                .py_5(),
        )
}

pub(super) fn waiting(status: &'static str) -> Div {
    centered(
        column()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .line_height(px(23.))
                    .text_center()
                    .child(status),
            )
            .child(track("activity", status).w_full().max_w(px(208.))),
    )
}

#[test]
fn sweep_touches_both_ends_and_returns_without_a_jump() {
    assert_eq!(sweep_offset(0.), 0.);
    assert_eq!(sweep_offset(0.5) + SEGMENT_WIDTH, 1.);
    assert_eq!(sweep_offset(1.), sweep_offset(0.));
}

#[test]
fn sweep_accelerates_to_the_center_and_slows_down_in_both_directions() {
    for start in [0., 0.5] {
        let step = |i: usize| {
            let phase = start + i as f32 / 16.;
            (sweep_offset(phase + 1. / 16.) - sweep_offset(phase)).abs()
        };
        assert!(step(0) < step(1) && step(1) < step(2) && step(2) < step(3));
        assert!(step(4) > step(5) && step(5) > step(6) && step(6) > step(7));
        assert!((step(3) - step(4)).abs() < f32::EPSILON);
    }
}
