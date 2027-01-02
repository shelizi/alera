//! Who works on something in the group chat, and what they say meanwhile.
use super::{
    busy_motion::{BusySign, Motion},
    center_tabs::BotChatEvent,
    markdown_view::markdown_blocks,
    rooms_board::RoomPanel,
    rooms_kinds::EntryKind,
    rooms_undo::undo_items,
    rooms_waiting::{spot, MOST_LIST},
    transcript_rows::duration_text,
    transcript_view::column,
    *,
};
use alera_gpui_desktop::{
    management_bot_work::{Assignment, AssignmentState},
    management_cache::Cache,
    management_rooms::{RoomMessage, RoomState},
    visual_tokens::AGENT_WORKING,
};
use gpui_kit::component::menu::DropdownMenu as _;

const NOT_SET: &str = "The setting could not be changed. Try again.";

/// A kind of thing that the line counts. Each can be listed alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WorkPart {
    Waiting,
    QuotaPaused,
    Working,
    Checking,
    Unchecked,
    Open,
    Own,
    Others,
    Todos,
}

/// Whether the list is open and what it shows after a press on a part of the
/// line, or on the button for all. The same again closes it.
fn pressed(
    open: bool,
    shown: Option<WorkPart>,
    part: Option<WorkPart>,
) -> (bool, Option<WorkPart>) {
    let same = open && shown == part;
    (!same, part.filter(|_| !same))
}

/// Where someone can be seen working.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RoomPlace {
    Terminal { workspace: String, tab: String },
    Chat(String),
}

/// Someone who has a message or a task right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RoomBusy {
    /// Empty beside a message, which already names the Agent.
    pub name: String,
    /// What it works on, or empty when nobody knows.
    pub title: String,
    /// Shows an approval or a question instead of working.
    pub waits: bool,
    pub since: Option<String>,
    pub place: Option<RoomPlace>,
    /// Set for a Bot, whose answer can be stopped.
    pub bot: Option<String>,
    pub item: Option<Assignment>,
    pub cache: Option<Cache>,
}

impl RoomBusy {
    pub(super) fn worker(item: &Assignment) -> Self {
        // A closed Agent has no Terminal until it is opened again.
        let gone = item.can_reopen || item.state == AssignmentState::Lost;
        Self {
            name: item.profile_name.clone(),
            title: item.title.clone(),
            waits: item.waits(),
            since: item.active_since.clone().filter(|_| item.is_busy()),
            place: item
                .tab_id
                .clone()
                .filter(|_| !gone)
                .map(|tab| RoomPlace::Terminal {
                    workspace: item.workspace_id.clone(),
                    tab,
                }),
            bot: None,
            item: Some(item.clone()),
            cache: item.cache.clone(),
        }
    }
}

/// None when nobody knows, and when a clock is behind.
pub(super) fn elapsed(since: Option<&str>) -> Option<String> {
    let since = chrono::DateTime::parse_from_rfc3339(since?).ok()?;
    let spent = chrono::Utc::now().signed_duration_since(since);
    Some(duration_text(u64::try_from(spent.num_milliseconds()).ok()?))
}

pub(super) fn busy_label(waits: bool) -> (&'static str, u32) {
    if waits {
        ("Waits for Your Answer", AGENT_WAITING)
    } else {
        ("Working", AGENT_WORKING)
    }
}

fn waiting_sign() -> gpui::AnyElement {
    let sign = icon(UiIcon::ShieldQuestion, 14., AGENT_WAITING);
    sign.flex_shrink_0().into_any_element()
}

fn tinted(color: u32) -> gpui::HighlightStyle {
    gpui::HighlightStyle {
        color: Some(rgb(color).into()),
        ..Default::default()
    }
}

impl NativeManagementPanel {
    /// A Bot is seen in its chat and an Agent in its Terminal.
    pub(super) fn busy_worker(&self, item: &Assignment) -> RoomBusy {
        let bot = item.worker_bot_id.as_ref();
        let chat = bot.and_then(|bot| self.rooms.page.chat_of("", bot));
        let mut one = RoomBusy::worker(item);
        one.place = one.place.or(chat.cloned().map(RoomPlace::Chat));
        one
    }

