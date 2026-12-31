//! Finding the message another one is about, and everything that belongs to it.
use super::{
    center_tabs::BotChatEvent, markdown_view::markdown_blocks, rooms::cited_words,
    rooms_close_question::host_words, transcript_view::column, *,
};
use alera_gpui_desktop::{
    management_bot_schedules::local_time,
    management_rooms::{RoomAuthor, RoomMessage, RoomPage},
};

/// Pages that are read back for one message.
const MAX_PAGES: u8 = 10;
/// The most messages between here and one that is looked for among all
/// projects. Beyond that its own project, of which the Host keeps fewer, is
/// read instead.
const FAR_AWAY: i64 = 2400;
const NOT_SHOWN: &str = "The message could not be shown. Try again.";
const MARK_TIME: Duration = Duration::from_secs(2);
const NOT_LOADED: &str = "The related messages could not be loaded. Try again.";

/// What led to a message and what came of it.
pub(super) struct RoomRelations {
    pub about: String,
    /// Oldest first. None while it loads, an error when it cannot.
    pub messages: Option<Result<Vec<RoomMessage>, ()>>,
}

/// A message that is not on screen yet.
#[derive(Clone)]
pub(super) struct RoomSeek {
    pub id: String,
    /// How often older messages were read for it.
    pages: u8,
    /// Its place and project when the Host has just told of it. It is reached
    /// however old it is.
    known: Option<(i64, String)>,
    /// Only its ID is known, and the Host is being asked for the rest.
    unplaced: bool,
}

impl RoomSeek {
    pub(super) fn can_be_reached(&self) -> bool {
        !self.unplaced
    }
}

/// Leaves something of the message before it in view.
pub(super) fn show_row(rows: &gpui::ListState, at: usize) {
    rows.scroll_to(gpui::ListOffset {
        item_ix: at.saturating_sub(1),
        offset_in_item: px(0.),
    });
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

pub(super) fn card_answer_question<'a>(
    messages: &'a [RoomMessage],
    answer_id: &str,
) -> Option<&'a RoomMessage> {
    messages.iter().find(|message| {
        message
            .question
            .as_ref()
            .and_then(|asked| asked.card_answer_id())
            == Some(answer_id)
    })
}

impl NativeManagementPanel {
    pub(super) fn shows_relations(&self) -> bool {
        let state = self.rooms.state.as_ref();
        state.is_some_and(|state| state.shows_relations)
    }

    /// Goes to a message, or shows it beside what belongs to it when it is too
    /// far away or hidden by the filter.
    pub(super) fn go_to_message(&mut self, id: String, cx: &mut Context<Self>) {
        self.open_message_link(&id, cx);
    }

    /// Goes to a message the Host has just told of, also when it is hidden by
    /// the filter or very old, and stays there.
    pub(super) fn open_message(&mut self, message: &RoomMessage, cx: &mut Context<Self>) {
        let question = card_answer_question(&self.rooms.page.messages, &message.id)
            .or_else(|| {
                self.rooms
                    .relations
                    .as_ref()?
                    .messages
                    .as_ref()?
                    .as_ref()
                    .ok()
                    .and_then(|story| card_answer_question(story, &message.id))
            })
            .cloned();
        let message = question.as_ref().unwrap_or(message);
        self.show_room_panel(rooms_board::RoomPanel::Messages, cx);
        if self.rooms.page.message(&message.id).is_none() {
            let open = self.rooms.open.as_deref().unwrap_or_default();
            if !open.is_empty() && open != message.project_id {
                self.open_room(Some(String::new()), cx);
            } else {
                self.filter_room(None, cx);
            }
        }
        self.rooms.error = None;
        self.rooms.stays.take();
        self.rooms.seek = Some(RoomSeek {
            id: message.id.clone(),
            pages: 0,
            known: Some((message.sequence, message.project_id.clone())),
            unplaced: false,
        });
        self.seek_message(cx);
        cx.notify();
    }

    /// Goes to a message a link refers to. A chat in the main work area leaves it
    /// to the page of the group chat.
    pub(super) fn open_message_link(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.center {
            let id = card_answer_question(&self.rooms.page.messages, id)
                .map(|message| message.id.as_str())
                .unwrap_or(id);
            cx.emit(BotChatEvent::OpenMessage(id.to_owned()));
            return;
        }
        if !self.in_room() {
            self.open_room(Some(String::new()), cx);
        }
        self.show_room_panel(rooms_board::RoomPanel::Messages, cx);
        if let Some(message) = self.rooms.page.message(id).cloned() {
            if let Some(question) = card_answer_question(&self.rooms.page.messages, id).cloned() {
                return self.open_message(&question, cx);
            }
            if message
                .reply_to
                .as_deref()
                .is_none_or(|parent| self.rooms.page.message(parent).is_some())
            {
                return self.open_message(&message, cx);
            }
        }
        self.rooms.error = None;
        self.rooms.seek = Some(RoomSeek {
            id: id.to_owned(),
            pages: 0,
            known: Some((0, String::new())),
            unplaced: true,
        });
        cx.notify();
        let (relay, id) = (self.relay.clone(), id.to_owned());
        cx.spawn(async move |owner, cx| {
            let (request, wanted) = (json!({"messageId":id}), id.clone());
            let found = cx
                .background_spawn(async move {
                    let answer = relay.request("roomRelations", request).ok()?;
                    let page = RoomPage::read(&answer)?;
                    card_answer_question(&page.messages, &wanted)
                        .or_else(|| page.message(&wanted))
                        .cloned()
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                // Given up, or something else is looked for by now.
                let seek = panel.rooms.seek.as_ref();
                if !seek.is_some_and(|seek| seek.unplaced && seek.id == id) {
                    return;
                }
                match found {
                    Some(message) => panel.open_message(&message, cx),
                    None => panel.seek_failed(cx),
                }
            });
        })
        .detach();
    }

