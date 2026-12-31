//! What an Agent of another computer can be started with, asked there when
//! somebody wants to choose. Never part of the list that computer offers.
use super::client_delivery::LocalClientRole;
use super::peer_access_requests::peer_failure;
use super::room_requests::stored;
use super::worker_choices::{for_reading, MOBILE};
use super::{ClientKind, ServerActor, ServerCommand};
use crate::management_agent::ManagementSearchLease;
use crate::mobile_access::host_name;
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{
    connection::PeerConnection, visible, PEER_MODEL_CHOICE_FEATURE,
};
use alera_core::managed_agent_launch::valid_launch_model;
use alera_core::runtime::PeerTarget;
use serde::Deserialize;
use serde_json::{json, Value};
use std::future::Future;

pub(super) const UPDATE_THERE: &str = "Alera on the other computer cannot choose a model or thinking level yet. Update it there, or leave them empty.";
const MAX_MODELS: usize = 500;
const MAX_EFFORTS: usize = 20;
const MAX_REFUSAL: usize = 2000;

/// Why the other computer did not take a choice, as it may be shown.
pub(super) fn refusal_words(why: &str) -> String {
    visible(why).chars().take(MAX_REFUSAL).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Asked {
    runtime_id: String,
    profile_id: String,
}

fn names(value: &Value) -> Vec<String> {
    let items = value.as_array().into_iter().flatten().take(MAX_EFFORTS);
    let items = items.filter_map(Value::as_str);
    items.map(visible).filter(|it| !it.is_empty()).collect()
}

/// Another computer sent it and it is shown, so only what is expected passes.
fn clean(runtime_id: &str, profile_id: &str, told: &Value) -> Value {
    let models = told["models"].as_array().into_iter().flatten();
    let models = models.take(MAX_MODELS).filter_map(|model| {
        let id = model["id"].as_str().filter(|id| valid_launch_model(id))?;
        let name = visible(model["name"].as_str().unwrap_or(id));
        let mut row = json!({"id":id,"name":name});
        if model["efforts"].is_array() {
            row["efforts"] = json!(names(&model["efforts"]));
        }
        Some(row)
    });
    json!({"runtimeId":runtime_id,"profileId":profile_id,
        "agentType":visible(told["agentType"].as_str().unwrap_or_default()),
        "choosesModel":told["choosesModel"] == true,"efforts":names(&told["efforts"]),
        "models":models.collect::<Vec<_>>(),"complete":told["complete"] == true,
        "problem":told["problem"].as_str().map(visible)})
}

async fn ask(
    service: &AleraAccountService,
    target: &PeerTarget,
    profile_id: &str,
) -> HostResult<Value> {
    let (id, key) = (&target.runtime_id, &target.public_key);
    let mut peer = PeerConnection::open(service, id, Some(key))
        .await
        .map_err(|error| peer_failure(&error))?;
    let answer = async {
        let state = peer.hello(&host_name()).await;
        if state.map_err(|error| peer_failure(&error))? != "allowed" {
            return Err(HostError::state(
                "The other computer did not approve this one yet.",
            ));
        }
        let able = peer
            .features
            .iter()
            .any(|it| it == PEER_MODEL_CHOICE_FEATURE);
        if !able {
            return Err(HostError::state(UPDATE_THERE));
        }
        let asked = json!({"profileId":profile_id});
        let told = peer.request("peer.models", asked).await;
        told.map_err(|error| peer_failure(&error))
    }
    .await;
    peer.close().await;
    answer
}

impl ServerActor {
    /// Always answers once the computer is known. `problem` says why nothing
    /// can be chosen, and then the work can still start as the profile says.
    pub(super) async fn models_elsewhere(
        &self,
        runtime_id: &str,
        profile_id: &str,
    ) -> HostResult<impl Future<Output = HostResult<Value>> + Send + 'static> {
        let (_, target, _) = self.remote_target(runtime_id).await?;
        let service = self.account_push.service.clone();
        let (runtime_id, profile_id) = (runtime_id.to_owned(), profile_id.to_owned());
        Ok(async move {
            let told = match ask(&service, &target, &profile_id).await {
                Ok(told) => told,
                Err(error) => json!({"problem":error.to_string()}),
            };
            Ok(clean(&runtime_id, &profile_id, &told))
        })
    }

    /// For the apps.
    pub(super) async fn remote_agent_models(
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
        let asked: Asked = serde_json::from_value(payload.clone())
            .map_err(|_| HostError::format("Invalid room request field."))?;
        self.models_elsewhere(&asked.runtime_id, &asked.profile_id)
            .await
    }

    /// For the lead, who alone sees other computers.
    pub(super) async fn start_remote_model_lookup(
        &mut self,
        client_id: u64,
        request_id: i64,
        generation: &str,
        lease: ManagementSearchLease,
        (host, profile_id, query): (&str, &str, Option<String>),
    ) -> HostResult<()> {
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Local && client.local_role == LocalClientRole::Cli
        }) {
            return Err(HostError::unauthorized("Not authorized."));
        }
        let bot = self.calling_bot(generation).await?;
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        if state.lead_bot_id.as_deref() != Some(bot.as_str()) {
            return Err(HostError::state(super::remote_lead_tools::NOT_LEAD));
        }
        let look = self.models_elsewhere(host, profile_id).await?;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_another_computer_says_of_its_models_is_cut_to_names() {
        let told = json!({"choosesModel":true,"efforts":["high",7],"token":"secret",
            "models":[{"id":"gpt","name":"G\u{202e}PT","path":"C:/x"},{"id":"a b\n"}]});
        let shown = clean("studio", "codex", &told);
        assert_eq!(
            shown["models"],
            json!([{"id":"gpt","name":visible("G\u{202e}PT")}])
        );
        assert_eq!(shown["efforts"], json!(["high"]));
        assert!(shown.get("token").is_none());
    }
}
