//! Sends queued follow-ups in order, and recalls earlier prompts.
use alera_gpui_desktop::editor_chat_context::words_only;
use super::{
    chat_sending::{last_turn_end, turn_active, SubmitRoute},
    prompt_queue::Prompt,
    *,
};

impl LocalSession {
    /// Replaces the draft. Callers check first that nothing gets lost.
    pub(super) fn fill_draft(&mut self, prompt: Prompt, cx: &mut Context<NativeManagementPanel>) {
        self.chat.files.ready = prompt.files;
        self.chat.project = prompt.project;
        self.draft
            .update(cx, |input, cx| input.set_query(words_only(&prompt.text), cx));
    }

    pub(super) fn draft_is_empty(&self, cx: &gpui::App) -> bool {
        let input = self.draft.read(cx);
        input.query().is_empty() && !input.composing() && self.chat.files.is_empty()
    }
}

impl NativeManagementPanel {
    /// Gives a working Agent what waits here, when it takes that. It decides
    /// itself when it reads a message.
    pub(super) fn hand_over(&mut self, cx: &mut Context<Self>) {
        let takes = self.phase() == "running" && self.view["live"]["takesMore"] == true;
        let Some(scope) = self.scope().filter(|_| takes && !self.handing_over) else {
            return;
        };
        let Some(local) = self.local.get_mut(&scope.session_id) else {
            return;
        };
        let Some(prompt) = local.chat.queue.take_for_now() else {
            return;
        };
        self.handing_over = true;
        let id = scope.session_id.clone();
        let mut payload = prompt.request();
        payload["meanwhile"] = json!(true);
        let payload = scope.payload(payload);
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move { relay.request("prompt", payload) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.handing_over = false;
                if let Err(error) = answer {
                    if let Some(local) = panel.local.get_mut(&id) {
                        // Without an answer it may have arrived, so nobody
                        // sends it again but the user.
                        match host_reason(&error) {
                            Some(_) => local.chat.queue.refused(prompt),
                            None => local.chat.queue.restore(prompt),
                        }
                    }
                } else {
                    panel.hand_over(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn send_next_queued(&mut self, cx: &mut Context<Self>) {
        self.hand_over(cx);
        if turn_active(self.phase()) {
            self.make_way(cx);
        }
        if self.busy
            || !self.fresh
            || self.pending_send.is_some()
            || self.view["live"]["configChangePending"] == true
            || turn_active(self.phase())
            || matches!(self.phase(), "starting" | "stopping")
        {
            return;
        }
        let ready = self.phase() == "ready" && self.view["record"]["archived"] != true;
        let reason = last_turn_end(&self.messages).filter(|_| ready);
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        if local.chat.outgoing.is_some() || local.unknown_prompt {
            return;
        }
        if let Some(prompt) = local.chat.queue.after_turn(reason) {
            self.begin_send(prompt, cx);
        }
    }

    /// Sends one queued message before the others, and before the running turn
    /// is done.
    pub(super) fn send_now(&mut self, index: usize, cx: &mut Context<Self>) {
        let turn = field(&self.view["live"], "turnId");
        let active = turn_active(self.phase());
        let idle = !active && self.fresh && (self.phase() == "ready" || self.startable());
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        if local.unknown_prompt || local.chat.outgoing.is_some() {
            return;
        }
        if active && !turn.is_empty() {
            local.chat.queue.steer(index, turn);
            self.make_way(cx);
        } else if idle {
            if let Some(prompt) = local.chat.queue.remove(index) {
                self.begin_send(prompt, cx);
            }
        }
        cx.notify();
    }

    /// Lets the draft replace the running turn. An empty composer sends the
    /// first queued message instead.
    pub(super) fn interrupt_and_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        let waiting = local.chat.queue.items().len();
        if local.draft_is_empty(cx) {
            if waiting > 0 {
                self.send_now(0, cx);
            }
            return;
        }
        let route = self.submit_route(cx);
        self.submit_draft(window, cx);
        let queued = self
            .selected_chat()
            .is_some_and(|chat| chat.queue.items().len() == waiting + 1);
        if route == Some(SubmitRoute::Queue) && queued {
            self.send_now(waiting, cx);
        }
    }

    /// Escape closes what is open, or stops the turn. It never answers a
    /// question of the Agent. Returns whether it did something.
    pub(super) fn escape_turn(&mut self, cx: &mut Context<Self>) -> bool {
        let writing = self
            .selected
            .as_ref()
            .and_then(|id| self.local.get(id))
            .is_some_and(|local| local.draft.read(cx).composing());
        if writing {
            return false;
        }
        if self.config_menu.take().is_some() {
            cx.notify();
            return true;
        }
        let stoppable = self.stoppable();
        if stoppable {
            self.stop_turn(cx);
        }
        stoppable
    }

    pub(super) fn clear_queue(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected.clone() {
            self.forget_sent_editor(&id);
        }
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        while local.chat.queue.remove(0).is_some() {}
        cx.notify();
    }

    /// Only ever ends the turn the person saw, never a later one.
    fn make_way(&mut self, cx: &mut Context<Self>) {
        let turn = field(&self.view["live"], "turnId");
        let wanted = self
            .selected_chat()
            .is_some_and(|chat| chat.queue.steering() == Some(turn.as_str()));
        if !wanted || self.busy || !matches!(self.phase(), "running" | "queued") {
            return;
        }
        if let Some(scope) = self.scope() {
            self.scoped(scope, "cancel", json!({"turnId":turn}), cx);
        }
    }

    pub(super) fn resume_queue(&mut self, cx: &mut Context<Self>) {
        let idle = !turn_active(self.phase()) && (self.phase() == "ready" || self.startable());
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        if local.unknown_prompt {
            return;
        }
        local.chat.queue.paused = false;
        if idle && local.chat.outgoing.is_none() {
            if let Some(prompt) = local.chat.queue.remove(0) {
                self.begin_send(prompt, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn take_queued(&mut self, index: usize, edit: bool, cx: &mut Context<Self>) {
        // What never leaves was not received either.
        if let Some(id) = self.selected.clone() {
            self.forget_sent_editor(&id);
        }
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        if edit && !local.draft_is_empty(cx) {
            return;
        }
        if let (Some(prompt), true) = (local.chat.queue.remove(index), edit) {
            local.fill_draft(prompt, cx);
        }
        cx.notify();
    }

    /// Whether the arrow key was used for recall.
    pub(super) fn recall_prompt(&mut self, older: bool, cx: &mut Context<Self>) -> bool {
        let messages = self.messages.clone();
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return false;
        };
        let input = local.draft.read(cx);
        if input.composing() {
            return false;
        }
        let mut prompts = local
            .chat
            .outgoing
            .iter()
            .map(|outgoing| words_only(&outgoing.prompt.text))
            .chain(
                messages
                    .iter()
                    .rev()
                    .filter(|message| message.kind == "You" && !message.text.is_empty())
                    .map(|message| words_only(&message.text)),
            )
            .collect::<Vec<_>>();
        prompts.dedup();
        let Some(text) = local.chat.recall.step(&prompts, input.query(), older) else {
            return false;
        };
        local
            .draft
            .update(cx, |input, cx| input.set_query(&text, cx));
        true
    }

    /// The same in the group chat, with what the user wrote there.
    pub(super) fn recall_room_message(&mut self, older: bool, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self.room_draft().cloned() else {
            return false;
        };
        let input = draft.read(cx);
        if input.composing() {
            return false;
        }
        let rooms = &mut self.rooms;
        let mut texts: Vec<&str> = rooms
            .page
            .messages
            .iter()
            .rev()
            .filter(|message| message.mine() && !message.text.is_empty())
            .map(|message| words_only(&message.text))
            .collect::<Vec<_>>();
        texts.dedup();
        let Some(text) = rooms.recall.step(&texts, input.query(), older) else {
            return false;
        };
        draft.update(cx, |input, cx| input.set_query(&text, cx));
        true
    }
}
