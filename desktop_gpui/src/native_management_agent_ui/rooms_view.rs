//! How the group chat looks: its header, entries and composer.
use super::{
    center_tabs::BotChatEvent, markdown_view::markdown_blocks, rooms::NOT_SENT,
    transcript_view::column, *,
};
use alera_gpui_desktop::{
    management_bot_schedules::local_time,
    management_bot_work::AssignmentState,
    management_rooms::{RoomAuthor, RoomMessage},
};
use gpui_kit::component::input::{Escape, IndentInline, MoveDown, MoveUp};
use gpui_kit::component::menu::DropdownMenu as _;

const NOT_ACCEPTED: &str = "The result could not be accepted. Its state may have changed.";
const NOT_STOPPED: &str = "The worker could not be stopped. Open its Terminal to check it.";
const NOT_CHANGED: &str = "The Bot could not be changed. Try again.";
const ON_ITS_WAY: &str = "The message is already on its way.";
const NOT_INTERRUPTED: &str = "The worker could not be interrupted. Its state may have changed.";

fn first_line(text: &str) -> String {
    text.trim().lines().next().unwrap_or_default().to_owned()
}

fn event_tint(event: Option<AssignmentState>) -> u32 {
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
            .min_h(px(32.))
            .rounded_md()
            .cursor_pointer()
            .when(self.in_room(), |row| row.bg(rgb(ELEVATED)))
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
                let shown = panel.rooms.open.clone().unwrap_or_default();
                panel.open_room(Some(shown), cx);
            }));
        Some(row)
    }

    /// `picker` leads back to the list, which is not beside the room.
    pub(super) fn room_view(&self, picker: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let messages = if self.rooms.page.messages.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(self.t(if !self.rooms.loaded {
                    "Loading…"
                } else if !self.shows_all_projects() {
                    "Nothing was written about this project yet."
                } else {
                    "Write @ to choose a Bot or a worker. Work they start and finish appears here."
                }))
                .into_any_element()
        } else {
            gpui::list(
                self.rooms.rows.clone(),
                cx.processor(|panel, index: usize, _, cx| panel.room_entry(index, cx)),
            )
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        };
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.room_header(picker, cx))
            .child(
                div()
                    .id("management-room-messages")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(messages),
            )
            .children(self.rooms.error.map(|error| {
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(self.t(error))
            }))
            .children(self.room_composer(cx))
            .into_any_element()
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
            .when(picker, |row| {
                row.child(
                    icon_button(
                        "management-room-picker",
                        UiIcon::List,
                        self.t("Choose session"),
                        false,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.mode = Mode::Sessions;
                        cx.notify();
                    })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(self.t("Group Chat")),
            );
        let header = header.when(!self.center, |row| {
            row.child(
                icon_button(
                    "management-room-open-tab",
                    UiIcon::External,
                    self.t("Open in a Tab"),
                    false,
                )
                .on_click(cx.listener(|panel, _, _, cx| panel.show_room_as_page(cx))),
            )
        });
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
        let nobody = self.t("Nobody");
        let lead = self.room_lead().map(str::to_owned);
        let bots = self
            .room_bots()
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect::<Vec<_>>();
        let lead_name = bots
            .iter()
            .find(|(id, _)| Some(id) == lead.as_ref())
            .map_or(nobody.clone(), |(_, name)| name.clone());
        let project = self.rooms.open.clone().unwrap_or_default();
        let owner = cx.entity().downgrade();
        let header = header.child(
            action(
                "management-room-lead",
                self.tf("Lead: {name}", &[("name", &lead_name)]),
                !self.rooms.busy,
            )
            .xsmall()
            .tooltip(self.t("Gets messages that name nobody"))
            .dropdown_menu(move |menu, _, _| {
                let entry = |label: String, value: Option<String>| {
                    let (owner, project) = (owner.clone(), project.clone());
                    PopupMenuItem::new(label)
                        .checked(lead == value)
                        .on_click(move |_, _, cx| {
                            let payload = json!({"projectId":project,"botId":value});
                            let _ = owner.update(cx, |panel, cx| {
                                panel.change_room(
                                    "setRoomLead",
                                    payload,
                                    NOT_CHANGED,
                                    |_, _, _| {},
                                    cx,
                                );
                            });
                        })
                };
                bots.iter().fold(
                    menu.item(entry(nobody.clone(), None)),
                    |menu, (id, name)| menu.item(entry(name.clone(), Some(id.clone()))),
                )
            }),
        );
        let worktrees = self
            .rooms
            .page
            .worktrees(self.rooms.open.as_deref().unwrap_or_default());
        let chosen = self.rooms.worktree.clone();
        if worktrees.len() < 2 && chosen.is_none() {
            return header;
        }
        let all = self.t("All Worktrees");
        let label = worktrees
            .iter()
            .find(|(id, _)| Some(id) == chosen.as_ref())
            .map_or(all.clone(), |(_, name)| name.clone());
        let owner = cx.entity().downgrade();
        header.child(
            action("management-room-worktree", label, true)
                .xsmall()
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
        )
    }

    fn room_entry(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(message) = self.rooms.page.messages.get(index) else {
            return div().into_any_element();
        };
        let mine = message.author == RoomAuthor::User;
        let worker = message
            .assignment_id
            .as_ref()
            .and_then(|id| self.rooms.page.workers.get(id));
        let tint = event_tint(message.event);
        let when = local_time(message.created_at.as_deref()).unwrap_or_default();
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let mut entry = div()
            .w_full()
            .min_w_0()
            .py(px(6.))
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
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(message.author_name.clone()),
                    )
                    .children(message.event_label().map(|label| {
                        muted()
                            .flex_shrink_0()
                            .text_color(rgb(tint))
                            .child(self.t(label))
                    }))
                    .children(project)
                    .child(div().flex_1())
                    .child(muted().flex_shrink_0().child(when.clone())),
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
            entry = entry.child(
                muted()
                    .when(!mine, |line| line.ml(px(20.)))
                    .max_w_full()
                    .pl_2()
                    .border_l_2()
                    .border_color(rgb(BORDER_ACTIVE))
                    .truncate()
                    .child(format!("{author}: {}", first_line(&text))),
            );
        }
        if let (Some(worker), Some(_)) = (worker, message.event) {
            let title = [&worker.title, &worker.workspace_name]
                .into_iter()
                .filter(|part| !part.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            entry = entry.child(muted().pl(px(20.)).truncate().child(title));
        }
        // The start only repeats the title above.
        let started = message.event == Some(AssignmentState::Running) && worker.is_some();
        if !message.text.is_empty() && !started {
            entry = entry.child(self.room_words(message, cx));
        }
        if let Some(problem) = &message.problem {
            entry = entry.child(
                muted()
                    .when(!mine, |line| line.pl(px(20.)))
                    .child(self.t(problem)),
            );
        }
        let mut foot = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .when(!mine, |foot| foot.pl(px(16.)));
        if mine {
            let state = message.delivery_label().map(|label| self.t(label));
            let line = state.into_iter().chain([when]).collect::<Vec<_>>();
            foot = foot.child(muted().child(line.join(" · ")));
        }
        let entry = entry.child(foot.children(self.room_actions(message, cx)));
        column(entry).into_any_element()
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
            color: Some(rgb(0x8bb5ed).into()),
            ..Default::default()
        };
        div()
            .max_w(gpui::relative(0.85))
            .min_w_0()
            .px_3()
            .py_2()
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .child(
                gpui::StyledText::new(text)
                    .with_highlights((mention > 0).then_some((0..mention, color))),
            )
            .into_any_element()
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
                    if panel.center {
                        cx.emit(BotChatEvent::Open {
                            chat: chat.clone(),
                            focus: true,
                        });
                        return;
                    }
                    panel.open_room(None, cx);
                    panel.select(Some(chat.clone()), cx);
                })),
            );
        }
        let tab = worker
            .filter(|item| item.state != AssignmentState::Lost)
            .and_then(|item| Some((item.workspace_id.clone(), item.tab_id.clone()?)));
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
        let own = json!({"messageId":message.id});
        match message.delivery.as_deref() {
            Some("queued") => {
                if message.target.as_ref().is_some_and(|target| !target.bot) {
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
        let reachable = worker.is_some_and(|item| page.reachable.contains(&item.id));
        if let Some(target) = message
            .answer_target()
            .filter(|target| target.bot || reachable)
        {
            let reply = (
                message.id.clone(),
                first_line(&message.text),
                message.project_id.clone(),
            );
            buttons.push(
                button("Reply").on_click(cx.listener(move |panel, _, window, cx| {
                    panel.clear_recipient();
                    panel.rooms.target = Some(target.clone());
                    panel.rooms.about = None;
                    panel.rooms.reply = Some(reply.clone());
                    if let Some(draft) = panel.room_draft() {
                        window.focus(&draft.read(cx).focus_handle(cx), cx);
                    }
                    cx.notify();
                })),
            );
        }
        buttons
    }

    fn room_completions(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (_, items, selected) = self.room_completion(cx)?;
        let rows = items
            .into_iter()
            .enumerate()
            .map(|(index, offer)| {
                div()
                    .id(gpui::SharedString::from(format!("room-mention-{index}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .min_h(px(28.))
                    .rounded_md()
                    .cursor_pointer()
                    .when(index == selected, |row| row.bg(rgb(ACTIVE)))
                    .hover(|style| style.bg(rgb(ACTIVE)))
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(180.))
                            .truncate()
                            .child(offer.target.name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(offer.detail),
                    )
                    // The caret has to stay where it is.
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |panel, _, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            panel.accept_room_completion(Some(index), window, cx);
                        }),
                    )
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .id("management-room-mentions")
                .max_h(px(220.))
                .overflow_y_scroll()
                .p_1()
                .rounded_xl()
                .border_1()
                .border_color(rgb(BORDER_ACTIVE))
                .bg(rgb(ELEVATED))
                .children(rows)
                .into_any_element(),
        )
    }

    fn room_composer(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let draft = self.room_draft()?.clone();
        let lead = self
            .room_bots()
            .find(|(id, _)| Some(*id) == self.room_lead())
            .map(|(_, name)| name);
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
        let enabled =
            !self.rooms.busy && !self.needs_worktree() && !draft.read(cx).query().trim().is_empty();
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
                if panel.step_room_completion(Some(false), cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &MoveDown, _, cx| {
                if panel.step_room_completion(Some(true), cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &IndentInline, window, cx| {
                if panel.accept_room_completion(None, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &Escape, _, cx| {
                let open = panel.step_room_completion(None, cx);
                let rooms = &panel.rooms;
                let chosen =
                    rooms.target.is_some() || rooms.reply.is_some() || rooms.about.is_some();
                if open || chosen {
                    if !open {
                        panel.clear_recipient();
                        panel.rooms.about = None;
                        cx.notify();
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
            .child(draft)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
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
                        icon_button(
                            "management-room-send",
                            UiIcon::ArrowUp,
                            self.t("Send"),
                            false,
                        )
                        .disabled(!enabled)
                        .on_click(cx.listener(|panel, _, _, cx| panel.send_room_message(cx))),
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
            .child(shell);
        Some(column(content))
    }
}
