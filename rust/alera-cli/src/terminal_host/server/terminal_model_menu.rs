//! User-initiated Agent Terminal model and thinking-level quick menu.
//!
//! Serves `terminalModel.{get,switch,cancel}` (desktop/GPUI) and
//! `mobile.terminalModel.{get,switch,cancel}` (mobile/web) across any live
//! Agent Terminal. Commands wait cleanly while the Agent is busy, typing, or
//! showing an approval/question/quota screen, and menu-only CLIs (Codex,
//! Antigravity, Devin) are driven by `terminal_model_picker_run.rs`, which presses
//! Enter only on the row and thinking level that were asked for.
use super::agent_context_copilot;
use super::agent_key_screen::render_terminal_screen;
use super::agent_model_switch::read_terminal_transcript_model;
use super::first_agent_message::check_idle_prompt;
use super::room_delivery::ROOM_GENERATION;
use super::terminal_model_choices::{
    announced_setting, choices, common_efforts, find_choice, shown_setting, Choice,
};
use super::terminal_model_menu_plan::{
    agent_display_name, composer_has_user_text, screen_block_reason, user_allowed_efforts,
    user_switch_steps, user_terminal_model_support, uses_picker, validate_user_effort,
    validate_user_model_id, UserSwitchStep,
};
use super::terminal_model_picker::menu_is_open;
use super::terminal_model_picker_run::{LeavingMenu, PickerRun};
use super::terminal_model_picker_steps::{LEVEL_NOT_OFFERED, LEVEL_UNKNOWN, TERMINAL_CLOSED};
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
pub(super) const TAIL_BYTES: usize = 65536;
/// How often an open menu is looked at.
pub(super) const MENU_LOOK_EVERY: Duration = Duration::from_millis(300);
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
pub(super) enum MenuStage {
    Queued {
        wait_reason: Option<&'static str>,
    },
    WritingSlash,
    InPicker(PickerRun),
    /// The choice was confirmed in the menu.
    ClosingPicker {
        deadline: Instant,
        next_action_at: Instant,
    },
    /// The menu is closed before the result is told.
    Leaving(LeavingMenu),
    Confirming {
        deadline: Instant,
    },
}

impl MenuStage {
    fn is_in_a_menu(&self) -> bool {
        matches!(
            self,
            Self::InPicker(_) | Self::ClosingPicker { .. } | Self::Leaving(_)
        )
    }
}

#[derive(Debug, Clone)]
pub(super) struct PendingMenuSwitch {
    pub(super) workspace_id: String,
    pub(super) tab_id: String,
    pub(super) session_id: String,
    pub(super) session_instance: u64,
    pub(super) agent_type: String,
    requested_model: Option<String>,
    requested_effort: Option<String>,
    native_id: Option<String>,
    transcript_before: TranscriptSetting,
    pub(super) steps: Vec<UserSwitchStep>,
    pub(super) next_index: usize,
    pub(super) stage: MenuStage,
}

type TranscriptSetting = (Option<String>, Option<String>);

struct PresentSetting {
    model: Option<String>,
    effort: Option<String>,
    source: &'static str,
    transcript: TranscriptSetting,
}

#[derive(Debug, Clone)]
struct MenuResult {
    status: &'static str,
    model: Option<String>,
    effort: Option<String>,
    reason: Option<String>,
    /// Certain that the Agent still uses what it used before.
    unchanged: bool,
    transcript_before: TranscriptSetting,
}

