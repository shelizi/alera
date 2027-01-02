//! How the group chat looks: its header, entries and composer.
use super::{
    center_tabs::BotChatEvent,
    chat_list::{at_end, jump_button},
    composer_view::round_button,
    rooms::NOT_SENT,
    rooms_board::RoomPanel,
    rooms_folded, rooms_peer,
    rooms_projects::ProjectList,
    transcript_view::column,
    *,
};
use alera_gpui_desktop::{
    management_bot_tabs::ROOM_TAB,
    management_bot_work::{AssignmentState, WorkerActivity},
    management_rooms::{RoomAuthor, RoomMessage},
};
use gpui_kit::base::Scrollbar;
use gpui_kit::component::input::{Escape, IndentInline, MoveDown, MoveRight, MoveUp};
use gpui_kit::component::menu::DropdownMenu as _;

pub(super) const NOT_STOPPED: &str =
    "The worker could not be stopped. Open its Terminal to check it.";
/// Below this a heading has no room for a second label.
const NARROW: f32 = 520.;
pub(super) const ON_ITS_WAY: &str = "The message is already on its way.";
pub(super) const NOT_INTERRUPTED: &str =
    "The worker could not be interrupted. Its state may have changed.";

/// The color of links in what an Agent writes.
pub(super) const LINK: u32 = 0x8bb5ed;

pub(super) fn first_line(text: &str) -> String {
    let said = alera_core::chat_card::words(text);
    said.trim().lines().next().unwrap_or_default().to_owned()
}

/// What introduces the exact words of the user in what a Bot tells an Agent.
/// The Flutter panel skips the same.
static LEAD_IN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(concat!(
        r"(?i)^[\s>#*-]*(?:(?:使用者|用戶|用户)(?:的)?原[話话文]|原[話话]|ユーザーの原文|",
        r"(?:the )?user(?:'s)?(?: exact| original)? (?:words|said))",
        r"\*{0,2}\s*(?:[（(][^）)]*[）)])?\s*\*{0,2}\s*[:：]\*{0,2}\s*",
    ))
    .expect("the lead-in pattern")
});

/// The first line that says something, without such a lead-in.
pub(super) fn said_start(text: &str) -> String {
    let said = alera_core::chat_card::words(text);
    said.lines()
        .map(|line| LEAD_IN.replace(line.trim(), "").into_owned())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// "Claude Code" says as much as "Claude" where there is little room.
pub(super) fn short_name(mut name: &str) -> &str {
    while let Some(shorter) = name
        .strip_suffix(" Code")
        .or_else(|| name.strip_suffix(" CLI"))
    {
        name = shorter.trim_end();
    }
    name
}

pub(super) fn event_tint(event: Option<AssignmentState>) -> u32 {
    use AssignmentState as State;
    match event {
        Some(State::Failed | State::Lost | State::Uncertain) => AGENT_BLOCKED,
        Some(State::NeedsInput | State::Reported) => AGENT_WAITING,
        Some(State::Accepted) => AGENT_DONE,
        _ => MUTED,
    }
}

/// What the button to a worker, or to a Terminal, says.
pub(super) fn link_label(message: &RoomMessage) -> &'static str {
    match message.terminal {
        Some(_) => "Open Terminal",
        None => "Open Agent",
    }
}

impl NativeManagementPanel {
    /// Leads to the group chat, above the sessions.
    pub(super) fn room_entrance(
        &self,
        query: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let title = self.t("Group Chat");
        if self.center || self.rooms.list.is_empty() || !title.to_lowercase().contains(query) {
            return None;
        }
        let unread = self.room_unread();
        let row = div()
            .id("management-room-entrance")
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .flex_shrink_0()
            .min_h(px(32.))
            .rounded_md()
            .cursor_pointer()
            .mx(px(6.))
            .when(self.is_current(None), |row| row.bg(rgb(ELEVATED)))
            .hover(|style| style.bg(rgb(ELEVATED)))
            .child(icon(UiIcon::Composer, 14., MUTED).flex_shrink_0())
            .child(div().flex_1().min_w_0().truncate().child(title))
            .when(unread > 0, |row| {
                let count = if unread > 99 {
                    "99+".to_owned()
                } else {
                    unread.to_string()
                };
                row.child(
                    div()
                        .flex_shrink_0()
                        .px(px(6.))
                        .rounded_full()
                        .bg(rgb(AGENT_WAITING))
                        .text_color(rgb(BG))
                        .text_xs()
                        .child(count),
                )
            })
            .on_click(cx.listener(|panel, _, _, cx| {
                if panel.beside.is_some() {
                    cx.emit(BotChatEvent::Open {
                        chat: ROOM_TAB.into(),
                        focus: true,
                    });
                    return;
                }
                let shown = panel.rooms.open.clone().unwrap_or_default();
                panel.open_room(Some(shown), cx);
            }));
        Some(row)
    }

