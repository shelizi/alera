//! User-initiated Agent Terminal model and thinking-level quick menu.
//!
//! Serves `terminalModel.{get,switch,cancel}` (desktop/GPUI) and
//! `mobile.terminalModel.{get,switch,cancel}` (mobile/web) across any live
//! Agent Terminal. Commands wait cleanly while the Agent is busy, typing, or
//! showing an approval/question/quota screen, and picker-only CLIs (Codex,
//! Antigravity) navigate step-by-step and press Enter only after confirming
//! the highlighted row matches the requested target.
use super::agent_context_copilot;
use super::agent_key_screen::{encode_keys, render_terminal_screen};
use super::agent_model_switch::read_terminal_transcript_model;
use super::room_delivery::ROOM_GENERATION;
use super::terminal_model_menu_plan::{
    agent_display_name, composer_has_user_text, inspect_picker_screen, screen_block_reason,
    user_allowed_efforts, user_switch_steps, user_terminal_model_support, validate_user_effort,
    validate_user_model_id, PickerState, UserSwitchStep,
};
use super::ServerActor;
use super::ServerCommand;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::orchestration::agent_prompt_injection::{
    build_agent_prompt_paste_bytes, AGENT_PROMPT_SUBMIT,
};
use crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS;
use crate::terminal_host::protocol::event;
use crate::terminal_host::session::{PtyWriteCompletion, NOT_TYPED};
use alera_core::agent_descriptor::canonical_agent_id;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) const TERMINAL_MODEL_MENU: &str = "terminal-model-menu:";
const TAIL_BYTES: usize = 65536;
const PICKER_OPEN_TIMEOUT: Duration = Duration::from_secs(6);
const PICKER_STEP_COOLDOWN: Duration = Duration::from_millis(250);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GetRequest {
    workspace_id: String,
    tab_id: String,
    session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SwitchRequest {
    workspace_id: String,
    tab_id: String,
    session_id: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum MenuStage {
    Queued { wait_reason: Option<&'static str> },
    WritingSlash,
    OpeningPicker {
        deadline: Instant,
        last_sent_screen: String,
        moves: usize,
        next_action_at: Instant,
    },
    Confirming { deadline: Instant },
}

#[derive(Debug, Clone)]
struct PendingMenuSwitch {
    workspace_id: String,
    tab_id: String,
    session_id: String,
    session_instance: u64,
    agent_type: String,
    requested_model: Option<String>,
    requested_effort: Option<String>,
    native_id: Option<String>,
    steps: Vec<UserSwitchStep>,
    next_index: usize,
    stage: MenuStage,
}

#[derive(Debug, Clone)]
struct MenuResult {
    status: &'static str,
    model: Option<String>,
    effort: Option<String>,
    reason: Option<String>,
}

impl MenuResult {
    fn to_json(&self) -> Value {
        json!({
            "status": self.status,
            "model": self.model,
            "effort": self.effort,
            "reason": self.reason,
        })
    }
}

#[derive(Default)]
pub(super) struct TerminalModelMenus {
    pending: HashMap<String, PendingMenuSwitch>,
    last_results: HashMap<(String, u64), MenuResult>,
}

impl TerminalModelMenus {
    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    fn pending_json(&self, session_id: &str) -> Value {
        let Some(entry) = self.pending.get(session_id) else {
            return Value::Null;
        };
        let (status, wait_reason) = match &entry.stage {
            MenuStage::Queued { wait_reason } => ("queued", *wait_reason),
            MenuStage::WritingSlash => ("applying", None),
            MenuStage::OpeningPicker { .. } => ("picking", None),
            MenuStage::Confirming { .. } => ("confirming", None),
        };
        json!({
            "status": status,
            "model": entry.requested_model,
            "effort": entry.requested_effort,
            "waitReason": wait_reason,
        })
    }
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
    serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid terminal model request field."))
}

impl ServerActor {
    pub(super) fn notify_terminal_model_changed(
        &self,
        workspace_id: &str,
        tab_id: &str,
        session_id: &str,
    ) {
        let payload = json!({
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "sessionId": session_id,
        });
        let changed = event("terminalModelChanged", payload);
        self.broadcast_authenticated_local(changed.clone());
        self.broadcast_authenticated_mobile(changed);
    }

    async fn resolve_terminal_agent_type(
        &self,
        workspace_id: &str,
        tab_id: &str,
        session_id: &str,
    ) -> String {
        if let Some(live) = self.sessions.get(session_id) {
            if let Some(detected) = live.agent_identity.detected {
                return canonical_agent_id(detected).unwrap_or(detected).to_owned();
            }
            if let Some(declared) = live.agent_identity.declared.as_deref() {
                return canonical_agent_id(declared).unwrap_or(declared).to_owned();
            }
        }
        if let Some(presence) = self.agent_presence.get(session_id) {
            let agent = presence.agent_type.as_str();
            if !agent.trim().is_empty() {
                return canonical_agent_id(agent).unwrap_or(agent).to_owned();
            }
        }
        if let Ok(tabs) = self.runtime_store.list_workspace_tabs(workspace_id).await {
            if let Some(tab) = tabs.into_iter().find(|t| t.id == tab_id) {
                if let Some(agent) = tab.payload.get("agentType").and_then(Value::as_str) {
                    return canonical_agent_id(agent).unwrap_or(agent).to_owned();
                }
            }
        }
        String::new()
    }

    fn verify_live_terminal_owner(
        &self,
        workspace_id: &str,
        tab_id: &str,
        session_id: &str,
    ) -> HostResult<u64> {
        let live = self
            .sessions
            .get(session_id)
            .filter(|s| s.running())
            .ok_or_else(|| HostError::state("Terminal session is not running."))?;
        if live.workspace_id != workspace_id || live.tab_id != tab_id {
            return Err(HostError::state(
                "Terminal owner changed. Refresh and try again.",
            ));
        }
        if !live.moved_workspace_fence.is_empty() || live.portable_prepare.is_some() {
            return Err(HostError::state(
                "Terminal is moving or preparing. Try again shortly.",
            ));
        }
        Ok(live.instance_id())
    }

    fn terminal_menu_wait_reason(&self, session_id: &str, session_instance: u64) -> Option<&'static str> {
        let live = self.sessions.get(session_id)?;
        if !live.running() || live.instance_id() != session_instance {
            return Some("closed");
        }
        if self.may_be_a_plain_shell(session_id) {
            return Some("busy");
        }
        if self.phone_is_writing(session_id) || self.is_being_typed_into(session_id) {
            return Some("phoneWriting");
        }
        if let Some(presence) = self.agent_presence.get(session_id) {
            if presence.state != AgentPresenceState::Done
                || presence.interrupted == Some(true)
            {
                return Some("busy");
            }
            if self.agent_presence.asks_the_user(session_id) {
                return Some("blockedScreen");
            }
        }
        let raw = live.exact_tail_bytes(TAIL_BYTES);
        if screen_block_reason(&raw, live.current_dims).is_some() {
            return Some("blockedScreen");
        }
        if composer_has_user_text(&raw, live.current_dims) {
            return Some("inputNotEmpty");
        }
        None
    }

    fn send_menu_command(
        &mut self,
        session_id: &str,
        session_instance: u64,
        command: &str,
    ) -> Result<(), &'static str> {
        let Some(permit) = self.agent_presence.terminal_management_input_permit(session_id) else {
            return Err("Another message is currently being sent to this Terminal.");
        };
        let Some(session) = self.sessions.get_mut(session_id) else {
            permit.revoke();
            return Err("Terminal session closed.");
        };
        if !session.running() || session.instance_id() != session_instance {
            permit.revoke();
            return Err("Terminal session restarted.");
        }
        let bytes = build_agent_prompt_paste_bytes(command);
        let result = session.queue_write_deferred(
            PtyWriteCompletion::ManagementAgentMessage {
                generation: ROOM_GENERATION.to_owned(),
                action_id: format!("{TERMINAL_MODEL_MENU}{session_id}"),
                session_instance_id: session_instance,
                permit: permit.clone(),
            },
            &bytes,
            Duration::from_millis(DEFERRED_ENTER_DELAY_MS),
            AGENT_PROMPT_SUBMIT,
        );
        if result.is_err() {
            permit.revoke();
            self.agent_presence.revoke_management_input(session_id);
            return Err("PTY input queue rejected the switch command.");
        }
        Ok(())
    }

    fn send_menu_key(
        &mut self,
        session_id: &str,
        session_instance: u64,
        key: &str,
        app_cursor: bool,
    ) -> Result<(), &'static str> {
        let bytes = encode_keys(&[key.to_owned()], app_cursor)?;
        let Some(session) = self.sessions.get_mut(session_id) else {
            return Err("Terminal session closed.");
        };
        if !session.running() || session.instance_id() != session_instance {
            return Err("Terminal session restarted.");
        }
        session
            .queue_write(
                PtyWriteCompletion::LeadKeyInput {
                    session_instance_id: session_instance,
                },
                &bytes,
            )
            .map_err(|_| "PTY input queue rejected the key.")
    }

    pub(super) async fn handle_terminal_model_get(
        &self,
        payload: &Value,
        mobile: bool,
    ) -> HostResult<Value> {
        let req: GetRequest = parse(payload)?;
        if mobile {
            self.validate_mobile_context_workspace(&req.workspace_id)
                .await?;
        }
        let session_instance =
            self.verify_live_terminal_owner(&req.workspace_id, &req.tab_id, &req.session_id)?;
        let agent_type = self
            .resolve_terminal_agent_type(&req.workspace_id, &req.tab_id, &req.session_id)
            .await;
        let agent_name = agent_display_name(&agent_type).to_owned();
        let support = user_terminal_model_support(&agent_type);
        let (offered, warming) = if support.model {
            if let Some(known) = self.rooms.models.fresh(&agent_type) {
                (known, false)
            } else {
                let models = self.rooms.models.clone();
                let store = self.runtime_store.clone();
                let runtime = self.runtime_dir.clone();
                let agent = agent_type.clone();
                let inbox = self.inbox.clone();
                let workspace_id = req.workspace_id.clone();
                let tab_id = req.tab_id.clone();
                let session_id = req.session_id.clone();
                tokio::spawn(async move {
                    models.find(&store, runtime, &agent).await;
                    let _ = inbox.send(ServerCommand::TerminalModelMenuChanged {
                        workspace_id,
                        tab_id,
                        session_id,
                    });
                });
                (self.rooms.models.last(&agent_type).unwrap_or_default(), true)
            }
        } else {
            (Default::default(), false)
        };
        let native_id = self
            .agent_presence
            .get(&req.session_id)
            .and_then(|p| p.conversation_id.clone());
        let (tx_model, tx_effort) = match native_id.as_deref() {
            Some(native) => {
                read_terminal_transcript_model(
                    &self.runtime_store,
                    &agent_type,
                    &req.workspace_id,
                    native,
                )
                .await
            }
            None => (None, None),
        };
        let last_result = self
            .rooms
            .model_menus
            .last_results
            .get(&(req.session_id.clone(), session_instance))
            .cloned();
        let (cur_model, cur_effort, source) = if tx_model.is_some() || tx_effort.is_some() {
            (tx_model, tx_effort, "transcript")
        } else if let Some(last) = last_result.as_ref().filter(|r| r.status != "failed") {
            (last.model.clone(), last.effort.clone(), last.status)
        } else {
            (None, None, "unknown")
        };
        let mut available = offered.view();
        available["efforts"] = json!(user_allowed_efforts(&agent_type));
        available["warming"] = json!(warming);
        Ok(json!({
            "workspaceId": req.workspace_id,
            "tabId": req.tab_id,
            "sessionId": req.session_id,
            "sessionInstanceId": session_instance,
            "agentType": agent_type,
            "agentName": agent_name,
            "current": {
                "model": cur_model,
                "effort": cur_effort,
                "source": source,
            },
            "supported": support,
            "available": available,
            "pending": self.rooms.model_menus.pending_json(&req.session_id),
            "lastResult": last_result.as_ref().map(MenuResult::to_json),
        }))
    }

    pub(super) async fn handle_terminal_model_switch(
        &mut self,
        payload: &Value,
        mobile: bool,
    ) -> HostResult<Value> {
        let req: SwitchRequest = parse(payload)?;
        if mobile {
            self.validate_mobile_context_workspace(&req.workspace_id)
                .await?;
        }
        if req.model.is_none() && req.effort.is_none() {
            return Err(HostError::format("Select a model or thinking level."));
        }
        let session_instance =
            self.verify_live_terminal_owner(&req.workspace_id, &req.tab_id, &req.session_id)?;
        if self.rooms.model_menus.pending.contains_key(&req.session_id) {
            return Err(HostError::state(
                "A model switch is already waiting for this Terminal. Cancel it first.",
            ));
        }
        let agent_type = self
            .resolve_terminal_agent_type(&req.workspace_id, &req.tab_id, &req.session_id)
            .await;
        let support = user_terminal_model_support(&agent_type);
        if req.model.is_some() && !support.model {
            return Err(HostError::format(
                support
                    .reason
                    .unwrap_or("Switching model is not supported for this Agent."),
            ));
        }
        if req.effort.is_some() && !support.effort {
            return Err(HostError::format(
                support
                    .reason
                    .unwrap_or("Switching thinking level is not supported for this Agent."),
            ));
        }
        let mut model_name: Option<String> = None;
        if let Some(ref model_id) = req.model {
            validate_user_model_id(&agent_type, model_id).map_err(HostError::format)?;
            let offered = self.rooms.models.last(&agent_type).unwrap_or_default();
            if let Some(found) = offered.models.iter().find(|m| m.id == *model_id) {
                model_name = Some(found.name.clone());
                if let (Some(levels), Some(effort)) = (&found.efforts, req.effort.as_deref()) {
                    if !levels.iter().any(|l| l == effort) {
                        return Err(HostError::format(format!(
                            "Model {model_id} does not support thinking level {effort}."
                        )));
                    }
                }
            } else if offered.complete {
                return Err(HostError::format(format!(
                    "{} does not offer model {model_id}.",
                    agent_display_name(&agent_type)
                )));
            }
        }
        if let Some(ref effort) = req.effort {
            validate_user_effort(&agent_type, effort).map_err(HostError::format)?;
        }
        let steps = user_switch_steps(
            &agent_type,
            req.model
                .as_deref()
                .map(|id| (id, model_name.as_deref())),
            req.effort.as_deref(),
        );
        if steps.is_empty() {
            return Err(HostError::format(
                support
                    .reason
                    .unwrap_or("Live model switching is not supported for this Agent."),
            ));
        }
        let native_id = self
            .agent_presence
            .get(&req.session_id)
            .and_then(|p| p.conversation_id.clone());
        let mut entry = PendingMenuSwitch {
            workspace_id: req.workspace_id.clone(),
            tab_id: req.tab_id.clone(),
            session_id: req.session_id.clone(),
            session_instance,
            agent_type,
            requested_model: req.model.clone(),
            requested_effort: req.effort.clone(),
            native_id,
            steps,
            next_index: 0,
            stage: MenuStage::Queued { wait_reason: None },
        };
        let wait_reason = self.terminal_menu_wait_reason(&req.session_id, session_instance);
        if wait_reason.is_none() {
            self.start_next_menu_step(&mut entry);
        } else {
            entry.stage = MenuStage::Queued { wait_reason };
        }
        self.rooms
            .model_menus
            .pending
            .insert(req.session_id.clone(), entry);
        self.notify_terminal_model_changed(&req.workspace_id, &req.tab_id, &req.session_id);
        self.look_at_rooms();
        let pending_json = self.rooms.model_menus.pending_json(&req.session_id);
        Ok(json!({
            "saved": true,
            "pending": pending_json,
        }))
    }

    pub(super) async fn handle_terminal_model_cancel(
        &mut self,
        payload: &Value,
        mobile: bool,
    ) -> HostResult<Value> {
        let req: GetRequest = parse(payload)?;
        if mobile {
            self.validate_mobile_context_workspace(&req.workspace_id)
                .await?;
        }
        let session_instance =
            self.verify_live_terminal_owner(&req.workspace_id, &req.tab_id, &req.session_id)?;
        let Some(entry) = self.rooms.model_menus.pending.remove(&req.session_id) else {
            return Ok(json!({"cancelled": false}));
        };
        if matches!(entry.stage, MenuStage::OpeningPicker { .. }) {
            let _ = self.send_menu_key(&entry.session_id, session_instance, "Esc", false);
        }
        self.rooms.model_menus.last_results.insert(
            (entry.session_id.clone(), entry.session_instance),
            MenuResult {
                status: "cancelled",
                model: entry.requested_model,
                effort: entry.requested_effort,
                reason: None,
            },
        );
        self.notify_terminal_model_changed(&entry.workspace_id, &entry.tab_id, &entry.session_id);
        Ok(json!({"cancelled": true}))
    }

    fn start_next_menu_step(&mut self, entry: &mut PendingMenuSwitch) {
        let Some(step) = entry.steps.get(entry.next_index).cloned() else {
            return;
        };
        let command = match &step {
            UserSwitchStep::SlashCommand(cmd) => cmd.as_str(),
            UserSwitchStep::Picker { open_command, .. } => open_command.as_str(),
        };
        match self.send_menu_command(&entry.session_id, entry.session_instance, command) {
            Ok(()) => {
                entry.stage = match step {
                    UserSwitchStep::SlashCommand(_) => MenuStage::WritingSlash,
                    UserSwitchStep::Picker { .. } => MenuStage::OpeningPicker {
                        deadline: Instant::now() + PICKER_OPEN_TIMEOUT,
                        last_sent_screen: String::new(),
                        moves: 0,
                        next_action_at: Instant::now() + PICKER_STEP_COOLDOWN,
                    },
                };
            }
            Err(_) => {
                entry.stage = MenuStage::Queued {
                    wait_reason: Some("busy"),
                };
            }
        }
    }

    pub(super) async fn finish_terminal_model_menu_write(
        &mut self,
        session_id: &str,
        error: Option<&str>,
    ) {
        let Some(mut entry) = self.rooms.model_menus.pending.remove(session_id) else {
            return;
        };
        if let Some(err) = error {
            if err.contains(NOT_TYPED) {
                entry.stage = MenuStage::Queued {
                    wait_reason: Some("busy"),
                };
                self.rooms
                    .model_menus
                    .pending
                    .insert(session_id.to_owned(), entry);
                return;
            }
            self.settle_menu_result(entry, "failed", Some(err.to_owned()));
            return;
        }
        if matches!(entry.stage, MenuStage::OpeningPicker { .. }) {
            // Picker screen polling takes over from here.
            self.rooms
                .model_menus
                .pending
                .insert(session_id.to_owned(), entry);
            return;
        }
        entry.next_index += 1;
        if entry.next_index < entry.steps.len() {
            entry.stage = MenuStage::Queued { wait_reason: None };
            self.rooms
                .model_menus
                .pending
                .insert(session_id.to_owned(), entry);
            return;
        }
        let support = user_terminal_model_support(&entry.agent_type);
        if support.reads_back && entry.native_id.is_some() && entry.requested_model.is_some() {
            entry.stage = MenuStage::Confirming {
                deadline: Instant::now() + CONFIRM_TIMEOUT,
            };
            self.rooms
                .model_menus
                .pending
                .insert(session_id.to_owned(), entry);
            return;
        }
        self.settle_menu_result(entry, "sentUnconfirmed", None);
    }

    pub(super) async fn tick_terminal_model_menus(&mut self) {
        let ids: Vec<String> = self.rooms.model_menus.pending.keys().cloned().collect();
        for id in ids {
            let Some(mut entry) = self.rooms.model_menus.pending.remove(&id) else {
                continue;
            };
            if self.step_terminal_model_menu(&mut entry).await {
                self.rooms.model_menus.pending.insert(id, entry);
            }
        }
    }

    async fn step_terminal_model_menu(&mut self, entry: &mut PendingMenuSwitch) -> bool {
        let alive = self
            .sessions
            .get(&entry.session_id)
            .is_some_and(|s| s.running() && s.instance_id() == entry.session_instance);
        if !alive && !matches!(entry.stage, MenuStage::Confirming { .. }) {
            self.settle_menu_result(
                entry.clone(),
                "failed",
                Some("Terminal closed before switch applied.".to_owned()),
            );
            return false;
        }
        match entry.stage.clone() {
            MenuStage::Queued { wait_reason: prev } => {
                let wait = self.terminal_menu_wait_reason(&entry.session_id, entry.session_instance);
                if let Some(reason) = wait {
                    if prev != Some(reason) {
                        entry.stage = MenuStage::Queued {
                            wait_reason: Some(reason),
                        };
                        self.notify_terminal_model_changed(
                            &entry.workspace_id,
                            &entry.tab_id,
                            &entry.session_id,
                        );
                    }
                    return true;
                }
                self.start_next_menu_step(entry);
                self.notify_terminal_model_changed(
                    &entry.workspace_id,
                    &entry.tab_id,
                    &entry.session_id,
                );
                true
            }
            MenuStage::WritingSlash => true,
            MenuStage::OpeningPicker {
                deadline,
                last_sent_screen,
                moves,
                next_action_at,
            } => {
                let Some(UserSwitchStep::Picker {
                    target_id,
                    target_name,
                    ..
                }) = entry.steps.get(entry.next_index).cloned()
                else {
                    return false;
                };
                if Instant::now() >= deadline {
                    let _ = self.send_menu_key(
                        &entry.session_id,
                        entry.session_instance,
                        "Esc",
                        false,
                    );
                    self.settle_menu_result(
                        entry.clone(),
                        "failed",
                        Some("Agent picker menu did not open in time.".to_owned()),
                    );
                    return false;
                }
                if Instant::now() < next_action_at {
                    return true;
                }
                let Some(live) = self.sessions.get(&entry.session_id) else {
                    return false;
                };
                let raw = live.exact_tail_bytes(TAIL_BYTES);
                let dims = live.current_dims;
                let Ok(rendered) = render_terminal_screen(entry.session_instance, &raw, dims)
                else {
                    return true;
                };
                if !last_sent_screen.is_empty() && rendered.screen_id == last_sent_screen {
                    // Wait for redraw before sending another navigation key.
                    return true;
                }
                match inspect_picker_screen(
                    &raw,
                    dims,
                    &target_id,
                    target_name.as_deref(),
                    moves,
                ) {
                    PickerState::NotOpen => true,
                    PickerState::Move { down } => {
                        let key = if down { "Down" } else { "Up" };
                        if self
                            .send_menu_key(
                                &entry.session_id,
                                entry.session_instance,
                                key,
                                rendered.application_cursor,
                            )
                            .is_err()
                        {
                            self.settle_menu_result(
                                entry.clone(),
                                "failed",
                                Some("Failed to send navigation key to picker.".to_owned()),
                            );
                            return false;
                        }
                        entry.stage = MenuStage::OpeningPicker {
                            deadline: Instant::now() + PICKER_OPEN_TIMEOUT,
                            last_sent_screen: rendered.screen_id,
                            moves: moves + 1,
                            next_action_at: Instant::now() + PICKER_STEP_COOLDOWN,
                        };
                        true
                    }
                    PickerState::ConfirmReady => {
                        if self
                            .send_menu_key(
                                &entry.session_id,
                                entry.session_instance,
                                "Enter",
                                rendered.application_cursor,
                            )
                            .is_err()
                        {
                            let _ = self.send_menu_key(
                                &entry.session_id,
                                entry.session_instance,
                                "Esc",
                                rendered.application_cursor,
                            );
                            self.settle_menu_result(
                                entry.clone(),
                                "failed",
                                Some("Failed to confirm selection in picker.".to_owned()),
                            );
                            return false;
                        }
                        entry.next_index += 1;
                        if entry.next_index < entry.steps.len() {
                            entry.stage = MenuStage::Queued { wait_reason: None };
                            return true;
                        }
                        let support = user_terminal_model_support(&entry.agent_type);
                        if support.reads_back
                            && entry.native_id.is_some()
                            && entry.requested_model.is_some()
                        {
                            entry.stage = MenuStage::Confirming {
                                deadline: Instant::now() + CONFIRM_TIMEOUT,
                            };
                            self.notify_terminal_model_changed(
                                &entry.workspace_id,
                                &entry.tab_id,
                                &entry.session_id,
                            );
                            return true;
                        }
                        self.settle_menu_result(entry.clone(), "sentUnconfirmed", None);
                        false
                    }
                    PickerState::Mismatch { reason } => {
                        let _ = self.send_menu_key(
                            &entry.session_id,
                            entry.session_instance,
                            "Esc",
                            rendered.application_cursor,
                        );
                        self.settle_menu_result(entry.clone(), "failed", Some(reason));
                        false
                    }
                    PickerState::Blocked { reason } => {
                        if reason == "quotaMenu" {
                            let _ = self.send_menu_key(
                                &entry.session_id,
                                entry.session_instance,
                                "Esc",
                                rendered.application_cursor,
                            );
                        }
                        self.settle_menu_result(
                            entry.clone(),
                            "failed",
                            Some(format!("Blocked by {reason} screen; nothing confirmed.")),
                        );
                        false
                    }
                }
            }
            MenuStage::Confirming { deadline } => {
                if let (Some(native), Some(wanted)) =
                    (entry.native_id.as_deref(), entry.requested_model.as_deref())
                {
                    let matched = if entry.agent_type == "copilot" {
                        agent_context_copilot::read_model(native).await.as_deref() == Some(wanted)
                    } else {
                        let (tx_model, _) = read_terminal_transcript_model(
                            &self.runtime_store,
                            &entry.agent_type,
                            &entry.workspace_id,
                            native,
                        )
                        .await;
                        tx_model.as_deref() == Some(wanted)
                    };
                    if matched {
                        self.settle_menu_result(entry.clone(), "confirmed", None);
                        return false;
                    }
                }
                if Instant::now() >= deadline {
                    self.settle_menu_result(entry.clone(), "sentUnconfirmed", None);
                    return false;
                }
                true
            }
        }
    }

    fn settle_menu_result(
        &mut self,
        entry: PendingMenuSwitch,
        status: &'static str,
        reason: Option<String>,
    ) {
        self.rooms.model_menus.last_results.insert(
            (entry.session_id.clone(), entry.session_instance),
            MenuResult {
                status,
                model: entry.requested_model,
                effort: entry.requested_effort,
                reason,
            },
        );
        self.notify_terminal_model_changed(&entry.workspace_id, &entry.tab_id, &entry.session_id);
    }
}
