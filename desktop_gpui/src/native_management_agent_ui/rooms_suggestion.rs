//! What the Agent of the lead expects the user to write next. It stands
//! faintly in the empty composer and is never sent by itself.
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

    /// Whether the key belonged to it.
    pub(super) fn take_room_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.room_suggestion(cx) else {
            return false;
        };
        if let Some(draft) = self.room_draft().cloned() {
            draft.update(cx, |input, cx| input.set_query(&text, cx));
        }
        true
    }

    pub(super) fn show_room_suggestion(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.room_draft().cloned() else {
            return;
        };
        let hint = self.room_suggestion(cx).unwrap_or_else(|| self.t(HINT));
        draft.update(cx, |input, cx| input.set_placeholder(hint, cx));
    }
}
