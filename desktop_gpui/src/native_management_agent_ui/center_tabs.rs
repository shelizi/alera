//! Bot chats as pages of the main work area. Each tab has its own panel, so
//! switching or closing one never disturbs a draft or a message being sent.
use super::{chat_project::ChatProject, open_place::OpenPlace, prompt_queue::Prompt, *};
use crate::{native_chat_file_ui::ChatFileLink, native_project_sidebar_ui::SidebarPathDrag};
use alera_gpui_desktop::{
    management_bot_tabs::{dropped_path_text, ChatTab, ROOM_TAB},
    worktree_review::{ReviewTarget, ReviewView},
};
use std::collections::HashSet;

/// What the dock and the Bots section ask the main work area to do.
pub(super) enum BotChatEvent {
    Open {
        chat: String,
        focus: bool,
    },
    Closed(Vec<String>),
    /// A chat that was just made from another one, and what to write next.
    Branched {
        chat: String,
        prompt: Prompt,
    },
    /// What the Host answered to a change of the workers of a Bot.
    WorkChanged(BotWork),
    OpenWorker {
        workspace: String,
        tab: String,
    },
    OpenFile(ChatFileLink),
    /// A change for the editor that an answer proposed.
    ReviewEdit {
        edit_id: String,
        proposal: String,
    },
    /// A look at a worktree, without going there.
    Review {
        target: ReviewTarget,
        view: ReviewView,
    },
    /// A message of the group chat, by its ID.
    OpenMessage(String),
    /// A command that the user wants to see run.
    RunCommand(String),
    /// The settings that pair other computers.
    PairComputers,
    /// A web link opened with the platform modifier rather than the default browser.
    OpenWebPreview(String),
}
impl gpui::EventEmitter<BotChatEvent> for NativeManagementPanel {}

#[derive(Default)]
pub(crate) struct CenterBotTabs {
    pub(crate) state: ChatTab,
    owner: Option<gpui::EntityId>,
    /// The chat that was drawn last.
    shown: Option<String>,
    /// Closed chats keep their panel, and with it their draft.
    pub(super) panels: HashMap<String, Entity<NativeManagementPanel>>,
    /// The panel whose form is shown in a dialog.
    pub(super) dialog: Option<Entity<NativeManagementPanel>>,
}

impl NativeManagementPanel {
    /// Leaves a chat to the main work area. Returns whether it was taken. The
    /// dock keeps every chat that is not on screen there.
    pub(super) fn show_elsewhere(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.center || !self.hub && !self.elsewhere.contains(id) {
            return false;
        }
        self.open &= self.hub;
        self.mode = Mode::Chat;
        cx.emit(BotChatEvent::Open {
            chat: id.to_owned(),
            focus: true,
        });
        cx.notify();
        true
    }

    /// Whether the list shows this conversation as the current one, or the
    /// group chat for none.
    pub(super) fn is_current(&self, chat: Option<&str>) -> bool {
        if self.hub {
            self.beside.as_ref().map(|(id, _)| id.as_str()) == chat
        } else {
            match chat {
                Some(id) => !self.in_room() && self.selected.as_deref() == Some(id),
                None => self.in_room(),
            }
        }
    }

    pub(super) fn session_title(&self, chat: &str) -> Option<String> {
        let mut records = self.sessions.iter().map(|row| &row["record"]);
        let record = records.find(|record| record["id"] == chat)?;
        Some(self.display_title(record))
    }

    /// Takes over what was written about a chat in another panel.
    fn take_draft(&mut self, chat: &str, draft: Prompt, cx: &mut Context<Self>) {
        self.ensure_local(chat, cx);
        if self.draft_prompt(chat, cx).as_ref() == Some(&draft) {
            return;
        }
        if let Some(local) = self.local.get_mut(chat) {
            local.fill_draft(draft, cx);
            cx.notify();
        }
    }

