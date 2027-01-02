//! Compact Agent Terminal model and thinking-level quick menu for GPUI.
//! Shares the Host RPC contract (`terminalModel.{get,switch,cancel}`) and the
//! `management_strings/` catalogs with Mobile, Classic, and Web.
use super::native_terminal_toolbar_ui::TOOLBAR_INSET;
use super::*;
use alera_gpui_desktop::native_i18n::{management_template, management_tr};
use alera_gpui_desktop::visual_tokens::{ACCENT, AGENT_BLOCKED};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) const MODEL_CHIP_HEIGHT: f32 = 26.0;
pub(super) const MODEL_CHIP_RESERVED_TOP: f32 = TOOLBAR_INSET + MODEL_CHIP_HEIGHT;

fn is_model_menu_agent_type(agent_type: Option<&str>) -> bool {
    agent_type
        .and_then(alera_core::agent_descriptor::canonical_agent_id)
        .is_some()
}

#[derive(Clone, Debug, Default)]
struct ModelChoice {
    id: String,
    name: String,
    efforts: Option<Vec<String>>,
    cost: Option<String>,
    paid: bool,
}

#[derive(Clone, Debug, Default)]
struct ModelPending {
    status: String,
    wait_reason: Option<String>,
    input_unreadable: bool,
}

#[derive(Clone, Debug, Default)]
struct ModelResult {
    status: String,
    reason: Option<String>,
    unchanged: bool,
}

#[derive(Clone, Debug, Default)]
struct ModelMenuSnapshot {
    agent_name: String,
    current_model: Option<String>,
    current_effort: Option<String>,
    supports_model: bool,
    supports_effort: bool,
    /// Its menu sets both together, so a model needs a thinking level too.
    chooses_together: bool,
    persists_defaults: bool,
    support_reason: Option<String>,
    models: Vec<ModelChoice>,
    efforts: Vec<String>,
    models_warming: bool,
    models_problem: Option<String>,
    pending: Option<ModelPending>,
    last_result: Option<ModelResult>,
}

impl ModelMenuSnapshot {
    fn from_json(value: &Value) -> Self {
        let current = &value["current"];
        let supported = &value["supported"];
        let available = &value["available"];
        let opt_str = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        let models = available["models"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| ModelChoice {
                id: item["id"].as_str().unwrap_or_default().to_owned(),
                name: item["name"]
                    .as_str()
                    .or_else(|| item["id"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                efforts: item["efforts"].as_array().map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                }),
                cost: opt_str(&item["cost"]),
                paid: item["paid"].as_bool() == Some(true),
            })
            .filter(|m| !m.id.is_empty())
            .collect();
        let efforts = available["efforts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let pending = value["pending"].is_object().then(|| ModelPending {
            status: value["pending"]["status"]
                .as_str()
                .unwrap_or("queued")
                .to_owned(),
            wait_reason: opt_str(&value["pending"]["waitReason"]),
            input_unreadable: value["pending"]["inputUnreadable"].as_bool() == Some(true),
        });
        let last_result = value["lastResult"].is_object().then(|| ModelResult {
            status: value["lastResult"]["status"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            reason: opt_str(&value["lastResult"]["reason"]),
            unchanged: value["lastResult"]["unchanged"].as_bool() == Some(true),
        });
        Self {
            agent_name: value["agentName"].as_str().unwrap_or_default().to_owned(),
            current_model: opt_str(&current["model"]),
            current_effort: opt_str(&current["effort"]),
            supports_model: supported["model"].as_bool() == Some(true),
            supports_effort: supported["effort"].as_bool() == Some(true),
            chooses_together: supported["method"].as_str() == Some("pickerMenu"),
            persists_defaults: supported["persistsDefaults"].as_bool() == Some(true),
            support_reason: opt_str(&supported["reason"]),
            models,
            efforts,
            models_warming: available["warming"].as_bool() == Some(true),
            models_problem: opt_str(&available["problem"]),
            pending,
            last_result,
        }
    }

    fn can_switch(&self) -> bool {
        self.supports_model || self.supports_effort
    }

    fn chip_label(&self, locale: UiLocale) -> String {
        let mut parts = Vec::new();
        if let Some(model) = self.current_model.as_deref() {
            parts.push(model);
        }
        if let Some(effort) = self.current_effort.as_deref() {
            parts.push(effort);
        }
        if parts.is_empty() {
            management_tr(locale, "Model")
        } else {
            parts.join(" · ")
        }
    }

