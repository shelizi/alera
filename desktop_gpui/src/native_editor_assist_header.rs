//! The head of the box: what the assistant is doing, its model, what it did
//! without asking and where among the changes the user is.
use super::*;
use alera_gpui_desktop::visual_tokens::AGENT_WORKING;
use gpui_kit::component::button::Button;

impl AssistBox {
    /// The model, small in the header, and its choices below it.
    fn model_picker(
        &self,
        session: &AssistSession,
        cx: &Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, Option<gpui::Stateful<gpui::Div>>)> {
        let current = self.model.clone().or_else(|| session.model.clone())?;
        let name = |value: &str| {
            let found = session.models.iter().find(|(id, _)| id == value);
            found.map_or_else(|| value.to_owned(), |(_, name)| name.clone())
        };
        let button = div()
            .id("editor-assist-model")
            .max_w(px(150.))
            .truncate()
            .text_xs()
            .text_color(rgb(MUTED))
            .cursor_pointer()
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(name(&current))
            .on_click(cx.listener(|this, _, _, cx| {
                this.models_open = !this.models_open;
                cx.notify();
            }));
        let choices = self.models_open.then(|| {
            div()
                .id("editor-assist-models")
                .max_h(px(160.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(div().child(management_tr(self.locale, "Model for This Time")))
                .children(
                    session
                        .models
                        .iter()
                        .enumerate()
                        .map(|(index, (value, name))| {
                            let value = value.clone();
                            div()
                                .id(("editor-assist-model-choice", index))
                                .px_2()
                                .cursor_pointer()
                                .hover(|style| style.text_color(rgb(TEXT)))
                                .child(name.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.model = Some(value.clone());
                                    this.models_open = false;
                                    cx.notify();
                                }))
                        }),
                )
        });
        Some((button, choices))
    }

    /// What the assistant is doing, in a word and an icon.
    fn state_of(&self, session: &AssistSession) -> (&'static str, UiIcon, u32) {
        let failed = session.error.is_some() || session.queue.error(&self.tab_id).is_some();
        if session.runs_for(&self.tab_id) && session.open_permission().is_some() {
            (
                "Needs Your Permission",
                UiIcon::ShieldQuestion,
                AGENT_WAITING,
            )
        } else if session.runs_for(&self.tab_id) {
            ("Working", UiIcon::Refresh, AGENT_WORKING)
        } else if session.tab_waits(&self.tab_id) {
            ("Queued", UiIcon::Refresh, MUTED)
        } else if self.waiting_changes() > 0 {
            ("Review Changes", UiIcon::Edit, TEXT)
        } else if failed {
            ("Failed", UiIcon::Close, AGENT_WAITING)
        } else if session.queue.reply(&self.tab_id).is_some() {
            ("Done", UiIcon::Check, MUTED)
        } else {
            ("Ask AI", UiIcon::Edit, MUTED)
        }
    }

    pub(super) fn header(
        &self,
        session: &AssistSession,
        cx: &Context<Self>,
    ) -> (gpui::Div, Option<gpui::Stateful<gpui::Div>>) {
        let (label, shown, color) = self.state_of(session);
        let label = if label == "Ask AI" {
            management_tr(self.locale, label)
        } else {
            tr(self.locale, label)
        };
        let (picker, choices) = self
            .model_picker(session, cx)
            .map_or((None, None), |(button, choices)| (Some(button), choices));
        let close = div()
            .id("editor-assist-close")
            .flex_shrink_0()
            .cursor_pointer()
            .child(icon(UiIcon::Close, 14., MUTED))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon(shown, 14., color).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(label),
            )
            .children(picker)
            .child(close);
        (header, choices)
    }

    /// Commands and files that went through without a question.
    pub(super) fn unasked(&self, session: &AssistSession, cx: &Context<Self>) -> Option<gpui::Div> {
        let done = &session.live.allowed_unasked;
        if done.is_empty() {
            return None;
        }
        let label = tr(self.locale, "Done Without Asking ({count})")
            .replace("{count}", &done.len().to_string());
        let lines = self.done_open.then(|| {
            div()
                .id("editor-assist-done-list")
                .max_h(px(120.))
                .overflow_y_scroll()
                .font_family("JetBrains Mono")
                .children(done.iter().map(|one| {
                    let text = |key: &str| one[key].as_str().filter(|text| !text.is_empty());
                    let what = text("command").or_else(|| text("path"));
                    div().child(match (text("title"), what) {
                        (Some(title), Some(what)) if title != what => format!("{title}: {what}"),
                        (title, what) => what.or(title).unwrap_or_default().to_owned(),
                    })
                }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(
                    div()
                        .id("editor-assist-done")
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(TEXT)))
                        .child(label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.done_open = !this.done_open;
                            cx.notify();
                        })),
                )
                .children(lines),
        )
    }

    /// "2 of 3" with the ways to the changes before and after.
    pub(super) fn position(&self, id: &'static str, cx: &Context<Self>) -> Option<gpui::Div> {
        let count = self.waiting_changes();
        let current = self.shown.as_ref()?.current;
        if count < 2 {
            return None;
        }
        let label = tr(self.locale, "{index} of {count}")
            .replace("{index}", &(current + 1).to_string())
            .replace("{count}", &count.to_string());
        let step = |name: &str, sign: &'static str, tip: &str, by: isize| {
            Button::new(gpui::SharedString::from(format!("{id}-{name}")))
                .small()
                .ghost()
                .label(sign)
                .tooltip(tr(self.locale, tip))
                .on_click(cx.listener(move |this, _, _, cx| this.go(by, cx)))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .child(step("previous", "‹", "Previous Change", -1))
                .child(label)
                .child(step("next", "›", "Next Change", 1)),
        )
    }
}