    fn set_elsewhere(&mut self, chats: HashSet<String>, cx: &mut Context<Self>) {
        if self.elsewhere == chats {
            return;
        }
        self.elsewhere = chats;
        if self
            .selected
            .as_ref()
            .is_some_and(|id| self.elsewhere.contains(id))
        {
            let mode = self.mode;
            let next = self.first_free_session();
            self.select_with_policy(next, false, cx);
            self.mode = mode;
        }
    }

    pub(super) fn first_free_session(&self) -> Option<String> {
        self.sessions
            .iter()
            .filter_map(|row| row["record"]["id"].as_str())
            .find(|id| !self.elsewhere.contains(*id))
            .map(str::to_owned)
    }

    pub(super) fn set_page_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        // A message waiting for its Agent keeps waiting: unlike closing the
        // dock, looking at another tab does not cancel it.
        if !open {
            self.rest_chat();
        }
        self.open = open || self.has_unsent_messages();
        if open {
            self.last_sync_failure = None;
            self.list_due = true;
            self.history_due = true;
            self.refresh(cx);
        }
    }

    /// Writes the path at the caret. Nothing is sent and the Agent gains no
    /// access to the folder.
    pub(super) fn drop_path(
        &mut self,
        drag: &SidebarPathDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.generation != self.drag_generation
            || self.mode != Mode::Chat
            || !self.fresh
            || self.view["record"]["archived"] == true
        {
            return;
        }
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        local.draft.clone().update(cx, |input, cx| {
            input.insert_at_caret(
                |before, after| dropped_path_text(&drag.path, before, after),
                window,
                cx,
            );
        });
    }
}

impl Workbench {
    pub(crate) fn bot_chat_visible(&self) -> bool {
        self.bot_tabs.state.visible && !self.global_agent_maximized
    }

    /// A chat, and not a file of one of its messages.
    pub(crate) fn bot_chat_shown(&self) -> bool {
        self.bot_chat_visible() && self.bot_tabs.state.file.is_none()
    }

    pub(super) fn on_bot_chat_event(&mut self, event: &BotChatEvent, cx: &mut Context<Self>) {
        match event {
            BotChatEvent::Open { chat, focus } => self.open_bot_chat(chat, *focus, cx),
            BotChatEvent::Closed(chats) => self.close_bot_chats(chats, cx),
            BotChatEvent::WorkChanged(work) => {
                if let Some(dock) = &self.management_panel {
                    dock.update(cx, |dock, cx| {
                        dock.take_bot_work(work.clone());
                        cx.notify();
                    });
                }
            }
            BotChatEvent::OpenWorker { workspace, tab } => self.open_worker(workspace, tab, cx),
            BotChatEvent::OpenFile(link) => self.open_chat_file(link.clone(), cx),
            BotChatEvent::ReviewEdit { edit_id, proposal } => {
                self.review_editor_change(edit_id.clone(), proposal.clone(), cx)
            }
            BotChatEvent::RunCommand(command) => self.run_chat_command(command, cx),
            BotChatEvent::PairComputers => {
                if let Err(code) = self.show_native_settings_section("peerAccess", cx) {
                    self.model
                        .set_status(format!("Native settings unavailable: {code}"));
                    cx.notify();
                }
            }
            BotChatEvent::OpenWebPreview(url) => {
                self.open_web_preview_url(url, self.mixed_panes.focused_pane(), cx);
            }
            BotChatEvent::Review { target, view } => {
                self.open_chat_review(target.clone(), *view, cx)
            }
            BotChatEvent::OpenMessage(id) => {
                self.open_bot_chat(ROOM_TAB, true, cx);
                if let Some(hub) = self.bot_tabs.panels.get(ROOM_TAB) {
                    hub.update(cx, |hub, cx| hub.open_message_link(id, cx));
                }
            }
            BotChatEvent::Branched { chat, prompt } => {
                if let Some(dock) = &self.management_panel {
                    // The Host already lists it under its Bot.
                    dock.update(cx, |dock, _| {
                        dock.list_due = true;
                        dock.expect_bot_change();
                    });
                }
                self.open_bot_chat(chat, true, cx);
                if let Some(page) = self.bot_tabs.panels.get(chat) {
                    page.update(cx, |page, cx| page.continue_with(chat, prompt.clone(), cx));
                }
            }
        }
    }