    /// Localized quota-wait label with local `HH:MM` estimate when known.
    pub(super) fn quota_wait_text(
        &self,
        pause: &alera_gpui_desktop::management_bot_work::QuotaPause,
    ) -> String {
        match pause.estimated_time_hh_mm() {
            Some(time) => self.tf("Waiting for Quota Reset, Est. {time}", &[("time", &time)]),
            None => self.t("Waiting for Quota Reset"),
        }
    }

    /// Where the replacement assignment lives, if known.
    pub(super) fn handover_place(&self, assignment_id: &str) -> Option<RoomPlace> {
        let from_state = self
            .rooms
            .state
            .iter()
            .flat_map(|state| state.workers.iter())
            .find(|worker| worker.id == assignment_id);
        let from_board = self
            .rooms
            .board
            .items
            .iter()
            .flatten()
            .find(|worker| worker.id == assignment_id);
        let item = from_state.or(from_board)?;
        RoomBusy::worker(item).place
    }

    /// Workers currently paused for quota or rate limit.
    pub(super) fn room_quota_paused(&self) -> Vec<RoomBusy> {
        self.rooms
            .state
            .iter()
            .flat_map(|state| state.workers.iter())
            .filter(|worker| worker.quota_pause.is_some() && worker.handed_over_to.is_none())
            .map(|item| self.busy_worker(item))
            .collect()
    }

    /// Everyone who works, the lead and the Bots first. Whoever needs the user
    /// is in the section above instead.
    pub(super) fn room_busy(&self) -> Vec<RoomBusy> {
        let mut bots = Vec::<(String, String, String)>::new();
        for message in &self.rooms.page.messages {
            let sent = message.sent().into_iter();
            for target in sent.filter(|each| each.answers()).map(|each| each.target) {
                if !target.bot {
                    continue;
                }
                bots.retain(|(id, ..)| *id != target.id);
                let said = alera_core::chat_card::words(&message.text);
                let title = said.trim().lines().next().unwrap_or_default();
                bots.push((target.id, target.name, title.to_owned()));
            }
        }
        let lead = self.known_lead().filter(|lead| lead.works);
        if let Some(lead) = lead {
            if bots.iter().all(|(id, ..)| *id != lead.id) {
                bots.insert(0, (lead.id.clone(), lead.name.clone(), String::new()));
            }
        }
        let asks = self
            .rooms
            .state
            .as_ref()
            .map(RoomState::waiting_for_approval);
        let asks = asks.unwrap_or_default();
        bots.retain(|(id, ..)| asks.iter().all(|one| one.bot != *id));
        let bots = bots.into_iter().map(|(id, name, title)| RoomBusy {
            name,
            title,
            place: self
                .rooms
                .page
                .chat_of("", &id)
                .cloned()
                .map(RoomPlace::Chat),
            cache: lead
                .filter(|lead| lead.id == id)
                .and_then(|lead| lead.cache.clone()),
            bot: Some(id),
            ..Default::default()
        });
        let state = self.rooms.state.iter();
        let workers = state.flat_map(|state| {
            let busy = |id: &String| state.reachable.contains(id);
            let mut workers = state.workers.iter().collect::<Vec<_>>();
            workers.retain(|worker| {
                worker.is_busy()
                    && !worker.waits()
                    && worker.quota_pause.is_none()
                    && worker.handed_over_to.is_none()
                    && busy(&worker.id)
            });
            workers
        });
        let workers = workers.map(|item| self.busy_worker(item));
        bots.chain(workers).collect()
    }

    /// Who works on this message, or else what became of it.
    pub(super) fn room_progress(
        &self,
        message: &RoomMessage,
    ) -> (Option<RoomBusy>, Option<&'static str>) {
        let label = message.delivery_label();
        if message.delivery.as_deref() == Some("answering") && message.problem.is_none() {
            return (Some(RoomBusy::default()), None);
        }
        let page = self.rooms.page_with(&message.id);
        let told = message.target.as_ref().filter(|target| !target.bot);
        let told = told
            .filter(|_| page.open_messages().contains(message.id.as_str()))
            .and_then(|target| page.workers.get(&target.id));
        match told {
            Some(worker) if worker.is_busy() => (
                Some(RoomBusy {
                    waits: worker.waits(),
                    since: worker.active_since.clone(),
                    ..Default::default()
                }),
                None,
            ),
            Some(worker) if worker.silent => {
                (None, Some("Delivered, This Agent Reports No Progress"))
            }
            _ => (None, label),
        }
    }

