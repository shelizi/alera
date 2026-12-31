//! A message that another one refers to, above whatever is on screen. What
//! waits for the user can be answered and ended there.
use super::{bots::bot_button, rooms::cited_words, *};
use alera_gpui_desktop::{
    management_citations::CitationState,
    management_rooms::{RoomMessage, RoomPage, RoomQuestions},
};

const LOOK_AGAIN: Duration = Duration::from_secs(4);
const GONE: &str = "This message no longer exists. It was deleted or is too old to be kept.";
const NOT_LOADED: &str = "The message could not be loaded. Try again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Loading,
    Yes,
    Gone,
    Failed,
}

pub(super) struct RoomPeek {
    /// The messages opened one from another. The last one shows.
    trail: Vec<String>,
    /// The message with what belongs to it.
    page: RoomPage,
    words: Vec<MarkdownBlock>,
    /// What the Host can do, for a chat that does not follow the group chat.
    pub features: Vec<String>,
    found: Found,
    looking: bool,
    looked: Instant,
}

impl RoomPeek {
    pub(super) fn id(&self) -> &str {
        self.trail.last().map(String::as_str).unwrap_or_default()
    }

    pub(super) fn words(&self, id: &str) -> Option<&Vec<MarkdownBlock>> {
        (self.id() == id && self.found == Found::Yes).then_some(&self.words)
    }

    fn restart(&mut self) {
        self.page = RoomPage::default();
        self.words.clear();
        self.found = Found::Loading;
        self.looking = false;
    }
}

impl rooms::NativeRooms {
    /// Where a message comes from with everything about it. The chat follows
    /// every change, so what it has comes first.
    pub(super) fn page_with(&self, id: &str) -> &RoomPage {
        let peek = self.peek.as_ref().map(|peek| &peek.page);
        match peek.filter(|page| self.page.message(id).is_none() && page.message(id).is_some()) {
            Some(page) => page,
            None => &self.page,
        }
    }
}

type Look = Result<(Option<RoomPage>, Option<Vec<String>>), ()>;

fn ask(relay: &ManagementRelay, id: &str, features: bool) -> Look {
    let page = match relay.request("roomRelations", json!({"messageId":id})) {
        Ok(answer) => Some(RoomPage::read(&answer).ok_or(())?),
        Err(error) if host_reason(&error) == Some("Message not found.") => None,
        Err(_) => return Err(()),
    };
    let features = features.then(|| {
        let answer = relay.request("rooms", json!({})).ok()?;
        serde_json::from_value(answer["room"]["features"].clone()).ok()
    });
    Ok((page, features.flatten()))
}

impl NativeManagementPanel {
    /// The settings of the group chat open above everything else.
    pub(super) fn peek_on_top(&self) -> bool {
        let rooms = &self.rooms;
        rooms.peek.is_some() && rooms.checks.is_none() && rooms.lead_form.is_none()
    }

    /// Shows a message without leaving the place where the user reads.
    pub(super) fn peek_message(&mut self, id: &str, cx: &mut Context<Self>) {
        self.rooms.error = None;
        let peek = self.rooms.peek.get_or_insert_with(|| RoomPeek {
            trail: Vec::new(),
            page: RoomPage::default(),
            words: Vec::new(),
            features: Vec::new(),
            found: Found::Loading,
            looking: false,
            looked: Instant::now(),
        });
        if peek.id() != id {
            peek.trail.push(id.to_owned());
        }
        peek.restart();
        self.load_peek(cx);
        cx.notify();
    }

    /// The message that led to this one.
    pub(super) fn back_to_peek(&mut self, cx: &mut Context<Self>) {
        if let Some(peek) = &mut self.rooms.peek {
            peek.trail.pop();
            peek.restart();
        }
        self.rooms.error = None;
        self.load_peek(cx);
        cx.notify();
    }

    pub(super) fn close_peek(&mut self, cx: &mut Context<Self>) {
        self.rooms.peek = None;
        self.rooms.error = None;
        cx.notify();
    }

    /// Runs with the tick of the dock.
    pub(super) fn refresh_peek(&mut self, cx: &mut Context<Self>) {
        let peek = self.rooms.peek.as_ref();
        if peek.is_some_and(|peek| !peek.looking && peek.looked.elapsed() >= LOOK_AGAIN) {
            self.load_peek(cx);
        }
    }

