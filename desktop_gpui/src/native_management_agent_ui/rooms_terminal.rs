//! A Terminal the user asked for in this window. It opens by itself while the
//! user still waits in the message field, and stays a button otherwise.
use super::*;
use alera_gpui_desktop::management_rooms::RoomPage;
use gpui::Focusable as _;

impl NativeManagementPanel {
    pub(super) fn open_asked_terminal(&mut self, next: &RoomPage, cx: &mut Context<Self>) {
        let asked = next.messages.iter().rev().find_map(|message| {
            let question = message.reply_to.as_ref()?;
            let terminal = message.terminal.clone()?;
            let new = self.rooms.page.message(&message.id).is_none();
            (new && self.rooms.sent_here.contains(question)).then_some(terminal)
        });
        let (Some((workspace, tab)), Some(draft)) = (asked, self.room_draft().cloned()) else {
            return;
        };
        cx.spawn(async move |owner, cx| {
            let waits = cx.update(|cx| {
                let window = cx.active_window()?;
                let shown = window.update(cx, |_, window, cx| {
                    let draft = draft.read(cx);
                    draft.query().trim().is_empty()
                        && !draft.composing()
                        && draft.focus_handle(cx).is_focused(window)
                });
                shown.ok()
            });
            if waits == Some(true) {
                let _ = owner.update(cx, |_, cx| {
                    cx.emit(BotChatEvent::OpenWorker { workspace, tab });
                });
            }
        })
        .detach();
    }
}
