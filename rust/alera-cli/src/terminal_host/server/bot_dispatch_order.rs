//! Selects a dispatch target from the saved `agents.dispatchOrder` list when
//! `alera.propose_worker` omits `profileId`.
use super::dispatch_profiles::{dispatch_profile, is_saved};
use super::room_requests::parse;
use super::ServerActor;
use crate::agent_quota::{agent_quota_verdict, QuotaVerdict};
use crate::management_actions::WorkerChoice;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::agent_order::AgentOrderEntry;
use alera_core::runtime::AgentProfile;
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

fn quota_exhausted_reason_from_view(view: Option<&Value>, canonical_agent: &str) -> Option<String> {
    let view = view?;
    match agent_quota_verdict(view, canonical_agent) {
        QuotaVerdict::Exhausted { resets_at } => Some(exhausted_quota_reason(resets_at)),
        QuotaVerdict::Available { .. } | QuotaVerdict::Unknown { .. } => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OrderRequest {
    order: Option<Vec<AgentOrderEntry>>,
    lead_order: Option<Vec<AgentOrderEntry>>,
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

impl ServerActor {
    pub(super) async fn set_bot_dispatch_order(&mut self, payload: &Value) -> HostResult<Value> {
        let request: OrderRequest = parse(payload)?;
        if request.order.is_none() && request.lead_order.is_none() {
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
        self.notice_room(None);
        Ok(json!({"saved": true, "order": saved}))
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
    ) -> HostResult<(AgentProfile, WorkerChoice, Option<String>, Value)> {
        let order = self
            .runtime_store
            .bot_dispatch_order()
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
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
        let mut skipped = Vec::new();
        let mut summary = Vec::new();
        for entry in &order {
            let Some(canonical) = canonical_agent_id(&entry.agent) else {
                let reason = "unknown agent";
                skipped.push(skipped_json(entry, reason));
                summary.push(format!("{}: {reason}", entry_label(entry)));
                continue;
            };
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
            let quota_reason = match &self.rooms.quota_lookup {
                Some(lookup) => lookup.exhausted_reason(canonical),
                None => quota_exhausted_reason_from_view(cached_quota.as_ref(), canonical),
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
            let receipt = json!({
                "fromOrder": true,
                "selected": selected,
                "skipped": skipped,
            });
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
