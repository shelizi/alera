//! The model and thinking level another computer chooses for work here. This
//! computer says what its Agents offer, because they and their accounts are
//! here, and checks a choice again before it starts anything.
use super::agent_models::Offered;
use super::dispatch_profiles::dispatch_profile;
use super::peer_task::Task;
use super::worker_choices::{kind, launch_choices};
use super::{ServerActor, ServerCommand};
use crate::management_actions::WorkerChoice;
use crate::terminal_host::peer_access::{PeerIdentity, Standing};
use alera_core::runtime::AgentProfile;
use serde::Deserialize;
use serde_json::{json, Value};
use std::future::Future;
use tokio::sync::oneshot::Sender;

/// Names only, and never why: that can name a path or an account.
const NO_LIST: &str = "Alera could not read the list of this Agent on that computer. Leave model and effort empty to use what its profile says.";
const MAX_SENT: usize = 500;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Asked {
    profile_id: String,
}

/// What may be told of it.
fn view(profile_id: &str, agent: &str, chooses: bool, efforts: &[&str], offered: Offered) -> Value {
    let models = offered.models.iter().take(MAX_SENT).map(|model| {
        let mut row = json!({"id":model.id,"name":model.name});
        if let Some(efforts) = &model.efforts {
            row["efforts"] = json!(efforts);
        }
        row
    });
    json!({"profileId":profile_id,"agentType":agent,"choosesModel":chooses,"efforts":efforts,
        "models":models.collect::<Vec<_>>(),"complete":offered.complete,
        "problem":offered.problem.map(|_| NO_LIST)})
}

impl ServerActor {
    /// Answers `peer.models`. Asking a program takes a while, so that part runs
    /// beside the Host.
    pub(super) async fn answer_peer_models(
        &self,
        peer: PeerIdentity,
        payload: Value,
        reply: Sender<Result<Value, &'static str>>,
    ) {
        match self.peer_models(&peer, payload).await {
            Ok(look) => {
                tokio::spawn(async move {
                    let _ = reply.send(Ok(look.await));
                });
            }
            Err(code) => {
                let _ = reply.send(Err(code));
            }
        }
    }

    async fn peer_models(
        &self,
        peer: &PeerIdentity,
        payload: Value,
    ) -> Result<impl Future<Output = Value> + Send + 'static, &'static str> {
        let asked: Asked = serde_json::from_value(payload).map_err(|_| "invalid_request")?;
        let profile = self.peer_profile(peer, &asked.profile_id).await?;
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
            view(&profile.id, &agent, chooses, efforts, offered)
        })
    }

    /// Only a profile this computer offers to that one.
    async fn peer_profile(
        &self,
        peer: &PeerIdentity,
        profile_id: &str,
    ) -> Result<AgentProfile, &'static str> {
        self.peer_account_matches(peer).await?;
        let access = &self.account_push.peer_access;
        let Standing::Allowed(source) = access.standing(peer).await else {
            return Err("not_approved");
        };
        let catalog = access.catalog(&source).await.map_err(|_| "unavailable")?;
        if !catalog.profiles.iter().any(|it| it.id == profile_id) {
            return Err("profile_denied");
        }
        dispatch_profile(&self.runtime_store, profile_id)
            .await
            .map_err(|_| "unavailable")?
            .ok_or("profile_denied")
    }

    /// Set when new work names a model and its Agent was not asked yet which
    /// ones it has. The request is taken up again after that.
    pub(super) async fn peer_models_to_read(
        &self,
        peer: &PeerIdentity,
        payload: &Value,
    ) -> Option<impl Future<Output = ()> + Send + 'static> {
        payload["model"].as_str()?;
        let id = payload["profileId"].as_str()?;
        let profile = self.peer_profile(peer, id).await.ok()?;
        let agent = kind(&profile).to_owned();
        if !launch_choices(&profile).0 || self.rooms.models.fresh(&agent).is_some() {
            return None;
        }
        let (models, store) = (self.rooms.models.clone(), self.runtime_store.clone());
        let runtime = self.runtime_dir.clone();
        Some(async move {
            models.find(&store, runtime, &agent).await;
        })
    }

    pub(super) async fn hold_peer_dispatch(
        &self,
        peer: PeerIdentity,
        payload: Value,
        reply: Sender<Result<Value, &'static str>>,
    ) -> Option<(PeerIdentity, Value, Sender<Result<Value, &'static str>>)> {
        let Some(look) = self.peer_models_to_read(&peer, &payload).await else {
            return Some((peer, payload, reply));
        };
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            look.await;
            let kind = "peer.dispatch".to_owned();
            let _ = inbox.send(ServerCommand::PeerWork {
                peer,
                kind,
                payload,
                reply,
            });
        });
        None
    }

    /// Tells the computer that gave out this work when the model it named
    /// starts without anyone having checked that the Agent has it. Never why,
    /// which can name a path or an account.
    pub(super) async fn note_peer_choice(
        &self,
        assignment: &str,
        profile: &AgentProfile,
        choice: &WorkerChoice,
    ) {
        let Some(model) = &choice.model else {
            return;
        };
        if !matches!(self.check_worker_choice(profile, choice), Ok(Some(_))) {
            return;
        }
        let note = format!("The computer that does the work could not check whether its Agent has the model {model}. Look at its Terminal.");
        if let Err(error) = self.runtime_store.note_peer_model(assignment, &note).await {
            tracing::warn!("an unchecked model was not noted: {error}");
        }
    }

    /// Why this computer does not start it with what was chosen, with what it
    /// does take. Nothing else is ever started in its place.
    pub(super) async fn peer_choice_refusal(
        &self,
        task: &Task,
    ) -> Result<Option<String>, &'static str> {
        let choice = WorkerChoice {
            model: task.model.clone(),
            effort: task.effort.clone(),
        };
        if choice.is_empty() {
            return Ok(None);
        }
        let profile = dispatch_profile(&self.runtime_store, &task.profile_id)
            .await
            .map_err(|_| "unavailable")?
            .ok_or("profile_denied")?;
        let checked = self.check_worker_choice(&profile, &choice);
        Ok(checked.err().map(|error| error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::agent_models::Model;
    use super::*;

    #[test]
    fn only_names_of_models_and_levels_leave_this_computer() {
        let offered = Offered {
            models: vec![Model {
                id: "gpt".into(),
                name: "GPT".into(),
                efforts: Some(vec!["high".into()]),
                cost: Some("Free".into()),
            }],
            complete: false,
            problem: Some("C:/Users/name/.codex could not be read".into()),
        };
        let told = view("codex", "codex", true, &["low"], offered);
        assert_eq!(
            told["models"],
            json!([{"id":"gpt","name":"GPT","efforts":["high"]}])
        );
        assert_eq!(told["problem"], NO_LIST);
        assert!(!told.to_string().contains("Users"));
    }
}
