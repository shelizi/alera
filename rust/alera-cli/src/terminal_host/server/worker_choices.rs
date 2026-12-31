//! The model and the thinking level chosen for one worker. They count for its
//! launch only: a profile stays as it is, and the tab keeps what it started
//! with, so opening it again brings the same back.
use super::agent_models::Offered;
use super::client_delivery::LocalClientRole;
use super::dispatch_profiles::dispatch_profile;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::management_actions::WorkerChoice;
use crate::management_agent::ManagementSearchLease;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::agent_descriptor::agent_descriptor;
use alera_core::managed_agent_launch::{chooses_launch_model, launch_efforts, with_launch_choices};
use alera_core::runtime::{AgentProfile, AgentProfileLaunchMode};
use serde_json::{json, Value};
use std::future::Future;

pub(super) const MOBILE: &str = "mobile.management.";
const MAX_READ: usize = 100;
const FIXED_COMMAND: &str = "This Agent Profile runs a fixed command, so its model and thinking level cannot be chosen. Start the same Agent without a profile, or edit the profile.";

impl WorkerChoice {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Reads both values and nothing else of a request.
    pub fn of(payload: &Value) -> HostResult<Self> {
        let text = |key: &str| match &payload[key] {
            Value::Null => Ok(None),
            Value::String(value) if !value.trim().is_empty() => Ok(Some(value.clone())),
            _ => Err(HostError::format(
                "Expected the name of a model or a thinking level.",
            )),
        };
        Ok(Self {
            model: text("model")?,
            effort: text("effort")?,
        })
    }

    pub fn add_to(&self, request: &mut Value) {
        for (key, value) in [("model", &self.model), ("effort", &self.effort)] {
            if let Some(value) = value {
                request[key] = json!(value);
            }
        }
    }

    /// Changes only this copy of the profile.
    pub fn apply(&self, profile: &mut AgentProfile) -> HostResult<()> {
        if self.is_empty() {
            return Ok(());
        }
        if profile.launch_mode != AgentProfileLaunchMode::Managed {
            return Err(HostError::format(FIXED_COMMAND));
        }
        let config = profile.managed_config.clone().unwrap_or_else(|| json!({}));
        let (model, effort) = (self.model.as_deref(), self.effort.as_deref());
        let config = with_launch_choices(&profile.agent_type, &config, model, effort)
            .map_err(HostError::format)?;
        profile.managed_config = Some(config);
        Ok(())
    }
}

pub(super) fn kind(profile: &AgentProfile) -> &str {
    agent_descriptor(&profile.agent_type).map_or(&profile.agent_type, |agent| agent.id)
}

/// What can be chosen for an Agent that starts from this profile.
pub(super) fn launch_choices(profile: &AgentProfile) -> (bool, &'static [&'static str]) {
    if profile.launch_mode != AgentProfileLaunchMode::Managed {
        return (false, &[]);
    }
    let agent = &profile.agent_type;
    (chooses_launch_model(agent), launch_efforts(agent))
}

/// Some Agents offer hundreds of models, too many for one answer.
pub(super) fn for_reading(mut view: Value, query: Option<&str>) -> Value {
    let wanted = query.unwrap_or_default().to_lowercase();
    let fits = |model: &Value| {
        ["id", "name"].iter().any(|key| {
            let text = model[*key].as_str().unwrap_or_default();
            text.to_lowercase().contains(&wanted)
        })
    };
    if let Some(models) = view["models"].as_array_mut() {
        models.retain(fits);
        let found = models.len();
        models.truncate(MAX_READ);
        view["modelCount"] = json!(found);
    }
    view["kind"] = json!("agentModels");
    view["note"] = json!("Omit model and effort to start the Agent as its profile says. The thinking levels of a model count before those of the Agent. With complete false the Agent may have more models than these.");
    view
}

/// Who waits until the models of an Agent are known.
pub(crate) struct HeldStart {
    client_id: u64,
    request_id: i64,
    request_type: String,
    payload: Value,
}

impl HeldStart {
    pub(super) fn new(
        client_id: u64,
        request_id: i64,
        request_type: String,
        payload: Value,
    ) -> Self {
        Self {
            client_id,
            request_id,
            request_type,
            payload,
        }
    }
}

impl ServerActor {
    /// Checks a choice against what the Agent offers. The answer is what the
    /// user should hear about it.
    pub(super) fn check_worker_choice(
        &self,
        profile: &AgentProfile,
        choice: &WorkerChoice,
    ) -> HostResult<Option<String>> {
        let applied = choice.apply(&mut profile.clone());
        let Some(model) = &choice.model else {
            return applied.map(|()| None);
        };
        let agent = kind(profile);
        let name = agent_descriptor(agent).map_or(agent, |agent| agent.display_name);
        let offered = self.rooms.models.last(agent).unwrap_or_else(|| Offered {
            problem: Some("its models were not read yet".into()),
            ..Offered::default()
        });
        let checked = offered.check(agent, name, model, choice.effort.as_deref());
        // No profile helps when the model does not exist, so that is said even
        // where the profile could not choose one.
        if applied.is_err() && offered.models.iter().any(|known| known.id == *model) {
            return applied.map(|()| None);
        }
        let note = checked.map_err(HostError::format)?;
        match (applied, note) {
            (Err(HostError::Format(fixed)), Some(note)) => {
                Err(HostError::format(format!("{note} {fixed}")))
            }
            (applied, note) => applied.map(|()| note),
        }
    }

