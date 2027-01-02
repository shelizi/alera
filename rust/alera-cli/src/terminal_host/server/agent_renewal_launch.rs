//! A new conversation that is a new process starts with the model and the
//! thinking level the Agent works with now, not with those it was opened with.

use super::agent_model_switch::read_terminal_transcript_model;
use super::agent_resume_settings::{insert_before_separator, remove_option};
use super::agent_title_state::AgentTitleState;
use super::terminal_startup_commands::tab_agent_type;
use super::ServerActor;
use crate::terminal_host::orchestration::agent_profile_launch_snapshot::AGENT_PROFILE_LAUNCH_SNAPSHOT_KEY;
use alera_core::managed_agent_launch::{
    build_managed_agent_launch, chooses_launch_model, launch_efforts, with_launch_choices,
};
use alera_core::runtime::WorkspaceTabRecord;
use anyhow::Result;
use serde_json::{json, Value};

const MODEL_UNREAD: &str =
    "The current model could not be read, so that of the launch settings is used.";
const EFFORT_UNREAD: &str =
    "The current thinking level could not be read, so that of the launch settings is used.";
const COMMAND_LINE: &str = "The launch is a command line, which Alera does not change, so it starts with the model and thinking level written there.";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Choice {
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
}

impl ServerActor {
    /// The transcript knows what was changed in the Terminal. The Agents
    /// without one leave what the Host itself chose or switched to.
    pub(super) async fn current_choice(&self, tab: &WorkspaceTabRecord) -> Result<Choice> {
        let state = AgentTitleState::read(tab);
        let native = state.as_ref().and_then(|state| state.native_id.as_deref());
        let (model, effort) = match (tab_agent_type(tab), native) {
            (Some(agent), Some(native)) => {
                let store = &self.runtime_store;
                read_terminal_transcript_model(store, agent, &tab.workspace_id, native).await
            }
            _ => (None, None),
        };
        let mut all = self.renewals().await?;
        let switched = all.tabs.remove(&tab.id).and_then(|kept| kept.effort);
        Ok(Choice {
            model: model.or_else(|| state.and_then(|state| state.known_model)),
            effort: effort.or(switched),
        })
    }

    /// Kept for a later new process, because no transcript has to tell it.
    pub(super) async fn remember_agent_effort(&self, tab: &str, effort: &str) -> Result<()> {
        let mut all = self.renewals().await?;
        all.tabs.entry(tab.to_owned()).or_default().effort = Some(effort.to_owned());
        self.keep_renewals(&all).await
    }
}

/// Puts `choice` into the launch of the tab. What is returned says what could
/// not be carried over.
pub(super) fn apply_choice(tab: &mut WorkspaceTabRecord, choice: &Choice) -> Option<String> {
    let agent = tab_agent_type(tab)?.to_owned();
    let models = chooses_launch_model(&agent);
    let efforts = !launch_efforts(&agent).is_empty();
    if !models && !efforts {
        return None;
    }
    let Some(arguments) = launch_arguments(&mut tab.payload) else {
        return Some(COMMAND_LINE.to_owned());
    };
    let Ok(mut words) = serde_json::from_value::<Vec<String>>(arguments.clone()) else {
        return Some(COMMAND_LINE.to_owned());
    };
    let mut unread = Vec::new();
    let model = choice.model.as_deref().filter(|_| models);
    if models && !model.is_some_and(|model| replace(&agent, &mut words, Some(model), None)) {
        unread.push(MODEL_UNREAD);
    }
    let effort = choice.effort.as_deref().filter(|_| efforts);
    if efforts && !effort.is_some_and(|effort| replace(&agent, &mut words, None, Some(effort))) {
        unread.push(EFFORT_UNREAD);
    }
    *arguments = json!(words);
    (!unread.is_empty()).then(|| unread.join(" "))
}

fn launch_arguments(payload: &mut Value) -> Option<&mut Value> {
    if payload[AGENT_PROFILE_LAUNCH_SNAPSHOT_KEY].is_object() {
        return payload[AGENT_PROFILE_LAUNCH_SNAPSHOT_KEY]
            .get_mut("launch")?
            .get_mut("argv");
    }
    payload
        .get_mut("initialManagedAgentLaunch")?
        .get_mut("arguments")
}

/// False when the Agent does not take this value at launch.
fn replace(
    agent: &str,
    words: &mut Vec<String>,
    model: Option<&str>,
    effort: Option<&str>,
) -> bool {
    let Ok(config) = with_launch_choices(agent, &json!({}), model, effort) else {
        return false;
    };
    let (Ok(plain), Ok(chosen)) = (
        build_managed_agent_launch(agent, &json!({})),
        build_managed_agent_launch(agent, &config),
    ) else {
        return false;
    };
    let added: Vec<String> = chosen
        .arguments
        .into_iter()
        .filter(|word| !plain.arguments.contains(word))
        .collect();
    let Some(flag) = added
        .first()
        .map(|word| word.split('=').next().unwrap_or(word))
    else {
        return false;
    };
    match flag {
        "--config" | "-c" => {
            remove_option(words, &["--config", "-c"], Some("model_reasoning_effort"))
        }
        "--model" => remove_option(words, &["--model", "-m"], None),
        flag => remove_option(words, &[flag], None),
    }
    insert_before_separator(words, added);
    true
}
