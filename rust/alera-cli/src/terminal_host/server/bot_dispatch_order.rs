//! Selects a dispatch target from the saved `agents.dispatchOrder` list when
//! `alera.propose_worker` omits `profileId`.
use super::bot_quota_pacing::{
    quota_pacing_candidate_for_row, resolve_profile_quota_row, row_verdict_at, PaceCandidate,
    ResolvedProfileAccount,
};
use super::dispatch_profiles::{dispatch_profile, is_saved};
use super::room_requests::parse;
use super::ServerActor;
use crate::agent_quota::QuotaVerdict;
use crate::management_actions::{DispatchRequest, WorkerChoice};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::agent_order::AgentOrderEntry;
use alera_core::runtime::{AgentProfile, DispatchOrderMode, FOLLOWED_AGENT};
use serde::Deserialize;
use serde_json::{json, Value};

/// Seam for external quota exhaustion data in tests or future sources.
/// Returning `None` means not known to be exhausted (treated as available).
pub(super) trait QuotaExhaustedLookup: Send + Sync {
    fn exhausted_reason(&self, agent_type: &str) -> Option<String>;
}

pub(super) fn exhausted_quota_reason(resets_at: Option<i64>) -> String {
    match resets_at.and_then(chrono::DateTime::from_timestamp_millis) {
        Some(at) => format!("quota exhausted (resets at {})", at.to_rfc3339()),
        None => "quota exhausted".into(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OrderRequest {
    order: Option<Vec<AgentOrderEntry>>,
    lead_order: Option<Vec<AgentOrderEntry>>,
    restrict_dispatch: Option<bool>,
    mode: Option<DispatchOrderMode>,
}

fn entry_label(entry: &AgentOrderEntry) -> String {
    match (&entry.model, &entry.effort) {
        (Some(model), Some(effort)) => format!("{} ({model}/{effort})", entry.agent),
        (Some(model), None) => format!("{} ({model})", entry.agent),
        (None, Some(effort)) => format!("{} ({effort})", entry.agent),
        (None, None) => entry.agent.clone(),
    }
}

fn skipped_json(entry: &AgentOrderEntry, reason: &str) -> Value {
    let mut row = json!({"agent": entry.agent, "reason": reason});
    if let Some(model) = &entry.model {
        row["model"] = json!(model);
    }
    if let Some(effort) = &entry.effort {
        row["effort"] = json!(effort);
    }
    row
}

fn validate_work_type(order: &[AgentOrderEntry], request: &DispatchRequest) -> HostResult<()> {
    if request.work_type.is_none() && order.iter().any(|row| !row.excluded_work_types.is_empty()) {
        return Err(HostError::state(
            "New dispatch requires workType because the order excludes work types.",
        ));
    }
    Ok(())
}

fn allows_work_type(row: &AgentOrderEntry, request: &DispatchRequest) -> bool {
    !request.work_type.as_ref().is_some_and(|kind| {
        row.excluded_work_types
            .iter()
            .any(|excluded| excluded.eq_ignore_ascii_case(kind))
    })
}

impl ServerActor {
    pub(super) async fn set_bot_dispatch_order(&mut self, payload: &Value) -> HostResult<Value> {
        let request: OrderRequest = parse(payload)?;
        if request.order.is_none()
            && request.lead_order.is_none()
            && request.restrict_dispatch.is_none()
            && request.mode.is_none()
        {
            return Err(HostError::format("Missing Agent order."));
        }
        if let Some(order) = &request.lead_order {
            super::lead_rotation::validate(order).map_err(HostError::format)?;
        }
        let saved = if let Some(order) = request.order {
            self.runtime_store
                .set_bot_dispatch_order(order)
                .await
                .map_err(|error| HostError::format(error.to_string()))?
        } else {
            self.runtime_store
                .bot_dispatch_order()
                .await
                .map_err(super::room_requests::stored)?
        };
        if let Some(order) = request.lead_order {
            self.set_lead_order(order)
                .await
                .map_err(super::room_requests::stored)?;
        }
        if let Some(restrict) = request.restrict_dispatch {
            self.runtime_store
                .set_metadata("agents.restrictDispatch", if restrict { "1" } else { "0" })
                .await
                .map_err(super::room_requests::stored)?;
        }
        let mode = if let Some(mode) = request.mode {
            self.runtime_store
                .set_bot_dispatch_order_mode(mode)
                .await
                .map_err(super::room_requests::stored)?;
            mode
        } else {
            self.runtime_store
                .bot_dispatch_order_mode()
                .await
                .map_err(super::room_requests::stored)?
        };
        self.notice_room(None);
        Ok(json!({"saved": true, "order": saved, "mode": mode.as_str()}))
    }

    pub(super) async fn restricts_dispatch(&self) -> HostResult<bool> {
        self.runtime_store
            .get_metadata("agents.restrictDispatch")
            .await
            .map(|value| value.as_deref() == Some("1"))
            .map_err(super::room_requests::stored)
    }

    pub(super) async fn dispatch_exception(
        &self,
        chat: Option<&str>,
        agent: &str,
        request: &DispatchRequest,
    ) -> HostResult<Option<String>> {
        let (Some(chat), Some(id)) = (chat, request.user_message_id.as_deref()) else {
            return Ok(None);
        };
        let message = self
            .runtime_store
            .room_message(id)
            .await
            .map_err(super::room_requests::stored)?;
        if self
            .message_behind(chat, None)
            .await
            .map_err(super::room_requests::stored)?
            .as_deref()
            == Some(id)
            && message.is_some_and(|message| {
                message.author == alera_core::runtime::RoomAuthor::User
                    && message
                        .text
                        .split(|character: char| {
                            !character.is_ascii_alphanumeric() && character != '-'
                        })
                        .any(|word| canonical_agent_id(&word.to_ascii_lowercase()) == Some(agent))
            })
        {
            return Ok(Some(id.to_owned()));
        }
        Err(HostError::state(
            "Use the current message in which the user named this Agent.",
        ))
    }

    pub(super) async fn enforce_dispatch(
        &self,
        chat: Option<&str>,
        agent: &str,
        choice: &mut WorkerChoice,
        request: &DispatchRequest,
    ) -> HostResult<Option<String>> {
        if !self.restricts_dispatch().await? {
            return Ok(None);
        }
        let order = self
            .runtime_store
            .bot_dispatch_order()
            .await
            .map_err(super::room_requests::stored)?;
        let agent = canonical_agent_id(agent).map_or(agent, |canonical| canonical);
        validate_work_type(&order, request)?;
        let Some(row) = order.iter().find(|row| {
            canonical_agent_id(&row.agent) == Some(agent)
                && choice
                    .model
                    .as_ref()
                    .is_none_or(|model| row.model.as_ref() == Some(model))
                && allows_work_type(row, request)
        }) else {
            // The user's own words allow the Agent, whichever of the agent,
            // model or work type the list does not have.
            if let Some(id) = self.dispatch_exception(chat, agent, request).await? {
                return Ok(Some(id));
            }
            let allowed = order
                .iter()
                .filter(|row| allows_work_type(row, request))
                .map(entry_label)
                .collect::<Vec<_>>();
            return Err(HostError::state(format!(
                "Agent, model or work type refused by agents.dispatchOrder. Allowed: {}.",
                if allowed.is_empty() {
                    "none".into()
                } else {
                    allowed.join(", ")
                }
            )));
        };
        choice.model = choice.model.take().or_else(|| row.model.clone());
        choice.effort = choice.effort.take().or_else(|| row.effort.clone());
        Ok(None)
    }

    /// A message to an Agent that no Bot dispatched is new work for it, also
    /// when it goes by its Terminal and not by an assignment.
    pub(super) async fn check_new_terminal_work(
        &self,
        generation: &str,
        handle: &str,
    ) -> HostResult<()> {
        if self.calling_bot(generation).await.is_err() {
            return Ok(());
        }
        let Some(session) = self.sessions.get(handle) else {
            return Ok(());
        };
        let dispatched = self
            .runtime_store
            .bot_assignment_of_session(handle, session.instance_id())
            .await
            .map_err(super::room_requests::stored)?
            .is_some_and(|item| item.is_of_a_bot() || item.profile_id != FOLLOWED_AGENT);
        let Some(agent) = self.agent_in(handle).filter(|_| !dispatched) else {
            return Ok(());
        };
        self.enforce_dispatch(None, &agent, &mut Default::default(), &Default::default())
            .await
            .map(drop)
    }

    fn waiting_for_confirmation(&self, workspace_id: &str, canonical_agent: &str) -> bool {
        self.sessions.values().any(|session| {
            session.workspace_id == workspace_id
                && self.agent_presence.asks_the_user(&session.id)
                && self
                    .agent_presence
                    .agent_type(&session.id)
                    .and_then(canonical_agent_id)
                    == Some(canonical_agent)
        })
    }

    async fn resolve_order_profile(
        &self,
        saved_profiles: &[AgentProfile],
        canonical_agent: &str,
        choice: &WorkerChoice,
    ) -> HostResult<Option<AgentProfile>> {
        #[cfg(test)]
        let saved = if let Some(lookup) = &self.rooms.dispatch_profile_lookup {
            lookup(canonical_agent)
        } else {
            saved_profiles
                .iter()
                .find(|profile| canonical_agent_id(&profile.agent_type) == Some(canonical_agent))
                .cloned()
        };
        #[cfg(not(test))]
        let saved = saved_profiles
            .iter()
            .find(|profile| canonical_agent_id(&profile.agent_type) == Some(canonical_agent))
            .cloned();
        let Some(profile) = saved else {
            return self.installed_order_profile(canonical_agent).await;
        };
        if choice.is_empty()
            || !is_saved(&profile)
            || self.check_worker_choice(&profile, choice).is_ok()
        {
            return Ok(Some(profile));
        }
        let installed = self.installed_order_profile(canonical_agent).await?;
        if installed
            .as_ref()
            .is_some_and(|candidate| self.check_worker_choice(candidate, choice).is_ok())
        {
            return Ok(installed);
        }
        Ok(Some(profile))
    }

    async fn installed_order_profile(
        &self,
        canonical_agent: &str,
    ) -> HostResult<Option<AgentProfile>> {
        #[cfg(test)]
        if let Some(lookup) = &self.rooms.dispatch_profile_lookup {
            return Ok(lookup(&format!("installed:{canonical_agent}")));
        }
        dispatch_profile(&self.runtime_store, &format!("installed:{canonical_agent}")).await
    }

    pub(super) async fn select_dispatch_target(
        &self,
        workspace_id: &str,
        explicit_choice: &WorkerChoice,
        request: &DispatchRequest,
    ) -> HostResult<(AgentProfile, WorkerChoice, Option<String>, Value)> {
        self.select_dispatch_target_excluding(workspace_id, explicit_choice, request, None)
            .await
    }

    pub(super) async fn select_dispatch_target_excluding(
        &self,
        workspace_id: &str,
        explicit_choice: &WorkerChoice,
        request: &DispatchRequest,
        exclude_canonical_agent: Option<&str>,
    ) -> HostResult<(AgentProfile, WorkerChoice, Option<String>, Value)> {
        let order = self
            .runtime_store
            .bot_dispatch_order()
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        let restricted = self.restricts_dispatch().await?;
        if restricted {
            if request.user_message_id.is_some() {
                return Err(HostError::state(
                    "Give profileId for the Agent the user named.",
                ));
            }
            validate_work_type(&order, request)?;
        }
        if order.is_empty() {
            return Err(HostError::state(
                "No dispatch order is configured in agents.dispatchOrder. Specify profileId explicitly or ask the user to configure the dispatch order.",
            ));
        }
        let saved_profiles = self
            .runtime_store
            .list_agent_profiles()
            .await
            .map_err(|_| HostError::state("Agent profiles unavailable."))?;
        let cached_quota = if self.rooms.quota_lookup.is_some() {
            None
        } else {
            self.cached_quota_view().await.ok()
        };
        let (order_mode, mode_note) = match self.runtime_store.bot_dispatch_order_mode().await {
            Ok(mode) => (mode, None),
            Err(error) => {
                tracing::warn!(
                    "dispatch order mode could not be read; keeping list order: {error}"
                );
                (
                    DispatchOrderMode::Manual,
                    Some("dispatch order mode could not be read; kept list order"),
                )
            }
        };
        let pacing_on = order_mode == DispatchOrderMode::Auto && request.user_message_id.is_none();
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut skipped = Vec::new();
        let mut summary = Vec::new();
        let mut candidates = Vec::new();
        for (index, entry) in order.iter().enumerate() {
            let Some(canonical) = canonical_agent_id(&entry.agent) else {
                let reason = "unknown agent";
                skipped.push(skipped_json(entry, reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            };
            if exclude_canonical_agent.is_some_and(|excluded| excluded == canonical) {
                let reason = "excluded (paused for quota)";
                skipped.push(skipped_json(entry, reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            }
            if restricted
                && (!allows_work_type(entry, request)
                    || explicit_choice
                        .model
                        .as_ref()
                        .is_some_and(|model| entry.model.as_ref() != Some(model)))
            {
                let reason = "model or work type excluded by dispatch order";
                skipped.push(skipped_json(entry, reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            }
            let effective_choice = WorkerChoice {
                model: explicit_choice
                    .model
                    .clone()
                    .or_else(|| entry.model.clone()),
                effort: explicit_choice
                    .effort
                    .clone()
                    .or_else(|| entry.effort.clone()),
            };
            let Some(profile) = self
                .resolve_order_profile(&saved_profiles, canonical, &effective_choice)
                .await?
            else {
                let reason = "not installed";
                skipped.push(skipped_json(entry, reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            };
            let account_binding = resolve_profile_quota_row(cached_quota.as_ref(), canonical);
            let quota_reason = match &self.rooms.quota_lookup {
                Some(lookup) => lookup.exhausted_reason(canonical),
                None => match account_binding {
                    ResolvedProfileAccount::Bound { row, .. } => {
                        match row_verdict_at(cached_quota.as_ref(), row, now_ms) {
                            QuotaVerdict::Exhausted { resets_at } => {
                                Some(exhausted_quota_reason(resets_at))
                            }
                            QuotaVerdict::Available { .. } | QuotaVerdict::Unknown { .. } => None,
                        }
                    }
                    ResolvedProfileAccount::Ambiguous | ResolvedProfileAccount::Missing => None,
                },
            };
            if let Some(reason) = quota_reason {
                skipped.push(skipped_json(entry, &reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            }
            if self.waiting_for_confirmation(workspace_id, canonical) {
                let reason = "waiting for confirmation";
                skipped.push(skipped_json(entry, reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            }
            let model_note = match self.check_worker_choice(&profile, &effective_choice) {
                Ok(note) => note,
                Err(error) => {
                    let reason = match error {
                        HostError::Format(message)
                        | HostError::State(message)
                        | HostError::Unauthorized(message)
                        | HostError::Timeout(message) => message,
                        other => other.to_string(),
                    };
                    skipped.push(skipped_json(entry, &reason));
                    summary.push(format!("{}: {reason}", entry_label(entry)));
                    continue;
                }
            };
            let mut selected = json!({
                "agent": canonical,
                "profileId": profile.id,
                "profileName": profile.name,
            });
            if let Some(model) = &effective_choice.model {
                selected["model"] = json!(model);
            }
            if let Some(effort) = &effective_choice.effort {
                selected["effort"] = json!(effort);
            }
            let pace = match account_binding {
                ResolvedProfileAccount::Bound { row, .. } => {
                    quota_pacing_candidate_for_row(cached_quota.as_ref(), canonical, row, now_ms)
                }
                ResolvedProfileAccount::Ambiguous | ResolvedProfileAccount::Missing => {
                    PaceCandidate::neutral()
                }
            };
            if !pacing_on {
                let reason = if request.user_message_id.is_some() {
                    "user-named Agent".to_string()
                } else {
                    pace.selection_reason(order_mode, 1)
                };
                let mut receipt = json!({
                    "fromOrder": true,
                    "mode": order_mode.as_str(),
                    "reason": reason,
                    "selected": selected,
                    "skipped": skipped,
                });
                if let Some(note) = mode_note {
                    receipt["modeNote"] = json!(note);
                }
                if let Some(line) = pace.status_line {
                    receipt["quotaStatus"] = json!(line);
                }
                return Ok((profile, effective_choice, model_note, receipt));
            }
            candidates.push((index, profile, effective_choice, model_note, selected, pace));
        }
        let eligible_count = candidates.len();
        if let Some((_, profile, effective_choice, model_note, selected, pace)) = candidates
            .into_iter()
            .min_by_key(|(index, _, _, _, _, pace)| pace.sort_key(*index))
        {
            let mut receipt = json!({
                "fromOrder": true,
                "mode": order_mode.as_str(),
                "reason": pace.selection_reason(order_mode, eligible_count),
                "selected": selected,
                "skipped": skipped,
            });
            if let Some(note) = mode_note {
                receipt["modeNote"] = json!(note);
            }
            if let Some(ref line) = pace.status_line {
                receipt["quotaStatus"] = json!(line);
            }
            if let Some(note) = pace.over_note_for(eligible_count) {
                receipt["quotaPacingNote"] = json!(note);
            }
            return Ok((profile, effective_choice, model_note, receipt));
        }
        Err(HostError::state(format!(
            "No agent from agents.dispatchOrder is available: {}",
            summary.join("; ")
        )))
    }
}

#[cfg(test)]
#[path = "bot_dispatch_order_tests.rs"]
mod bot_dispatch_order_tests;