    /// `picker` leads back to the list, which is not beside the room.
    pub(super) fn room_view(&self, picker: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        // The settings of the lead show their errors themselves.
        let error = self
            .rooms
            .error
            .filter(|_| self.rooms.lead_form.is_none() && self.rooms.checks.is_none());
        let uncovered = self.rooms.relations.is_none() && self.room_panel() == RoomPanel::Messages;
        let pins = uncovered.then(|| self.room_pins(cx)).flatten();
        div()
            .key_context("AleraManagementRoom")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .relative()
            .child(self.measure_list_room(cx))
            .children(picker.then(|| self.dock_selector(self.t("Group Chat"), false, None, cx)))
            .child(self.room_header(picker, cx))
            .children(self.seek_note(cx))
            .children(pins)
            .child(match (&self.rooms.relations, self.room_panel()) {
                (Some(story), _) => self.room_relations(story, cx),
                (None, RoomPanel::Board) => self.room_board(cx),
                (None, RoomPanel::Search) => self.room_search(cx),
                (None, RoomPanel::Agents) => self.room_agents(cx),
                (None, RoomPanel::Messages) => self.room_messages(cx),
            })
            .children(self.closing_question(cx))
            .children(self.fresh_chat_card(cx))
            .children(self.left_behind(cx))
            .children(self.room_approval(cx))
            .children(self.lead_missing_note(cx).filter(|_| error.is_none()))
            .children(error.map(|error| {
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(match &self.rooms.reason {
                        Some((of, reason)) if *of == error => self.t(reason),
                        _ => self.t(error),
                    })
            }))
            .children(self.room_working(cx))
            .children(self.room_composer(cx))
            .into_any_element()
    }