    fn efforts_for(&self, selected_model: Option<&str>) -> Vec<String> {
        if let Some(id) = selected_model {
            if let Some(found) = self.models.iter().find(|m| m.id == id) {
                if let Some(levels) = &found.efforts {
                    return levels.clone();
                }
            }
        }
        self.efforts.clone()
    }

    fn needs_level(&self, model: Option<&str>, effort: Option<&str>) -> bool {
        let levels = self.efforts_for(model);
        self.chooses_together
            && model.is_some()
            && model != self.current_model.as_deref()
            && !levels.is_empty()
            && !levels.iter().any(|level| Some(level.as_str()) == effort)
    }
}

fn model_label(locale: UiLocale, item: &ModelChoice, models: &[ModelChoice]) -> String {
    let alike = models.iter().filter(|other| other.name == item.name);
    let mut label = if alike.count() > 1 && item.name != item.id {
        format!("{} ({})", item.name, item.id)
    } else {
        item.name.clone()
    };
    if let Some(cost) = &item.cost {
        if item.paid {
            label = format!("{label} · {}", management_tr(locale, "Paid"));
        }
        label = format!("{label} · {}", management_tr(locale, cost));
    }
    label
}

#[derive(Default)]
pub(super) struct TerminalModelMenuUiState {
    open_target: Option<(PaneSlot, TerminalTabContextTarget)>,
    snapshots: HashMap<String, ModelMenuSnapshot>,
    loading: Option<String>,
    busy: bool,
    /// The panel closes by itself only after the switch of this Terminal went
    /// well, because the Host may accept it and still fail to send it.
    awaiting_result: Option<String>,
    error: Option<String>,
    draft_model: Option<String>,
    draft_effort: Option<String>,
}

fn pending_text(locale: UiLocale, pending: &ModelPending) -> String {
    if pending.input_unreadable {
        return management_tr(
            locale,
            "Waiting: Alera cannot tell whether the Terminal input line is empty. Check the Terminal.",
        );
    }
    match pending.wait_reason.as_deref() {
        Some("inputNotEmpty") => management_tr(
            locale,
            "Waiting: clear text in the Terminal input line first.",
        ),
        Some("blockedScreen") => management_tr(
            locale,
            "Waiting: close the prompt or menu in the Terminal first.",
        ),
        Some("phoneWriting") => {
            management_tr(locale, "Waiting: finish typing in the Terminal first.")
        }
        Some("busy") => management_tr(locale, "Queued until the current turn ends."),
        _ => match pending.status.as_str() {
            "picking" => management_tr(locale, "Selecting from the Agent menu..."),
            "applying" => management_tr(locale, "Sending switch command..."),
            "confirming" => management_tr(locale, "Waiting for confirmation..."),
            _ => management_tr(locale, "Queued until the current turn ends."),
        },
    }
}

fn result_text(locale: UiLocale, result: &ModelResult) -> String {
    match result.status.as_str() {
        "confirmed" => management_tr(locale, "Confirmed"),
        "sentUnconfirmed" => management_tr(locale, "Sent, Unconfirmed"),
        "cancelled" => management_tr(locale, "Cancelled"),
        "failed" => {
            let reason = result.reason.as_deref().unwrap_or("Unknown error");
            let reason = management_tr(locale, reason);
            let failed =
                management_template(locale, "Switch failed: {reason}", &[("reason", &reason)]);
            if !result.unchanged {
                return failed;
            }
            let unchanged = management_tr(locale, "The current setting was not changed.");
            format!("{failed} {unchanged}")
        }
        other => other.to_owned(),
    }
}

fn model_menu_session<'a>(
    handle: &str,
    sessions: &'a [TerminalSession],
) -> Option<&'a TerminalSession> {
    let session = sessions.iter().find(|session| session.handle == handle)?;
    (session.running && is_model_menu_agent_type(session.agent_type.as_deref()))
        .then_some(session)
}

fn support_reason_text(locale: UiLocale, reason: Option<&str>) -> String {
    reason.map_or_else(
        || management_tr(locale, "Live model switching is not supported for this Agent."),
        |reason| management_tr(locale, reason),
    )
}

