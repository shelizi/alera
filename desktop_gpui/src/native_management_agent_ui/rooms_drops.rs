//! What can be dropped on the message of the group chat: who and what it is
//! about, files of the computer, and paths from inside Alera.
use super::*;
use crate::native_project_sidebar_ui::{
    SidebarOrderDrag, SidebarOrderKind, SidebarPathDrag, SidebarRoomDrag,
};
use alera_gpui_desktop::{explorer_drag::ExplorerDragBatch, management_rooms::RoomTarget};
use gpui_kit::component::input::Paste;

impl NativeManagementPanel {
    /// Whether this Host can do what not every one can.
    pub(super) fn room_can(&self, feature: &str) -> bool {
        let state = self.rooms.state.as_ref();
        // The chat of a Bot does not follow the group chat.
        let told = self.rooms.peek.as_ref().filter(|_| state.is_none());
        state.is_some_and(|state| state.can(feature))
            || told.is_some_and(|peek| peek.features.iter().any(|known| known == feature))
    }

    /// The conversation that keeps a pasted picture. All of one message have to
    /// be in the same, wherever the message goes.
    pub(super) fn room_upload_chat(&mut self) -> Option<String> {
        if self.rooms.files.is_empty() || self.rooms.upload_chat.is_none() {
            let lead = self.known_lead().and_then(|lead| lead.chat.clone());
            let target = self.rooms.target.as_ref().filter(|target| target.bot);
            let target = target.and_then(|target| self.rooms.page.chat_of("", &target.id));
            let any = self.rooms.page.chats.values().min();
            let chat = lead.or_else(|| target.or(any).cloned());
            self.rooms.upload_chat = chat;
        }
        self.rooms.upload_chat.clone()
    }

    /// The same as `#`. A worker stays in the project of its work.
    fn drop_project(&mut self, project: &str) {
        let target = self.rooms.target.as_ref();
        let worker = !self.rooms.starts && target.is_some_and(|target| !target.bot);
        if !worker && self.room_name(project).is_some() {
            self.rooms.about = Some(project.to_owned());
            self.rooms.forget_remote_choice();
            self.rooms.remote.selected = None;
            self.settle_start_place();
        }
    }

    pub(super) fn drop_worktree(&mut self, project: &str, worktree: &str) {
        let state = self.rooms.state.as_ref();
        let free = state.is_some_and(|state| state.start.free(worktree).is_some());
        if self.rooms.starts && free {
            self.rooms.start_in = Some(worktree.to_owned());
            self.rooms.about = None;
        } else {
            self.drop_project(project);
        }
    }

    pub(super) fn drop_from_sidebar(&mut self, drag: &SidebarRoomDrag, cx: &mut Context<Self>) {
        if drag.generation != self.drag_generation {
            return;
        }
        let agent = drag.agent.as_ref();
        match agent.and_then(|(worktree, tab)| self.worker_of_tab(worktree, tab)) {
            Some(target) => {
                self.clear_recipient();
                self.rooms.about = None;
                self.rooms.target = Some(target);
            }
            None => self.drop_project(&drag.project),
        }
        self.rooms.focus = true;
        cx.notify();
    }

    /// The grip that sorts the sidebar leads here as well.
    fn drop_sorted(&mut self, drag: &SidebarOrderDrag, cx: &mut Context<Self>) {
        if drag.generation != self.drag_generation {
            return;
        }
        if drag.kind == SidebarOrderKind::Project {
            self.drop_project(&drag.id);
        } else {
            let state = self.rooms.state.as_ref();
            let known = state.and_then(|state| {
                let mut places = state.start.worktrees.iter();
                places.find(|place| place.id == drag.id)
            });
            if let Some(project) = known.map(|place| place.project_id.clone()) {
                self.drop_worktree(&project, &drag.id);
            }
        }
        self.rooms.focus = true;
        cx.notify();
    }

    /// The Agent in this tab, when it takes messages.
    fn worker_of_tab(&self, worktree: &str, tab: &str) -> Option<RoomTarget> {
        let state = self.rooms.state.as_ref()?;
        let worker = state.workers.iter().find(|worker| {
            worker.workspace_id == worktree
                && worker.tab_id.as_deref() == Some(tab)
                && state.reachable.contains(&worker.id)
        })?;
        Some(RoomTarget {
            bot: false,
            id: worker.id.clone(),
            name: worker.profile_name.clone(),
        })
    }

    /// Makes the message take all of it.
    pub(super) fn takes_drops(&self, shell: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let over = |style: gpui::StyleRefinement| style.bg(rgb(BORDER_ACTIVE));
        shell
            .drag_over::<SidebarRoomDrag>(move |style, _, _, _| over(style))
            .on_drop(cx.listener(|panel, drag: &SidebarRoomDrag, _, cx| {
                panel.drop_from_sidebar(drag, cx);
            }))
            .drag_over::<SidebarOrderDrag>(move |style, _, _, _| over(style))
            .on_drop(cx.listener(|panel, drag: &SidebarOrderDrag, _, cx| {
                panel.drop_sorted(drag, cx);
            }))
            .drag_over::<SidebarPathDrag>(move |style, _, _, _| over(style))
            .on_drop(cx.listener(|panel, drag: &SidebarPathDrag, window, cx| {
                if drag.generation != panel.drag_generation {
                    return;
                }
                match &drag.place {
                    Some((project, worktree)) => panel.drop_worktree(project, worktree),
                    None => panel.write_paths(std::slice::from_ref(&drag.path), window, cx),
                }
                panel.rooms.focus = true;
                cx.notify();
            }))
            .drag_over::<ExplorerDragBatch>(move |style, _, _, _| over(style))
            .on_drop(cx.listener(|panel, drag: &ExplorerDragBatch, window, cx| {
                let paths = drag.paths(panel.drag_generation).to_vec();
                panel.write_paths(&paths, window, cx);
            }))
            .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| over(style))
            .on_drop(cx.listener(|panel, paths: &gpui::ExternalPaths, window, cx| {
                panel.drop_paths(paths.paths(), window, cx);
            }))
            .capture_action(cx.listener(|panel, _: &Paste, _, cx| {
                if panel.paste_files(cx) {
                    cx.stop_propagation();
                }
            }))
    }

    pub(super) fn room_attach_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::component::button::Button> {
        self.room_can("attachments").then(|| {
            icon_button(
                "management-room-attach",
                UiIcon::Add,
                chat_text(self.locale, "Attach Files"),
                false,
            )
            .on_click(cx.listener(|panel, _, _, cx| panel.choose_files(cx)))
        })
    }
}