    fn room_messages(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let nothing = self.rooms.page.messages.is_empty() && self.rooms.live.is_empty();
        let listed = !(nothing || self.room_place_is_open());
        let messages = if !listed {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .text_xs()
                .text_color(rgb(MUTED))
                .text_center()
                .child(div().min_w_0().child(self.t(if !self.rooms.loaded || !nothing {
                    "Loading…"
                } else if !self.shows_all_projects() {
                    "Nothing was written about this project yet."
                } else {
                    "Write @ to choose a Bot or a worker. Work they start and finish appears here."
                })))
                .into_any_element()
        } else {
            let whole = gpui::StyleRefinement::default().size_full();
            let messages = self.motion.messages.clone().cached(whole);
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(messages)
                .into_any_element()
        };
        let (narrow, owner) = (self.rooms.narrow.clone(), cx.entity().downgrade());
        let size = self.rooms.size.clone();
        let measure = gpui::canvas(
            move |bounds, _, cx| {
                size.set(bounds.size);
                let little = bounds.size.width < px(NARROW);
                if narrow.replace(little) != little {
                    let owner = owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |panel, cx| {
                            panel.rooms.rows.remeasure();
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        );
        div()
            .id("management-room-messages")
            // Ctrl+C copies what is marked here, not in the composer.
            .track_focus(&self.chat_focus)
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(measure.absolute().inset_0())
            .child(messages)
            .on_scroll_wheel(cx.listener(|panel, _, _, cx| {
                panel.motion.stamp.update(cx, |stamp, cx| stamp.wake(cx));
            }))
            .children(listed.then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .child(Scrollbar::vertical(&self.rooms.rows))
            }))
            .children(self.room_rail(cx))
            .children(listed.then(|| div().absolute().inset_0().child(self.motion.stamp.clone())))
            .children(self.room_jump(cx))
            .into_any_element()
    }

    /// Back to the end, which also says when something was written there.
    pub(super) fn room_jump(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let rows = &self.rooms.rows;
        let mut stored = self.rooms.page.messages.iter().rev();
        let last = stored.find(|message| message.confirmed());
        let last = last.map_or(0, |message| message.sequence);
        if at_end(rows) {
            self.rooms.seen.set(last);
        }
        let news = last > self.rooms.seen.get() || self.first_unread().is_some();
        let jump = cx.listener(|panel, _: &gpui::ClickEvent, _, cx| {
            panel.jump_room_to_latest(cx);
        });
        let news = news.then(|| self.t("New Messages"));
        jump_button(self.locale, rows, news, jump)
    }

    pub(super) fn jump_room_to_latest(&mut self, cx: &mut Context<Self>) {
        self.rooms.stays.take();
        self.rooms.seek = None;
        self.rooms.reader.follow(&self.rooms.rows);
        cx.notify();
    }

    pub(super) fn room_as_page(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::component::button::Button> {
        (!self.center && !self.hub).then(|| {
            icon_button(
                "management-room-open-tab",
                UiIcon::External,
                self.t("Open in a Tab"),
                false,
            )
            .on_click(cx.listener(|panel, _, _, cx| panel.show_room_as_page(cx)))
        })
    }

    fn room_header(&self, picker: bool, cx: &mut Context<Self>) -> gpui::Div {
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(rgb(BORDER))
            // The row above names it where the list is not beside it.
            .when(!picker, |row| {
                row.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(self.t("Group Chat")),
                )
            });
        let lead = self.lead_button(cx);
        let replies = self.room_replies_menu(cx);
        let as_page = (!picker).then(|| self.room_as_page(cx)).flatten();
        let shown = self.room_panel();
        let search = self.room_can("search").then(|| {
            let here = shown == RoomPanel::Search;
            let shortcut = if cfg!(target_os = "macos") {
                "⌘F"
            } else {
                "Ctrl+F"
            };
            let label = format!("{} ({shortcut})", self.t("Search Messages"));
            icon_button("management-room-search", UiIcon::Search, label, here).on_click(
                cx.listener(move |panel, _, window, cx| match here {
                    true => panel.show_room_panel(RoomPanel::Messages, cx),
                    false => panel.open_room_search(window, cx),
                }),
            )
        });
        let board = self.room_can("board").then(|| {
            let here = shown == RoomPanel::Board;
            let next = if here {
                RoomPanel::Messages
            } else {
                RoomPanel::Board
            };
            let label = self.t("Board");
            icon_button("management-room-board-open", UiIcon::GridView, label, here)
                .on_click(cx.listener(move |panel, _, _, cx| panel.show_room_panel(next, cx)))
        });
        let agents = self.room_can("followAgents").then(|| {
            let here = shown == RoomPanel::Agents;
            let next = if here {
                RoomPanel::Messages
            } else {
                RoomPanel::Agents
            };
            let label = self.t("Agents in the Chat");
            icon_button("management-room-agents-open", UiIcon::User, label, here).on_click(
                cx.listener(move |panel, _, _, cx| {
                    panel.rooms.agents.problem = None;
                    panel.show_room_panel(next, cx);
                    panel.refresh_room_agents(cx);
                }),
            )
        });
        let end = |header: gpui::Div| {
            let header = header
                .child(div().flex_1())
                .children(search)
                .children(board);
            let header = header.children(agents);
            let header = header.children(replies);
            header.child(lead).children(as_page)
        };
        let every = self.t("All Projects");
        let shown = self.rooms.open.clone().unwrap_or_default();
        let shown_name = self.room_name(&shown).unwrap_or(every);
        let trigger = action("management-room-project", shown_name, true)
            .xsmall()
            .child(icon(UiIcon::ChevronDown, 12., MUTED).flex_shrink_0())
            .tooltip(self.t("Show one project only"));
        let header = header.child(self.project_filter(ProjectList::Room, trigger, cx));
        let worktrees = self
            .rooms
            .page
            .worktrees(self.rooms.open.as_deref().unwrap_or_default());
        let chosen = self.rooms.worktree.clone();
        if worktrees.len() < 2 && chosen.is_none() {
            return end(header);
        }
        let all = self.t("All Worktrees");
        let label = worktrees
            .iter()
            .find(|(id, _)| Some(id) == chosen.as_ref())
            .map_or(all.clone(), |(_, name)| name.clone());
        let owner = cx.entity().downgrade();
        end(header.child(
            action("management-room-worktree", label, true)
                .xsmall()
                .child(icon(UiIcon::ChevronDown, 12., MUTED).flex_shrink_0())
                .tooltip(self.t("Filter by worktree"))
                .dropdown_menu(move |menu, _, _| {
                    let entry = |label: String, value: Option<String>| {
                        let owner = owner.clone();
                        PopupMenuItem::new(label).checked(chosen == value).on_click(
                            move |_, _, cx| {
                                let value = value.clone();
                                let _ = owner.update(cx, |panel, cx| panel.filter_room(value, cx));
                            },
                        )
                    };
                    worktrees
                        .iter()
                        .fold(menu.item(entry(all.clone(), None)), |menu, (id, name)| {
                            menu.item(entry(name.clone(), Some(id.clone())))
                        })
                }),
        ))
    }

    /// Where the worker of this entry runs: the one it is about, or the one
    /// it was written to.
    pub(super) fn worker_link(&self, message: &RoomMessage) -> Option<(String, String)> {
        if message.terminal.is_some() {
            return message.terminal.clone();
        }
        let told = message.target.as_ref().filter(|target| !target.bot);
        let id = message
            .assignment_id
            .as_ref()
            .or(told.map(|target| &target.id))?;
        let worker = self.rooms.page_with(&message.id).workers.get(id)?;
        if worker.state == AssignmentState::Lost {
            return None;
        }
        Some((worker.workspace_id.clone(), worker.tab_id.clone()?))
    }

    pub(super) fn room_actions(
        &self,
        message: &RoomMessage,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::component::button::Button> {
        let (mut first, rest) = self.room_action_parts(message, peeked, cx);
        first.extend(rest);
        first
    }

    /// The buttons that come before those of the worktree, what the card waits
    /// for and the way to the Agent, and the rest.
    pub(super) fn room_action_parts(
        &self,
        message: &RoomMessage,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> (
        Vec<gpui_kit::component::button::Button>,
        Vec<gpui_kit::component::button::Button>,
    ) {
        let page = self.rooms.page_with(&message.id);
        let enabled = !self.rooms.busy;
        let button = |label: &'static str| {
            let id = gpui::SharedString::from(format!("room-{label}-{}", message.id));
            localized_action(self.locale, id, label, enabled).xsmall()
        };
        let mut buttons = Vec::new();
        // First among the buttons, and drawn apart from them.
        let mut open_worker = None;
        let worker = message
            .assignment_id
            .as_ref()
            .filter(|_| page.is_newest_of_worker(message, &self.rooms.accepted))
            .and_then(|id| page.workers.get(id));
        let chat = message.target.as_ref().filter(|_| {
            message.problem.is_some()
                && matches!(
                    message.delivery.as_deref(),
                    Some("queued" | "answering" | "interrupted")
                )
        });
        let chat = chat.and_then(|target| page.chat_of(&message.project_id, &target.id).cloned());
        if let Some(chat) = chat {
            buttons.push(
                button("Open Chat").on_click(cx.listener(move |panel, _, _, cx| {
                    panel.open_room_chat(chat.clone(), cx);
                })),
            );
        }
        let own = message.author == RoomAuthor::User;
        let told = message.target.as_ref().filter(|target| own && !target.bot);
        let told = told.and_then(|target| page.workers.get(&target.id));
        let bot = worker.or(told).and_then(|item| item.worker_bot_id.as_ref());
        if let Some(chat) = bot.and_then(|bot| page.chat_of("", bot)).cloned() {
            buttons.push(
                button("Open Chat").on_click(cx.listener(move |panel, _, _, cx| {
                    panel.rooms.peek = None;
                    panel.open_room_chat(chat.clone(), cx);
                })),
            );
        }
        buttons.extend(self.remote_results_button(worker, peeked, cx));
        let tab = self
            .worker_link(message)
            .filter(|_| peeked || worker.is_some() || own || message.terminal.is_some());
        if let Some(id) = worker
            .or(told)
            .filter(|item| item.remote.as_ref().is_some_and(|remote| remote.can_check))
            .map(|item| item.id.clone())
        {
            buttons.push(
                button("Check Again").on_click(cx.listener(move |panel, _, _, cx| {
                    panel.change_room(
                        "checkRemoteWork",
                        json!({"assignmentId":id}),
                        rooms_work::REMOTE_CHECK_FAILED,
                        |_, _, _| {},
                        cx,
                    );
                })),
            );
        }
        let remote = worker
            .or(told)
            .filter(|item| item.remote.is_some() && item.state != AssignmentState::Unknown)
            .cloned();
        if let Some(item) = remote {
            let name = item
                .remote
                .as_ref()
                .map_or("", |remote| remote.host_name.as_str());
            let label = self.tf("Open On {name}", &[("name", name)]);
            let id = gpui::SharedString::from(format!("room-open-remote-{}", message.id));
            let open = rooms_folded::open_button(id, label, true, true)
                .disabled(!enabled)
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel.open_remote_place(&item, window, cx);
                }));
            open_worker = Some(open);
        } else if let Some((workspace, tab)) = tab {
            let id = gpui::SharedString::from(format!("room-open-{}", message.id));
            let label = self.t(link_label(message));
            let open = rooms_folded::open_button(id, label, true, true).disabled(!enabled);
            open_worker = Some(open.on_click(cx.listener(move |panel, _, _, cx| {
                panel.rooms.peek = None;
                cx.emit(BotChatEvent::OpenWorker {
                    workspace: workspace.clone(),
                    tab: tab.clone(),
                });
            })));
        }
        if message.wakes.is_some() && self.has_checks() {
            buttons.push(
                button("Automatic Checks")
                    .on_click(cx.listener(|panel, _, _, cx| panel.open_checks(cx))),
            );
        }
        let reported = message.assignment_id.as_ref();
        let reported = reported.filter(|_| page.is_last_report(message));
        let reported = reported.and_then(|id| page.workers.get(id));
        let accepts = |item: &&alera_gpui_desktop::management_bot_work::Assignment| {
            // Work on another computer is accepted only when its Host says so.
            item.remote
                .as_ref()
                .map_or_else(|| item.waits_for_user(), |remote| remote.can_accept)
        };
        // What the card waits for is pressed first.
        let mut first = Vec::new();
        if let Some(item) = reported.filter(accepts) {
            first.push(self.accept_button(message, item, cx));
        }
        if let Some(item) = worker.filter(|_| !peeked) {
            first.extend(self.dispatch_now_button(item, cx));
        }
        first.extend(open_worker);
        if let Some(report) = page.report_to_show(message) {
            let show = button("View Report").on_click(cx.listener(move |panel, _, _, cx| {
                if peeked {
                    return panel.peek_message(&report, cx);
                }
                panel.show_report(&report, cx);
            }));
            buttons.insert(0, show);
        }
        // The rest belongs to the chat itself.
        if peeked {
            return (first, buttons);
        }
        if let Some(item) = worker {
            buttons.extend(self.peer_buttons(item, cx));
        }
        if let Some(item) = worker {
            let stopping = item.remote.as_ref().is_some_and(|remote| remote.stopping);
            if item.state.is_active() && !stopping {
                let item = item.clone();
                buttons.push(button("Stop").outline().on_click(
                    cx.listener(move |panel, _, window, cx| panel.stop_work(&item, window, cx)),
                ));
            }
        }
        // A task another computer did not take, to choose something else.
        let failed = message.delivery.as_deref() == Some("failed");
        let elsewhere = self.rooms.outgoing.remote_task(&message.id).is_some()
            || page
                .workers
                .get(&message.id)
                .is_some_and(|work| work.remote.is_some());
        if failed && message.mine() && elsewhere && !rooms_peer::is_further_remote(message) {
            let task = message.clone();
            buttons.push(button("Change and Send Again").on_click(
                cx.listener(move |panel, _, _, cx| panel.send_elsewhere_again(task.clone(), cx)),
            ));
        }
        if !message.confirmed() {
            if failed {
                let (again, gone) = (message.id.clone(), message.id.clone());
                buttons.push(button("Retry").on_click(
                    cx.listener(move |panel, _, _, cx| panel.retry_outgoing(&again, cx)),
                ));
                buttons.push(button("Discard").on_click(
                    cx.listener(move |panel, _, _, cx| panel.discard_outgoing(&gone, cx)),
                ));
            }
            return (first, buttons);
        }
        let undo = self.undo_button(message, cx);
        if message.held {
            buttons.extend(undo);
            return (first, buttons);
        }
        let mut change = |label: &'static str,
                          method: &'static str,
                          payload: Value,
                          failure: &'static str,
                          cx: &mut Context<Self>| {
            buttons.push(button(label).on_click(cx.listener(move |panel, _, _, cx| {
                panel.change_room(method, payload.clone(), failure, |_, _, _| {}, cx);
            })));
        };
        let own = json!({"messageId":message.id});
        let any = |state| message.is_any(&[state]).then_some(state);
        match any("queued") {
            Some(_) => {
                // Interrupting must not answer what the worker asks. A Bot
                // reads it after what it does now.
                let asks = |id: &str| {
                    let worker = page.workers.get(id);
                    worker.is_some_and(|worker| {
                        worker.activity == WorkerActivity::Waiting || worker.worker_bot_id.is_some()
                    })
                };
                if message
                    .target
                    .as_ref()
                    .is_some_and(|target| !target.bot && !asks(&target.id))
                {
                    let own = own.clone();
                    change("Send Now", "sendRoomMessageNow", own, NOT_INTERRUPTED, cx);
                }
                change("Cancel", "cancelRoomMessage", own, ON_ITS_WAY, cx);
            }
            None => {}
        }
        // A worker that never started cannot get it later either.
        if message.can_retry()
            && message
                .target
                .as_ref()
                .is_none_or(|target| target.bot || page.reachable.contains(&target.id))
        {
            let own = json!({"messageId":message.id});
            change("Retry", "retryRoomMessage", own, NOT_SENT, cx);
        }
        // What only a message to another computer can still do.
        if rooms_peer::is_further_remote(message) {
            let work = message.target.as_ref();
            let work = work.and_then(|target| page.workers.get(&target.id));
            let remote = work.and_then(|work| work.remote.as_ref());
            let pending = remote.is_some_and(|remote| {
                let mut files = remote.files.iter();
                files.any(|file| file.message_id == message.id && file.active())
            });
            let own = json!({"messageId":message.id});
            if message.delivery.as_deref() == Some("sending") && pending {
                change("Cancel", "cancelRoomMessage", own, ON_ITS_WAY, cx);
            }
        }
        buttons.extend(undo);
        (first, buttons)
    }

    fn room_completions(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (_, items, selected) = self.room_completion(cx)?;
        let rows = self.room_completion_rows(&items, selected, cx);
        if !(items.iter().any(|item| item.project) && self.lacks_other_computers()) {
            return Some(rows);
        }
        let pair = self.pair_computers_button("management-room-pair", cx);
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(div().w_full().child(rows))
                .child(pair)
                .into_any_element(),
        )
    }

    fn room_composer(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let draft = self.room_draft()?.clone();
        let lead = self.room_lead();
        let target = self
            .rooms
            .target
            .as_ref()
            .map(|target| target.name.as_str());
        let remote_target = self.remote_target_name();
        let target = remote_target.as_deref().or(target);
        let several = self.several_recipients(cx);
        let one = several.is_none();
        let chosen = one
            && (target.is_some()
                || self.rooms.reply.is_some()
                || self.rooms.remote.selected.is_some());
        let (to, tint) = match target.or(lead) {
            Some(name) => {
                let label = if self.rooms.starts || self.rooms.remote.selected.is_some() {
                    "New: {name}"
                } else if self.rooms.join.is_some() {
                    "Add to Chat and Send to: {name}"
                } else {
                    "To: {name}"
                };
                (self.tf(label, &[("name", name)]), TEXT)
            }
            None => (self.t("Note: nobody is asked to act"), MUTED),
        };
        // They stand above the words.
        let to = Some(to).filter(|_| one);
        let files = &self.rooms.files;
        let empty = draft.read(cx).query().trim().is_empty() && files.ready.is_empty();
        let stop = self.stoppable_lead(cx);
        let stops = stop.is_some();
        let enabled = if stops {
            !self.rooms.busy
        } else {
            !self.needs_worktree()
                && !empty
                && !files.uploading()
                && self.remote_start_problem().is_none()
                && self.unsendable_now().is_none()
        };
        let cache = self.lead_cache_time(cx);
        // Its tooltip tells the size too, where there is room for only one.
        let ring = self.lead_context_ring();
        let ring = ring.filter(|_| cache.is_none() || !self.rooms.narrow.get());
        let field = draft.clone();
        let shell = div()
            .on_key_down(
                cx.listener(move |panel, event: &gpui::KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    let input = field.read(cx);
                    if !matches!(key.key.as_str(), "enter" | "return")
                        || key.modifiers.modified()
                        || input.composing()
                        || !input.focus_handle(cx).is_focused(window)
                    {
                        return;
                    }
                    if !panel.accept_room_completion(None, window, cx) {
                        panel.send_room_message(cx);
                    }
                    cx.stop_propagation();
                }),
            )
            // Captured, because the field itself would consume these keys.
            .capture_action(cx.listener(|panel, _: &MoveUp, _, cx| {
                if panel.step_room_completion(Some(false), cx)
                    || panel.recall_room_message(true, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &MoveDown, _, cx| {
                if panel.step_room_completion(Some(true), cx)
                    || panel.recall_room_message(false, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &IndentInline, window, cx| {
                if panel.accept_room_completion(None, window, cx) || panel.take_suggestion(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &MoveRight, _, cx| {
                if panel.take_suggestion(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &Escape, _, cx| {
                let open = panel.step_room_completion(None, cx)
                    || std::mem::take(&mut panel.rooms.lead_menu)
                    || std::mem::take(&mut panel.rooms.worker.menu);
                let rooms = &panel.rooms;
                let chosen =
                    rooms.target.is_some() || rooms.reply.is_some() || rooms.about.is_some();
                if open || chosen {
                    cx.notify();
                    if !open {
                        panel.clear_recipient();
                        panel.rooms.about = None;
                    }
                    cx.stop_propagation();
                }
            }))
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .p(px(6.))
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .children(self.rooms.reply.as_ref().map(|(_, text, _)| {
                div()
                    .px_2()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(format!("↪ {text}"))
            }))
            .children(several)
            .children(self.editor_context_bar(cx))
            .children(self.draft_files(&self.rooms.files, false, cx))
            .children(self.recipient_note())
            .child(draft)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(self.room_attach_button(cx))
                    .child(
                        div()
                            .flex_1()
                            // The model gives way first, never who gets it.
                            .min_w(px(80.))
                            .pl_2()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(tint))
                            .children(to),
                    )
                    .children(self.start_worktree_choice(cx))
                    .children(self.worker_pill(cx))
                    .children(self.remote_choices(cx))
                    .children(self.project_choice(cx))
                    .children(self.lead_pill(cx))
                    .children(ring)
                    .children(cache)
                    .when(chosen, |row| {
                        row.child(
                            icon_button(
                                "management-room-clear-target",
                                UiIcon::Close,
                                self.t("Remove Recipient"),
                                false,
                            )
                            .on_click(cx.listener(
                                |panel, _, _, cx| {
                                    panel.clear_recipient();
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(
                        round_button(
                            "management-room-send",
                            chat_text(self.locale, if stops { "Stop Agent" } else { "Send" }),
                            stops,
                            enabled,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            match &stop {
                                Some(lead) => panel.stop_room_answer(lead, cx),
                                None => panel.send_room_message(cx),
                            }
                        })),
                    ),
            );
        let content = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .pt_1()
            .pb_3()
            .children(self.room_completions(cx))
            .child(self.takes_drops(shell, cx));
        Some(column(content))
    }
}
