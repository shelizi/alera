//! All work of the projects shown, in place of the messages.
use super::{rooms_working::*, *};
use alera_gpui_desktop::agent_preview_text::agent_preview_text;
use alera_gpui_desktop::management_bot_work::{Assignment, AssignmentState, BOARD_COLUMNS};

/// From here on the columns stand side by side.
const WIDE: f32 = 700.;

/// What covers the messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum RoomPanel {
    #[default]
    Messages,
    Board,
    Search,
    Agents,
}

#[derive(Default)]
pub(super) struct RoomBoard {
    /// None until the Host has answered.
    pub items: Option<Vec<Assignment>>,
    pub failed: bool,
    pub(super) type_filter: crate::native_global_agents_ui::activity_feed::SharedAgentTypeFilter,
    /// Whether there was room for columns when it was last drawn.
    wide: std::rc::Rc<std::cell::Cell<bool>>,
}

impl NativeManagementPanel {
    /// A Host may stop offering what is open.
    pub(super) fn room_panel(&self) -> RoomPanel {
        match self.rooms.panel {
            RoomPanel::Board if !self.room_can("board") => RoomPanel::Messages,
            RoomPanel::Search if !self.room_can("search") => RoomPanel::Messages,
            RoomPanel::Agents if !self.room_can("followAgents") => RoomPanel::Messages,
            panel => panel,
        }
    }

    pub(super) fn show_room_panel(&mut self, panel: RoomPanel, cx: &mut Context<Self>) {
        self.rooms.panel = panel;
        self.rooms.relations = None;
        self.look_again(cx);
        cx.notify();
    }

    /// Whether something else than before has to be drawn.
    pub(super) fn take_board(&mut self, answer: std::io::Result<Vec<Assignment>>) -> bool {
        let board = &mut self.rooms.board;
        let failed = answer.is_err();
        // What was read before stays.
        let items = answer.ok().or_else(|| board.items.clone());
        let changed = board.failed != failed || board.items != items;
        board.failed = failed;
        board.items = items;
        changed
    }

