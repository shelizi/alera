//! How the group chat looks: its header, entries and composer.
use super::{
    center_tabs::BotChatEvent, markdown_view::markdown_blocks, rooms::NOT_SENT,
    chat_completion::completion_rows, composer_view::round_button, rooms_board::RoomPanel, chat_list::{at_end, jump_button}, rooms_kinds::EntryKind, selectable_text::selectable, transcript_view::column, *,
};
use alera_gpui_desktop::{
    management_bot_schedules::local_time,
    management_bot_tabs::ROOM_TAB,
    management_bot_work::{AssignmentState, WorkerActivity},
    management_rooms::{RoomAuthor, RoomMessage},
};
use gpui_kit::component::input::{Escape, IndentInline, MoveDown, MoveRight, MoveUp};
use gpui_kit::component::menu::DropdownMenu as _;

const NOT_ACCEPTED: &str = "The result could not be accepted. Its state may have changed.";
const NOT_STOPPED: &str = "The worker could not be stopped. Open its Terminal to check it.";
const ON_ITS_WAY: &str = "The message is already on its way.";
const NOT_INTERRUPTED: &str = "The worker could not be interrupted. Its state may have changed.";

/// The color of links in what an Agent writes.
pub(super) const LINK: u32 = 0x8bb5ed;