    /// From an acceptance to its card, however old that is.
    pub(super) fn show_report(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.rooms.page.message(id).cloned() {
            Some(message) => self.open_message(&message, cx),
            None => self.open_message_link(id, cx),
        }
    }

    pub(super) fn seek_failed(&mut self, cx: &mut Context<Self>) {
        let seek = self.rooms.seek.take_if(|seek| seek.known.is_some());
        if seek.is_some() {
            self.rooms.error = Some(NOT_SHOWN);
            cx.notify();
        }
    }

    /// An old message may take many pages.
    pub(super) fn seek_note(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        self.rooms.seek.as_ref().filter(|seek| seek.known.is_some())?;
        let stop = localized_action(self.locale, "management-room-seek-stop", "Cancel", true)
            .xsmall()
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.rooms.seek = None;
                cx.notify();
            }));
        let note = div()
            .flex_1()
            .min_w_0()
            .text_xs()
            .text_color(rgb(MUTED))
            .child(self.t("Looking for the message…"));
        Some(div().flex().items_center().gap_2().px_3().py_1().child(note).child(stop))
    }

    pub(super) fn seek_message(&mut self, cx: &mut Context<Self>) {
        let seek = self.rooms.seek.clone().filter(RoomSeek::can_be_reached);
        let Some(RoomSeek { id, pages, known, .. }) = seek else {
            return;
        };
        let id = self.rooms.accepted.get(&id).cloned().unwrap_or(id);
        let id = card_answer_question(&self.rooms.page.messages, &id)
            .map(|message| message.id.clone())
            .unwrap_or(id);
        let messages = &self.rooms.page.messages;
        if let Some(at) = messages.iter().position(|message| message.id == id) {
            self.rooms.seek = None;
            // Whoever looks for a message wants to read it.
            if self.is_folded(&self.rooms.page.messages[at]) {
                self.toggle_folded(&id, cx);
            }
            if known.is_some() {
                self.rooms.rows.set_follow_mode(gpui::FollowMode::Normal);
                *self.rooms.stays.borrow_mut() = Some(id.clone());
            } else {
                self.rooms.rows.pause_following_tail();
            }
            show_row(&self.rooms.rows, at);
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
        if let Some((sequence, project)) = &known {
            if !self.rooms.loaded {
                return;
            }
            let mut stored = messages.iter().filter(|message| message.confirmed());
            let first = stored.next().map(|message| message.sequence);
            let last = stored.next_back().map(|message| message.sequence).or(first);
            // Kept from the last visit. The newer ones are on their way.
            if last.is_some_and(|last| *sequence > last) {
                return;
            }
            let far = first.is_some_and(|first| first - sequence > FAR_AWAY);
            if far && self.shows_all_projects() && self.room_name(project).is_some() {
                let seek = self.rooms.seek.take();
                self.open_room(Some(project.clone()), cx);
                self.rooms.seek = seek;
            } else if !self.rooms.page.has_more || first.is_none_or(|first| first <= *sequence) {
                self.seek_failed(cx);
            } else {
                self.load_older(cx);
            }
            return;
        }
        if !self.rooms.page.has_more || pages >= MAX_PAGES {
            self.rooms.seek = None;
            return self.show_relations(id, cx);
        }
        // Another look may be on its way. The next one goes on from here.
        if !self.rooms.polling() {
            self.rooms.seek = Some(RoomSeek {
                id,
                pages: pages + 1,
                known,
                unplaced: false,
            });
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

    fn related_messages(&self) -> &[RoomMessage] {
        let story = self.rooms.relations.as_ref();
        let messages = story.and_then(|story| story.messages.as_ref()?.as_ref().ok());
        messages.map_or(&[], |messages| messages.as_slice())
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
        let found = message.clone();
        // Only the heading leads there: the text can be selected.
        let head = div()
            .id(gpui::SharedString::from(format!("room-related-{id}")))
            .text_xs()
            .text_color(rgb(MUTED))
            .cursor_pointer()
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(about.collect::<Vec<_>>().join(" · "))
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.open_message(&found, cx);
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
                &cited_words(
                    message,
                    super::rooms_close_question::card_choice_words(
                        self.locale,
                        self.related_messages(),
                        Some(&message.id),
                        &message.text,
                    )
                    .unwrap_or_else(|| host_words(self.locale, &message.text))
                    .trim(),
                ),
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

#[cfg(test)]
#[test]
fn only_the_card_generated_message_resolves_to_its_question() {
    let asked = json!({"sequence":1,"id":"asked","author":"bot","authorName":"Scout",
        "text":"Which?","question":{"open":false,"items":[{"question":"Which?",
        "multiple":false,"options":[{"label":"Agree"},{"label":"No"}]}],
        "answers":[[0]],"answeredBy":{"id":"card-answer"}}});
    let answer = json!({"sequence":2,"id":"card-answer","author":"user","text":"Agree",
        "replyTo":"asked"});
    let reply = json!({"sequence":3,"id":"external-reply","author":"user",
        "text":"Agree, and I will send the notes.","replyTo":"asked"});
    let page = RoomPage::read(&json!({"assignments":[],"messages":[asked,answer,reply]})).unwrap();

    assert_eq!(
        card_answer_question(&page.messages, "card-answer")
            .unwrap()
            .id,
        "asked"
    );
    assert!(card_answer_question(&page.messages, "external-reply").is_none());
    let only_reply = [page.message("card-answer").unwrap().clone()];
    assert!(card_answer_question(&only_reply, "card-answer").is_none());
}
