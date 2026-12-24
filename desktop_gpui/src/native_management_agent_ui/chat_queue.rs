//! Sends queued follow-ups in order, and recalls earlier prompts.
use super::{
    chat_sending::{last_turn_end, turn_active},
    prompt_queue::Prompt,
    *,
};

impl LocalSession {
    /// Replaces the draft. Callers check first that nothing gets lost.
    pub(super) fn fill_draft(&mut self, prompt: Prompt, cx: &mut Context<NativeManagementPanel>) {
        self.chat.files.ready = prompt.files;
        self.draft
            .update(cx, |input, cx| input.set_query(&prompt.text, cx));
    }

    pub(super) fn draft_is_empty(&self, cx: &gpui::App) -> bool {
        let input = self.draft.read(cx);
        input.query().is_empty() && !input.composing() && self.chat.files.is_empty()
    }
}

impl NativeManagementPanel {
    pub(super) fn send_next_queued(&mut self, cx: &mut Context<Self>) {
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
            .map(|outgoing| outgoing.prompt.text.as_str())
            .chain(
                messages
                    .iter()
                    .rev()
                    .filter(|message| message.kind == "You" && !message.text.is_empty())
                    .map(|message| message.text.as_str()),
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
}