impl Workbench {
    pub(super) fn terminal_model_agent_target(
        &self,
        pane: PaneSlot,
    ) -> Option<TerminalTabContextTarget> {
        let WorkbenchTabIdentity::Host(target) = self.mixed_panes.active_in(pane)? else {
            return None;
        };
        if self.terminal_panes.secondary.is_some()
            || !self.terminals.context_target_is_live(target)
            || self.host_tab_is_detached(target)
        {
            return None;
        }
        model_menu_session(&target.handle, &self.terminals.sessions).map(|_| target.clone())
    }

    fn refresh_terminal_model_menu(
        &mut self,
        target: &TerminalTabContextTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let handle = target.handle.clone();
        let poll_target = target.clone();
        let payload = json!({
            "workspaceId": target.workspace_id(),
            "tabId": target.tab_id(),
            "sessionId": target.handle,
        });
        self.terminal_model_menu.loading = Some(handle.clone());
        self.terminal_model_menu.error = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.terminal_model_request("terminalModel.get", payload)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.terminal_model_menu.loading.as_deref() == Some(handle.as_str()) {
                    view.terminal_model_menu.loading = None;
                }
                match result {
                    Ok(value) => {
                        let snap = ModelMenuSnapshot::from_json(&value);
                        if view
                            .terminal_model_menu
                            .open_target
                            .as_ref()
                            .is_some_and(|(_, t)| t.handle == handle)
                        {
                            view.terminal_model_menu.draft_model = snap.current_model.clone();
                            view.terminal_model_menu.draft_effort = snap.current_effort.clone();
                        }
                        let pending = snap.pending.is_some();
                        let failed = snap
                            .last_result
                            .as_ref()
                            .is_some_and(|result| result.status == "failed");
                        view.terminal_model_menu
                            .snapshots
                            .insert(handle.clone(), snap);
                        if view.terminal_model_menu.awaiting_result.as_deref()
                            == Some(handle.as_str())
                        {
                            if pending {
                                view.look_again_at_model_switch(poll_target, cx);
                            } else {
                                view.terminal_model_menu.awaiting_result = None;
                                if !failed && view.terminal_model_menu_shows(&handle) {
                                    view.terminal_model_menu.open_target = None;
                                }
                            }
                        }
                    }
                    Err(error) => {
                        view.terminal_model_menu.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn terminal_model_menu_shows(&self, handle: &str) -> bool {
        self.terminal_model_menu
            .open_target
            .as_ref()
            .is_some_and(|(_, target)| target.handle == handle)
    }

    /// Only while the panel is open. Opening it again reads the state anyway.
    fn look_again_at_model_switch(
        &mut self,
        target: TerminalTabContextTarget,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.terminal_model_menu_shows(&target.handle)
                    && view.terminal_model_menu.awaiting_result.as_deref()
                        == Some(target.handle.as_str())
                {
                    view.refresh_terminal_model_menu(&target, cx);
                }
            });
        })
        .detach();
    }

    fn send_terminal_model_action(
        &mut self,
        method: &'static str,
        target: TerminalTabContextTarget,
        model: Option<String>,
        effort: Option<String>,
        follow_result: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let mut payload = json!({
            "workspaceId": target.workspace_id(),
            "tabId": target.tab_id(),
            "sessionId": target.handle,
        });
        if let Some(m) = model {
            payload["model"] = json!(m);
        }
        if let Some(e) = effort {
            payload["effort"] = json!(e);
        }
        self.terminal_model_menu.busy = true;
        self.terminal_model_menu.error = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.terminal_model_request(method, payload) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.terminal_model_menu.busy = false;
                match result {
                    Ok(_) => {
                        view.terminal_model_menu.awaiting_result =
                            follow_result.then(|| target.handle.clone());
                        view.refresh_terminal_model_menu(&target, cx);
                    }
                    Err(error) => {
                        view.terminal_model_menu.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_terminal_model_chip(
        &self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let target = self.terminal_model_agent_target(pane)?;
        let corner = self.terminal_toolbar_corner();
        let locale = self.settings_menu_locale;
        let snapshot = self.terminal_model_menu.snapshots.get(&target.handle);
        let label = snapshot
            .map(|s| s.chip_label(locale))
            .unwrap_or_else(|| management_tr(locale, "Model"));
        let pending = snapshot.is_some_and(|s| s.pending.is_some());
        let chip_target = target.clone();
        Some(
            div()
                .id(gpui::SharedString::from(format!(
                    "terminal-model-chip-{pane:?}"
                )))
                .absolute()
                .top(px(TOOLBAR_INSET))
                .map(|el| {
                    if corner.left {
                        el.right(px(TOOLBAR_INSET))
                    } else {
                        el.left(px(TOOLBAR_INSET))
                    }
                })
                .occlude()
                .cursor_pointer()
                .px_2()
                .h(px(MODEL_CHIP_HEIGHT))
                .rounded_full()
                .flex()
                .items_center()
                .max_w(px(180.0))
                .border_1()
                .border_color(rgb(if pending { ACCENT } else { BORDER }))
                .bg(rgb(if pending { ACTIVE } else { ELEVATED }))
                .hover(|s| s.bg(rgb(ACTIVE)))
                .text_xs()
                .text_color(rgb(TEXT))
                .overflow_hidden()
                .whitespace_nowrap()
                .on_click(cx.listener(move |view, _, _, cx| {
                    let already_open = view
                        .terminal_model_menu
                        .open_target
                        .as_ref()
                        .is_some_and(|(p, t)| *p == pane && t == &chip_target);
                    if already_open {
                        view.terminal_model_menu.open_target = None;
                    } else {
                        view.terminal_model_menu.open_target = Some((pane, chip_target.clone()));
                        view.refresh_terminal_model_menu(&chip_target, cx);
                    }
                    cx.notify();
                }))
                .child(label)
                .into_any_element(),
        )
    }

    pub(super) fn render_terminal_model_panel(
        &self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (open_pane, target) = self.terminal_model_menu.open_target.as_ref()?;
        if *open_pane != pane {
            return None;
        }
        let target = target.clone();
        let locale = self.settings_menu_locale;
        let corner = self.terminal_toolbar_corner();
        let snapshot = self.terminal_model_menu.snapshots.get(&target.handle);
        let loading = self.terminal_model_menu.loading.as_deref() == Some(target.handle.as_str());
        let busy = self.terminal_model_menu.busy;
        let draft_model = self.terminal_model_menu.draft_model.clone();
        let draft_effort = self.terminal_model_menu.draft_effort.clone();
        let title = match snapshot {
            Some(s) if !s.agent_name.is_empty() => format!(
                "{} · {}",
                s.agent_name,
                management_tr(locale, "Model and Thinking Level")
            ),
            _ => management_tr(locale, "Model and Thinking Level"),
        };

        let mut body = div().flex().flex_col().gap_2();
        if loading && snapshot.is_none() {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(management_tr(locale, "Loading models...")),
            );
        } else if let Some(snap) = snapshot {
            if !snap.can_switch() {
                body = body.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(ELEVATED))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(support_reason_text(locale, snap.support_reason.as_deref())),
                );
            } else if snap.persists_defaults {
                body = body.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(ELEVATED))
                        .border_1()
                        .border_color(rgb(BORDER_ACTIVE))
                        .text_xs()
                        .text_color(rgb(TEXT))
                        .child(management_tr(
                            locale,
                            "Future new sessions will also use this setting.",
                        )),
                );
            }
            if let Some(pending) = &snap.pending {
                let cancel_target = target.clone();
                body = body.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(ACTIVE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .child(pending_text(locale, pending)),
                        )
                        .child(
                            div()
                                .id("terminal-model-cancel")
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if !view.terminal_model_menu.busy {
                                        view.send_terminal_model_action(
                                            "terminalModel.cancel",
                                            cancel_target.clone(),
                                            None,
                                            None,
                                            false,
                                            cx,
                                        );
                                    }
                                }))
                                .child(management_tr(locale, "Cancel")),
                        ),
                );
            } else if let Some(result) = &snap.last_result {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(if result.status == "failed" {
                            AGENT_BLOCKED
                        } else {
                            MUTED
                        }))
                        .child(result_text(locale, result)),
                );
            }
            if snap.supports_model {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(management_tr(locale, "Model")),
                );
                if snap.models.is_empty() {
                    body = body.child(div().text_xs().text_color(rgb(MUTED)).child(
                        if snap.models_warming {
                            management_tr(locale, "Loading models...")
                        } else {
                            snap.models_problem.clone().unwrap_or_else(|| {
                                management_tr(locale, "No model list is available for this Agent.")
                            })
                        },
                    ));
                } else {
                    let mut list = div()
                        .id("terminal-model-list")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(180.0))
                        .overflow_y_scroll();
                    for item in &snap.models {
                        let id = item.id.clone();
                        let selected = draft_model.as_deref() == Some(id.as_str());
                        let label = model_label(locale, item, &snap.models);
                        let click_id = id.clone();
                        let efforts_for = snap.efforts_for(Some(&id));
                        list = list.child(
                            div()
                                .id(gpui::SharedString::from(format!("terminal-model-opt-{id}")))
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(if selected { ACCENT } else { BORDER }))
                                .bg(rgb(if selected { ACTIVE } else { ELEVATED }))
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.terminal_model_menu.draft_model = Some(click_id.clone());
                                    if view
                                        .terminal_model_menu
                                        .draft_effort
                                        .as_ref()
                                        .is_some_and(|e| !efforts_for.contains(e))
                                    {
                                        view.terminal_model_menu.draft_effort = None;
                                    }
                                    cx.notify();
                                }))
                                .child(label),
                        );
                    }
                    body = body.child(list);
                    let mut models = snap.models.iter();
                    if models.any(|item| item.paid && Some(&item.id) == draft_model.as_ref()) {
                        body = body.child(
                            div()
                                .text_xs()
                                .text_color(rgb(AGENT_BLOCKED))
                                .child(management_tr(locale, "This model may cost money.")),
                        );
                    }
                }
            }
            if snap.supports_effort {
                let efforts = snap.efforts_for(draft_model.as_deref());
                if !efforts.is_empty() {
                    body = body.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(management_tr(locale, "Thinking Level")),
                    );
                    let mut chips = div().flex().flex_wrap().gap_1();
                    for level in efforts {
                        let selected = draft_effort.as_deref() == Some(level.as_str());
                        let click_level = level.clone();
                        chips = chips.child(
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "terminal-model-effort-{level}"
                                )))
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(if selected { ACCENT } else { BORDER }))
                                .bg(rgb(if selected { ACTIVE } else { ELEVATED }))
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.terminal_model_menu.draft_effort = if selected {
                                        None
                                    } else {
                                        Some(click_level.clone())
                                    };
                                    cx.notify();
                                }))
                                .child(level),
                        );
                    }
                    body = body.child(chips);
                    if snap.needs_level(draft_model.as_deref(), draft_effort.as_deref()) {
                        body = body.child(div().text_xs().text_color(rgb(MUTED)).child(
                            management_tr(locale, "Choose a thinking level for this model."),
                        ));
                    }
                }
            }
        }
        if let Some(error) = &self.terminal_model_menu.error {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(error.clone()),
            );
        }

        let model_changed = snapshot.is_some_and(|s| {
            s.supports_model && draft_model.is_some() && draft_model != s.current_model
        });
        let effort_changed = snapshot.is_some_and(|s| {
            s.supports_effort
                && draft_effort.is_some()
                && (draft_effort != s.current_effort || s.chooses_together && model_changed)
        });
        let needs_level = snapshot
            .is_some_and(|s| s.needs_level(draft_model.as_deref(), draft_effort.as_deref()));
        let can_send = !busy
            && !needs_level
            && snapshot.is_some_and(|s| s.can_switch() && s.pending.is_none())
            && (model_changed || effort_changed);
        let refresh_target = target.clone();
        let send_target = target.clone();
        let send_model = model_changed.then_some(draft_model).flatten();
        let send_effort = effort_changed.then_some(draft_effort).flatten();

        Some(
            div()
                .id(gpui::SharedString::from(format!(
                    "terminal-model-panel-{pane:?}"
                )))
                .absolute()
                .top(px(TOOLBAR_INSET + 32.0))
                .map(|el| {
                    if corner.left {
                        el.right(px(TOOLBAR_INSET))
                    } else {
                        el.left(px(TOOLBAR_INSET))
                    }
                })
                .occlude()
                .w(px(320.0))
                .p_3()
                .rounded_md()
                .bg(rgb(PANEL))
                .border_1()
                .border_color(rgb(BORDER_ACTIVE))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().text_color(rgb(TEXT)).child(title))
                        .child(
                            div()
                                .id("terminal-model-refresh")
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.refresh_terminal_model_menu(&refresh_target, cx);
                                }))
                                .child(management_tr(locale, "Refresh")),
                        ),
                )
                .child(body)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            div()
                                .id("terminal-model-close")
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.terminal_model_menu.open_target = None;
                                    cx.notify();
                                }))
                                .child(management_tr(locale, "Close")),
                        )
                        .child(
                            div()
                                .id("terminal-model-send")
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(if can_send { ACCENT } else { BORDER }))
                                .bg(rgb(if can_send { ACTIVE } else { ELEVATED }))
                                .text_xs()
                                .text_color(rgb(if can_send { TEXT } else { MUTED }))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if can_send {
                                        view.send_terminal_model_action(
                                            "terminalModel.switch",
                                            send_target.clone(),
                                            send_model.clone(),
                                            send_effort.clone(),
                                            true,
                                            cx,
                                        );
                                    }
                                }))
                                .child(management_tr(locale, "Send")),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{model_label, model_menu_session, result_text, support_reason_text};
    use super::{ModelMenuSnapshot, ModelResult};
    use alera_gpui_desktop::native_i18n::UiLocale;
    use alera_gpui_desktop::terminal::TerminalSession;

    fn session(handle: &str, agent_type: Option<&str>, running: bool) -> TerminalSession {
        TerminalSession {
            handle: handle.into(),
            workspace_id: "workspace".into(),
            tab_id: format!("tab-{handle}"),
            running,
            agent_type: agent_type.map(str::to_owned),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
        }
    }

    #[test]
    fn model_button_uses_the_active_handle_when_session_order_differs() {
        let sessions = [
            session("codex-session", Some("codex"), true),
            session("shell-session", None, true),
            session("claude-session", Some("claude"), true),
            session("closed-session", Some("codex"), false),
        ];
        let tab_switches = [
            ("shell-session", None),
            ("claude-session", Some("claude-session")),
            ("codex-session", Some("codex-session")),
            ("closed-session", None),
        ];
        for (active, expected) in tab_switches {
            assert_eq!(
                model_menu_session(active, &sessions).map(|session| session.handle.as_str()),
                expected
            );
        }
    }

    #[test]
    fn a_menu_agent_needs_a_level_and_names_the_price() {
        let snapshot = ModelMenuSnapshot::from_json(&serde_json::json!({
            "current": {"model": "swe-2", "effort": "max"},
            "supported": {"model": true, "effort": true, "method": "pickerMenu"},
            "available": {"models": [
                {"id": "swe-2", "name": "SWE-2", "efforts": ["max"], "cost": "Free", "paid": false},
                {"id": "gpt-6-luna", "name": "GPT-6 Luna", "efforts": ["low"], "cost": "$5", "paid": true},
            ]},
        }));
        assert!(!snapshot.needs_level(Some("swe-2"), None));
        assert!(snapshot.needs_level(Some("gpt-6-luna"), Some("max")));
        assert!(!snapshot.needs_level(Some("gpt-6-luna"), Some("low")));
        let label = |at: usize| {
            let models = &snapshot.models;
            model_label(UiLocale::TraditionalChinese, &models[at], models)
        };
        assert_eq!(label(0), "SWE-2 · 免費");
        assert_eq!(label(1), "GPT-6 Luna · 付費 · $5");
    }

    #[test]
    fn a_failed_switch_is_explained_in_the_language_of_the_user() {
        let failed = ModelResult {
            status: "failed".into(),
            reason: Some("The Agent menu does not list this model.".into()),
            unchanged: true,
        };
        assert_eq!(
            result_text(UiLocale::TraditionalChinese, &failed),
            "切換失敗：Agent 的選單裡沒有這個模型。 目前的設定沒有改變。"
        );
    }

    #[test]
    fn host_support_reasons_use_the_management_translation_catalog() {
        assert_eq!(
            support_reason_text(
                UiLocale::TraditionalChinese,
                Some("Live model switching is not supported for this Agent.")
            ),
            "此 Agent 不支援即時切換模型。"
        );
    }
}

#[cfg(test)]
#[test]
fn terminal_model_menu_is_limited_to_known_agent_types() {
    assert!(is_model_menu_agent_type(Some("codex")));
    assert!(is_model_menu_agent_type(Some("claude")));
    assert!(!is_model_menu_agent_type(Some("powershell")));
    assert!(!is_model_menu_agent_type(None));
}
