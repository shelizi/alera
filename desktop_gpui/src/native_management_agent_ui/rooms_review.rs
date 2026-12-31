//! Buttons on the cards of the group chat that show the worktree behind them.
use super::{center_tabs::BotChatEvent, *};
use alera_gpui_desktop::{
    management_rooms::RoomMessage,
    worktree_review::{ReviewTarget, ReviewView},
};

impl NativeManagementPanel {
    /// The worktree a message is about: the one a Bot shows, or that of the
    /// work on its newest card and on every one that lists changes.
    pub(super) fn review_target(&self, message: &RoomMessage) -> Option<ReviewTarget> {
        if !self.room_can("review") {
            return None;
        }
        if message.shows.is_some() {
            return message.shows.clone();
        }
        let page = self.rooms.page_with(&message.id);
        let reported = message.changes.is_some();
        if !reported && !page.is_newest_of_worker(message, &self.rooms.accepted) {
            return None;
        }
        let work = page.workers.get(message.assignment_id.as_ref()?)?;
        (!work.workspace_id.is_empty()).then(|| ReviewTarget {
            project_id: work.project_id.clone(),
            workspace_id: work.workspace_id.clone(),
            instance_id: work.workspace_instance_id.clone(),
            workspace_name: work.workspace_name.clone(),
            assignment_id: Some(work.id.clone()),
            message_id: reported.then(|| message.id.clone()),
        })
    }

    pub(super) fn review_buttons(
        &self,
        message: &RoomMessage,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let target = self.review_target(message)?;
        let button = |label: &'static str, kind, view| {
            let id = gpui::SharedString::from(format!("room-{label}-{}", message.id));
            let target = target.clone();
            localized_action(self.locale, id, label, true)
                .xsmall()
                .icon(crate::native_ui_icons::menu_icon(kind))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.rooms.peek = None;
                    let target = target.clone();
                    cx.emit(BotChatEvent::Review { target, view });
                }))
        };
        let changes = button("View Changes", UiIcon::GitCompare, ReviewView::Changes);
        let graph = button("Git Graph", UiIcon::Graph, ReviewView::Graph);
        let row = div().max_w_full().min_w_0().flex().flex_wrap().gap_1();
        Some(row.child(changes).child(graph))
    }
}