    async fn worker_profile(&self, id: &str) -> HostResult<AgentProfile> {
        dispatch_profile(&self.runtime_store, id)
            .await?
            .ok_or_else(|| HostError::state("Configured Agent profile not found."))
    }

    /// What the Agent of a profile can be started with. Asking its CLI takes a
    /// while, so that part runs beside the Host.
    async fn models_of(
        &self,
        profile_id: &str,
    ) -> HostResult<impl Future<Output = HostResult<Value>> + Send + 'static> {
        let profile = self.worker_profile(profile_id).await?;
        let (chooses, efforts) = launch_choices(&profile);
        let agent = kind(&profile).to_owned();
        let (models, store) = (self.rooms.models.clone(), self.runtime_store.clone());
        let runtime = self.runtime_dir.clone();
        Ok(async move {
            let offered = if chooses {
                models.find(&store, runtime, &agent).await
            } else {
                Offered::default()
            };
            let mut view = offered.view();
            view["profileId"] = json!(profile.id);
            view["agentType"] = json!(agent);
            view["choosesModel"] = json!(chooses);
            view["efforts"] = json!(efforts);
            Ok(view)
        })
    }

    /// For the apps.
    pub(super) async fn room_agent_models(
        &self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<impl Future<Output = HostResult<Value>> + Send + 'static> {
        if request_type.starts_with(MOBILE) {
            self.admit_mobile_management(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let only = payload.as_object().is_some_and(|fields| fields.len() == 1);
        let profile = payload["profileId"].as_str().filter(|_| only);
        let profile = profile.ok_or_else(|| HostError::format("Invalid room request field."))?;
        self.models_of(profile).await
    }

    /// For the management Agents, which ask with their own capability.
    pub(super) async fn start_model_lookup(
        &self,
        client_id: u64,
        request_id: i64,
        lease: ManagementSearchLease,
        (profile_id, query): (&str, Option<String>),
    ) -> HostResult<()> {
        let look = self.models_of(profile_id).await?;
        let look = async move { Ok(for_reading(look.await?, query.as_deref())) };
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementMcp.lookup",
            look,
            move |client_id, request_id, result| ServerCommand::ManagementLookupFinished {
                client_id,
                request_id,
                lease,
                result,
            },
        )
    }

    /// Whether a request to start a worker waits here, because it names a model
    /// and nobody asked its Agent yet which ones it has. Anything wrong with
    /// the request is said when it goes on.
    pub(super) async fn hold_worker_start(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        let request = match request_type {
            "managementMcp.call" if payload["tool"] == "alera.propose_worker" => {
                let cli = self.clients.get(&client_id).is_some_and(|client| {
                    client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
                });
                let (generation, token) = (&payload["generation"], &payload["capability"]);
                let allowed = matches!((generation.as_str(), token.as_str()),
                    (Some(generation), Some(token))
                        if cli && self.management_agent.authorize_mcp(generation, token, true));
                if !allowed {
                    return Ok(false);
                }
                // Another computer chooses from its own profiles.
                if !payload["arguments"]["hostId"].is_null() {
                    return Ok(false);
                }
                &payload["arguments"]
            }
            "managementAgent.startRoomWorker" => {
                self.require_desktop_app(client_id)?;
                payload
            }
            "mobile.management.startRoomWorker" => {
                self.admit_mobile_management(client_id, request_type, payload)
                    .await?;
                payload
            }
            _ => return Ok(false),
        };
        self.require_auth(client_id)?;
        let (Some(_), Some(id)) = (request["model"].as_str(), request["profileId"].as_str()) else {
            return Ok(false);
        };
        let profile = self.worker_profile(id).await?;
        let agent = kind(&profile).to_owned();
        if !launch_choices(&profile).0 || self.rooms.models.fresh(&agent).is_some() {
            return Ok(false);
        }
        let (models, store) = (self.rooms.models.clone(), self.runtime_store.clone());
        let runtime = self.runtime_dir.clone();
        let (request_type, payload) = (request_type.to_owned(), payload.clone());
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementAgent.workerModels",
            async move {
                models.find(&store, runtime, &agent).await;
                Ok(())
            },
            move |client_id, request_id, _: HostResult<()>| {
                ServerCommand::HeldWorkerStart(HeldStart {
                    client_id,
                    request_id,
                    request_type,
                    payload,
                })
            },
        )?;
        Ok(true)
    }

    pub(super) async fn finish_held_worker_start(&mut self, held: HeldStart) {
        // Whoever asked has gone.
        if self.require_auth(held.client_id).is_err() {
            return;
        }
        let (client, kind, payload) = (held.client_id, &*held.request_type, &held.payload);
        let result = if kind.starts_with(MOBILE) {
            self.handle_mobile_management_request(client, kind, payload)
                .await
        } else if kind == "managementMcp.call" {
            self.handle_management_mcp_request(client, kind, payload)
                .await
        } else {
            self.handle_management_agent_request(client, kind, payload)
                .await
        };
        self.finish_deferred_request(client, held.request_id, result);
    }
}

#[cfg(test)]
#[path = "worker_choices_tests.rs"]
mod tests;