impl MenuResult {
    fn to_json(&self) -> Value {
        json!({
            "unchanged": self.unchanged,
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

    pub(super) fn in_a_menu(&self) -> bool {
        self.pending
            .values()
            .any(|entry| entry.stage.is_in_a_menu())
    }

    fn pending_json(&self, session_id: &str) -> Value {
        let Some(entry) = self.pending.get(session_id) else {
            return Value::Null;
        };
        let (status, wait_reason) = match &entry.stage {
            MenuStage::Queued { wait_reason } => ("queued", *wait_reason),
            MenuStage::WritingSlash => ("applying", None),
            MenuStage::InPicker(_) | MenuStage::ClosingPicker { .. } | MenuStage::Leaving(_) => {
                ("picking", None)
            }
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

/// The level to choose together with a model in a menu.
fn level_for(
    agent: &str,
    choice: &Choice,
    asked: Option<String>,
    present: Option<&str>,
) -> Result<Option<String>, &'static str> {
    let levels = choice.efforts.as_deref().unwrap_or_default();
    match (asked, present, levels) {
        (Some(asked), ..) => Ok(Some(asked)),
        (None, _, []) => Ok(None),
        (None, _, [only]) => Ok(Some(only.clone())),
        (None, Some(present), levels) if levels.iter().any(|level| level == present) => {
            Ok(Some(present.to_owned()))
        }
        (None, Some(_), _) => Err(LEVEL_NOT_OFFERED),
        // Its menu shows the present level.
        (None, None, _) if agent == "agy" => Ok(None),
        (None, None, _) => Err(LEVEL_UNKNOWN),
    }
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

    fn terminal_menu_wait_reason(
        &self,
        agent_type: &str,
        session_id: &str,
        session_instance: u64,
    ) -> Option<&'static str> {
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
            if presence.state != AgentPresenceState::Done || presence.interrupted == Some(true) {
                return Some("busy");
            }
            if self.agent_presence.asks_the_user(session_id) {
                return Some("blockedScreen");
            }
        }
        let raw = live.exact_tail_bytes(TAIL_BYTES);
        // The command would be typed into a menu the user opened.
        if self
            .visible_rows(session_id, session_instance)
            .is_some_and(|lines| menu_is_open(agent_type, &lines))
        {
            return Some("blockedScreen");
        }
        // This looks only at the input, so earlier messages cannot hold it up.
        let text = String::from_utf8_lossy(&raw);
        if check_idle_prompt(agent_type, &text, live.current_dims).is_ok() {
            return None;
        }
        if screen_block_reason(&raw, live.current_dims).is_some() {
            return Some("blockedScreen");
        }
        if composer_has_user_text(&raw, live.current_dims) {
            return Some("inputNotEmpty");
        }
        // Its input has a mark of its own, so a draft is not found above.
        (agent_type == "devin").then_some("inputNotEmpty")
    }

    fn send_menu_command(
        &mut self,
        session_id: &str,
        session_instance: u64,
        command: &str,
    ) -> Result<(), &'static str> {
        let Some(permit) = self
            .agent_presence
            .terminal_management_input_permit(session_id)
        else {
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

    /// The present setting, as far as anything certain is known about it.
    async fn terminal_model_setting(
        &self,
        agent_type: &str,
        owner: &GetRequest,
        session_instance: u64,
        choices: &[Choice],
    ) -> PresentSetting {
        let native_id = self
            .agent_presence
            .get(&owner.session_id)
            .and_then(|presence| presence.conversation_id.clone());
        let transcript = match native_id.as_deref() {
            Some(native) => {
                read_terminal_transcript_model(
                    &self.runtime_store,
                    agent_type,
                    &owner.workspace_id,
                    native,
                )
                .await
            }
            None => (None, None),
        };
        let shown = self.visible_rows(&owner.session_id, session_instance);
        let shown = shown.and_then(|lines| shown_setting(agent_type, &lines, choices));
        // The history learns of a switch only with the next turn.
        let last = self
            .rooms
            .model_menus
            .last_results
            .get(&(owner.session_id.clone(), session_instance))
            .filter(|last| matches!(last.status, "confirmed" | "sentUnconfirmed"))
            .filter(|last| last.transcript_before == transcript);
        let (model, effort) = transcript.clone();
        let (model, effort, source) = if let Some((shown, level)) = shown {
            let same = model.as_deref() == Some(shown.as_str());
            let level = level.or(effort.filter(|_| same));
            (Some(shown), level, "screen")
        } else if let Some(last) = last {
            let model = last.model.clone().or(model);
            (model, last.effort.clone().or(effort), last.status)
        } else if model.is_some() || effort.is_some() {
            (model, effort, "transcript")
        } else {
            (None, None, "unknown")
        };
        PresentSetting {
            model,
            effort,
            source,
            transcript,
        }
    }

    fn visible_rows(&self, session_id: &str, session_instance: u64) -> Option<Vec<String>> {
        let live = self.sessions.get(session_id)?;
        let raw = live.exact_tail_bytes(TAIL_BYTES);
        let screen = render_terminal_screen(session_instance, &raw, live.current_dims);
        screen.ok().map(|screen| screen.raw_lines)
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
                (
                    self.rooms.models.last(&agent_type).unwrap_or_default(),
                    true,
                )
            }
        } else {
            (Default::default(), false)
        };
        let choices = choices(&agent_type, &offered);
        let current = self
            .terminal_model_setting(&agent_type, &req, session_instance, &choices)
            .await;
        let last_result = self
            .rooms
            .model_menus
            .last_results
            .get(&(req.session_id.clone(), session_instance));
        let mut available = offered.view();
        available["models"] = choices.iter().map(Choice::view).collect();
        available["efforts"] = match common_efforts(&choices) {
            Some(levels) if uses_picker(&agent_type) => json!(levels),
            _ => json!(user_allowed_efforts(&agent_type)),
        };
        available["warming"] = json!(warming);
        Ok(json!({
            "workspaceId": req.workspace_id,
            "tabId": req.tab_id,
            "sessionId": req.session_id,
            "sessionInstanceId": session_instance,
            "agentType": agent_type,
            "agentName": agent_name,
            "current": {
                "model": current.model,
                "effort": current.effort,
                "source": current.source,
            },
            "supported": support,
            "available": available,
            "pending": self.rooms.model_menus.pending_json(&req.session_id),
            "lastResult": last_result.map(MenuResult::to_json),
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
            return Err(HostError::format(support.reason.unwrap_or(
                "Switching thinking level is not supported for this Agent.",
            )));
        }
        if let Some(effort) = &req.effort {
            validate_user_effort(&agent_type, effort).map_err(HostError::format)?;
        }
        let owner = GetRequest {
            workspace_id: req.workspace_id.clone(),
            tab_id: req.tab_id.clone(),
            session_id: req.session_id.clone(),
        };
        let offered = self.rooms.models.last(&agent_type).unwrap_or_default();
        let choices = choices(&agent_type, &offered);
        let present = self
            .terminal_model_setting(&agent_type, &owner, session_instance, &choices)
            .await;
        let mut model = req.model;
        let mut effort = req.effort;
        if agent_type == "devin" && model.is_none() {
            // Its menu does not mark the present model.
            model = present.model.clone();
            if model.is_none() {
                return Err(HostError::format("Select a model first."));
            }
        }
        let mut model_name = None;
        let mut free = false;
        if let Some(id) = &mut model {
            validate_user_model_id(&agent_type, id).map_err(HostError::format)?;
            if let Some((choice, level)) = find_choice(&choices, id) {
                *id = choice.id.clone();
                model_name = Some(choice.name.clone());
                effort = effort.or(level.map(str::to_owned));
                if uses_picker(&agent_type) {
                    effort = level_for(&agent_type, choice, effort, present.effort.as_deref())
                        .map_err(HostError::format)?;
                }
                if let (Some(levels), Some(effort)) = (&choice.efforts, &effort) {
                    if !levels.contains(effort) {
                        return Err(HostError::format(LEVEL_NOT_OFFERED));
                    }
                }
                free = choice.is_free(effort.as_deref());
            } else if offered.complete || agent_type == "devin" {
                return Err(HostError::format(format!(
                    "{} does not offer model {id}.",
                    agent_display_name(&agent_type)
                )));
            }
        }
        let mut steps = user_switch_steps(
            &agent_type,
            model.as_deref().map(|id| (id, model_name.as_deref())),
            effort.as_deref(),
        );
        for step in &mut steps {
            if let UserSwitchStep::Picker { target, .. } = step {
                target.keep = present.effort.clone();
                target.free = free;
            }
        }
        if steps.is_empty() {
            return Err(HostError::format(support.reason.unwrap_or(
                "Live model switching is not supported for this Agent.",
            )));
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
            requested_model: model,
            requested_effort: effort,
            native_id,
            transcript_before: present.transcript,
            steps,
            next_index: 0,
            stage: MenuStage::Queued { wait_reason: None },
        };
        let wait_reason =
            self.terminal_menu_wait_reason(&entry.agent_type, &req.session_id, session_instance);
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
        self.verify_live_terminal_owner(&req.workspace_id, &req.tab_id, &req.session_id)?;
        let Some(mut entry) = self.rooms.model_menus.pending.remove(&req.session_id) else {
            return Ok(json!({"cancelled": false}));
        };
        if !entry.stage.is_in_a_menu() {
            self.settle_menu_result(entry, "cancelled", None, false);
            return Ok(json!({"cancelled": true}));
        }
        // It is told once the menu is closed.
        if matches!(entry.stage, MenuStage::InPicker(_)) {
            entry.stage = MenuStage::Leaving(LeavingMenu::cancelled());
        }
        self.rooms
            .model_menus
            .pending
            .insert(req.session_id.clone(), entry);
        self.look_at_rooms();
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
                    UserSwitchStep::Picker { .. } => MenuStage::InPicker(PickerRun::new()),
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
            if matches!(entry.stage, MenuStage::Leaving(_)) {
                // The menu never opened.
                self.settle_menu_result(entry, "cancelled", None, false);
                return;
            }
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
            self.settle_menu_result(entry, "failed", Some(err.to_owned()), false);
            return;
        }
        if entry.stage.is_in_a_menu() {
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
        self.settle_menu_result(entry, "sentUnconfirmed", None, false);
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
                Some(TERMINAL_CLOSED.to_owned()),
                false,
            );
            return false;
        }
        match entry.stage.clone() {
            MenuStage::Queued { wait_reason: prev } => {
                let wait = self.terminal_menu_wait_reason(
                    &entry.agent_type,
                    &entry.session_id,
                    entry.session_instance,
                );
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
            MenuStage::InPicker(run) => self.step_model_picker(entry, run),
            MenuStage::ClosingPicker {
                deadline,
                next_action_at,
            } => self.step_closing_picker(entry, deadline, next_action_at),
            MenuStage::Leaving(leaving) => self.step_leaving_menu(entry, leaving),
            MenuStage::Confirming { deadline } => {
                if uses_picker(&entry.agent_type) && self.shows_the_new_model(entry) {
                    self.settle_menu_result(entry.clone(), "confirmed", None, false);
                    return false;
                }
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
                        self.settle_menu_result(entry.clone(), "confirmed", None, false);
                        return false;
                    }
                }
                if Instant::now() >= deadline {
                    self.settle_menu_result(entry.clone(), "sentUnconfirmed", None, false);
                    return false;
                }
                true
            }
        }
    }

    fn shows_the_new_model(&self, entry: &PendingMenuSwitch) -> bool {
        let offered = self.rooms.models.last(&entry.agent_type);
        let choices = choices(&entry.agent_type, &offered.unwrap_or_default());
        let Some(lines) = self.visible_rows(&entry.session_id, entry.session_instance) else {
            return false;
        };
        let announced = (entry.agent_type == "codex")
            .then(|| announced_setting(&lines, &choices))
            .flatten();
        let shown = shown_setting(&entry.agent_type, &lines, &choices);
        [shown, announced].into_iter().flatten().any(|(id, level)| {
            let model = entry.requested_model.as_ref();
            let effort = &entry.requested_effort;
            model.is_none_or(|model| *model == id) && (effort.is_none() || *effort == level)
        })
    }

    pub(super) fn settle_menu_result(
        &mut self,
        entry: PendingMenuSwitch,
        status: &'static str,
        reason: Option<String>,
        unchanged: bool,
    ) {
        self.rooms.model_menus.last_results.insert(
            (entry.session_id.clone(), entry.session_instance),
            MenuResult {
                status,
                model: entry.requested_model,
                effort: entry.requested_effort,
                reason,
                unchanged,
                transcript_before: entry.transcript_before,
            },
        );
        self.notify_terminal_model_changed(&entry.workspace_id, &entry.tab_id, &entry.session_id);
    }
}

#[cfg(test)]
#[path = "terminal_model_menu_tests.rs"]
mod terminal_model_menu_tests;
