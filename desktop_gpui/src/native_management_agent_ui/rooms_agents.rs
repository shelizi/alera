//! The open Agents in place of the messages. They are added to the chat here,
//! without going to their tabs.
use super::{
    agent_picker::agent_icon, rooms_board::RoomPanel, rooms_recipient::RoomOffer,
    rooms_working::busy_label, *,
};
use alera_gpui_desktop::{
    management_bot_work::WorkerActivity,
    management_room_agents::{read_room_agents, RoomAgent, RoomAgentLink},
    management_rooms::RoomTarget,
};
use std::collections::HashSet;

const INTERVAL: Duration = Duration::from_secs(3);
/// More are offered once a name is written.
const FIRST_OFFERS: usize = 3;

#[derive(Default)]
pub(super) struct RoomAgents {
    /// None until the Host has answered.
    pub items: Option<Vec<RoomAgent>>,
    failed: bool,
    /// Tabs whose Agent is being added or taken out.
    changing: HashSet<String>,
    pub problem: Option<&'static str>,
    asking: bool,
    asked: Option<Instant>,
}

impl RoomAgents {
    fn take(&mut self, answer: Option<Vec<RoomAgent>>) -> bool {
        let failed = answer.is_none();
        // What was read before stays.
        let items = answer.or_else(|| self.items.clone());
        let changed = self.failed != failed || self.items != items;
        self.failed = failed;
        self.items = items;
        changed
    }
}