    /// The editor assistant conversation, at the request that `edit_id` names.
    pub(crate) fn show_editor_assist_chat(
        &mut self,
        chat: &str,
        edit_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.open_bot_chat(chat, true, cx);
        if let Some(page) = self.bot_tabs.panels.get(chat) {
            page.update(cx, |page, cx| page.want_edit(edit_id, cx));
        }
    }

    fn open_bot_chat(&mut self, chat: &str, focus: bool, cx: &mut Context<Self>) {
        self.bot_tabs.state.open(chat);
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        self.sync_bot_tabs(cx);
        if let Some(hub) = self.bot_tabs.panels.get(ROOM_TAB) {
            hub.update(cx, |hub, cx| {
                hub.mode = Mode::Chat;
                cx.notify();
            });
        }
        if let (true, Some(page)) = (focus, self.bot_tabs.panels.get(chat)) {
            page.update(cx, |page, _| {
                if page.in_room() {
                    page.rooms.focus = true;
                    return;
                }
                page.warm_start_due = Some(chat.to_owned());
                page.focus_new_draft = Some(chat.to_owned());
            });
        }
        cx.notify();
    }

    pub(crate) fn close_bot_chats(&mut self, chats: &[String], cx: &mut Context<Self>) {
        if self.bot_tabs.state.forget(chats) {
            cx.notify();
        }
    }

    /// The keys for closing a tab and for the next one, while something covers
    /// the workspace. The chat stays, and the next one is what is covered.
    pub(crate) fn bot_tab_shortcut(
        &mut self,
        step: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.bot_chat_visible() || window.has_active_dialog(cx) {
            return false;
        }
        match (step, self.shown_chat_file()) {
            (Some(_), _) => self.show_workspace(cx),
            (None, Some(file)) => self.close_chat_file(file, cx),
            (None, None) => {}
        }
        true
    }

