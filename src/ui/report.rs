use super::{Cleanup, LINE, column, footer, heading, line, primary, secondary, size};
use crate::cleanup::{Operation, Outcome, Report, ResultItem};
use crate::i18n::tr;
use gpui::{
    Context, Div, FontWeight, ListAlignment, ListState, SharedString, div, list, prelude::*, px,
    rgb, rgba,
};
use std::rc::Rc;

pub(super) struct ReportView {
    report: Rc<Report>,
    summary: Summary,
    rows: ListState,
}

impl ReportView {
    pub(super) fn new(result: Report) -> Self {
        let summary = Summary::new(&result.items);
        let rows = ListState::new(result.items.len(), ListAlignment::Top, px(0.));
        Self {
            report: Rc::new(result),
            summary,
            rows,
        }
    }
}

#[derive(Default)]
struct Summary {
    succeeded: usize,
    failed: usize,
    cancelled: usize,
    skipped: usize,
    commands: usize,
    commands_succeeded: usize,
    deleted: u64,
    trashed: u64,
}

impl Summary {
    fn new(items: &[ResultItem]) -> Self {
        let mut summary = Self::default();
        for item in items {
            if item.operation == Operation::Command {
                summary.commands += 1;
            }
            match &item.outcome {
                Outcome::Success => {
                    summary.succeeded += 1;
                    match item.operation {
                        Operation::Delete => {
                            summary.deleted = summary.deleted.saturating_add(item.bytes)
                        }
                        Operation::Trash => {
                            summary.trashed = summary.trashed.saturating_add(item.bytes)
                        }
                        Operation::Command => summary.commands_succeeded += 1,
                    }
                }
                Outcome::Failed(_) => summary.failed += 1,
                Outcome::Cancelled => summary.cancelled += 1,
                Outcome::Skipped => summary.skipped += 1,
            }
        }
        summary
    }

    fn status(&self) -> Status {
        match (self.succeeded, self.failed) {
            _ if self.cancelled > 0 || self.skipped > 0 => Status::Cancelled,
            (0, 0) => Status::Empty,
            (0, _) => Status::Failed,
            (_, 0) => Status::Success,
            _ => Status::Partial,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Status {
    Success,
    Partial,
    Failed,
    Cancelled,
    Empty,
}

impl Status {
    fn banner_text(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Success => (
                "✓",
                tr("Cleanup Complete"),
                tr("All selected actions completed."),
            ),
            Self::Partial => (
                "!",
                tr("Some Actions Failed"),
                tr("See the list below for details."),
            ),
            Self::Failed => (
                "×",
                tr("Cleanup Failed"),
                tr("See the list below for details."),
            ),
            Self::Cancelled => (
                "Ⅱ",
                tr("Cleanup Stopped"),
                tr("Completed actions were not undone."),
            ),
            Self::Empty => ("–", tr("Nothing to Clean"), tr("No cleanup actions ran.")),
        }
    }

    fn accent(&self, dark: bool) -> u32 {
        match (self, dark) {
            (Self::Success, true) => 0x7fdfac,
            (Self::Success, false) => 0x1b6945,
            (Self::Partial | Self::Cancelled, true) => 0xffc478,
            (Self::Partial | Self::Cancelled, false) => 0x903d0c,
            (Self::Failed, true) => 0xffa0a9,
            (Self::Failed, false) => 0x9f2939,
            (Self::Empty, true) => 0xb9c7d9,
            (Self::Empty, false) => 0x4c5970,
        }
    }
}

impl Cleanup {
    pub(super) fn report_view(&self, cx: &mut Context<Self>) -> Div {
        let report = self.report.as_ref().unwrap();
        let summary = &report.summary;
        let status = summary.status();
        let dark = self.dark;
        let (icon, title, subtitle) = status.banner_text();
        column()
            .flex_1()
            .pt_4()
            .child(banner(icon, title, subtitle, status.accent(dark)))
            .when(status != Status::Empty, |el| {
                let result = Rc::clone(&report.report);
                el.child(
                    line()
                        .gap_2()
                        .mt_3()
                        .flex_none()
                        .items_stretch()
                        .child(metric(tr("Completed"), summary.succeeded.to_string()))
                        .child(metric(tr("Failures"), summary.failed.to_string()))
                        .child(metric(tr("Not Started"), summary.skipped.to_string()))
                        .when(summary.cancelled > 0, |el| {
                            el.child(metric(tr("Cancelled"), summary.cancelled.to_string()))
                        })
                        .child(metric(tr("Deleted"), size(summary.deleted)))
                        .child(metric(tr("Moved to Trash"), size(summary.trashed))),
                )
                .child(
                    line()
                        .mt_3()
                        .px_1()
                        .h(px(30.))
                        .flex_none()
                        .justify_between()
                        .border_b_1()
                        .border_color(rgba(LINE))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Details")))
                        .when(summary.commands > 0, |el| {
                            el.child(secondary(trf!(
                                "Commands completed: {} of {}",
                                summary.commands_succeeded,
                                summary.commands
                            )))
                        }),
                )
                .child(
                    list(report.rows.clone(), move |ix, _, _| {
                        result_row(&result.items[ix], dark).into_any_element()
                    })
                    .flex_1()
                    .min_h_0(),
                )
            })
            .when(status == Status::Empty, |el| el.child(div().flex_1()))
            .child(
                footer()
                    .justify_end()
                    .child(
                        primary("report-done", tr("Done"), true).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.report = None;
                                this.refresh(cx);
                            },
                        )),
                    ),
            )
    }

    pub(super) fn message_view(&self, message: &str, cx: &mut Context<Self>) -> Div {
        let accent = Status::Failed.accent(self.dark);
        column()
            .flex_1()
            .pt_4()
            .child(banner("!", tr("An Error Occurred"), tr("Details"), accent))
            .child(
                column()
                    .id("error-details")
                    .flex_1()
                    .my_3()
                    .p_3()
                    .overflow_y_scroll()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgba(LINE))
                    .child(detail(message.to_owned())),
            )
            .child(footer().justify_end().child(
                primary("message-done", tr("Done"), true).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.message = None;
                        this.refresh(cx);
                    },
                )),
            ))
    }
}

