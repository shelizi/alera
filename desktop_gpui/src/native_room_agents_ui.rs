//! Adds the Agent of a tab to the group chat from its menu, its row on the
//! Agents page, and above a Terminal that went on without the work it had.
use super::*;
use alera_gpui_desktop::{
    management_room_agents::{read_room_agents, RoomAgent},
    native_i18n::management_tr,
    workbench_toast::ToastTone,
};
use std::collections::HashSet;

const INTERVAL: Duration = Duration::from_secs(10);
/// An older Host does not know the request, and every try starts a process.
const UNSUPPORTED_INTERVAL: Duration = Duration::from_secs(60);

pub(crate) struct RoomAgentsUi {
    agents: Vec<RoomAgent>,
    loading: bool,
    pub(crate) next_poll: Instant,
    changing: HashSet<String>,
    /// Tabs whose notice was closed.
    closed: HashSet<String>,
}

impl RoomAgentsUi {
    pub(crate) fn new() -> Self {
        Self {
            agents: Vec::new(),
            loading: false,
            next_poll: Instant::now(),
            changing: HashSet::new(),
            closed: HashSet::new(),
        }
    }

    pub(crate) fn of(&self, tab: &str) -> Option<&RoomAgent> {
        self.agents.iter().find(|agent| agent.tab_id == tab)
    }
}

impl Workbench {
    pub(crate) fn poll_room_agents(&mut self, cx: &mut Context<Self>) {
        let ui = &self.agent_activity.rooms;
        if ui.loading || !ui.changing.is_empty() || Instant::now() < ui.next_poll {
            return;
        }
        let Some(relay) = self.agent_activity_relay() else {
            return;
        };
        let ui = &mut self.agent_activity.rooms;
        ui.loading = true;
        ui.next_poll = Instant::now() + UNSUPPORTED_INTERVAL;
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move {
                    relay.request("roomAgents", serde_json::json!({})).ok()
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let ui = &mut view.agent_activity.rooms;
                ui.loading = false;
                // An answer from before a change would undo it on screen.
                if !ui.changing.is_empty() {
                    return;
                }
                let agents = answer.as_ref().and_then(read_room_agents);
                if agents.is_some() {
                    ui.next_poll = ui.next_poll.min(Instant::now() + INTERVAL);
                }
                let agents = agents.unwrap_or_default();
                if ui.agents != agents {
                    ui.agents = agents;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn change_tab_agent(&mut self, tab: &str, cx: &mut Context<Self>) {
        let ui = &mut self.agent_activity.rooms;
        let Some(agent) = ui.of(tab).cloned() else {
            return;
        };
        let Some((_, method, request)) = agent.change() else {
            return;
        };
        if !ui.changing.insert(agent.tab_id.clone()) {
            return;
        }
        let Some(relay) = self.agent_activity_relay() else {
            self.agent_activity.rooms.changing.remove(tab);
            return;
        };
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move { relay.request(method, request).ok() })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let ui = &mut view.agent_activity.rooms;
                ui.changing.remove(&agent.tab_id);
                ui.next_poll = Instant::now() + INTERVAL;
                let (tone, message) = match answer.as_ref().and_then(read_room_agents) {
                    None => (ToastTone::Error, agent.failure()),
                    Some(agents) => {
                        ui.agents = agents;
                        let message = if agent.in_chat() {
                            "The Agent no longer reports to the chat."
                        } else {
                            "The Agent reports to the chat from now on."
                        };
                        (ToastTone::Success, message)
                    }
                };
                let message = management_tr(view.settings_menu_locale, message);
                view.show_toast(tone, message, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// None when there is nothing to add or take out.
    pub(crate) fn tab_agent_item(
        &self,
        tab: &str,
        owner: gpui::WeakEntity<Self>,
    ) -> Option<PopupMenuItem> {
        let (label, ..) = self.agent_activity.rooms.of(tab)?.change()?;
        let label = management_tr(self.settings_menu_locale, label);
        let tab = tab.to_owned();
        let item = PopupMenuItem::new(label)
            .icon(crate::native_ui_icons::menu_icon(UiIcon::Composer))
            .on_click(move |_, _, cx| {
                let _ = owner.update(cx, |view, cx| view.change_tab_agent(&tab, cx));
            });
        Some(item)
    }

    /// `top` clears any pane header the positioned parent includes.
    pub(super) fn render_lost_agent_notice(
        &self,
        pane: PaneSlot,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let target = self.terminals.context_target_at(self.terminal_index_in_pane(pane)?)?;
        let ui = &self.agent_activity.rooms;
        let agent = ui.of(target.tab_id())?;
        if !agent.lost()
            || !agent.can_join()
            || ui.closed.contains(&agent.tab_id)
            || self.host_tab_is_detached(&target)
            || self.terminal_drivers.is_mobile_driven(&target.handle)
        {
            return None;
        }
        let text = |source: &str| management_tr(self.settings_menu_locale, source);
        let id = |part: &str| gpui::SharedString::from(format!("lost-agent-{part}-{pane:?}"));
        let (join, close) = (agent.tab_id.clone(), agent.tab_id.clone());
        let free = !ui.changing.contains(&agent.tab_id);
        let notice = div()
            .id(id("notice"))
            // Clicks must not reach the terminal below it.
            .occlude()
            .max_w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(rgb(ELEVATED))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .text_sm()
            .child(native_components::icon(UiIcon::Composer, 12.0, AGENT_WAITING).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .child(text("Does Not Report to the Chat")),
            )
            .child(
                native_components::compact_action(id("join"), text("Add to Chat"), free)
                    .on_click(cx.listener(move |view, _, _, cx| view.change_tab_agent(&join, cx))),
            )
            .child(
                icon_button(id("close"), UiIcon::Close, text("Close"), false).on_click(
                    cx.listener(move |view, _, _, cx| {
                        view.agent_activity.rooms.closed.insert(close.clone());
                        cx.notify();
                    }),
                ),
            );
        let place = div()
            .absolute()
            .top(px(top))
            .left_0()
            .w_full()
            .px_3()
            .flex()
            .justify_center()
            .child(notice);
        Some(place.into_any_element())
    }
}
