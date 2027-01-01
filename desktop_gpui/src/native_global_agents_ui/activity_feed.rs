//! The Agents page as one list, the same as Classic: every Agent of every
//! project, whoever started it, with a read state shared through the Host.
use super::*;
use alera_gpui_desktop::{
    agent_activity::{
        mark_batches, mark_payload, project_agent_feed, AgentActivityMark, AgentActivityStore,
        AgentFeedGroup, AgentFeedRow, AgentTurn,
    },
    agent_preview_text::agent_preview_text,
    agent_type_filter::{
        build_agent_type_filter_options, matches_agent_type_filter, normalize_agent_filter_key,
        AgentTypeFilterOption,
    },
    management_room_agents::RoomAgentLink,
    management_runtime_bridge::ManagementRelay,
    native_i18n::management_tr,
    session::PreviewSessionStore,
};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct SharedAgentTypeFilter {
    selected: Rc<RefCell<BTreeSet<String>>>,
    store: Option<PreviewSessionStore>,
}

impl SharedAgentTypeFilter {
    pub(crate) fn load(store: Option<PreviewSessionStore>) -> Self {
        let initial: BTreeSet<String> = store
            .as_ref()
            .and_then(|s| s.load_agent_type_filter().ok())
            .into_iter()
            .flatten()
            .map(|key| normalize_agent_filter_key(&key))
            .collect();
        Self {
            selected: Rc::new(RefCell::new(initial)),
            store,
        }
    }

    pub(crate) fn snapshot(&self) -> BTreeSet<String> {
        self.selected.as_ref().borrow().clone()
    }

    pub(crate) fn sorted_keys(&self) -> Vec<String> {
        self.selected.as_ref().borrow().iter().cloned().collect()
    }

    pub(crate) fn matches(&self, raw: &str) -> bool {
        matches_agent_type_filter(raw, &self.selected.as_ref().borrow())
    }

    pub(crate) fn toggle(&self, key: &str) {
        let normalized = normalize_agent_filter_key(key);
        let next = {
            let mut selected = self.selected.as_ref().borrow_mut();
            if !selected.insert(normalized.clone()) {
                selected.remove(&normalized);
            }
            selected.iter().cloned().collect::<Vec<_>>()
        };
        if let Some(store) = &self.store {
            let _ = store.save_agent_type_filter(&next);
        }
    }

    pub(crate) fn clear(&self) {
        {
            let mut selected = self.selected.as_ref().borrow_mut();
            if selected.is_empty() {
                return;
            }
            selected.clear();
        }
        if let Some(store) = &self.store {
            let _ = store.save_agent_type_filter(&[]);
        }
    }
}

pub(crate) fn filter_agent_label(locale: UiLocale, key: &str) -> String {
    if key == "external" {
        // No program of this computer names an external Agent.
        alera_gpui_desktop::native_i18n::management_tr(locale, "External Agent")
    } else if key == "unknown" || key.trim().is_empty() {
        tr(locale, "Unknown")
    } else {
        native_agent_quota_ui::sidebar_agent_display_name(key).to_owned()
    }
}

pub(crate) fn agent_type_filter_bar(
    id_prefix: &'static str,
    options: &[AgentTypeFilterOption],
    locale: UiLocale,
    on_toggle: impl Fn(String, &mut gpui::App) + 'static,
    on_clear: impl Fn(&mut gpui::App) + 'static,
) -> Option<gpui::AnyElement> {
    if options.is_empty() {
        return None;
    }
    let has_selection = options.iter().any(|option| option.selected);
    let on_toggle = Rc::new(on_toggle);
    let mut row = div()
        .id(id_prefix)
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1();
    for (index, option) in options.iter().enumerate() {
        let key = option.key.clone();
        let on_toggle = on_toggle.clone();
        let icon_key = if option.key == "unknown" {
            "unknown"
        } else {
            option.key.as_str()
        };
        row = row.child(
            native_components::choice_button(
                (id_prefix, index),
                format!("{} ({})", option.label, option.count),
                option.selected,
                true,
            )
            .child(native_agent_quota_ui::sidebar_agent_identity_icon(
                icon_key,
                option.selected,
            ))
            .on_click(move |_, _, cx| on_toggle(key.clone(), cx)),
        );
    }
    if has_selection {
        row = row.child(
            native_components::compact_action(
                (id_prefix, options.len()),
                tr(locale, "Clear Filter"),
                true,
            )
            .on_click(move |_, _, cx| on_clear(cx)),
        );
    }
    Some(row.into_any_element())
}