    /// Keeps pages and dock in step with the tab before drawing.
    pub(crate) fn sync_bot_tabs(&mut self, cx: &mut Context<Self>) {
        let (Some(dock), Some(bridge)) = (self.management_panel.clone(), &self.runtime_bridge)
        else {
            return;
        };
        if self.bot_tabs.owner != Some(dock.entity_id()) {
            // Another Host never sees the chats or drafts of the previous one.
            self.chat_files.clear();
            self.bot_tabs = CenterBotTabs {
                state: ChatTab::default(),
                owner: Some(dock.entity_id()),
                shown: None,
                panels: HashMap::new(),
                dialog: self.bot_tabs.dialog.take(),
            };
        }
        let shown = self
            .bot_chat_shown()
            .then(|| self.bot_tabs.state.active.clone());
        let (locale, generation) = (self.settings_menu_locale, self.workspace_generation);
        let type_filter = self.agent_activity.type_filter.clone();
        let room = ROOM_TAB.to_owned();
        for chat in shown.iter().chain(shown.as_ref().map(|_| &room)) {
            if !self.bot_tabs.panels.contains_key(chat) {
                let relay = bridge.management_relay();
                let draft = dock.read(cx).draft_prompt(chat, cx);
                let target = chat.clone();
                let directory = bridge.management_metadata_directory().to_owned();
                let type_filter = type_filter.clone();
                let page = cx.new(|cx| {
                    let mut page = NativeManagementPanel::new(relay, locale, cx);
                    page.rooms.board.type_filter = type_filter;
                    if target == ROOM_TAB {
                        page.hub = true;
                        page.expanded = true;
                        page.open_room(Some(String::new()), cx);
                        return page;
                    }
                    page.center = true;
                    page.chat_places = chat_place::ChatPlaces::load(directory);
                    page.select_with_policy(Some(target.clone()), true, cx);
                    if let (Some(draft), Some(local)) = (draft, page.local.get_mut(&target)) {
                        local.fill_draft(draft, cx);
                    }
                    page
                });
                cx.subscribe(&page, |view, _, event: &BotChatEvent, cx| {
                    view.on_bot_chat_event(event, cx);
                })
                .detach();
                bots::follow_bot_forms(&page, cx);
                self.bot_tabs.panels.insert(chat.clone(), page);
            }
        }
        let projects = self
            .runtime_catalog
            .iter()
            .flat_map(|catalog| &catalog.projects);
        let projects = projects.map(|project| ChatProject {
            id: project.id.clone(),
            name: project.name.clone(),
        });
        let projects = projects.collect::<Vec<_>>();
        let place = self.runtime_catalog.as_ref();
        let place = place.and_then(|catalog| OpenPlace::find(catalog, self.model.root()));
        let panels = &self.bot_tabs.panels;
        // What is still on its way finishes where it was written.
        let sends = |chat: &String, cx: &gpui::App| {
            panels
                .get(chat)
                .is_some_and(|page| page.read(cx).has_unsent_messages())
        };
        let before = std::mem::replace(&mut self.bot_tabs.shown, shown.clone());
        if before != shown {
            // The draft goes along between the page and the dock.
            if let Some(chat) = before.filter(|chat| chat != ROOM_TAB && !sends(chat, cx)) {
                let draft = panels
                    .get(&chat)
                    .and_then(|page| page.read(cx).draft_prompt(&chat, cx));
                if let Some(draft) = draft {
                    dock.update(cx, |dock, cx| dock.take_draft(&chat, draft, cx));
                }
            }
            if let Some(chat) = shown.as_ref().filter(|chat| *chat != ROOM_TAB) {
                let draft = dock.read(cx).draft_prompt(chat, cx);
                if let (Some(page), Some(draft)) = (panels.get(chat), draft) {
                    if !sends(chat, cx) {
                        page.update(cx, |page, cx| page.take_draft(chat, draft, cx));
                    }
                }
            }
        }
        let mut elsewhere: HashSet<String> = panels
            .keys()
            .filter(|chat| *chat != ROOM_TAB && sends(chat, cx))
            .cloned()
            .collect();
        elsewhere.extend(shown.clone().filter(|chat| chat != ROOM_TAB));
        let beside = shown.clone().filter(|chat| chat != ROOM_TAB);
        let beside = beside.and_then(|chat| Some((chat.clone(), panels.get(&chat)?.clone())));
        for (tab, page) in panels {
            let hub = tab == ROOM_TAB;
            let open = shown.as_ref() == Some(tab) || hub && shown.is_some();
            let beside = beside.clone().filter(|_| hub);
            let worktree = dock.read(cx).bot_worktree(tab);
            let bot = dock.read(cx).page_bot_of(tab);
            let work = dock.read(cx).work_of_chat(tab).cloned();
            let bots = hub.then(|| dock.read(cx).bots.profiles.clone());
            let works = hub.then(|| dock.read(cx).bots.work.clone());
            page.update(cx, |page, cx| {
                if page.beside != beside {
                    page.beside = beside;
                    cx.notify();
                }
                page.set_page_open(open, cx);
                page.set_projects(&projects, cx);
                page.set_open_place(place.clone(), cx);
                page.drag_generation = generation;
                page.files.source = worktree;
                page.page_bot = bot;
                page.follow_work(work, cx);
                if let Some(bots) = bots.filter(|bots| *bots != page.bots.profiles) {
                    page.bots.profiles = bots;
                    cx.notify();
                }
                if let Some(works) = works {
                    if works != page.bots.work {
                        page.bots.work = works;
                        cx.notify();
                    }
                }
                page.set_locale(locale, cx);
            });
        }
        dock.update(cx, |dock, cx| {
            dock.drag_generation = generation;
            dock.set_projects(&projects, cx);
            dock.center_chat = shown;
            dock.set_elsewhere(elsewhere, cx);
        });
    }

    pub(crate) fn group_chat_visible(&self) -> bool {
        self.bot_chat_shown() && self.bot_tabs.state.active == ROOM_TAB
    }

