//! Computers this one can give work to, on the Other Computers settings page.
//! Calls only the existing Host `peerHosts.*` RPCs.
use super::*;
use crate::native_settings_resource_layout::confirm_settings_action;
use crate::native_settings_row::{divided_rows, setting_note, setting_text};
use alera_gpui_desktop::peer_host_model::{
    connect_label, peer_host_standing, server_problem, standing_words, PeerHost, PeerHostLook,
    PeerHostStanding,
};
use gpui_kit::component::Disableable as _;
use std::collections::HashMap;

/// The six digits both users compare.
#[derive(Clone, Debug)]
pub(crate) struct PeerAsk {
    runtime_id: String,
    name: String,
    request_id: String,
    code: String,
}

#[derive(Default)]
pub(crate) struct PeerHostsUi {
    server: Option<String>,
    hosts: Vec<PeerHost>,
    looks: HashMap<String, PeerHostLook>,
    asking: Option<PeerAsk>,
    busy: bool,
    error: String,
    /// When the list was last read, to say how old it is after a failure.
    updated: Option<String>,
    /// Polls of the page since it was first opened.
    ticks: u64,
    /// Whether the running round reads the list, which is tried again.
    listing: bool,
    failures: u32,
    /// Only the newest waiting retry runs.
    retry: u64,
}

/// What one round with the Host brought back.
struct Round {
    list: Option<Value>,
    looks: Vec<(String, Value)>,
}

fn list_and_look(bridge: &RuntimeCliBridge) -> std::io::Result<Round> {
    let list = bridge.peer_access_call("peerHosts.list", json!({}))?;
    let mut looks = Vec::new();
    // The Host does not ask a computer that files are on their way to.
    for host in list["hosts"].as_array().into_iter().flatten() {
        let Some(host) = PeerHost::read(host) else {
            continue;
        };
        if host.state == "confirmed" && host.online {
            let payload = json!({ "runtimeId": host.runtime_id });
            let look = bridge.peer_access_call("peerHosts.refresh", payload)?;
            looks.push((host.runtime_id, look));
        }
    }
    Ok(Round {
        list: Some(list),
        looks,
    })
}