pub(crate) fn filtered_agent_types_empty(
    id: &'static str,
    selected_labels: &[String],
    locale: UiLocale,
    on_clear: impl Fn(&mut gpui::App) + 'static,
) -> gpui::AnyElement {
    div()
        .py_4()
        .px_3()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
            "{}: {}",
            tr(locale, "No Agents match the selected types"),
            selected_labels.join(", ")
        )))
        .child(
            native_components::compact_action(id, tr(locale, "Clear Filter"), true)
                .on_click(move |_, _, cx| on_clear(cx)),
        )
        .into_any_element()
}

const FEED_OPEN_INTERVAL: Duration = Duration::from_secs(3);
const FEED_CLOSED_INTERVAL: Duration = Duration::from_secs(10);
/// An older Host does not know the request, and every try starts a process.
const UNSUPPORTED_INTERVAL: Duration = Duration::from_secs(60);
/// Lets the Host store a turn before the list is read.
const AFTER_STATUS_CHANGE: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq, Eq)]
enum FeedKey {
    Group(AgentFeedGroup),
    Tab(String),
}

enum FeedItem {
    Group(AgentFeedGroup, usize),
    Row(Box<AgentFeedRow>),
}

impl FeedItem {
    fn key(&self) -> FeedKey {
        match self {
            Self::Group(group, _) => FeedKey::Group(*group),
            Self::Row(row) => FeedKey::Tab(row.tab_id.clone()),
        }
    }
}

pub(crate) struct AgentActivityUi {
    store: AgentActivityStore,
    relay: Option<ManagementRelay>,
    loading: bool,
    next_poll: Instant,
    show_board: bool,
    project: String,
    unread_only: bool,
    pub(crate) type_filter: SharedAgentTypeFilter,
    lane: std::cell::RefCell<MeasuredLane<FeedKey, ()>>,
    pub(crate) rooms: crate::native_room_agents_ui::RoomAgentsUi,
}

impl AgentActivityUi {
    pub(crate) fn new_with_store(store: Option<PreviewSessionStore>) -> Self {
        Self {
            store: AgentActivityStore::default(),
            relay: None,
            loading: false,
            next_poll: Instant::now(),
            show_board: false,
            project: String::new(),
            unread_only: false,
            type_filter: SharedAgentTypeFilter::load(store),
            lane: std::cell::RefCell::new(MeasuredLane::new()),
            rooms: crate::native_room_agents_ui::RoomAgentsUi::new(),
        }
    }

    pub(super) fn supported(&self) -> bool {
        self.store.entries().is_some()
    }

    pub(super) fn list_shown(&self) -> bool {
        self.supported() && !self.show_board
    }

    pub(crate) fn refresh_soon(&mut self) {
        let soon = Instant::now() + AFTER_STATUS_CHANGE;
        self.next_poll = self.next_poll.min(soon);
        self.rooms.next_poll = self.rooms.next_poll.min(soon);
    }
}