    pub(crate) fn show_group_chat(&mut self, cx: &mut Context<Self>) {
        if let Some(dock) = self.management_panel.clone() {
            dock.update(cx, |dock, cx| dock.show_room_as_page(cx));
        }
        // It may have shown one of the conversations before.
        if let Some(page) = self.bot_tabs.panels.get(ROOM_TAB) {
            page.update(cx, |page, cx| {
                let shown = page.rooms.open.clone().unwrap_or_default();
                page.open_room(Some(shown), cx);
            });
        }
    }

    /// Whatever opens or selects something of the workspace calls this, also
    /// when it already was the selected one under the chat.
    pub(crate) fn uncover_workspace(&mut self) {
        self.bot_tabs.state.visible = false;
    }

    /// Back to the editor and Terminals.
    pub(crate) fn show_workspace(&mut self, cx: &mut Context<Self>) {
        self.bot_tabs.state.visible = false;
        self.global_agent_maximized = false;
        cx.notify();
    }

    /// The list with the group chat or the open conversation beside it.
    pub(crate) fn bot_page(&self) -> Option<Entity<NativeManagementPanel>> {
        self.bot_tabs.panels.get(ROOM_TAB).cloned()
    }

    /// The panel of the page that has the conversation.
    pub(super) fn bot_chat_page(&self) -> Option<Entity<NativeManagementPanel>> {
        self.bot_tabs
            .panels
            .get(&self.bot_tabs.state.active)
            .cloned()
    }

    /// Leads to what the tab showed last. Selected again it leads to the group
    /// chat, which may be behind a conversation.
    fn open_chat_tab(&mut self, cx: &mut Context<Self>) {
        if self.bot_chat_shown() {
            return self.show_group_chat(cx);
        }
        let chat = self.bot_tabs.state.active.clone();
        self.open_bot_chat(&chat, true, cx);
    }

    /// What stands before the tabs of the workspace and never scrolls away.
    pub(crate) fn chat_tabs(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let dock = self.management_panel.as_ref()?;
        let selected = self.bot_chat_shown();
        let count = dock.read(cx).room_count();
        let label = management_tr(self.settings_menu_locale, "Group Chat");
        let tooltip = label.clone();
        let color = if selected { TEXT } else { MUTED };
        let badge = (count > 0).then(|| {
            let count = if count > 99 {
                "99+".to_owned()
            } else {
                count.to_string()
            };
            div()
                .id("native-chat-tab-count")
                .px(px(5.))
                .rounded_full()
                .bg(rgb(AGENT_WAITING))
                .text_color(rgb(BG))
                .text_size(px(10.))
                .child(count)
        });
        let chat = crate::native_components::tab_chip_shell("native-chat-tab", selected)
            .flex_shrink_0()
            .gap_1()
            .cursor_pointer()
            .role(gpui::Role::Button)
            .aria_label(label)
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .child(icon(UiIcon::Composer, 16.0, color))
            .children(badge)
            .on_click(cx.listener(|view, _, _, cx| view.open_chat_tab(cx)));
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let chat = crate::native_chat_cover_smoke::note_place(chat);
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl_2()
                .child(chat)
                .children(self.chat_file_tabs(cx)),
        )
    }

    /// Covers all panes. None shows them.
    pub(crate) fn workspace_cover(&self) -> Option<gpui::AnyElement> {
        let cover = div()
            .id("native-bot-center-page")
            .flex_1()
            .min_w_0()
            .min_h_0();
        if let Some(shown) = self.shown_chat_file() {
            return Some(cover.child(self.chat_files.view(shown)?).into_any_element());
        }
        let page = self.bot_page().filter(|_| self.bot_chat_visible())?;
        Some(cover.child(page).into_any_element())
    }
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(crate) fn capture_window(window: &Window, name: &str) {
    #[cfg(feature = "terminal-visual-smoke")]
    if let Some(directory) = std::env::var_os("ALERA_CHAT_CAPTURE_DIR") {
        let image = window.render_to_image().expect("read the window back");
        image
            .save(PathBuf::from(directory).join(format!("{name}.png")))
            .expect("save the picture");
    }
    #[cfg(not(feature = "terminal-visual-smoke"))]
    let _ = (window, name);
}
