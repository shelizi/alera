//! Asks about an idle chat only when the Host said that something changed.
use super::*;
use alera_gpui_desktop::management_session_changes::{chat_is_quiet, chat_look, ChatLook};

/// How far this panel has followed the notices of the Host.
#[derive(Default)]
pub(super) struct ChatChanges {
    chat_seen: u64,
    list_seen: u64,
    asked: Option<Instant>,
    /// The messages were read to their end together with the shown state.
    caught_up: bool,
    window_hidden: bool,
}

impl ChatChanges {
    /// Call with the count from before the request.
    pub(super) fn list_read(&mut self, count: u64) {
        self.list_seen = count;
    }

    pub(super) fn chat_read(&mut self, count: u64, caught_up: bool) {
        self.chat_seen = count;
        self.caught_up = caught_up;
        self.asked = Some(Instant::now());
    }
}

impl NativeManagementPanel {
    /// Nothing is expected before the Host says so. Whatever the panel itself
    /// still waits for keeps the usual pace.
    fn chat_quiet(&self) -> bool {
        self.fresh
            && self.last_list.is_some()
            && !self.list_due
            && !self.history_due
            && self.changes.caught_up
            && self.sync_warning.is_none()
            && self.last_sync_failure.is_none()
            && !self.has_unsent_messages()
            && chat_is_quiet(self.selected.as_deref(), &self.sessions, &self.view)
    }

    /// Runs with every step of the panel clock. `due` is the usual pace.
    pub(super) fn follow_chat(&mut self, due: bool, cx: &mut Context<Self>) {
        let asking = self.busy || self.polling || self.attention_polling;
        let look = if !self.open || self.mode == Mode::Bots || asking || !self.chat_quiet() {
            ChatLook::Usual
        } else {
            let changes = &self.changes;
            let news = self.relay.changes().news(
                self.selected.as_deref(),
                changes.chat_seen,
                changes.list_seen,
            );
            let since = |at: Option<Instant>| at.map_or(Duration::MAX, |at| at.elapsed());
            chat_look(true, news, since(self.last_list), since(changes.asked))
        };
        match look {
            ChatLook::Usual if due || self.turn_live() => self.refresh(cx),
            ChatLook::Usual => {}
            ChatLook::Now => self.ask_everything(cx),
            ChatLook::Wait if due => self.tend_quiet_chat(cx),
            ChatLook::Wait => {}
        }
    }

    fn ask_everything(&mut self, cx: &mut Context<Self>) {
        self.list_due = true;
        self.history_due = true;
        self.refresh(cx);
    }

    /// What otherwise happens after each answer of the Host. It draws nothing
    /// unless something waits for the next frame.
    fn tend_quiet_chat(&mut self, cx: &mut Context<Self>) {
        let hidden = !self.room_window_visible();
        let returned = self.changes.window_hidden && !hidden;
        self.changes.window_hidden = hidden;
        self.watch_chat(cx);
        if returned || self.history_due {
            self.ask_everything(cx);
            return;
        }
        self.schedule_markdown_highlighting(cx);
        if self.refresh_probe(cx) {
            return;
        }
        self.maybe_warm_start(cx);
        self.load_tool_details(cx);
        self.load_for_find(cx);
        self.settle_chat();
        self.find_chat_place(cx);
        if self.focus_new_draft.is_some() {
            cx.notify();
        }
    }
}