impl Workbench {
    fn run_peer_hosts<T: Send + 'static>(
        &mut self,
        ask: impl FnOnce(RuntimeCliBridge) -> std::io::Result<T> + Send + 'static,
        take: impl FnOnce(&mut PeerHostsUi, T) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.peer_access_ui.hosts.busy {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.peer_access_ui.hosts.error = "Local Runtime Host unavailable.".into();
            cx.notify();
            return;
        };
        self.peer_access_ui.hosts.busy = true;
        self.peer_access_ui.hosts.error.clear();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { ask(bridge) }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.peer_access_ui.hosts;
                state.busy = false;
                let listing = std::mem::take(&mut state.listing);
                match result {
                    Ok(value) => {
                        take(state, value);
                        state.failures = 0;
                    }
                    Err(error) => {
                        state.error = error.to_string();
                        if listing {
                            view.retry_peer_hosts_later(cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps the open page up to date: at once while an approval is waited
    /// for, otherwise every half minute.
    pub(super) fn follow_peer_hosts(&mut self, cx: &mut Context<Self>) {
        self.peer_access_ui.hosts.ticks = self.peer_access_ui.hosts.ticks.wrapping_add(1);
        let tick = self.peer_access_ui.hosts.ticks;
        let ready = self
            .peer_access_ui
            .snapshot
            .as_ref()
            .is_some_and(|value| value["cloudEnabled"] == true && value["signedIn"] == true);
        let state = &self.peer_access_ui.hosts;
        let waiting = state.looks.values().any(|look| look.state == "waiting");
        if ready && state.failures == 0 && state.asking.is_none() && (waiting || tick % 3 == 0) {
            self.refresh_peer_hosts(cx);
        }
    }

    /// Longer after every failure, as the Classic page waits.
    fn retry_peer_hosts_later(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.peer_access_ui.hosts;
        state.failures = state.failures.saturating_add(1);
        state.retry = state.retry.wrapping_add(1);
        let retry = state.retry;
        let seconds = (1_u64 << state.failures.min(6)).min(60);
        cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(seconds))
                .await;
            let _ = owner.update(cx, |view, cx| {
                let shown = view.settings_section.as_deref() == Some("peerAccess");
                if view.peer_access_ui.hosts.retry != retry {
                    return;
                }
                if shown {
                    view.refresh_peer_hosts(cx);
                } else {
                    view.peer_access_ui.hosts.failures = 0;
                }
            });
        })
        .detach();
    }

    pub(super) fn refresh_peer_hosts(&mut self, cx: &mut Context<Self>) {
        if self.peer_access_ui.hosts.busy {
            return;
        }
        self.peer_access_ui.hosts.listing = true;
        self.run_peer_hosts(
            |bridge| list_and_look(&bridge),
            |state, round| state.take_round(round),
            cx,
        );
    }

    fn look_at_peer_host(&mut self, runtime_id: String, cx: &mut Context<Self>) {
        self.run_peer_hosts(
            move |bridge| {
                let payload = json!({ "runtimeId": runtime_id });
                let look = bridge.peer_access_call("peerHosts.refresh", payload)?;
                Ok((runtime_id, look))
            },
            |state, (runtime_id, look)| {
                state.looks.insert(runtime_id, PeerHostLook::read(&look));
            },
            cx,
        );
    }

    fn connect_peer_host(&mut self, runtime_id: String, cx: &mut Context<Self>) {
        self.run_peer_hosts(
            move |bridge| {
                let payload = json!({ "runtimeId": runtime_id });
                let answer = bridge.peer_access_call("peerHosts.connect", payload)?;
                Ok((runtime_id, answer))
            },
            |state, (runtime_id, answer)| {
                let text = |key: &str| answer[key].as_str().unwrap_or_default().to_owned();
                state.asking = Some(PeerAsk {
                    runtime_id,
                    name: text("name"),
                    request_id: text("requestId"),
                    code: text("code"),
                });
            },
            cx,
        );
    }

    fn confirm_peer_host(&mut self, agreed: bool, cx: &mut Context<Self>) {
        if self.peer_access_ui.hosts.busy {
            return;
        }
        let Some(ask) = self.peer_access_ui.hosts.asking.take() else {
            return;
        };
        self.run_peer_hosts(
            move |bridge| {
                let payload = json!({
                    "requestId": ask.request_id, "code": ask.code, "agreed": agreed,
                });
                bridge.peer_access_call("peerHosts.confirm", payload)?;
                if !agreed {
                    return Ok(None);
                }
                list_and_look(&bridge).map(|mut round| {
                    // The new approval is asked about even when an older
                    // answer is still stored.
                    let payload = json!({ "runtimeId": ask.runtime_id });
                    if let Ok(look) = bridge.peer_access_call("peerHosts.refresh", payload) {
                        round.looks.push((ask.runtime_id, look));
                    }
                    Some(round)
                })
            },
            |state, round| {
                if let Some(round) = round {
                    state.take_round(round);
                }
            },
            cx,
        );
    }

    fn forget_peer_host(&mut self, runtime_id: String, cx: &mut Context<Self>) {
        self.run_peer_hosts(
            move |bridge| {
                let payload = json!({ "runtimeId": runtime_id });
                bridge.peer_access_call("peerHosts.forget", payload)?;
                let mut round = list_and_look(&bridge)?;
                round.looks.retain(|(id, _)| *id != runtime_id);
                Ok((runtime_id, round))
            },
            |state, (runtime_id, round)| {
                state.looks.remove(&runtime_id);
                state.take_round(round);
            },
            cx,
        );
    }

    pub(super) fn render_peer_hosts_group(
        &self,
        snapshot: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui.hosts;
        let cloud = snapshot["cloudEnabled"] == true;
        let signed_in = snapshot["signedIn"] == true;
        let blocked = if !cloud {
            Some("Enable your own private cloud server and sign in, both under Account, to pair computers.")
        } else if !signed_in {
            Some("Sign in to your Alera account under Account to pair computers.")
        } else {
            state.server.as_deref().and_then(server_problem)
        };
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        if let Some(reason) = blocked {
            rows.push(
                div()
                    .p_4()
                    .child(setting_text(
                        tr(locale, "Pairing Is Not Available"),
                        tr(locale, reason),
                    ))
                    .into_any_element(),
            );
        }
        if let Some(updated) = state.updated.as_ref().filter(|_| !state.error.is_empty()) {
            let words = tr(locale, "Not updated since {time}. Trying again. {reason}")
                .replace("{time}", updated)
                .replace("{reason}", "")
                .trim_end()
                .to_owned();
            rows.push(div().p_4().child(setting_note(words)).into_any_element());
        }
        if !state.error.is_empty() {
            rows.push(
                div()
                    .p_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(AGENT_WAITING))
                            .child(self.peer_access_ui.format_error(locale, &state.error)),
                    )
                    .into_any_element(),
            );
        }
        if let Some(ask) = state.asking.as_ref() {
            rows.push(self.render_peer_digits(ask, cx));
        }
        if blocked.is_none() && state.hosts.is_empty() {
            let words = if state.server.is_none() {
                "Looking for computers…"
            } else {
                "No other computer is signed in to this account. Sign in on the other computer, then refresh."
            };
            rows.push(
                div()
                    .p_4()
                    .child(setting_note(tr(locale, words)))
                    .into_any_element(),
            );
        }
        for host in &state.hosts {
            rows.push(self.render_peer_host(host, cx));
        }
        if cloud && signed_in {
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .justify_end()
                    .child(
                        native_components::action_button(
                            "peer-hosts-refresh",
                            tr(locale, "Refresh List"),
                            false,
                            false,
                        )
                        .disabled(state.busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.peer_access_ui.hosts.looks.clear();
                            view.refresh_peer_hosts(cx)
                        })),
                    )
                    .into_any_element(),
            );
        }
        divided_rows(rows).into_any_element()
    }

    fn render_peer_digits(&self, ask: &PeerAsk, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let busy = self.peer_access_ui.hosts.busy;
        let words = tr(
            locale,
            "{name} shows six digits under Pairing Requests. Continue only when both computers show the same ones, and approve there too.",
        )
        .replace("{name}", &ask.name);
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .bg(rgb(TOOLBAR))
            .child(setting_text(tr(locale, "Compare The Six Digits"), words))
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(ask.code.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "peer-digits-match",
                            tr(locale, "They Match"),
                            true,
                            false,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|view, _, _, cx| view.confirm_peer_host(true, cx))),
                    )
                    .child(
                        native_components::action_button(
                            "peer-digits-differ",
                            tr(locale, "They Do Not Match"),
                            false,
                            false,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|view, _, _, cx| view.confirm_peer_host(false, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_peer_host(&self, host: &PeerHost, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui.hosts;
        let look = state.looks.get(&host.runtime_id);
        let standing = peer_host_standing(host, look);
        let (label, detail) = standing_words(standing);
        let offered = look
            .and_then(|look| look.offered)
            .or(host.offered)
            .unwrap_or(0);
        let detail = tr(locale, detail).replace("{count}", &offered.to_string());
        let agents = look
            .and_then(|look| look.offered_agents)
            .or(host.offered_agents)
            .unwrap_or(0);
        let missing = (standing == PeerHostStanding::Paired && (offered == 0 || agents == 0))
            .then(|| {
                if offered == 0 {
                    "That computer offers no project yet. Allow one there under Settings, Other Computers."
                } else {
                    "That computer allows no Agent yet. Allow one there under Settings, Other Computers."
                }
            });
        let idle = !state.busy;
        let mut buttons = div().flex().flex_wrap().gap_2();
        if let Some(connect) = connect_label(standing) {
            let id = host.runtime_id.clone();
            buttons = buttons.child(
                native_components::action_button(
                    format!("peer-connect-{id}"),
                    tr(locale, connect),
                    true,
                    false,
                )
                .disabled(!idle || !host.online)
                .on_click(
                    cx.listener(move |view, _, _, cx| view.connect_peer_host(id.clone(), cx)),
                ),
            );
        }
        if host.state == "confirmed" && standing != PeerHostStanding::Checking {
            let id = host.runtime_id.clone();
            buttons = buttons.child(
                native_components::action_button(
                    format!("peer-look-{id}"),
                    tr(locale, "Refresh"),
                    false,
                    false,
                )
                .disabled(!idle)
                .on_click(
                    cx.listener(move |view, _, _, cx| view.look_at_peer_host(id.clone(), cx)),
                ),
            );
        }
        if host.state != "new" {
            let id = host.runtime_id.clone();
            let name = host.name.clone();
            buttons = buttons.child(
                native_components::action_button(
                    format!("peer-forget-{id}"),
                    tr(locale, "Forget"),
                    false,
                    false,
                )
                .disabled(!idle)
                .on_click(cx.listener(move |view, _, window, cx| {
                    let locale = view.settings_menu_locale;
                    let id = id.clone();
                    confirm_settings_action(
                        tr(locale, "Forget {name}?").replace("{name}", &name),
                        tr(
                            locale,
                            "This computer stops asking it for work. Work already sent there may go on and cannot be followed until you pair again.",
                        ),
                        tr(locale, "Forget"),
                        tr(locale, "Cancel"),
                        true,
                        move |view, _, cx| view.forget_peer_host(id.clone(), cx),
                        window,
                        cx,
                    );
                })),
            );
        }
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child(host.name.clone()),
                    )
                    .child(native_components::status_tag(
                        tr(locale, label),
                        TOOLBAR,
                        TEXT,
                    )),
            )
            .child(setting_note(detail))
            .children(missing.map(|words| {
                div()
                    .text_xs()
                    .text_color(rgb(AGENT_WAITING))
                    .child(tr(locale, words))
            }))
            .child(buttons)
            .into_any_element()
    }
}

impl PeerHostsUi {
    fn take_round(&mut self, round: Round) {
        if let Some(list) = round.list {
            self.updated = Some(chrono::Local::now().format("%H:%M").to_string());
            self.server = Some(
                list["server"]
                    .as_str()
                    .unwrap_or("serverUnavailable")
                    .to_owned(),
            );
            self.hosts = list["hosts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(PeerHost::read)
                .collect();
        }
        for (id, look) in round.looks {
            self.looks.insert(id, PeerHostLook::read(&look));
        }
    }
}
