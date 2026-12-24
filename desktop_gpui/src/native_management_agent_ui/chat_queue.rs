//! Sends queued follow-ups in order, and recalls earlier prompts.
use super::{
    chat_sending::{last_turn_end, turn_active},
    *,
};

impl NativeManagementPanel {
    pub(super) fn send_next_queued(&mut self, cx: &mut Context<Self>) {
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
        if let Some(text) = local.chat.queue.after_turn(reason) {
            self.begin_send(text, cx);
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
            if let Some(text) = local.chat.queue.remove(0) {
                self.begin_send(text, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn take_queued(&mut self, index: usize, edit: bool, cx: &mut Context<Self>) {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        let input = local.draft.read(cx);
        if edit && (!input.query().is_empty() || input.composing()) {
            return;
        }
        if let (Some(text), true) = (local.chat.queue.remove(index), edit) {
            local
                .draft
                .update(cx, |input, cx| input.set_query(&text, cx));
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
            .map(|outgoing| outgoing.text.as_str())
            .chain(
                messages
                    .iter()
                    .rev()
                    .filter(|message| message.kind == "You")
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