fn banner(icon: &'static str, title: &'static str, subtitle: &'static str, accent: u32) -> Div {
    line()
        .flex_none()
        .rounded(px(16.))
        .px_4()
        .py_3()
        .border_1()
        .border_color(rgba((accent << 8) | 0x34))
        .bg(rgba((accent << 8) | 0x11))
        .child(
            line()
                .size(px(44.))
                .flex_none()
                .justify_center()
                .rounded_full()
                .bg(rgba((accent << 8) | 0x24))
                .text_color(rgb(accent))
                .text_size(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon),
        )
        .child(heading(title, subtitle))
}

fn metric(label: &'static str, value: String) -> Div {
    column()
        .flex_1()
        .gap_1()
        .rounded_lg()
        .px_3()
        .py_2()
        .border_1()
        .border_color(rgba(LINE))
        .bg(rgba(0x8791a30d))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
        .child(secondary(label).text_size(px(12.)))
}

fn detail(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .min_w_0()
        .text_size(px(13.))
        .line_height(px(18.))
        .whitespace_normal()
        .child(text.into())
}

fn result_row(item: &ResultItem, dark: bool) -> Div {
    let (status, tone) = match &item.outcome {
        Outcome::Success => (
            match item.operation {
                Operation::Delete => tr("Deleted"),
                Operation::Trash => tr("In Trash"),
                Operation::Command => tr("Command Completed"),
            },
            Status::Success,
        ),
        Outcome::Failed(_) => (tr("Error"), Status::Failed),
        Outcome::Cancelled => (tr("Cancelled"), Status::Cancelled),
        Outcome::Skipped => (tr("Not Started"), Status::Empty),
    };
    let accent = tone.accent(dark);
    column()
        .w_full()
        .gap_1()
        .px_1()
        .py_2()
        .border_b_1()
        .border_color(rgba(LINE))
        .child(
            line()
                .justify_between()
                .items_start()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.label.clone()),
                )
                .child(
                    line()
                        .gap_2()
                        .flex_none()
                        .when(
                            tone == Status::Success && item.operation != Operation::Command,
                            |el| el.child(secondary(size(item.bytes)).text_size(px(12.))),
                        )
                        .child(
                            div()
                                .rounded_full()
                                .px_2()
                                .text_size(px(12.))
                                .bg(rgba((accent << 8) | 0x19))
                                .text_color(rgb(accent))
                                .child(status),
                        ),
                ),
        )
        .when_some(item.path.as_deref(), |el, path| {
            el.child(detail(path.display().to_string()).opacity(0.78))
        })
        .when_some(
            match &item.outcome {
                Outcome::Failed(reason) => Some(reason),
                _ => None,
            },
            |el, reason| el.child(detail(reason.clone()).text_color(rgb(accent))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(operation: Operation, outcome: Outcome, bytes: u64) -> ResultItem {
        ResultItem {
            label: String::new(),
            path: None,
            bytes,
            operation,
            outcome,
        }
    }

    #[test]
    fn totals_count_only_successful_file_operations_as_bytes() {
        use Operation::*;
        use Outcome::*;
        let summary = Summary::new(&[
            item(Delete, Success, u64::MAX),
            item(Delete, Success, 1),
            item(Trash, Success, 20),
            item(Trash, Failed("denied".into()), 30),
            item(Delete, Cancelled, 40),
            item(Trash, Skipped, 50),
            item(Command, Success, 60),
            item(Command, Skipped, 70),
        ]);
        assert_eq!((summary.deleted, summary.trashed), (u64::MAX, 20));
        assert_eq!(
            (
                summary.succeeded,
                summary.failed,
                summary.cancelled,
                summary.skipped
            ),
            (4, 1, 1, 2)
        );
        assert_eq!((summary.commands_succeeded, summary.commands), (1, 2));
        assert_eq!(summary.status(), Status::Cancelled);
    }

    #[test]
    fn status_distinguishes_empty_partial_and_failed_reports() {
        use Operation::Trash;
        use Outcome::*;
        assert_eq!(Summary::new(&[]).status(), Status::Empty);
        assert_eq!(
            Summary::new(&[item(Trash, Success, 0)]).status(),
            Status::Success
        );
        assert_eq!(
            Summary::new(&[item(Trash, Failed("denied".into()), 0)]).status(),
            Status::Failed
        );
        assert_eq!(
            Summary::new(&[item(Trash, Skipped, 0)]).status(),
            Status::Cancelled
        );
        assert_eq!(
            Summary::new(&[
                item(Trash, Success, 0),
                item(Trash, Failed("denied".into()), 0)
            ])
            .status(),
            Status::Partial,
        );
    }
}