    pub(super) fn panel_header(&self, title: &str, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .px_3()
            .py_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(self.t(title)),
            )
            .child(
                icon_button(
                    "management-room-panel-close",
                    UiIcon::Close,
                    self.t("Back to Messages"),
                    false,
                )
                .on_click(cx.listener(|panel, _, _, cx| {
                    panel.show_room_panel(RoomPanel::Messages, cx);
                })),
            )
    }

    pub(super) fn room_board(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let board = &self.rooms.board;
        let shell = div()
            .id("management-room-board-panel")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.panel_header("Board", cx));
        let Some(items) = &board.items else {
            let note = if board.failed {
                "The board could not be loaded. Try again."
            } else {
                "Loading…"
            };
            let note = div()
                .p_4()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(self.t(note));
            return shell.child(note).into_any_element();
        };
        let mut columns: [Vec<gpui::Div>; 4] = Default::default();
        let shown = self.rooms.worktree.as_ref();
        let scoped: Vec<&Assignment> = items
            .iter()
            .filter(|item| shown.is_none_or(|worktree| *worktree == item.workspace_id))
            .collect();
        let selected_types = board.type_filter.snapshot();
        let type_options = alera_gpui_desktop::agent_type_filter::build_agent_type_filter_options(
            scoped.iter().map(|item| item.agent_type.as_str()),
            &selected_types,
            |key| {
                crate::native_global_agents_ui::activity_feed::filter_agent_label(self.locale, key)
            },
        );
        let selected_labels: Vec<String> = type_options
            .iter()
            .filter(|option| option.selected)
            .map(|option| option.label.clone())
            .collect();
        let mut matched = 0usize;
        for item in scoped {
            if board.type_filter.matches(&item.agent_type) {
                matched += 1;
                columns[item.state.column()].push(self.work_card(item, cx));
            }
        }
        let type_filter_active = !selected_types.is_empty();
        let toggle_owner = cx.entity().downgrade();
        let clear_owner = cx.entity().downgrade();
        let type_bar = crate::native_global_agents_ui::activity_feed::agent_type_filter_bar(
            "management-room-agent-filter",
            &type_options,
            self.locale,
            move |key, cx| {
                let _ = toggle_owner.update(cx, |panel, cx| {
                    panel.rooms.board.type_filter.toggle(&key);
                    cx.notify();
                });
            },
            move |cx| {
                let _ = clear_owner.update(cx, |panel, cx| {
                    panel.rooms.board.type_filter.clear();
                    cx.notify();
                });
            },
        );
        if matched == 0 && type_filter_active {
            let clear_empty_owner = cx.entity().downgrade();
            return shell
                .children(type_bar.map(|bar| div().px_3().pb_1().child(bar)))
                .child(
                    crate::native_global_agents_ui::activity_feed::filtered_agent_types_empty(
                        "management-room-agent-filter-empty-clear",
                        &selected_labels,
                        self.locale,
                        move |cx| {
                            let _ = clear_empty_owner.update(cx, |panel, cx| {
                                panel.rooms.board.type_filter.clear();
                                cx.notify();
                            });
                        },
                    ),
                )
                .into_any_element();
        }
        let title = |index: usize, count: usize| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.))
                .py_2()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(self.t(BOARD_COLUMNS[index])),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(count.to_string()),
                )
        };
        let columns = columns.into_iter().enumerate();
        let body = if board.wide.get() {
            let columns = columns.map(|(index, cards)| {
                let empty_hint = (cards.is_empty() && type_filter_active).then(|| {
                    div()
                        .py_1()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("No matching items"))
                });
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .px(px(6.))
                    .child(title(index, cards.len()))
                    .child(
                        div()
                            .id(("management-room-column", index))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(empty_hint)
                            .children(cards),
                    )
            });
            div()
                .id("management-room-board-columns")
                .flex_1()
                .min_h_0()
                .flex()
                .px(px(6.))
                .children(columns)
        } else {
            let sections = columns.map(|(index, cards)| {
                let head = title(index, cards.len());
                let empty_hint = (cards.is_empty() && type_filter_active).then(|| {
                    div()
                        .py_1()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("No matching items"))
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(head)
                    .children(empty_hint)
                    .children(cards)
            });
            div()
                .id("management-room-board-sections")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_3()
                .pb_3()
                .children(sections)
        };
        let (wide, owner) = (board.wide.clone(), cx.entity().downgrade());
        let measure = gpui::canvas(
            move |bounds, _, cx| {
                let fits = bounds.size.width >= px(WIDE);
                if wide.replace(fits) != fits {
                    let owner = owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        );
        shell
            .child(measure.absolute().inset_0())
            .children(type_bar.map(|bar| div().px_3().pb_1().child(bar)))
            .child(body)
            .into_any_element()
    }

    fn work_card(&self, item: &Assignment, cx: &mut Context<Self>) -> gpui::Div {
        let one = self.busy_worker(item);
        let handover = item.handed_over_to.as_ref();
        let works = item.is_busy() && item.quota_pause.is_none() && handover.is_none();
        let (label_text, tint) = if let Some(h) = handover {
            (
                self.tf("Handed Over to {agent}", &[("agent", &h.profile_name)]),
                MUTED,
            )
        } else if let Some(pause) = item.quota_pause.as_ref() {
            (self.quota_wait_text(pause), AGENT_WAITING)
        } else if works {
            let (label, tint) = busy_label(one.waits);
            (self.t(label), tint)
        } else {
            let state = Some(item.state).filter(|_| !item.is_checked_by_bot());
            (self.t(item.label()), rooms_view::event_tint(state))
        };
        let sign = if handover.is_some() {
            icon(UiIcon::ArrowRight, 12., tint)
                .flex_shrink_0()
                .into_any_element()
        } else if item.quota_pause.is_some() {
            icon(UiIcon::Gauge, 12., tint)
                .flex_shrink_0()
                .into_any_element()
        } else if works {
            self.busy_sign(one.waits)
        } else {
            let sign = match item.state {
                AssignmentState::Accepted => UiIcon::Check,
                AssignmentState::Stopped => UiIcon::Stop,
                AssignmentState::Reported => UiIcon::Tasks,
                AssignmentState::Failed | AssignmentState::Lost => UiIcon::Error,
                _ => UiIcon::Bot,
            };
            icon(sign, 12., tint).flex_shrink_0().into_any_element()
        };
        let ended = item.ended_at.as_ref().or(item.reported_at.as_ref());
        let ended = ended.or(item.updated_at.as_ref()).map(String::as_str);
        let time = elapsed(one.since.as_deref())
            .or_else(|| alera_gpui_desktop::management_bot_schedules::local_time(ended));
        let agent = Some(item.profile_name.clone()).filter(|name| !name.is_empty());
        let place = agent.into_iter().chain(self.work_place(Some(item)));
        let said = match (&item.approval, &item.error) {
            (Some(asks), _) => asks.title.clone(),
            (None, Some(error)) => self.t(error),
            (None, None) => agent_preview_text(&item.report),
        };
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        div()
            .flex_shrink_0()
            .min_w_0()
            .p_2()
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded_md()
            .border_1()
            .border_color(rgb(if one.waits { AGENT_WAITING } else { BORDER }))
            .bg(rgb(ELEVATED))
            .child(
                muted()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(sign)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(tint))
                            .child(label_text),
                    )
                    .children(time.map(|time| div().flex_shrink_0().child(time))),
            )
            .child(
                div()
                    .min_w_0()
                    .text_sm()
                    .line_clamp(2)
                    .child(item.title.clone()),
            )
            .child(
                muted()
                    .truncate()
                    .child(place.collect::<Vec<_>>().join(" · ")),
            )
            .children(item.cache.as_ref().and_then(|cache| {
                let id = format!("room-card-cache-{}", item.id);
                let shown = self.cache_time(id, cache, true, false, cx)?;
                Some(div().flex().child(shown))
            }))
            .children(
                self.renewal_notes(item.renewal.as_ref())
                    .into_iter()
                    .map(|note| muted().child(note)),
            )
            .children(
                item.from
                    .as_ref()
                    .map(|name| muted().child(self.tf("From {name}", &[("name", name)]))),
            )
            .children(item.current_usage.as_ref().and_then(|usage| {
                let text = match usage.status.as_str() {
                    "noData" => Some(self.t("Usage so far: no data")),
                    "estimated" => match (usage.week_percent, usage.tokens) {
                        (Some(pct), _) => {
                            let formatted = if (pct - pct.round()).abs() < f64::EPSILON {
                                format!("{}", pct.round() as i64)
                            } else if (pct - (pct * 10.0).round() / 10.0).abs() < 0.005 {
                                format!("{pct:.1}")
                            } else {
                                format!("{pct:.2}")
                            };
                            Some(self.tf(
                                "Usage so far: about {percent}% of week",
                                &[("percent", &formatted)],
                            ))
                        }
                        (None, Some(tokens)) => Some(self.tf(
                            "Usage so far: {tokens} tokens",
                            &[("tokens", &tokens.to_string())],
                        )),
                        _ => None,
                    },
                    _ => None,
                }?;
                Some(muted().child(text))
            }))
            .children(
                self.remote_place_label(item)
                    .map(|label| muted().child(label)),
            )
            .children(self.remote_model_note(item).map(|note| muted().child(note)))
            .children(
                self.remote_status_note(item)
                    .map(|note| muted().text_color(rgb(AGENT_BLOCKED)).child(note)),
            )
            .when(!said.is_empty(), |card| {
                card.child(div().min_w_0().text_xs().line_clamp(3).child(said))
            })
            .children(self.external_lines(item))
            .children(self.external_commands_view(item, cx))
            .children(handover.and_then(|h| {
                let place = self.handover_place(&h.assignment_id)?;
                let id = gpui::SharedString::from(format!("room-card-handover-{}", item.id));
                let text = self.tf("Handed Over to {agent}", &[("agent", &h.profile_name)]);
                Some(
                    div().flex().child(
                        action(id, text, true)
                            .xsmall()
                            .child(icon(UiIcon::External, 12., MUTED).flex_shrink_0())
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.open_room_place(place.clone(), cx);
                            })),
                    ),
                )
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .children(self.dispatch_now_button(item, cx))
                    .children(self.work_buttons(&format!("room-card-{}", item.id), &one, cx)),
            )
    }
}
