use super::*;
use crate::i18n::tr;

impl Cleanup {
    fn toggle(&mut self, ix: usize, cx: &mut Context<Self>) {
        let id = self.categories[ix].id;
        if !self.selection.remove(id) {
            self.selection.insert(id.into());
        }
        if let Err(e) = cleanup::save(&self.home, &self.selection) {
            self.message = Some(trf!("Couldn’t save the selection: {}", e));
        }
        cx.notify();
    }

    fn review_system(&mut self, cx: &mut Context<Self>) {
        let rows = self
            .categories
            .iter()
            .filter(|c| self.selection.contains(c.id))
            .flat_map(|c| c.rows.iter().cloned())
            .collect();
        self.review = Some(Review {
            title: tr("Review Cleanup").into(),
            rows,
            skipped: self.skipped,
        });
        cx.notify();
    }

    pub(super) fn system_view(&self, cx: &mut Context<Self>) -> Div {
        let selected = self
            .categories
            .iter()
            .filter(|c| !c.rows.is_empty() && self.selection.contains(c.id));
        let bytes = selected.clone().map(|c| c.bytes).sum();
        let count = selected.count();
        let subtitle = if self.skipped > 0 {
            trf!(
                "Unavailable or changed: {}. Your selection is saved automatically.",
                self.skipped
            )
        } else {
            tr("Your selection is saved automatically. You can review each path before cleanup.")
                .into()
        };
        let list = uniform_list(
            "categories",
            self.categories.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|ix| {
                        let item = &this.categories[ix];
                        let checked = this.selection.contains(item.id);
                        let amount = if item.unavailable {
                            tr("Unavailable").into()
                        } else if item.rows.is_empty() {
                            tr("No Cache").into()
                        } else if item.rows.iter().all(|r| r.path().is_none()) {
                            tr("Command").into()
                        } else {
                            size(item.bytes)
                        };
                        let name = trf!("{}, {}, {}", item.title, item.detail, amount);
                        line()
                            .w_full()
                            .h(px(64.))
                            .py_1()
                            .border_b_1()
                            .border_color(rgba(LINE))
                            .child(
                                checkbox(("category", ix), name, checked)
                                    .when(checked, |el| el.bg(rgba(SELECTED)))
                                    .child(
                                        column().flex_1().gap_1().child(label(item.title)).child(
                                            secondary(item.detail).when(item.risky, |el| {
                                                el.text_color(this.warning()).opacity(1.)
                                            }),
                                        ),
                                    )
                                    .child(label(amount))
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.toggle(ix, cx)),
                                    ),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();
        column()
            .flex_1()
            .child(
                line()
                    .h(px(98.))
                    .flex_none()
                    .child(heading(tr("System Cleanup"), subtitle)),
            )
            .child(list)
            .child(
                footer()
                    .child(
                        line()
                            .child(label(size(bytes)).text_size(px(20.)))
                            .child(secondary(trf!("Selected Categories: {}", count)))
                            .when(self.removal == Removal::Delete, |el| {
                                el.child(
                                    secondary(tr("Bypasses Trash"))
                                        .text_color(self.warning())
                                        .opacity(1.),
                                )
                            }),
                    )
                    .child(
                        primary("review", tr("Review Selection"), count > 0)
                            .when(count > 0, |el| {
                                el.on_click(cx.listener(|this, _, _, cx| this.review_system(cx)))
                            }),
                    ),
            )
    }
}
