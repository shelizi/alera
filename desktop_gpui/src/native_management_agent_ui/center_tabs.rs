//! Bot chats as pages of the main work area. Each tab has its own panel, so
//! switching or closing one never disturbs a draft or a message being sent.
use super::{prompt_queue::Prompt, *};
use crate::native_project_sidebar_ui::SidebarPathDrag;
use alera_gpui_desktop::management_bot_tabs::{dropped_path_text, BotTab, BotTabs, ROOM_TAB};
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
}
impl gpui::EventEmitter<BotChatEvent> for NativeManagementPanel {}

#[derive(Default)]
pub(crate) struct CenterBotTabs {
    pub(crate) state: BotTabs,
    owner: Option<gpui::EntityId>,
    directory: PathBuf,
    /// The chat that was drawn last.
    shown: Option<String>,
    /// Closed chats keep their panel, and with it their draft.
    panels: HashMap<String, Entity<NativeManagementPanel>>,
    /// The panel whose form is shown in a dialog.
    pub(super) dialog: Option<Entity<NativeManagementPanel>>,
}

impl CenterBotTabs {
    fn save(&self) {
        if let Err(error) = self.state.save(&self.directory) {
            eprintln!("Alera GPUI: Bot tabs were not saved: {:?}", error.kind());
        }
    }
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

    fn tab_label(&self, tab: &str) -> Option<String> {
        if tab == ROOM_TAB {
            return Some(self.t("Group Chat"));
        }
        self.bot_tab_label(tab).or_else(|| self.session_title(tab))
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

    fn set_page_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        // A message waiting for its Agent keeps waiting: unlike closing the
        // dock, looking at another tab does not cancel it.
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

    fn open_bot_chat(&mut self, chat: &str, focus: bool, cx: &mut Context<Self>) {
        // The page may list a chat that was made there a moment ago.
        let hub = self.bot_tabs.panels.get(ROOM_TAB);
        let label = self
            .management_panel
            .iter()
            .chain(hub)
            .find_map(|panel| panel.read(cx).tab_label(chat))
            .unwrap_or_default();
        self.bot_tabs.state.open(chat, &label);
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        self.bot_tabs.save();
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
        if self.bot_tabs.state.close(chats) {
            self.bot_tabs.save();
            cx.notify();
        }
    }

    /// Closes the page that is on screen. There is no next or previous one, and
    /// the tabs behind the page must not change unseen.
    pub(crate) fn bot_tab_shortcut(
        &mut self,
        shortcut: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.bot_chat_visible() || window.has_active_dialog(cx) {
            return false;
        }
        let Some(active) = self.bot_tabs.state.active.clone() else {
            return false;
        };
        if shortcut.is_none() {
            self.close_bot_chats(&[active], cx);
        }
        true
    }

    /// Keeps pages, dock and labels in step with the tabs before drawing.
    pub(crate) fn sync_bot_tabs(&mut self, cx: &mut Context<Self>) {
        let (Some(dock), Some(bridge)) = (self.management_panel.clone(), &self.runtime_bridge)
        else {
            return;
        };
        if self.bot_tabs.owner != Some(dock.entity_id()) {
            // Another Host never sees the chats or drafts of the previous one.
            let directory = bridge.management_metadata_directory().to_owned();
            self.bot_tabs = CenterBotTabs {
                state: BotTabs::load(&directory).unwrap_or_default(),
                owner: Some(dock.entity_id()),
                directory,
                shown: None,
                panels: HashMap::new(),
                dialog: self.bot_tabs.dialog.take(),
            };
        }
        let mut renamed = false;
        for tab in &mut self.bot_tabs.state.tabs {
            if let Some(label) = dock.read(cx).tab_label(&tab.chat) {
                renamed |= label != tab.label;
                tab.label = label;
            }
        }
        if renamed {
            self.bot_tabs.save();
        }
        let shown = self
            .bot_chat_visible()
            .then(|| self.bot_tabs.state.active.clone())
            .flatten();
        let (locale, generation) = (self.settings_menu_locale, self.workspace_generation);
        let room = ROOM_TAB.to_owned();
        for chat in shown.iter().chain(shown.as_ref().map(|_| &room)) {
            if !self.bot_tabs.panels.contains_key(chat) {
                let relay = bridge.management_relay();
                let draft = dock.read(cx).draft_prompt(chat, cx);
                let target = chat.clone();
                let page = cx.new(|cx| {
                    let mut page = NativeManagementPanel::new(relay, locale, cx);
                    if target == ROOM_TAB {
                        page.hub = true;
                        page.expanded = true;
                        page.open_room(Some(String::new()), cx);
                        return page;
                    }
                    page.center = true;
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
            dock.center_chat = shown;
            dock.set_elsewhere(elsewhere, cx);
        });
    }

    pub(crate) fn group_chat_visible(&self) -> bool {
        self.bot_chat_visible() && self.bot_tabs.state.active.as_deref() == Some(ROOM_TAB)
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

    /// Back to the editor and Terminals. Open Bot chats keep their tabs.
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
        let active = self.bot_tabs.state.active.as_ref()?;
        self.bot_tabs.panels.get(active).cloned()
    }

    pub(crate) fn bot_tab_strip(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.bot_tabs.state.tabs.is_empty() {
            return None;
        }
        let locale = self.settings_menu_locale;
        let visible = self.bot_chat_visible();
        let mut strip = div()
            .id("native-bot-tab-strip")
            .h(px(crate::TAB_STRIP_HEIGHT))
            .flex_shrink_0()
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .overflow_x_scroll()
            .bg(rgb(TOOLBAR))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                bot_tab(
                    "native-bot-tab-workspace".into(),
                    UiIcon::Terminal,
                    bot_text(locale, "Workspace"),
                    !visible && !self.global_agent_maximized,
                )
                .on_click(cx.listener(|view, _, _, cx| view.show_workspace(cx))),
            );
        for BotTab { chat, label } in &self.bot_tabs.state.tabs {
            let label = if label.is_empty() {
                bot_text(locale, "Bot Chat")
            } else {
                label.clone()
            };
            let selected = visible && self.bot_tabs.state.active.as_ref() == Some(chat);
            let (open, close, middle) = (chat.clone(), chat.clone(), chat.clone());
            strip = strip.child(
                bot_tab(
                    format!("native-bot-tab-{chat}").into(),
                    if chat == ROOM_TAB {
                        UiIcon::Composer
                    } else {
                        UiIcon::Bot
                    },
                    label,
                    selected,
                )
                .on_click(cx.listener(move |view, _, _, cx| view.open_bot_chat(&open, true, cx)))
                .on_mouse_down(
                    gpui::MouseButton::Middle,
                    cx.listener(move |view, _, _, cx| view.close_bot_chats(&[middle.clone()], cx)),
                )
                .child(
                    icon_button(
                        gpui::SharedString::from(format!("native-bot-tab-close-{chat}")),
                        UiIcon::Close,
                        bot_text(locale, "Close Tab"),
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.close_bot_chats(&[close.clone()], cx);
                    })),
                ),
            );
        }
        Some(strip.into_any_element())
    }
}

fn bot_tab(
    id: gpui::SharedString,
    kind: UiIcon,
    label: String,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    let color = if selected { TEXT } else { MUTED };
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .text_color(rgb(color))
        .when(selected, |tab| tab.bg(rgb(PANEL)))
        .child(icon(kind, 14.0, color))
        .child(div().max_w(px(180.)).truncate().child(label))
}