impl Workbench {
    pub(crate) fn start_agent_activity_polling(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |owner, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if owner
                .update(cx, |view, cx| {
                    view.poll_agent_activity(cx);
                    view.poll_room_agents(cx);
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn agent_activity_relay(&mut self) -> Option<ManagementRelay> {
        let bridge = self.runtime_bridge.as_ref()?;
        if !self
            .agent_activity
            .relay
            .as_ref()
            .is_some_and(|relay| bridge.owns_management_relay(relay))
        {
            self.agent_activity.relay = Some(bridge.management_relay());
        }
        self.agent_activity.relay.clone()
    }

    fn poll_agent_activity(&mut self, cx: &mut Context<Self>) {
        if self.agent_activity.loading || Instant::now() < self.agent_activity.next_poll {
            return;
        }
        let Some(relay) = self.agent_activity_relay() else {
            return;
        };
        self.agent_activity.loading = true;
        // A status change during the request asks for the next one again.
        self.agent_activity.next_poll = Instant::now() + UNSUPPORTED_INTERVAL;
        let revision = self.agent_activity.store.revision();
        cx.spawn(async move |owner, cx| {
            let reply = cx
                .background_spawn(
                    async move { relay.request("agentActivity", serde_json::json!({})) },
                )
                .await;
            let _ = owner.update(cx, |view, cx| {
                let ui = &mut view.agent_activity;
                ui.loading = false;
                let before = ui.store.entries().cloned();
                let current = match &reply {
                    Ok(reply) => ui.store.apply_list(
                        reply,
                        revision,
                        &mut view.agent_completion_acknowledgements,
                    ),
                    Err(_) => {
                        ui.store.fail();
                        true
                    }
                };
                let wait = if !current {
                    AFTER_STATUS_CHANGE
                } else if !ui.supported() {
                    UNSUPPORTED_INTERVAL
                } else if view.global_agent_maximized {
                    FEED_OPEN_INTERVAL
                } else {
                    FEED_CLOSED_INTERVAL
                };
                ui.next_poll = ui.next_poll.min(Instant::now() + wait);
                if ui.store.entries() != before.as_ref() {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Called while drawing, right after the visible tab got its receipt.
    pub(crate) fn sync_agent_activity_receipts(&mut self, cx: &mut Context<Self>) {
        if self.terminals.session_list_is_stale() {
            return;
        }
        let seen = self.agent_activity.store.reconcile_receipts(
            &self.terminals.sessions,
            dashboard_completion,
            &mut self.agent_completion_acknowledgements,
        );
        self.mark_agent_activity(AgentActivityMark::Read, seen, false, cx);
    }

    pub(super) fn mark_agent_activity(
        &mut self,
        mark: AgentActivityMark,
        turns: Vec<AgentTurn>,
        asked: bool,
        cx: &mut Context<Self>,
    ) {
        if turns.is_empty() {
            return;
        }
        let Some(relay) = self.agent_activity_relay() else {
            return;
        };
        if mark == AgentActivityMark::Unread {
            self.agent_completion_acknowledgements
                .retain(|(_, _, tab), _| !turns.iter().any(|(marked, _)| marked == tab));
        }
        if asked {
            self.global_agent_control_status = String::new();
        }
        for turns in mark_batches(turns) {
            let payload = mark_payload(&turns);
            let ticket = self.agent_activity.store.begin_mark(mark, turns);
            let relay = relay.clone();
            cx.spawn(async move |owner, cx| {
                let saved = cx
                    .background_spawn(async move { relay.request(mark.method(), payload).is_ok() })
                    .await;
                let _ = owner.update(cx, |view, cx| {
                    view.agent_activity.store.finish_mark(ticket, saved);
                    view.agent_activity.refresh_soon();
                    if !saved && asked {
                        view.global_agent_control_status = tr(
                            view.settings_menu_locale,
                            "Could not save the change. Try again.",
                        );
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        if asked {
            cx.notify();
        }
    }

    /// "Mark as unread" of a board card, whose turn the Host may know as well.
    pub(super) fn mark_dashboard_turn_unread(
        &mut self,
        identity: &(String, String, String),
        cx: &mut Context<Self>,
    ) {
        let turn = self
            .agent_feed_rows()
            .into_iter()
            .find(|row| {
                row.tab_id == identity.2 && row.handle.as_deref() == Some(identity.0.as_str())
            })
            .and_then(|row| row.turn());
        self.mark_agent_activity(
            AgentActivityMark::Unread,
            turn.into_iter().collect(),
            true,
            cx,
        );
    }

    fn agent_feed_rows(&self) -> Vec<AgentFeedRow> {
        let Some(entries) = self.agent_activity.store.entries() else {
            return Vec::new();
        };
        project_agent_feed(
            self.runtime_catalog.as_deref(),
            &self.terminals.sessions,
            entries,
            |session| {
                self.host_pin_snapshots
                    .get(&(session.workspace_id.clone(), session.tab_id.clone()))
                    .filter(|snapshot| snapshot.matches_session(session))
                    .and_then(|snapshot| snapshot.title.clone())
            },
            |session| !dashboard_done_unread(session, &self.agent_completion_acknowledgements),
        )
    }

    /// The Agents button of the sidebar, with how many Agents want attention.
    pub(crate) fn global_agents_button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let count = self
            .agent_feed_rows()
            .iter()
            .filter(|row| row.wants_attention())
            .count();
        div()
            .relative()
            .child(
                icon_button(
                    id,
                    UiIcon::Bell,
                    tr(self.settings_menu_locale, "Global Agents"),
                    self.global_agent_maximized,
                )
                .on_click(cx.listener(|view, _, _, cx| view.open_global_agent_dashboard(cx))),
            )
            .when(count > 0, |button| {
                button.child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .min_w(px(14.0))
                        .px_1()
                        .rounded_full()
                        .bg(rgb(AGENT_WAITING))
                        .text_color(rgb(BG))
                        .text_size(px(9.0))
                        .text_center()
                        .child(if count > 99 {
                            "99+".to_owned()
                        } else {
                            count.to_string()
                        }),
                )
            })
            .into_any_element()
    }

    fn open_agent_feed_row(&mut self, row: &AgentFeedRow, cx: &mut Context<Self>) {
        if row.unread {
            self.mark_agent_activity(
                AgentActivityMark::Read,
                row.turn().into_iter().collect(),
                true,
                cx,
            );
        }
        if let Some(handle) = row.handle.clone() {
            self.open_sidebar_agent_tab(handle, row.workspace_id.clone(), row.tab_id.clone(), cx);
            return;
        }
        // Its terminal is gone, so its Worktree is the closest place to go.
        let locale = self.settings_menu_locale;
        let path = self
            .runtime_catalog
            .as_ref()
            .and_then(|catalog| {
                catalog
                    .workspaces
                    .iter()
                    .find(|row_| row_.id == row.workspace_id)
            })
            .and_then(|workspace| dunce::canonicalize(&workspace.path).ok());
        let Some(path) = path else {
            self.global_agent_control_status =
                tr(locale, "The Worktree of this Agent is not available.");
            cx.notify();
            return;
        };
        let at_path =
            |view: &Self| dunce::canonicalize(view.model.root()).is_ok_and(|root| root == path);
        if !at_path(self) {
            self.switch_workspace_without_terminal(path.clone(), cx);
        }
        // An unsaved draft may have kept the current Worktree open. The switch
        // has said so already.
        if at_path(self) {
            self.return_from_agent_dashboard(cx);
            self.model
                .set_info_status(tr(locale, "This Agent has ended. Its Worktree is open."));
        }
        cx.notify();
    }

    fn agent_feed_menu(
        owner: gpui::WeakEntity<Self>,
        row: AgentFeedRow,
        locale: UiLocale,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |menu, _, cx| {
            let chat = owner
                .upgrade()
                .and_then(|view| view.read(cx).tab_agent_item(&row.tab_id, owner.clone()));
            let item = |label: &str, mark: AgentActivityMark, turn: Option<AgentTurn>| {
                let owner = owner.clone();
                PopupMenuItem::new(tr(locale, label))
                    .disabled(turn.is_none())
                    .on_click(move |_, _, cx| {
                        let turns = turn.clone().into_iter().collect();
                        let _ = owner.update(cx, |view, cx| {
                            view.mark_agent_activity(mark, turns, true, cx);
                        });
                    })
            };
            menu.item(if row.unread {
                item("Mark as Read", AgentActivityMark::Read, row.turn())
            } else {
                item("Mark as Unread", AgentActivityMark::Unread, row.turn())
            })
            .item(item("Clear", AgentActivityMark::Clear, row.clearable()))
            .when_some(chat, |menu, chat| menu.item(chat))
        }
    }
}

/// Switches between the list and the board. Nothing with an older Host, which
/// only has the board.
pub(super) fn view_toggle(view: &Workbench, cx: &mut Context<Workbench>) -> Option<Button> {
    view.agent_activity.supported().then(|| {
        let label = if view.agent_activity.show_board {
            "Show List"
        } else {
            "Show Board"
        };
        native_components::compact_action(
            "global-agent-view-toggle",
            tr(view.settings_menu_locale, label),
            true,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.clear_dashboard_popup_state();
            view.agent_activity.show_board = !view.agent_activity.show_board;
            cx.notify();
        }))
    })
}

pub(super) fn feed(
    view: &Workbench,
    search: &str,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let locale = view.settings_menu_locale;
    let ui = &view.agent_activity;
    let all = view.agent_feed_rows();
    let empty = all.is_empty();
    let mut projects: Vec<(String, String)> = Vec::new();
    for row in &all {
        if !row.project_id.is_empty() && !projects.iter().any(|(id, _)| *id == row.project_id) {
            projects.push((row.project_id.clone(), row.project.clone()));
        }
    }
    projects.sort_by_key(|(_, name)| name.to_lowercase());
    // A project whose last row went away must not leave an empty page behind.
    let project = projects.iter().find(|(id, _)| *id == ui.project).cloned();
    let scoped: Vec<AgentFeedRow> = all
        .into_iter()
        .filter(|row| {
            project.as_ref().is_none_or(|(id, _)| *id == row.project_id)
                && (!ui.unread_only || row.wants_attention())
                && row.matches(search)
        })
        .collect();
    let selected_types = ui.type_filter.snapshot();
    let type_options = build_agent_type_filter_options(
        scoped.iter().map(|row| row.agent_type.as_str()),
        &selected_types,
        |key| filter_agent_label(locale, key),
    );
    let selected_labels: Vec<String> = type_options
        .iter()
        .filter(|option| option.selected)
        .map(|option| option.label.clone())
        .collect();
    let rows: Vec<AgentFeedRow> = scoped
        .into_iter()
        .filter(|row| ui.type_filter.matches(&row.agent_type))
        .collect();
    let unread: Vec<AgentTurn> = rows
        .iter()
        .filter(|row| row.unread)
        .filter_map(AgentFeedRow::turn)
        .collect();
    let clearable: Vec<AgentTurn> = rows.iter().filter_map(AgentFeedRow::clearable).collect();
    let mut items = Vec::with_capacity(rows.len() + 3);
    let mut last = None;
    for row in &rows {
        if last != Some(row.group) {
            last = Some(row.group);
            let count = rows.iter().filter(|other| other.group == row.group).count();
            items.push(FeedItem::Group(row.group, count));
        }
        items.push(FeedItem::Row(Box::new(row.clone())));
    }

    let owner = cx.entity().downgrade();
    let selected = project
        .as_ref()
        .map(|(id, _)| id.clone())
        .unwrap_or_default();
    let filters = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            native_components::select_trigger(
                "agent-feed-project",
                project
                    .map(|(_, name)| name)
                    .unwrap_or_else(|| tr(locale, "All Projects")),
                false,
            )
            .small()
            .dropdown_menu(move |mut menu, _, _| {
                let all = (String::new(), tr(locale, "All Projects"));
                for (id, name) in std::iter::once(&all).chain(&projects) {
                    let (owner, id) = (owner.clone(), id.clone());
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(id == selected)
                            .on_click(move |_, _, cx| {
                                let id = id.clone();
                                let _ = owner.update(cx, |view, cx| {
                                    view.agent_activity.project = id;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                view.native_popup_menu_open = *open;
                cx.notify();
            })),
        )
        .child(
            native_components::choice_button(
                "agent-feed-unread-only",
                tr(locale, "Unread Only"),
                ui.unread_only,
                true,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.agent_activity.unread_only = !view.agent_activity.unread_only;
                cx.notify();
            })),
        )
        .child(
            native_components::compact_action(
                "agent-feed-read-all",
                tr(locale, "Mark All as Read"),
                !unread.is_empty(),
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.mark_agent_activity(AgentActivityMark::Read, unread.clone(), true, cx);
            })),
        )
        .child(
            native_components::compact_action(
                "agent-feed-clear",
                tr(locale, "Clear Finished"),
                !clearable.is_empty(),
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.mark_agent_activity(AgentActivityMark::Clear, clearable.clone(), true, cx);
            })),
        );

    let toggle_owner = cx.entity().downgrade();
    let clear_owner = cx.entity().downgrade();
    let type_bar = agent_type_filter_bar(
        "agent-feed-type-filter",
        &type_options,
        locale,
        move |key, cx| {
            let _ = toggle_owner.update(cx, |view, cx| {
                view.agent_activity.type_filter.toggle(&key);
                cx.notify();
            });
        },
        move |cx| {
            let _ = clear_owner.update(cx, |view, cx| {
                view.agent_activity.type_filter.clear();
                cx.notify();
            });
        },
    );
    let body = if items.is_empty() {
        if !selected_types.is_empty() {
            let clear_empty_owner = cx.entity().downgrade();
            filtered_agent_types_empty(
                "agent-feed-type-filter-empty-clear",
                &selected_labels,
                locale,
                move |cx| {
                    let _ = clear_empty_owner.update(cx, |view, cx| {
                        view.agent_activity.type_filter.clear();
                        cx.notify();
                    });
                },
            )
        } else {
            let message = if empty {
                "No Agent activity yet."
            } else {
                "No Agents match."
            };
            div()
                .py_3()
                .text_sm()
                .text_color(rgb(MUTED))
                .child(tr(locale, message))
                .into_any_element()
        }
    } else {
        let mut lane = ui.lane.borrow_mut();
        lane.reconcile(
            items
                .iter()
                .map(|item| LaneRow {
                    key: item.key(),
                    layout: (),
                })
                .collect(),
            false,
        );
        let state = lane.list.clone();
        drop(lane);
        let items = Rc::new(items);
        gpui::list(
            state,
            cx.processor(move |view, index: usize, _, cx| match items.get(index) {
                Some(FeedItem::Group(group, count)) => div()
                    .pt_3()
                    .pb_1()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(format!("{} ({count})", tr(locale, group.label())))
                    .into_any_element(),
                Some(FeedItem::Row(row)) => {
                    let agent = view.agent_activity.rooms.of(&row.tab_id);
                    let in_chat = agent.is_some_and(|agent| agent.link == RoomAgentLink::Followed);
                    feed_row(row, in_chat, locale, cx)
                }
                None => div().into_any_element(),
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };
    div()
        .id("agent-feed")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(filters)
        .children(type_bar)
        .child(body)
        .into_any_element()
}

fn feed_row(
    row: &AgentFeedRow,
    in_chat: bool,
    locale: UiLocale,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let wants = row.wants_attention();
    let dot = match row.group {
        AgentFeedGroup::NeedsYou => AGENT_WAITING,
        _ => AGENT_DONE,
    };
    let opened = row.clone();
    let id = |part: &str| gpui::SharedString::from(format!("agent-feed-{part}:{}", row.tab_id));
    let place = if row.project.is_empty() {
        row.workspace.clone()
    } else {
        format!("{} / {}", row.project, row.workspace)
    };
    let text = agent_preview_text(&row.text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let tag = |label: &str| native_components::status_tag(tr(locale, label), ELEVATED, MUTED);
    div()
        .w_full()
        .min_w_0()
        .px_2()
        .py_1()
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .hover(|style| style.bg(rgb(PANEL)))
        .child(
            div()
                .id(id("open"))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, _, cx| view.open_agent_feed_row(&opened, cx)))
                .child(
                    div()
                        .size(px(8.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .when(wants, |mark| mark.bg(rgb(dot))),
                )
                .child(native_agent_quota_ui::sidebar_agent_identity_icon(
                    &row.agent_type,
                    wants,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .when(wants, |title| {
                                            title.font_weight(gpui::FontWeight::SEMIBOLD)
                                        })
                                        .child(row.title.clone()),
                                )
                                .when(row.assigned, |line| line.child(tag("Assigned")))
                                .when(in_chat, |line| {
                                    let label = management_tr(locale, "In the Chat");
                                    line.child(native_components::status_tag(
                                        label, ELEVATED, MUTED,
                                    ))
                                })
                                .when(row.interrupted, |line| line.child(tag("Interrupted"))),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(place),
                        )
                        .when(!text.is_empty(), |lines| {
                            lines.child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(text),
                            )
                        }),
                )
                .when(row.at > 0, |line| {
                    line.child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(native_git_graph_rows_ui::relative_commit_time(
                                row.at / 1_000_000,
                                chrono::Utc::now().timestamp(),
                                locale,
                            )),
                    )
                }),
        )
        .child(
            icon_button(id("more"), UiIcon::More, tr(locale, "More Actions"), false)
                .dropdown_menu(Workbench::agent_feed_menu(
                    cx.entity().downgrade(),
                    row.clone(),
                    locale,
                ))
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.native_popup_menu_open = *open;
                    cx.notify();
                })),
        )
        .into_any_element()
}
