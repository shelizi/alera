//! Finding the message another one is about, and everything that belongs to it.
use super::{markdown_view::markdown_blocks, transcript_view::column, *};
use alera_gpui_desktop::{
    management_markdown::parse,
    management_bot_schedules::local_time,
    management_rooms::{RoomAuthor, RoomMessage, RoomPage},
};

/// Pages that are read back for one message.
const MAX_PAGES: u8 = 10;
const MARK_TIME: Duration = Duration::from_secs(2);
const NOT_LOADED: &str = "The related messages could not be loaded. Try again.";

/// What led to a message and what came of it.
pub(super) struct RoomRelations {
    pub about: String,
    /// Oldest first. None while it loads, an error when it cannot.
    pub messages: Option<Result<Vec<RoomMessage>, ()>>,
}

/// How many answers lead from the beginning to each message.
fn depths(story: &[RoomMessage]) -> Vec<usize> {
    let mut known = HashMap::<&str, usize>::new();
    story
        .iter()
        .map(|message| {
            let before = message.reply_to.as_deref().and_then(|id| known.get(id));
            let depth = before.map_or(0, |before| before + 1);
            known.insert(&message.id, depth);
            depth
        })
        .collect()
}

impl NativeManagementPanel {
    pub(super) fn shows_relations(&self) -> bool {
        let state = self.rooms.state.as_ref();
        state.is_some_and(|state| state.shows_relations)
    }

    /// Goes to a message, or shows it beside what belongs to it when it is too
    /// far away or hidden by the filter.
    pub(super) fn go_to_message(&mut self, id: String, cx: &mut Context<Self>) {
        self.rooms.relations = None;
        self.rooms.panel = rooms_board::RoomPanel::Messages;
        self.rooms.seek = Some((id, 0));
        self.seek_message(cx);
        cx.notify();
    }

    pub(super) fn seek_message(&mut self, cx: &mut Context<Self>) {
        let Some((id, pages)) = self.rooms.seek.clone() else {
            return;
        };
        let messages = &self.rooms.page.messages;
        if let Some(at) = messages.iter().position(|message| message.id == id) {
            self.rooms.seek = None;
            // Whoever looks for a message wants to read it.
            if self.is_folded(&self.rooms.page.messages[at]) {
                self.toggle_folded(&id, cx);
            }
            self.rooms.rows.pause_following_tail();
            self.rooms.rows.scroll_to(gpui::ListOffset {
                item_ix: at.saturating_sub(1),
                offset_in_item: px(0.),
            });
            self.rooms.marked = Some(id.clone());
            cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(MARK_TIME).await;
                let _ = owner.update(cx, |panel, cx| {
                    if panel.rooms.marked.as_ref() == Some(&id) {
                        panel.rooms.marked = None;
                        cx.notify();
                    }
                });
            })
            .detach();
            cx.notify();
            return;
        }
        if !self.rooms.page.has_more || pages >= MAX_PAGES {
            self.rooms.seek = None;
            return self.show_relations(id, cx);
        }
        // Another look may be on its way. The next one goes on from here.
        if !self.rooms.polling() {
            self.rooms.seek = Some((id, pages + 1));
            self.load_older(cx);
        }
    }

    pub(super) fn show_relations(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.shows_relations() {
            return;
        }
        self.rooms.relations = Some(RoomRelations {
            about: id.clone(),
            messages: None,
        });
        cx.notify();
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let request = json!({"messageId":id});
            let story = cx
                .background_spawn(async move {
                    let answer = relay.request("roomRelations", request).map_err(|_| ())?;
                    RoomPage::read(&answer).map(|page| page.messages).ok_or(())
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                let shown = panel.rooms.relations.as_mut();
                if let Some(shown) = shown.filter(|shown| shown.about == id) {
                    shown.messages = Some(story);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn room_relations(
        &self,
        story: &RoomRelations,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let note = |text: &str| {
            div()
                .p_3()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(self.t(text))
        };
        let entries = match &story.messages {
            None => vec![note("Loading…").into_any_element()],
            Some(Err(())) => vec![note(NOT_LOADED).into_any_element()],
            Some(Ok(messages)) => messages
                .iter()
                .zip(depths(messages))
                .map(|(message, depth)| {
                    let marked = message.id == story.about;
                    self.related_message(message, depth, marked, cx)
                })
                .collect(),
        };
        let head = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .px_3()
            .py_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(self.t("Related Messages")),
            )
            .child(
                icon_button(
                    "management-relations-close",
                    UiIcon::Close,
                    self.t("Close"),
                    false,
                )
                .on_click(cx.listener(|panel, _, _, cx| {
                    panel.rooms.relations = None;
                    cx.notify();
                })),
            );
        div()
            .id("management-room-relations")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .id("management-related-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(entries),
            )
            .into_any_element()
    }

    fn related_message(
        &self,
        message: &RoomMessage,
        depth: usize,
        marked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let author = if message.author == RoomAuthor::User {
            self.t("You")
        } else {
            message.author_name.clone()
        };
        let to = message.target.as_ref();
        let to = to.map(|to| self.tf("To: {name}", &[("name", &to.name)]));
        let event = message.event_label().map(|label| self.t(label));
        let when = local_time(message.created_at.as_deref());
        let about = std::iter::once(author).chain(to).chain(event).chain(when);
        let id = message.id.clone();
        // Only the heading leads there: the text can be selected.
        let head = div()
            .id(gpui::SharedString::from(format!("room-related-{id}")))
            .text_xs()
            .text_color(rgb(MUTED))
            .cursor_pointer()
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(about.collect::<Vec<_>>().join(" · "))
            .on_click(cx.listener(move |panel, _, _, cx| {
                // One that is out of reach would only open this again.
                let hidden = panel.rooms.page.message(&id).is_none() && !panel.rooms.page.has_more;
                if !hidden {
                    panel.go_to_message(id.clone(), cx);
                }
            }));
        let entry = div()
            .ml(px(16. * depth.min(4) as f32))
            .my_1()
            .pl_2()
            .py_1()
            .border_l_2()
            .border_color(rgb(BORDER_ACTIVE))
            .rounded_md()
            .when(marked, |row| row.bg(rgb(ACTIVE)))
            .child(head)
            .child(markdown_blocks(
                self.locale,
                &parse(message.text.trim()),
                &format!("room-related-text-{}", message.id),
                cx,
            ));
        column(entry).into_any_element()
    }
}

#[cfg(test)]
#[test]
fn management_room_story_is_indented_by_its_answers() {
    let message = |id: &str, to: Option<&str>| {
        json!({"sequence":1,"id":id,"author":"user","text":"x","replyTo":to})
    };
    let story = RoomPage::read(&json!({"assignments":[],"messages":[
        message("a", Some("gone")), message("b", Some("a")), message("c", Some("b")),
        message("d", Some("a"))]}))
    .unwrap();
    assert_eq!(depths(&story.messages), [0, 1, 2, 1]);
}