    pub(super) fn busy_sign(&self, waits: bool) -> gpui::AnyElement {
        if waits {
            return waiting_sign();
        }
        let sign = self.motion.sign(Motion::Spinner);
        div().flex_shrink_0().child(sign).into_any_element()
    }

    /// Says beside a message that an Agent works, and for how long.
    pub(super) fn busy_mark(&self, busy: &RoomBusy) -> gpui::Div {
        let (label, color) = busy_label(busy.waits);
        let time = elapsed(busy.since.as_deref()).filter(|_| !busy.waits);
        let sign = if busy.waits {
            waiting_sign()
        } else {
            BusySign(Motion::Spinner).into_any_element()
        };
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .text_color(rgb(color))
            .child(sign)
            .child(div().min_w_0().truncate().child(self.t(label)))
            .children((!busy.waits).then(|| BusySign(Motion::Dots)))
            .children(time)
    }

    /// The same where there is no room for words.
    pub(super) fn busy_time(&self, busy: &RoomBusy) -> gpui::Div {
        let (_, color) = busy_label(busy.waits);
        let time = elapsed(busy.since.as_deref()).filter(|_| !busy.waits);
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(6.))
            .text_color(rgb(color))
            .child(match busy.waits {
                true => waiting_sign(),
                false => BusySign(Motion::Spinner).into_any_element(),
            })
            .children(time)
    }

    /// What the one line says, in parts with their colors.
    pub(super) fn working_summary(&self, busy: &[RoomBusy]) -> Vec<(String, u32)> {
        let mut parts = self.waiting_summary(busy.is_empty());
        match busy {
            [] => {}
            [only] => {
                let known = [&only.name, &only.title].into_iter();
                let known = known.filter(|word| !word.is_empty());
                parts.extend(known.map(|word| (word.clone(), MUTED)));
                parts.push((self.t("Working"), AGENT_WORKING));
            }
            several => {
                let count = several.len().to_string();
                parts.push((
                    self.tf("{count} Working", &[("count", &count)]),
                    AGENT_WORKING,
                ));
            }
        }
        parts
    }

    pub(super) fn open_room_place(&mut self, place: RoomPlace, cx: &mut Context<Self>) {
        match place {
            RoomPlace::Terminal { workspace, tab } => {
                cx.emit(BotChatEvent::OpenWorker { workspace, tab });
            }
            RoomPlace::Chat(chat) => self.open_room_chat(chat, cx),
        }
    }

    /// Opens the list for one kind, or for all without one. The same again
    /// closes it.
    fn toggle_working(&mut self, part: Option<WorkPart>, cx: &mut Context<Self>) {
        let rooms = &mut self.rooms;
        (rooms.working_open, rooms.working_part) =
            pressed(rooms.working_open, rooms.working_part, part);
        self.remeasure_listed();
        cx.notify();
    }

    /// Everyone who works, above the composer, so a silent Agent does not look
    /// like one that got nothing. One line until it is opened, however many
    /// there are. Finished work follows until it is checked, and keeps the line there
    /// when nobody works. Only the button of a row leaves the chat.
    pub(super) fn room_working(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (busy, reports) = (self.room_busy(), self.room_reports());
        let quota_paused = self.room_quota_paused();
        let waiting = self.waiting_count();
        let other = self.other_running_agents();
        let todos = self.room_todo_section(cx);
        if busy.is_empty()
            && quota_paused.is_empty()
            && reports.is_empty()
            && waiting == 0
            && other.is_empty()
            && todos.is_none()
        {
            return None;
        }
        // What waits for the user, who asks the lead, or ends it without one.
        let (waits, checked): (Vec<_>, Vec<_>) = reports
            .iter()
            .cloned()
            .partition(|(item, _)| item.waits_for_user());
        let (checking, asked): (Vec<_>, Vec<_>) = checked
            .into_iter()
            .partition(|(item, _)| item.is_being_checked());
        let checks = !checking.is_empty();
        let tint = if waits.is_empty() { MUTED } else { AGENT_DONE };
        let (unchecked, own): (Vec<_>, Vec<_>) = waits
            .into_iter()
            .partition(|(item, _)| item.lead_check.is_some());
        let finished = [
            (
                WorkPart::Checking,
                "The Lead Is Checking",
                "The Lead Is Checking {count}",
                checking,
                AGENT_WORKING,
            ),
            (
                WorkPart::Unchecked,
                "Waiting for the Lead to Check",
                "{count} Waiting for the Lead to Check",
                asked,
                MUTED,
            ),
            (
                WorkPart::Open,
                "Not Checked Yet",
                "{count} Not Checked Yet",
                unchecked,
                AGENT_DONE,
            ),
            (
                WorkPart::Own,
                "Not Marked as Done",
                "{count} Not Marked as Done",
                own,
                AGENT_DONE,
            ),
        ];
        let todo_label = todos.as_ref().map(|(label, _)| label.clone());
        // What the line says, one part for each kind.
        let mut parts = Vec::<(WorkPart, Vec<(String, u32)>)>::new();
        let mut asked_words = self.working_summary(&busy);
        let working = asked_words.split_off(self.waiting_summary(busy.is_empty()).len());
        for (kind, words) in [
            (WorkPart::Waiting, asked_words),
            (WorkPart::Working, working),
        ] {
            if !words.is_empty() {
                parts.push((kind, words));
            }
        }
        if !quota_paused.is_empty() {
            let count = quota_paused.len().to_string();
            parts.push((
                WorkPart::QuotaPaused,
                vec![(
                    self.tf("{count} Waiting for Quota Reset", &[("count", &count)]),
                    AGENT_WAITING,
                )],
            ));
        }
        for (kind, _, words, some, color) in &finished {
            if !some.is_empty() {
                let count = some.len().to_string();
                parts.push((*kind, vec![(self.tf(words, &[("count", &count)]), *color)]));
            }
        }
        if parts.is_empty() && !other.is_empty() {
            let words = vec![(self.t("Other Running Agents"), MUTED)];
            parts.push((WorkPart::Others, words));
        }
        if let Some(label) = todo_label {
            parts.push((WorkPart::Todos, vec![(label, MUTED)]));
        }
        // A kind that is gone takes its list with it.
        let part = self.rooms.working_part;
        let gone = part.is_some_and(|kind| !parts.iter().any(|(one, _)| *one == kind));
        if gone {
            let owner = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |panel, cx| {
                    panel.rooms.working_open = false;
                    panel.rooms.working_part = None;
                    cx.notify();
                });
            });
        }
        let open = self.rooms.working_open && !gone;
        let shows = |kind: WorkPart| part.is_none_or(|one| one == kind);
        let only = busy.first().filter(|_| busy.len() == 1);
        let time = only.and_then(|one| elapsed(one.since.as_deref()));
        let idle = busy.is_empty() && !checks;
        let list = if open {
            // Of the waiting ones, a card has to fit.
            let cards = waiting > 0 && shows(WorkPart::Waiting);
            let height = self.list_height(if cards { MOST_LIST } else { 200. });
            let asks = shows(WorkPart::Waiting).then(|| self.waiting_section(cx));
            let rows = busy.iter().enumerate().filter(|_| shows(WorkPart::Working));
            let rows: Vec<_> = rows
                .map(|(index, one)| self.working_row(waiting + index, one, cx))
                .collect();
            let quota_rows: Vec<_> = quota_paused
                .iter()
                .enumerate()
                .filter(|_| shows(WorkPart::QuotaPaused))
                .map(|(index, one)| self.working_row(waiting + busy.len() + index, one, cx))
                .collect();
            let mixed = shows(WorkPart::Working)
                && !busy.is_empty()
                && (waiting > 0 || !quota_paused.is_empty() || !reports.is_empty());
            let show_quota_heading = shows(WorkPart::QuotaPaused) && !quota_paused.is_empty();
            let lead_todos = todos
                .filter(|_| shows(WorkPart::Todos))
                .map(|(label, rows)| div().child(self.list_heading(&label)).child(rows));
            Some(
                div()
                    .id("management-room-working-list")
                    .max_h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.rooms.waiting_scroll)
                    .children(asks.into_iter().flatten())
                    .children(mixed.then(|| self.list_heading(&self.t("Working"))))
                    .children(rows)
                    .children(
                        show_quota_heading
                            .then(|| self.list_heading(&self.t("Waiting for Quota Reset"))),
                    )
                    .children(quota_rows)
                    .children(
                        finished
                            .iter()
                            .filter(|(kind, _, _, some, _)| !some.is_empty() && shows(*kind))
                            .map(|(_, label, _, some, _)| {
                                let rows = some.iter().map(|one| self.report_row(one, cx));
                                div()
                                    .child(self.list_heading(&self.t(label)))
                                    .children(rows.collect::<Vec<_>>())
                            })
                            .collect::<Vec<_>>(),
                    )
                    .children((!other.is_empty() && shows(WorkPart::Others)).then(|| {
                        let problem = self.rooms.agents.problem.map(|problem| {
                            div()
                                .px(px(6.))
                                .py_1()
                                .text_xs()
                                .text_color(rgb(AGENT_BLOCKED))
                                .child(self.t(problem))
                        });
                        let rows = other.iter().map(|agent| {
                            div().px(px(6.)).text_xs().child(self.room_agent_row(
                                agent,
                                "room-other-agent",
                                cx,
                            ))
                        });
                        div()
                            .id("management-room-other-agents")
                            .child(self.list_heading(&self.t("Other Running Agents")))
                            .children(problem)
                            .children(rows.collect::<Vec<_>>())
                    }))
                    .children(lead_todos),
            )
        } else {
            None
        };
        let last = parts.len().saturating_sub(1);
        let segments = parts.iter().enumerate().map(|(index, (kind, words))| {
            let kind = *kind;
            let (mut text, mut marks) = (String::new(), Vec::new());
            for (word, color) in words {
                if !text.is_empty() {
                    text.push_str(" · ");
                }
                let from = text.len();
                text.push_str(word);
                marks.push((from..text.len(), tinted(*color)));
            }
            let selected = open && part == Some(kind);
            let tip = self.t(if selected {
                "Collapse"
            } else {
                "Show Only This Kind"
            });
            let moves = kind == WorkPart::Working && !idle;
            let time = time.clone().filter(|_| kind == WorkPart::Working);
            let button = Button::new(("management-room-working-part", kind as usize))
                .ghost()
                .xsmall()
                .compact()
                .h(px(24.))
                .max_w_full()
                .selected(selected)
                .tooltip(tip)
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(gpui::StyledText::new(text).with_highlights(marks)),
                        )
                        .children(moves.then(|| self.motion.sign(Motion::Dots)))
                        .children(time.map(|time| div().flex_shrink_0().child(time))),
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.toggle_working(Some(kind), cx);
                }));
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(2.))
                // Only what says what it is about is long.
                .max_w(gpui::relative(if words.len() > 1 { 0.55 } else { 1. }))
                .child(button)
                .children((index < last).then(|| div().flex_shrink_0().child("·")))
        });
        let segments = segments.collect::<Vec<_>>();
        let all = open && part.is_none();
        let chevron = if all {
            UiIcon::ChevronDown
        } else {
            UiIcon::ChevronUp
        };
        let all_button = div()
            .flex_shrink_0()
            .relative()
            .child(
                Button::new("management-room-working-all")
                    .ghost()
                    .xsmall()
                    .compact()
                    .h(px(24.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_xs()
                            .text_color(rgb(rooms_view::LINK))
                            .child(self.t(if all { "Collapse" } else { "Expand All" }))
                            .child(icon(chevron, 14., rooms_view::LINK)),
                    )
                    .on_click(cx.listener(|panel, _, _, cx| panel.toggle_working(None, cx))),
            )
            .children(spot("list:line"));
        let line = div()
            .id("management-room-working")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .py(px(2.))
            .text_xs()
            .text_color(rgb(MUTED))
            .child(match idle && waiting == 0 {
                true => icon(UiIcon::Checks, 14., tint)
                    .flex_shrink_0()
                    .into_any_element(),
                false => self.busy_sign(waiting > 0),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(2.))
                    .children(segments)
                    .child(all_button),
            );
        let covered = self.rooms.panel == RoomPanel::Board;
        let board = (self.room_can("board") && !covered).then(|| {
            action("management-room-board", self.t("Board"), true)
                .xsmall()
                .on_click(
                    cx.listener(|panel, _, _, cx| panel.show_room_panel(RoomPanel::Board, cx)),
                )
        });
        let line = div()
            .flex()
            .flex_shrink_0()
            .min_w_0()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(line)
            .children(board.map(|board| board.flex_shrink_0()));
        Some(column(
            self.motion
                .ground(idle, idle && waiting == 0)
                .w_full()
                .min_w_0()
                .px(px(6.))
                .py(px(2.))
                .flex()
                .flex_col()
                .children(list)
                .child(line),
        ))
    }

    pub(super) fn working_row(
        &self,
        index: usize,
        one: &RoomBusy,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let handover = one
            .item
            .as_ref()
            .and_then(|item| item.handed_over_to.as_ref());
        let quota_pause = one
            .item
            .as_ref()
            .and_then(|item| item.quota_pause.as_ref())
            .filter(|_| handover.is_none());
        let (state, sign_el) = if let Some(h) = handover {
            (
                self.tf("Handed Over to {agent}", &[("agent", &h.profile_name)]),
                icon(UiIcon::ArrowRight, 14., MUTED)
                    .flex_shrink_0()
                    .into_any_element(),
            )
        } else if let Some(pause) = quota_pause {
            (
                self.quota_wait_text(pause),
                icon(UiIcon::Gauge, 14., AGENT_WAITING)
                    .flex_shrink_0()
                    .into_any_element(),
            )
        } else {
            let (label, _) = busy_label(one.waits);
            (self.t(label), self.busy_sign(one.waits))
        };
        let state_tip = state.clone();
        let sign = div()
            .id(("room-busy-state", index))
            .flex_shrink_0()
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(state_tip.clone()).build(window, cx)
            })
            .child(sign_el);
        let mut text = one.name.clone();
        let mut name = tinted(if one.waits || quota_pause.is_some() {
            AGENT_WAITING
        } else {
            TEXT
        });
        name.font_weight = Some(gpui::FontWeight::MEDIUM);
        let marks = [(0..text.len(), name)];
        let asks = one.item.as_ref().and_then(|item| item.approval.as_ref());
        let title = asks.map_or(&one.title, |asks| &asks.title);
        if !title.is_empty() {
            text.push_str(" · ");
            text.push_str(title);
        }
        if handover.is_some() || quota_pause.is_some() {
            text.push_str(" · ");
            text.push_str(&state);
        }
        let mut buttons = self.work_buttons(&format!("room-busy-{index}"), one, cx);
        if let Some(h) = handover {
            if let Some(place) = self.handover_place(&h.assignment_id) {
                let id = gpui::SharedString::from(format!("room-busy-{index}-handover"));
                buttons.push(
                    action(id, h.profile_name.clone(), true)
                        .xsmall()
                        .flex_shrink_0()
                        .child(icon(UiIcon::External, 12., MUTED).flex_shrink_0())
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.open_room_place(place.clone(), cx);
                        })),
                );
            }
        }
        let cache = one.cache.as_ref().and_then(|cache| {
            let sized = !self.rooms.narrow.get();
            self.cache_time(format!("room-busy-cache-{index}"), cache, sized, false, cx)
        });
        let time = elapsed(one.since.as_deref());
        let place = self.work_place(one.item.as_ref());
        let narrow = self.rooms.narrow.get();
        let (behind, below) = if narrow { (None, place) } else { (place, None) };
        // The title needs the room more than the time of the cache.
        let (cache, cache_below) = if below.is_some() {
            (None, cache)
        } else {
            (cache, None)
        };
        // What stands behind only gets what the title leaves.
        let rest = div().flex_1().min_w_0().truncate().children(behind);
        let line = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .min_h(px(28.))
            .child(sign)
            .child(
                div()
                    .when(narrow, |title| title.flex_1())
                    .min_w_0()
                    .truncate()
                    .child(gpui::StyledText::new(text).with_highlights(marks)),
            )
            .children((!narrow).then_some(rest))
            .children(cache)
            .children(time.map(|time| div().flex_shrink_0().child(time)))
            .children(buttons);
        let from = one
            .item
            .as_ref()
            .and_then(|item| item.from.as_ref())
            .map(|name| {
                div()
                    .pl(px(20.))
                    .text_xs()
                    .child(self.tf("From {name}", &[("name", name)]))
            });
        let remote_place = one
            .item
            .as_ref()
            .and_then(|item| self.remote_place_label(item))
            .map(|label| div().pl(px(20.)).text_xs().child(label));
        let remote_note = one
            .item
            .as_ref()
            .and_then(|item| self.remote_status_note(item))
            .map(|note| {
                div()
                    .pl(px(20.))
                    .text_xs()
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(note)
            });
        let below = below.map(|place| {
            div()
                .flex()
                .items_center()
                .pl(px(20.))
                .pb_1()
                .child(div().flex_1().min_w_0().truncate().child(place))
                .children(cache_below)
        });
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .px(px(6.))
            .text_xs()
            .text_color(rgb(MUTED))
            .child(line)
            .children(from)
            .children(remote_place)
            .children(remote_note)
            .children(below)
    }

    /// The project and the worktree of a worker. A Bot has none.
    pub(super) fn work_place(&self, item: Option<&Assignment>) -> Option<String> {
        let item = item?;
        let project = self
            .room_name(&item.project_id)
            .or_else(|| {
                item.remote
                    .as_ref()
                    .map(|remote| format!("{} / {}", remote.host_name, remote.project_name))
            })
            .unwrap_or_default();
        let parts = [project.as_str(), item.workspace_name.as_str()];
        let parts = parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        (!parts.is_empty()).then(|| parts.join(" / "))
    }

    /// What a Bot is saying, below the newest message.
    pub(super) fn room_live_entry(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let at = index.checked_sub(self.rooms.page.messages.len());
        let Some((said, blocks)) = at.and_then(|at| self.rooms.live.get(at)) else {
            return div().into_any_element();
        };
        let prefix = format!("room-live-{}", said.bot);
        let entry = EntryKind::Progress
            .decorate(div(), false)
            .w_full()
            .min_w_0()
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(UiIcon::Bot, 14., MUTED).flex_shrink_0())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(said.name.clone()),
                    )
                    .child(self.busy_mark(&RoomBusy::default())),
            )
            .when(!blocks.is_empty(), |entry| {
                entry.child(div().min_w_0().pl(px(20.)).child(markdown_blocks(
                    self.locale,
                    blocks,
                    &prefix,
                    cx,
                )))
            })
            .when(!said.tool.is_empty(), |entry| {
                entry.child(
                    div()
                        .min_w_0()
                        .pl(px(20.))
                        .truncate()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(said.tool.clone()),
                )
            });
        let row = div().w_full().min_w_0().py(px(6.)).child(entry);
        column(row).into_any_element()
    }

    /// Whether everything an Agent says appears, or only its answers. An older
    /// Host has no choice.
    pub(super) fn room_replies_menu(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let live = self.rooms.state.as_ref()?.shows_live?;
        let choices = [
            (false, self.t("Final Answers Only")),
            (true, self.t("Show Everything Live")),
        ];
        let undo = self.undo_setting();
        let undo_words = [
            self.t("Undo Sending"),
            self.t("A message waits 3 seconds before it leaves."),
        ];
        let owner = cx.entity().downgrade();
        let kind = if live { UiIcon::Activity } else { UiIcon::Text };
        let menu = icon_button(
            "management-room-replies",
            kind,
            self.t("How Replies Appear"),
            live,
        )
        .disabled(self.rooms.busy)
        .dropdown_menu(move |menu, _, _| {
            let undo_owner = owner.clone();
            let menu = choices.iter().fold(menu, |menu, (value, label)| {
                let (owner, value) = (owner.clone(), *value);
                menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(value == live)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                let request = json!({"live":value});
                                panel.change_room(
                                    "setRoomLiveReplies",
                                    request,
                                    NOT_SET,
                                    |_, _, _| {},
                                    cx,
                                );
                            });
                        }),
                )
            });
            match undo {
                Some(on) => undo_items(menu, undo_words.clone(), on, undo_owner),
                None => menu,
            }
        });
        Some(menu.into_any_element())
    }
}

#[cfg(test)]
#[test]
fn management_room_time_is_only_shown_when_it_is_known() {
    assert_eq!(elapsed(None), None);
    assert_eq!(elapsed(Some("yesterday")), None);
    let at = |seconds| {
        let at = chrono::Utc::now() + chrono::Duration::seconds(seconds);
        elapsed(Some(&at.to_rfc3339()))
    };
    assert_eq!(at(60), None);
    assert!(at(-5).is_some());
}

#[cfg(test)]
#[test]
fn management_room_line_lists_one_kind_or_all() {
    let todos = Some(WorkPart::Todos);
    assert_eq!(pressed(false, None, todos), (true, todos));
    assert_eq!(pressed(true, todos, todos), (false, None));
    let working = Some(WorkPart::Working);
    assert_eq!(pressed(true, todos, working), (true, working));
    // One step from one kind to all, and from all to closed.
    assert_eq!(pressed(true, working, None), (true, None));
    assert_eq!(pressed(true, None, None), (false, None));
    assert_eq!(pressed(false, None, None), (true, None));
}