    pub(super) fn load_peek(&mut self, cx: &mut Context<Self>) {
        let alone = self.rooms.state.is_none();
        let Some(peek) = &mut self.rooms.peek else {
            return;
        };
        peek.looking = true;
        peek.looked = Instant::now();
        let started = peek.looked;
        let features = alone && peek.features.is_empty();
        let (relay, id) = (self.relay.clone(), peek.id().to_owned());
        cx.spawn(async move |owner, cx| {
            let look = cx
                .background_spawn({
                    let id = id.clone();
                    async move { ask(&relay, &id, features) }
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                // A later look knows more.
                let peek = panel.rooms.peek.as_ref();
                if peek.is_some_and(|peek| peek.id() == id && peek.looked == started) {
                    panel.take_peek(look, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn take_peek(&mut self, look: Look, cx: &mut Context<Self>) {
        let Some(peek) = &mut self.rooms.peek else {
            return;
        };
        peek.looking = false;
        match look {
            Ok((page, features)) => {
                peek.features.extend(features.into_iter().flatten());
                let page = page.unwrap_or_default();
                peek.found = match page.message(peek.id()) {
                    Some(message) => {
                        if peek.page.message(&message.id) != Some(message) {
                            peek.words = cited_words(message, &message.text);
                        }
                        Found::Yes
                    }
                    None => Found::Gone,
                };
                peek.page = page;
            }
            // What was read before still helps without a connection.
            Err(()) if matches!(peek.found, Found::Yes | Found::Gone) => {}
            Err(()) => peek.found = Found::Failed,
        }
        cx.notify();
    }

    fn peeked(&self) -> Option<&RoomMessage> {
        let id = self.rooms.peek.as_ref()?.id();
        self.rooms.page_with(id).message(id)
    }

    pub(super) fn peek_title(&self) -> String {
        let title = self.t("Referenced Message");
        let asked = self.peeked().and_then(|message| message.question.as_ref());
        match asked.is_some_and(RoomQuestions::waits) {
            true => format!("{title} · {}", self.t(CitationState::Asks.label())),
            false => title,
        }
    }

    pub(super) fn peek_view(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some(message) = self.peeked() {
            return self.message_entry(message, true, false, cx);
        }
        let found = self.rooms.peek.as_ref().map(|peek| peek.found);
        let text = match found {
            Some(Found::Gone) => GONE,
            Some(Found::Failed) => NOT_LOADED,
            _ => "Loading…",
        };
        let text = div().text_color(rgb(MUTED)).child(self.t(text));
        div().py_4().child(text).into_any_element()
    }

    pub(super) fn peek_buttons(
        &self,
        row: gpui::Div,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let peek = self.rooms.peek.as_ref()?;
        let back = (peek.trail.len() > 1).then(|| {
            let label = self.t("Back to the Previous Message");
            bot_button("management-peek-back", label, false).on_click(cx.listener(
                |panel, _, _, cx| panel.back_to_peek(cx),
            ))
        });
        let failed = peek.found == Found::Failed && self.peeked().is_none();
        let again = failed.then(|| {
            bot_button("management-peek-again", self.t("Try Again"), peek.looking)
                .on_click(cx.listener(|panel, _, _, cx| panel.load_peek(cx)))
        });
        let id = peek.id().to_owned();
        let jump = self.peeked().is_some().then(|| {
            bot_button("management-peek-jump", self.t("Jump to This Message"), false).on_click(
                cx.listener(move |panel, _, _, cx| {
                    panel.close_peek(cx);
                    panel.open_message_link(&id, cx);
                }),
            )
        });
        // A message further up is answered in its place.
        let shown = self.rooms.page.message(peek.id());
        let reply = shown.filter(|message| self.in_room() && self.can_reply(message));
        let reply = reply.map(|message| {
            let id = message.id.clone();
            bot_button("management-peek-reply", self.t("Reply"), false).on_click(cx.listener(
                move |panel, _, _, cx| {
                    panel.close_peek(cx);
                    panel.reply_to(&id, cx);
                },
            ))
        });
        Some(row.children(back).children(again).children(reply).children(jump))
    }
}
