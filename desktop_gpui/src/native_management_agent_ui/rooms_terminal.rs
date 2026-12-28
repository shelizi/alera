//! A Terminal the user asked for in this window. It opens by itself while the
//! user still waits in the message field, and stays a button otherwise.
use super::*;
use alera_gpui_desktop::management_rooms::RoomPage;
use gpui::Focusable as _;

impl NativeManagementPanel {
    pub(super) fn new_terminal(&mut self, next: &RoomPage) -> Option<(String, String)> {
        // Another project shows the same message on another page, and a page
        // that was kept may be older than it.
        let mut asked = None;
        for message in next.messages.iter().rev() {
            let (Some(question), Some(terminal)) = (&message.reply_to, &message.terminal) else {
                continue;
            };
            if self.rooms.sent_here.contains(question)
                && self.rooms.terminals_seen.insert(message.id.clone())
            {
                asked = asked.or_else(|| Some(terminal.clone()));
            }
        }
        asked
    }

    pub(super) fn open_asked_terminal(&mut self, next: &RoomPage, cx: &mut Context<Self>) {
        let asked = self.new_terminal(next);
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