impl NativeManagementPanel {
    /// Runs with the tick of the dock while the list is open, or somebody is
    /// being named.
    pub(super) fn refresh_room_agents(&mut self, cx: &mut Context<Self>) {
        if !self.open || !self.in_room() || !self.room_can("followAgents") {
            return;
        }
        let naming = || {
            let draft = self.room_draft()?.read(cx);
            draft.query().contains('@').then_some(())
        };
        let agents = &self.rooms.agents;
        let recent = agents.asked.is_some_and(|at| at.elapsed() < INTERVAL);
        let shown = self.mode == Mode::Chat && self.room_window_visible();
        if agents.asking
            || recent
            || !shown && self.room_panel() != RoomPanel::Agents && naming().is_none()
        {
            return;
        }
        self.rooms.agents.asking = true;
        self.rooms.agents.asked = Some(Instant::now());
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move { relay.request("roomAgents", json!({})).ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                let agents = &mut panel.rooms.agents;
                agents.asking = false;
                // An answer from before a change would undo it on screen.
                if !agents.changing.is_empty() {
                    agents.asked = None;
                } else if agents.take(answer.as_ref().and_then(read_room_agents)) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn change_room_agent(&mut self, agent: &RoomAgent, cx: &mut Context<Self>) {
        let Some((_, method, request)) = agent.change() else {
            return;
        };
        if !self.rooms.agents.changing.insert(agent.tab_id.clone()) {
            return;
        }
        self.rooms.agents.problem = None;
        cx.notify();
        let (relay, tab, failure) = (self.relay.clone(), agent.tab_id.clone(), agent.failure());
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move { relay.request(method, request).ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                let agents = &mut panel.rooms.agents;
                agents.changing.remove(&tab);
                match answer.as_ref().and_then(read_room_agents) {
                    Some(items) => {
                        agents.take(Some(items));
                    }
                    None => agents.problem = Some(failure),
                }
                panel.look_again(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Agents nobody added yet. The list stays short until a name is written.
    pub(super) fn joining_offers(&self, wanted: &str) -> Vec<RoomOffer> {
        if !self.room_can("followAgents") {
            return Vec::new();
        }
        let agents = self.rooms.agents.items.iter().flatten();
        let agents = agents.filter(|agent| agent.can_join()).map(|agent| {
            let note = self.t("Not in the chat yet, added when you send");
            let parts = [note, agent.agent.clone(), agent.place()].into_iter();
            let parts = parts.filter(|part| !part.is_empty());
            RoomOffer {
                target: RoomTarget {
                    bot: false,
                    id: agent.tab_id.clone(),
                    name: agent.name().to_owned(),
                },
                detail: parts.collect::<Vec<_>>().join(" · "),
                starts: false,
                project: false,
                insert: None,
                join: Some(agent.clone()),
            }
        });
        let found = agents.filter(|offer| offer.matches(wanted));
        let most = if wanted.is_empty() {
            FIRST_OFFERS
        } else {
            usize::MAX
        };
        found.take(most).collect()
    }

    pub(super) fn room_agents(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let agents = &self.rooms.agents;
        let shell = div()
            .id("management-room-agents-panel")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.panel_header("Agents in the Chat", cx));
        let muted = || div().text_xs().text_color(rgb(MUTED));
        let Some(items) = &agents.items else {
            let note = if agents.failed {
                "The Agents could not be loaded. Try again."
            } else {
                "Loading…"
            };
            return shell
                .child(muted().p_4().child(self.t(note)))
                .into_any_element();
        };
        let project = self.rooms.open.as_deref().filter(|open| !open.is_empty());
        let worktree = self.rooms.worktree.as_deref();
        // What works for the chat is listed as work already.
        let shown = items.iter().filter(|agent| {
            agent.link != RoomAgentLink::Work
                && project.is_none_or(|project| agent.project_id == project)
                && worktree.is_none_or(|worktree| agent.workspace_id == worktree)
        });
        let (inside, mut outside): (Vec<_>, Vec<_>) = shown.partition(|agent| agent.in_chat());
        // Whoever lost its work is what one most likely looks for.
        outside.sort_by_key(|agent| !agent.lost());
        let nothing = inside.is_empty() && outside.is_empty();
        let mut list = div()
            .id("management-room-agents")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(muted().child(self.t(
                "An Agent you add tells the chat when it finishes, asks or stops. It stays added when its conversation is resumed.",
            )));
        for (label, agents) in [("Not in the Chat", outside), ("In the Chat", inside)] {
            if !agents.is_empty() {
                let label = div()
                    .pt_2()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(self.t(label));
                let rows = agents
                    .into_iter()
                    .map(|agent| self.room_agent_row(agent, "room-agent", cx));
                list = list.child(label).children(rows.collect::<Vec<_>>());
            }
        }
        if nothing {
            list = list.child(
                muted()
                    .py_4()
                    .text_center()
                    .child(self.t("No other Agent is open.")),
            );
        }
        let problem = agents.problem.map(|problem| {
            let text = div().px_3().py_1().text_xs().text_color(rgb(AGENT_BLOCKED));
            text.child(self.t(problem))
        });
        shell.children(problem).child(list).into_any_element()
    }

    /// Running Agents that are not in the chat yet for the current filter.
    pub(super) fn other_running_agents(&self) -> Vec<RoomAgent> {
        if !self.room_can("followAgents") {
            return Vec::new();
        }
        let project = self.rooms.open.as_deref().filter(|open| !open.is_empty());
        let worktree = self.rooms.worktree.as_deref();
        self.rooms
            .agents
            .items
            .iter()
            .flatten()
            .filter(|agent| {
                !agent.in_chat()
                    && !agent.closed
                    && matches!(
                        agent.state,
                        WorkerActivity::Working | WorkerActivity::Waiting
                    )
                    && project.is_none_or(|project| agent.project_id == project)
                    && worktree.is_none_or(|worktree| agent.workspace_id == worktree)
            })
            .cloned()
            .collect()
    }

    pub(super) fn room_agent_row(
        &self,
        agent: &RoomAgent,
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let muted = || div().min_w_0().truncate().text_xs().text_color(rgb(MUTED));
        let busy = match agent.state {
            WorkerActivity::Working => Some(false),
            WorkerActivity::Waiting => Some(true),
            _ => None,
        };
        let (state_text, tint, quota_sign) = if let Some(pause) = agent.quota_pause.as_ref() {
            (self.quota_wait_text(pause), AGENT_WAITING, true)
        } else {
            let (label, tint) = match busy {
                _ if agent.closed => ("Tab Closed", MUTED),
                Some(waits) => busy_label(waits),
                None => (agent.quiet_label(), MUTED),
            };
            (self.t(label), tint, false)
        };
        let note = agent.problem_note();
        let note = note.or(agent.lost().then_some("Does Not Report to the Chat"));
        let told = agent.bot.as_deref();
        let told = told.map(|name| self.tf("Tells {name}", &[("name", name)]));
        let state = std::iter::once(state_text);
        let state = state.chain(note.map(|note| self.t(note))).chain(told);
        let state = state.collect::<Vec<_>>().join(" · ");
        let tint = if agent.lost() { AGENT_WAITING } else { tint };
        let place = [agent.agent.clone(), agent.place()].into_iter();
        let place = place.filter(|part| !part.is_empty()).collect::<Vec<_>>();
        let button = agent.change().map(|(label, ..)| {
            let id = gpui::SharedString::from(format!("{id_prefix}-{}", agent.tab_id));
            let free = !self.rooms.agents.changing.contains(&agent.tab_id);
            let agent = agent.clone();
            action(id, self.t(label), free)
                .on_click(cx.listener(move |panel, _, _, cx| panel.change_room_agent(&agent, cx)))
        });
        let sign = if quota_sign {
            Some(
                icon(UiIcon::Gauge, 12., AGENT_WAITING)
                    .flex_shrink_0()
                    .into_any_element(),
            )
        } else {
            busy.filter(|_| !agent.closed)
                .map(|waits| self.busy_sign(waits))
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .py_1()
            .child(agent_icon(&agent.agent_type, false))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(agent.name().to_owned()))
                    .child(muted().child(place.join(" · ")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .children(sign)
                            .child(muted().text_color(rgb(tint)).child(state)),
                    ),
            )
            .children(button)
    }
}