pub(super) fn first_line(text: &str) -> String {
    text.trim().lines().next().unwrap_or_default().to_owned()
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
        let error = self.rooms.error.filter(|_| self.rooms.lead_form.is_none());
        let uncovered =
            self.rooms.relations.is_none() && self.room_panel() == RoomPanel::Messages;
        let pins = uncovered.then(|| self.room_pins(cx)).flatten();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .children(picker.then(|| self.dock_selector(self.t("Group Chat"), false, None, cx)))
            .child(self.room_header(picker, cx))
            .children(pins)
            .child(match (&self.rooms.relations, self.room_panel()) {
                (Some(story), _) => self.room_relations(story, cx),
                (None, RoomPanel::Board) => self.room_board(cx),
                (None, RoomPanel::Search) => self.room_search(cx),
                (None, RoomPanel::Messages) => self.room_messages(cx),
            })
            .children(self.closing_question(cx))
            .children(self.room_approval(cx))
            .children(error.map(|error| {
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(self.t(error))
            }))
            .children(self.room_working(cx))
            .children(self.room_composer(cx))
            .into_any_element()
    }

    fn room_messages(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let messages = if self.rooms.page.messages.is_empty() && self.rooms.live.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .text_xs()
                .text_color(rgb(MUTED))
                .text_center()
                .child(div().min_w_0().child(self.t(if !self.rooms.loaded {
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
        div()
            .id("management-room-messages")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(messages)
            .children(self.room_rail(cx))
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
        let news = last > self.rooms.seen.get();
        let jump = cx.listener(|panel, _: &gpui::ClickEvent, _, cx| {
            panel.rooms.rows.set_follow_mode(gpui::FollowMode::Tail);
            cx.notify();
        });
        let news = news.then(|| self.t("New Messages"));
        jump_button(self.locale, rows, news, jump)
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
            let label = self.t("Search Messages");
            icon_button("management-room-search", UiIcon::Search, label, here).on_click(
                cx.listener(move |panel, _, window, cx| match here {
                    true => panel.show_room_panel(RoomPanel::Messages, cx),
                    false => panel.open_room_search(window, cx),
                }),
            )
        });
        let board = self.room_can("board").then(|| {
            let here = shown == RoomPanel::Board;
            let next = if here { RoomPanel::Messages } else { RoomPanel::Board };
            let label = self.t("Board");
            icon_button("management-room-board-open", UiIcon::GridView, label, here)
                .on_click(cx.listener(move |panel, _, _, cx| panel.show_room_panel(next, cx)))
        });
        let end = |header: gpui::Div| {
            let header = header.child(div().flex_1()).children(search).children(board);
            let header = header.children(replies);
            header.child(lead).children(as_page)
        };
        let every = self.t("All Projects");
        let shown = self.rooms.open.clone().unwrap_or_default();
        let shown_name = self.room_name(&shown).unwrap_or_else(|| every.clone());
        let projects = self.rooms.list.iter().map(|room| {
            let label = match room.unread {
                0 => room.name.clone(),
                unread => format!("{} ({unread})", room.name),
            };
            (room.project_id.clone(), label)
        });
        let projects = std::iter::once((String::new(), every))
            .chain(projects)
            .collect::<Vec<_>>();
        let owner = cx.entity().downgrade();
        let header = header.child(
            action("management-room-project", shown_name, true)
                .xsmall()
                .child(icon(UiIcon::ChevronDown, 12., MUTED).flex_shrink_0())
                .tooltip(self.t("Show one project only"))
                .dropdown_menu(move |menu, _, _| {
                    projects.iter().fold(menu, |menu, (id, label)| {
                        let (owner, id) = (owner.clone(), id.clone());
                        menu.item(
                            PopupMenuItem::new(label.clone())
                                .checked(id == shown)
                                .on_click(move |_, _, cx| {
                                    let id = id.clone();
                                    let _ =
                                        owner.update(cx, |panel, cx| panel.open_room(Some(id), cx));
                                }),
                        )
                    })
                }),
        );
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

    pub(super) fn room_entry(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(message) = self.rooms.page.messages.get(index) else {
            return self.room_live_entry(index, cx);
        };
        let mine = message.author == RoomAuthor::User;
        let worker = message
            .assignment_id
            .as_ref()
            .and_then(|id| self.rooms.page.workers.get(id));
        let open = self.worker_link(message);
        let to_worker = |part: &str, line: gpui::Div, cx: &mut Context<Self>| {
            let line = line.id(gpui::SharedString::from(format!(
                "room-worker-{part}-{}",
                message.id
            )));
            let Some((workspace, tab)) = open.clone() else {
                return line;
            };
            let label = self.t("Open Agent");
            line.cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(BotChatEvent::OpenWorker {
                        workspace: workspace.clone(),
                        tab: tab.clone(),
                    });
                }))
        };
        let linked = if open.is_some() { LINK } else { MUTED };
        let kind = EntryKind::of(message);
        let tint = match message.event {
            None => kind.tint().unwrap_or(MUTED),
            event => event_tint(event),
        };
        let when = local_time(message.created_at.as_deref()).unwrap_or_default();
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let mut entry = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(mine, |entry| entry.items_end());
        let project = self.room_name(&message.project_id);
        let project = project.filter(|_| self.shows_all_projects()).map(|name| {
            let id = message.project_id.clone();
            muted()
                .id(gpui::SharedString::from(format!(
                    "room-project-{}",
                    message.id
                )))
                .truncate()
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .child(format!("# {name}"))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.open_room(Some(id.clone()), cx);
                }))
        });
        if mine {
            entry = entry.children(project);
        } else {
            let glyph = if message.author == RoomAuthor::Bot {
                UiIcon::Bot
            } else {
                UiIcon::Terminal
            };
            entry = entry.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(glyph, 14., tint).flex_shrink_0())
                    .child({
                        // Who speaks stays readable where the time has no room.
                        let name = div()
                            .flex_shrink_0()
                            .max_w(gpui::relative(0.6))
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(message.author_name.clone());
                        if message.author == RoomAuthor::Worker {
                            to_worker("name", name, cx).into_any_element()
                        } else {
                            name.into_any_element()
                        }
                    })
                    .children(message.event_label().map(|label| {
                        muted()
                            .flex_shrink_0()
                            .text_color(rgb(tint))
                            .child(self.t(label))
                    }))
                    .children(project)
                    .child(div().flex_1())
                    .child(muted().truncate().child(when.clone())),
            );
        }
        let quote = message.quote.clone().or_else(|| {
            let answered = self.rooms.page.message(message.reply_to.as_deref()?)?;
            Some((answered.author_name.clone(), answered.text.clone()))
        });
        if let Some((mut author, text)) = quote {
            if author == "You" {
                author = self.t("You");
            }
            let line = muted()
                .id(gpui::SharedString::from(format!("room-quote-{}", message.id)))
                .when(!mine, |line| line.ml(px(20.)))
                .max_w_full()
                .pl_2()
                .border_l_2()
                .border_color(rgb(BORDER_ACTIVE))
                .truncate()
                .child(format!("{author}: {}", first_line(&text)));
            let source = message.reply_to.clone().filter(|id| {
                self.rooms.page.message(id).is_some() || self.shows_relations()
            });
            entry = entry.child(match source {
                Some(source) => {
                    let label = self.t("Go to Original Message");
                    line.cursor_pointer()
                        .hover(|style| style.text_color(rgb(TEXT)))
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label.clone())
                                .build(window, cx)
                        })
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.go_to_message(source.clone(), cx);
                        }))
                }
                None => line,
            });
        }
        if let (Some(worker), Some(_)) = (worker, message.event) {
            let title = [&worker.title, &worker.workspace_name]
                .into_iter()
                .filter(|part| !part.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            let title = muted().truncate().text_color(rgb(linked)).child(title);
            let title = to_worker("title", title, cx);
            entry = entry.child(div().max_w_full().min_w_0().flex().pl(px(20.)).child(title));
        }
        // The start only repeats the title above.
        let started = message.event == Some(AssignmentState::Running) && worker.is_some();
        let key = format!("room-{}", message.id);
        let files = self.sent_files(&self.rooms.files, &key, &message.attachments);
        // The words of the question are in its card.
        if let Some(asked) = &message.question {
            entry = entry.child(self.room_question(message, asked, cx));
        } else if !started && (!message.text.is_empty() || files.is_some() && mine) {
            entry = entry.child(self.room_words(message, cx));
        }
        let changes = self.room_changes(message, cx);
        entry = entry.children(changes.map(|card| card.when(!mine, |card| card.pl(px(20.)))));
        entry = entry.children(files.map(|files| files.when(!mine, |files| files.pl(px(20.)))));
        if let Some(problem) = &message.problem {
            entry = entry.child(
                muted()
                    .when(!mine, |line| line.pl(px(20.)))
                    .child(self.t(problem)),
            );
        }
        let (busy, delivery) = self.room_progress(message);
        // What a Bot tells a worker is on its way like a message of the user.
        if let (false, Some(target)) = (mine, &message.target) {
            let to = self.tf("To: {name}", &[("name", &target.name)]);
            let state = delivery.map(|label| self.t(label));
            let line = std::iter::once(to).chain(state).collect::<Vec<_>>();
            let line = muted().child(line.join(" · "));
            let line = if target.bot {
                line.into_any_element()
            } else {
                to_worker("told", line.text_color(rgb(linked)), cx).into_any_element()
            };
            let line = div().max_w_full().min_w_0().flex().gap_2().pl(px(20.)).child(line);
            entry = entry.child(line.children(busy.as_ref().map(|busy| self.busy_mark(busy))));
        }
        let mut foot = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .when(!mine, |foot| foot.pl(px(16.)));
        if mine {
            foot = foot.children(busy.as_ref().map(|busy| self.busy_mark(busy)));
            let state = delivery.map(|label| self.t(label));
            let line = state.into_iter().chain([when]).collect::<Vec<_>>();
            foot = foot.child(muted().child(line.join(" · ")));
        }
        let entry = entry.child(foot.children(self.room_actions(message, cx)));
        column(self.with_reply(message, entry, cx)).into_any_element()
    }

    /// The arrow at the right, and the same with the right button.
    fn with_reply(
        &self,
        message: &RoomMessage,
        entry: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let id = message.id.clone();
        // Nothing can refer to what the Host does not have.
        let replies = message.confirmed() && self.reply_target(message).is_some();
        let arrow = replies.then(|| {
            let id = id.clone();
            icon_button(
                gpui::SharedString::from(format!("room-reply-{id}")),
                UiIcon::Reply,
                self.t("Reply"),
                false,
            )
            .on_click(cx.listener(move |panel, _, _, cx| panel.reply_to(&id, cx)))
        });
        let text = message.text.trim().to_owned();
        let copies = (!text.is_empty()).then(|| {
            let text = text.clone();
            icon_button(
                gpui::SharedString::from(format!("room-copy-{id}")),
                UiIcon::Copy,
                self.t("Copy message"),
                false,
            )
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            })
        });
        let (reply, copy) = (self.t("Reply"), self.t("Copy message"));
        let related = message.confirmed() && self.shows_relations();
        let relations = related.then(|| self.t("Show Related Messages"));
        let marked = self.rooms.marked.as_ref() == Some(&id);
        let pinned = self.pinned(message);
        let pin = pinned.map(|pinned| {
            self.t(if pinned { "Unpin Message" } else { "Pin Message" })
        });
        let owner = cx.entity().downgrade();
        let (pin_owner, pin_id) = (owner.clone(), id.clone());
        let kind = EntryKind::of(message);
        // The bubble of the user has its own ground.
        let card = kind.tint().is_some() && kind != EntryKind::Mine;
        let entry = match card {
            true => kind.decorate(entry.px(px(10.)).py(px(8.)), marked),
            false => entry.rounded_md().when(marked, |row| row.bg(rgb(ACTIVE))),
        };
        let row = div()
            .id(gpui::SharedString::from(format!("room-entry-{id}")))
            .w_full()
            .min_w_0()
            .flex()
            .items_start()
            .gap_1()
            .child(entry.flex_1())
            .child(
                div()
                    .w(px(60.))
                    .pt(px(2.))
                    .flex()
                    .flex_shrink_0()
                    .justify_end()
                    .children(copies)
                    .children(arrow),
            )
            .context_menu(move |menu, _, _| {
                let (owner, id, text) = (owner.clone(), id.clone(), text.clone());
                let menu = if replies {
                    let (owner, id) = (owner.clone(), id.clone());
                    menu.item(PopupMenuItem::new(reply.clone()).on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |panel, cx| panel.reply_to(&id, cx));
                    }))
                } else {
                    menu
                };
                let menu = match relations.clone() {
                    Some(label) => {
                        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                panel.show_relations(id.clone(), cx);
                            });
                        }))
                    }
                    None => menu,
                };
                let menu = match (pin.clone(), pinned) {
                    (Some(label), Some(pinned)) => {
                        let (owner, id) = (pin_owner.clone(), pin_id.clone());
                        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                panel.pin_message(&id, !pinned, cx);
                            });
                        }))
                    }
                    _ => menu,
                };
                if text.is_empty() {
                    return menu;
                }
                menu.item(PopupMenuItem::new(copy.clone()).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                }))
            });
        div()
            .w_full()
            .min_w_0()
            .py(px(6.))
            .child(row)
            .into_any_element()
    }

    fn room_words(&self, message: &RoomMessage, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some(blocks) = self
            .rooms
            .markdown
            .get(&message.id)
            .filter(|_| message.author != RoomAuthor::User)
        {
            let prefix = format!("room-{}", message.id);
            return div()
                .w_full()
                .min_w_0()
                .pl(px(20.))
                .child(markdown_blocks(self.locale, blocks, &prefix, cx))
                .into_any_element();
        }
        let name = message
            .target
            .as_ref()
            .map(|target| format!("@{} ", target.name));
        let mention = name.as_ref().map_or(0, String::len);
        let text = format!("{}{}", name.unwrap_or_default(), message.text);
        let color = gpui::HighlightStyle {
            color: Some(rgb(LINK).into()),
            ..Default::default()
        };
        let marked = self.rooms.marked.as_ref() == Some(&message.id);
        let words = div().max_w(gpui::relative(0.85)).min_w_0();
        let words = match message.author {
            RoomAuthor::User => EntryKind::Mine.decorate(words.px_3().py_2(), marked),
            _ => words.pl(px(20.)),
        };
        words
            .child(selectable(
                format!("room-{}-text", message.id),
                text,
                (mention > 0).then_some((0..mention, color)),
            ))
            .into_any_element()
    }

    /// Where the worker of this entry runs: the one it is about, or the one
    /// it was written to.
    pub(super) fn worker_link(&self, message: &RoomMessage) -> Option<(String, String)> {
        let told = message.target.as_ref().filter(|target| !target.bot);
        let id = message
            .assignment_id
            .as_ref()
            .or(told.map(|target| &target.id))?;
        let worker = self.rooms.page.workers.get(id)?;
        if worker.state == AssignmentState::Lost {
            return None;
        }
        Some((worker.workspace_id.clone(), worker.tab_id.clone()?))
    }

    fn room_actions(
        &self,
        message: &RoomMessage,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::component::button::Button> {
        let page = &self.rooms.page;
        let enabled = !self.rooms.busy;
        let button = |label: &'static str| {
            let id = gpui::SharedString::from(format!("room-{label}-{}", message.id));
            localized_action(self.locale, id, label, enabled).xsmall()
        };
        let mut buttons = Vec::new();
        let worker = message
            .assignment_id
            .as_ref()
            .filter(|_| page.is_newest_of_worker(message))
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
        let tab = self
            .worker_link(message)
            .filter(|_| worker.is_some() || own);
        if let Some((workspace, tab)) = tab {
            buttons.push(
                button("Open Agent").on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(BotChatEvent::OpenWorker {
                        workspace: workspace.clone(),
                        tab: tab.clone(),
                    });
                })),
            );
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
        if let Some(item) = worker {
            if item.state == AssignmentState::Reported {
                let payload =
                    json!({"assignmentId":item.id,"evidence":"Accepted by the user in Alera."});
                change("Accept", "acceptAssignment", payload, NOT_ACCEPTED, cx);
            }
            if item.state.is_active() {
                let payload = json!({"assignmentId":item.id});
                change("Stop", "stopAssignment", payload, NOT_STOPPED, cx);
            }
        }
        if !message.confirmed() {
            if message.delivery.as_deref() == Some("failed") {
                let (again, gone) = (message.id.clone(), message.id.clone());
                buttons.push(button("Retry").on_click(
                    cx.listener(move |panel, _, _, cx| panel.retry_outgoing(&again, cx)),
                ));
                buttons.push(button("Discard").on_click(
                    cx.listener(move |panel, _, _, cx| panel.discard_outgoing(&gone, cx)),
                ));
            }
            return buttons;
        }
        let own = json!({"messageId":message.id});
        match message.delivery.as_deref() {
            Some("queued") => {
                // Interrupting must not answer what the worker asks.
                let asks = |id: &str| {
                    let worker = page.workers.get(id);
                    worker.is_some_and(|worker| worker.activity == WorkerActivity::Waiting)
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
            // A worker that never started cannot get it later either.
            Some("failed")
                if message
                    .target
                    .as_ref()
                    .is_none_or(|target| target.bot || page.reachable.contains(&target.id)) =>
            {
                change("Retry", "retryRoomMessage", own, NOT_SENT, cx)
            }
            _ => {}
        }
        buttons
    }

    fn room_completions(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (_, items, selected) = self.room_completion(cx)?;
        let items = items.into_iter();
        let items = items.map(|offer| (offer.target.name, offer.detail)).collect();
        Some(completion_rows(
            "management-room-mentions",
            items,
            selected,
            &self.completion_scroll,
            |panel, index, window, cx| {
                panel.accept_room_completion(Some(index), window, cx);
            },
            cx,
        ))
    }

    fn room_composer(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let draft = self.room_draft()?.clone();
        let lead = self.room_lead();
        let target = self
            .rooms
            .target
            .as_ref()
            .map(|target| target.name.as_str());
        let chosen = target.is_some() || self.rooms.reply.is_some();
        let (to, tint) = match target.or(lead) {
            Some(name) => {
                let label = if self.rooms.starts {
                    "New: {name}"
                } else {
                    "To: {name}"
                };
                (self.tf(label, &[("name", name)]), TEXT)
            }
            None => (self.t("Note: nobody is asked to act"), MUTED),
        };
        let files = &self.rooms.files;
        let empty = draft.read(cx).query().trim().is_empty() && files.ready.is_empty();
        let stop = self.stoppable_lead(cx);
        let stops = stop.is_some();
        let enabled = if stops {
            !self.rooms.busy
        } else {
            !self.needs_worktree() && !empty && !files.uploading()
        };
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
                if panel.accept_room_completion(None, window, cx)
                    || panel.take_suggestion(cx)
                {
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
                    || std::mem::take(&mut panel.rooms.lead_menu);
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
            .children(self.draft_files(&self.rooms.files, false, cx))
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
                            .min_w_0()
                            .pl_2()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(tint))
                            .child(to),
                    )
                    .children(self.start_worktree_choice(cx))
                    .children(self.project_choice(cx))
                    .children(self.lead_pill(cx))
                    .children(self.lead_context_ring())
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
                            self.t(if stops { "Stop Agent" } else { "Send" }),
                            stops,
                            enabled,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| match &stop {
                            Some(lead) => panel.stop_room_answer(lead, cx),
                            None => panel.send_room_message(cx),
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
