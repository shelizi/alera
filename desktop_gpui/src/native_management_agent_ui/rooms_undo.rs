//! Getting back what was sent: before it leaves, and by asking its reader to
//! ignore it afterwards.
use alera_gpui_desktop::editor_chat_context::words_only;
use super::{rooms_view::ON_ITS_WAY, *};
use alera_gpui_desktop::management_rooms::{RoomMessage, TakenBack};
use gpui_kit::component::{button::Button, menu::PopupMenu};

const NOT_TAKEN_BACK: &str = "The message could not be taken back.";
const NOT_SET: &str = "The setting could not be changed. Try again.";

/// What became of taking it back, and the color of that.
pub(super) fn taken_back_label(state: TakenBack) -> (&'static str, u32) {
    match state {
        TakenBack::Requested => ("Taking Back…", AGENT_WAITING),
        TakenBack::Delivered => ("Asked to Ignore This", AGENT_WAITING),
        TakenBack::Failed => ("Not Taken Back", AGENT_BLOCKED),
    }
}

impl NativeManagementPanel {
    pub(super) fn takes_back(&self, message: &RoomMessage) -> bool {
        self.room_can("recall") && message.can_take_back()
    }

    /// Only one at a time: before it leaves, or right after. Later it is in the
    /// menu, where nobody presses it by mistake.
    pub(super) fn undo_button(
        &self,
        message: &RoomMessage,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let button = |label: &'static str| {
            let id = gpui::SharedString::from(format!("room-{label}-{}", message.id));
            localized_action(self.locale, id, label, !self.rooms.busy).xsmall()
        };
        let id = message.id.clone();
        if message.held && message.mine() {
            return Some(button("Undo").on_click(cx.listener(move |panel, _, _, cx| {
                panel.undo_message(&id, cx);
            })));
        }
        let fresh = message.is_any(&["answering", "delivered"]);
        (fresh && self.takes_back(message)).then(|| {
            button("Take Back").on_click(cx.listener(move |panel, _, _, cx| {
                panel.take_back(&id, cx);
            }))
        })
    }

    pub(super) fn take_back(&mut self, id: &str, cx: &mut Context<Self>) {
        let request = json!({"messageId":id});
        self.change_room("recallRoomMessage", request, NOT_TAKEN_BACK, |_, _, _| {}, cx);
    }

    pub(super) fn undo_message(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(message) = self.rooms.page.message(id).cloned() else {
            return;
        };
        let done = move |panel: &mut Self, answer: Option<Value>, cx: &mut Context<Self>| {
            if answer.is_some() {
                panel.write_again(message, cx);
            }
        };
        self.change_room("cancelRoomMessage", json!({"messageId":id}), ON_ITS_WAY, done, cx);
    }

    /// Back into the composer, before what was written there since.
    pub(super) fn write_again(&mut self, message: RoomMessage, cx: &mut Context<Self>) {
        let made = self.rooms.outgoing.undone(&message.id);
        let page = self.rooms.page.clone();
        self.show_page(page);
        let Some(draft) = self.room_draft().cloned() else {
            return;
        };
        let since = draft.read(cx).query().to_owned();
        if since.trim().is_empty() && self.rooms.files.is_empty() {
            self.clear_recipient();
            let project = message.project_id.clone();
            self.rooms.about = Some(project.clone()).filter(|id| !id.is_empty());
            self.rooms.target = message.target.clone();
            let more = message.targets.iter().skip(1);
            self.rooms.also_to = more.map(|each| each.target.clone()).collect();
            self.rooms.reply = message.reply_to.clone().map(|id| {
                let known = self.rooms.page.message(&id).map(|answered| &answered.text);
                let text = known.or(message.quote.as_ref().map(|(_, text)| text));
                let words = text.map(|text| {
                    let shown = super::rooms_close_question::card_choice_words(
                        self.locale,
                        &self.rooms.page.messages,
                        Some(&id),
                        text,
                    );
                    shown.unwrap_or_else(|| {
                        super::rooms_close_question::own_answer_words(self.locale, text)
                    })
                });
                let start = words
                    .as_deref()
                    .and_then(|words| words.trim().lines().next());
                (id, start.unwrap_or_default().to_owned(), project)
            });
        }
        self.forget_sent_editor("room");
        let files = made.map_or(message.attachments, |made| made.attachments);
        self.rooms.files.ready.splice(0..0, files);
        let text = match since.trim().is_empty() {
            true => words_only(&message.text).to_owned(),
            false => format!("{}\n{since}", words_only(&message.text)),
        };
        draft.update(cx, |input, cx| input.set_query(&text, cx));
        self.rooms.focus = true;
        cx.notify();
    }

    /// Whether messages wait a moment. An older Host sends them at once.
    pub(super) fn undo_setting(&self) -> Option<bool> {
        let state = self.rooms.state.as_ref()?;
        self.room_can("undo").then_some(state.undo_seconds > 0)
    }

    pub(super) fn set_undo(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let request = json!({"enabled":enabled});
        self.change_room("setRoomUndo", request, NOT_SET, |_, _, _| {}, cx);
    }
}

/// The switch below the choice of how replies appear.
pub(super) fn undo_items(
    menu: PopupMenu,
    words: [String; 2],
    on: bool,
    owner: gpui::WeakEntity<NativeManagementPanel>,
) -> PopupMenu {
    let [label, about] = words;
    menu.separator()
        .item(PopupMenuItem::new(label).checked(on).on_click(move |_, _, cx| {
            let _ = owner.update(cx, |panel, cx| panel.set_undo(!on, cx));
        }))
        .label(about)
}
