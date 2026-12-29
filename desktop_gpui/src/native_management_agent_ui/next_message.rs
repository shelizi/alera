//! What an Agent expects the user to write next. It stands faintly in the
//! empty composer and is never sent by itself.
use super::*;

const HINT: &str = "Write a message, @ for who, # for a project";

impl NativeManagementPanel {
    pub(super) fn room_suggestion(&self, cx: &gpui::App) -> Option<String> {
        let input = self.room_draft()?.read(cx);
        let rooms = &self.rooms;
        let lead = rooms.state.as_ref()?.lead.as_ref()?;
        let to_lead = rooms
            .target
            .as_ref()
            .is_none_or(|target| target.bot && target.id == lead.id);
        let free = to_lead
            && rooms.also_to.is_empty()
            && rooms.reply.is_none()
            && !rooms.starts
            && !rooms.busy
            && !lead.works
            && !lead.archived
            && input.query().is_empty()
            && !input.composing();
        lead.suggestion
            .clone()
            .filter(|text| free && rooms.old_suggestion.as_ref() != Some(text))
    }

    /// The same in the chat of one Agent.
    pub(super) fn chat_suggestion(&self, cx: &gpui::App) -> Option<String> {
        let id = self.selected.as_ref()?;
        let local = self.local.get(id)?;
        let (record, live) = (&self.view["record"], &self.view["live"]);
        let free = self.phase() == "ready"
            && self.fresh
            && record["id"].as_str() == Some(id.as_str())
            && record["archived"] != true
            && local.draft_is_empty(cx)
            && local.chat.queue.is_empty()
            && local.chat.outgoing.is_none()
            && !local.unknown_prompt
            && self.confirm_edit.is_none();
        let text = live["suggestion"].as_str().filter(|_| free)?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Writes it into the open chat. Whether the key belonged to it.
    pub(super) fn take_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        let (text, draft) = if self.in_room() {
            (self.room_suggestion(cx), self.room_draft())
        } else {
            let local = self.selected.as_ref().and_then(|id| self.local.get(id));
            (self.chat_suggestion(cx), local.map(|local| &local.draft))
        };
        let (Some(text), Some(draft)) = (text, draft.cloned()) else {
            return false;
        };
        draft.update(cx, |input, cx| input.set_query(&text, cx));
        true
    }

    pub(super) fn show_room_hint(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.room_draft().cloned() else {
            return;
        };
        let hint = self.room_suggestion(cx).unwrap_or_else(|| self.t(HINT));
        draft.update(cx, |input, cx| input.set_placeholder(hint, cx));
    }
}
