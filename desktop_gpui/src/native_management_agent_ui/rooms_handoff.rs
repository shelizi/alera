//! A conversation the user had handed over to the lead: what the user wrote
//! there and what its Agent says about it, kept apart.
use super::{rooms_note_fold::fold_note, rooms_view::LINK, selectable_text::selectable, *};
use alera_gpui_desktop::management_rooms::{RoomHandoff, RoomMessage};

const FOLD_CHARS: usize = 240;
const FOLD_LINES: usize = 4;

/// Where a long text is cut, or None when all of it is shown.
fn fold_at(text: &str) -> Option<usize> {
    let lines = text.match_indices('\n').nth(FOLD_LINES - 1);
    let lines = lines.map(|(at, _)| at);
    let chars = text.char_indices().nth(FOLD_CHARS).map(|(at, _)| at);
    match (lines, chars) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The frame of everything the group chat shows apart from plain words.
pub(super) fn room_card() -> gpui::Div {
    div()
        .ml(px(20.))
        .max_w(px(560.))
        .min_w_0()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(BORDER))
}

/// What the user decides, whichever buttons are below it.
pub(super) fn card_title() -> gpui::Div {
    div().min_w_0().font_weight(gpui::FontWeight::SEMIBOLD)
}

impl NativeManagementPanel {
    /// What helps to decide: the explanation of a Bot, or what an answer changes.
    pub(super) fn card_note(
        &self,
        message: &str,
        part: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        // The chat is not known before it was drawn once.
        let chat = self.rooms.size.get();
        let (width, height) = match (f32::from(chat.width), f32::from(chat.height)) {
            (width, height) if width > 0. && height > 0. => (width, height),
            _ => (600., 600.),
        };
        // The margins of the entry and of the card, which is 560 wide at most.
        let width = (width - 70.).min(534.).max(100.);
        let cut = fold_note(text, width, height);
        self.words_cut_at(message, part, text, cut, cx)
            .text_xs()
            .text_color(rgb(MUTED))
    }

    /// Shows only the beginning of long words, so what follows stays in view.
    pub(super) fn folded_words(
        &self,
        message: &str,
        part: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        self.words_cut_at(message, part, text, fold_at(text), cx)
    }

    fn words_cut_at(
        &self,
        message: &str,
        part: &str,
        text: &str,
        cut: Option<usize>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let key = format!("room-{part}-{message}");
        let full = self.rooms.full_texts.contains(&key);
        let shown = match cut {
            Some(at) if !full => format!("{} …", text[..at].trim_end()),
            _ => text.to_owned(),
        };
        let words = div()
            .min_w_0()
            .child(selectable(format!("{key}-text"), shown, []));
        let Some(_) = cut else {
            return words;
        };
        let label = self.t(if full { "Show Less" } else { "Show More" });
        let arrow = if full { "▴" } else { "▾" };
        let label = format!("{label} {arrow}");
        let message = message.to_owned();
        words.child(
            div()
                .id(gpui::SharedString::from(format!("{key}-fold")))
                .text_xs()
                .text_color(rgb(LINK))
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .child(label)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    if !panel.rooms.full_texts.remove(&key) {
                        panel.rooms.full_texts.insert(key.clone());
                    }
                    panel.resize_entry(&message);
                    cx.notify();
                })),
        )
    }

    pub(super) fn handoff_card(
        &self,
        message: &RoomMessage,
        handoff: &RoomHandoff,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let muted = || div().text_xs().text_color(rgb(MUTED));
        let provider = handoff.provider.as_deref();
        let provider = provider.map(crate::native_agent_quota_ui::sidebar_agent_display_name);
        let about = [
            provider,
            handoff.project_name.as_deref(),
            handoff.workspace_name.as_deref(),
        ];
        let about = about.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let chat = handoff.chat_id.clone();
        let hint = self.t("Open Chat");
        let id = message.id.as_str();
        let title = card_title()
            .id(gpui::SharedString::from(format!("room-handoff-{id}")))
            .text_color(rgb(LINK))
            .cursor_pointer()
            .hover(|title| title.underline())
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
            .child(handoff.title.clone())
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.rooms.peek = None;
                panel.open_room_chat(chat.clone(), cx);
            }));
        let mut card = room_card()
            .child(muted().child(self.t("Conversation Handed Over to the Lead")))
            .child(title)
            .when(!about.is_empty(), |card| card.child(muted().child(about)));
        if !handoff.user_words.is_empty() {
            card = card.child(muted().child(self.t("What You Wrote There")));
        }
        for (at, words) in handoff.user_words.iter().enumerate() {
            let words = self.folded_words(id, &format!("handed-{at}"), words, cx);
            let quote = words.pl_2().border_l_2().border_color(rgb(AGENT_WORKING));
            card = card.child(quote);
        }
        card.child(muted().child(self.t("Summary by the Agent, Not Verified")))
            .child(self.folded_words(id, "summary", &handoff.summary, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_are_cut_by_characters_and_lines() {
        assert_eq!(fold_at(&"字".repeat(FOLD_CHARS)), None);
        let long = "字".repeat(FOLD_CHARS + 1);
        let at = fold_at(&long).unwrap();
        assert_eq!(long[..at].chars().count(), FOLD_CHARS);
        let lines = "line\n".repeat(FOLD_LINES + 1);
        assert_eq!(
            lines[..fold_at(&lines).unwrap()].lines().count(),
            FOLD_LINES
        );
    }

    /// The list holds itself while it draws a row, and asking it then ends the
    /// whole program. Nothing that builds a card may ask it.
    #[test]
    fn cards_never_ask_the_list_that_draws_them() {
        for source in [
            include_str!("rooms_handoff.rs"),
            include_str!("rooms_question_view.rs"),
        ] {
            let code = source.split("#[cfg(test)]").next().unwrap_or_default();
            assert!(!code.contains("viewport_bounds") && !code.contains("bounds_for_item"));
        }
    }
}
