//! The Agents that can be given work: the saved profiles and, for every other
//! kind of Agent, the CLI installed on this computer. Without the second part
//! only users who had written a profile could hand work to Claude or Codex.
use super::mobile_agent_terminal_requests::installed_agents;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::managed_agent_launch::ManagedAgentLaunch;
use alera_core::agent_descriptor::{agent_descriptor, AgentDescriptor};
use alera_core::runtime::{AgentProfile, AgentProfileLaunchMode, RuntimeStore};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Marks the installed CLI itself. Saved profiles have generated ids.
const INSTALLED: &str = "installed:";
/// The Agent for work when the user names none.
const USUAL: &str = "claude";
const LOOK_AGAIN: Duration = Duration::from_secs(15);
static LAST_LOOK: Mutex<Option<(Instant, Vec<AgentProfile>)>> = Mutex::new(None);

/// What the tab of an installed CLI holds instead of a profile: the same as
/// one opened from the menu, and a task that is given only once.
pub(super) fn installed_agent_launch(
    profile: &AgentProfile,
    launch: Option<&ManagedAgentLaunch>,
) -> Option<Map<String, Value>> {
    let launch = launch.filter(|_| profile.id.starts_with(INSTALLED))?;
    let fields = json!({
        "agentType": profile.agent_type,
        "initialManagedAgentLaunch": {
            "executable": profile.command,
            "arguments": launch.arguments,
        },
        "initialPromptOnce": true,
    });
    fields.as_object().cloned()
}

/// `command` holds the executable that was found, which may be one the user
/// chose in the settings instead of the first on the path.
fn installed_profile(agent: &AgentDescriptor, executable: String) -> AgentProfile {
    AgentProfile {
        id: format!("{INSTALLED}{}", agent.id),
        name: agent.display_name.into(),
        sort_order: 0,
        agent_type: agent.id.into(),
        command: executable,
        launch_mode: AgentProfileLaunchMode::Managed,
        managed_config: Some(json!({})),
        custom_prompt: String::new(),
        description: String::new(),
        quota_group: None,
        revision: 0,
        created_at: DateTime::<Utc>::UNIX_EPOCH,
        updated_at: DateTime::<Utc>::UNIX_EPOCH,
    }
}

fn kind(agent: &str) -> &str {
    agent_descriptor(agent).map_or(agent, |agent| agent.id)
}

/// A saved profile is how the user wants that kind of Agent to run, so the
/// plain CLI is only offered for the other kinds.
fn with_installed(
    mut saved: Vec<AgentProfile>,
    mut installed: Vec<AgentProfile>,
) -> Vec<AgentProfile> {
    installed.retain(|new| {
        !saved
            .iter()
            .any(|old| kind(&old.agent_type) == new.agent_type)
    });
    installed.sort_by_key(|agent| agent.agent_type != USUAL);
    saved.extend(installed);
    saved
}

fn unavailable<E>(_: E) -> HostError {
    HostError::state("Agent profiles unavailable.")
}

pub(super) async fn dispatch_profiles(store: &RuntimeStore) -> HostResult<Vec<AgentProfile>> {
    let saved = store.list_agent_profiles().await.map_err(unavailable)?;
    Ok(with_installed(saved, recently_installed(store).await))
}

/// Apps read the list every second, and each look goes through the whole path.
/// A launch looks again itself.
async fn recently_installed(store: &RuntimeStore) -> Vec<AgentProfile> {
    if let Some((at, agents)) = LAST_LOOK.lock().unwrap().as_ref() {
        if at.elapsed() < LOOK_AGAIN {
            return agents.clone();
        }
    }
    // An unreadable installation must not hide the saved profiles.
    let agents: Vec<_> = installed_agents(store, None)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!("the installed Agents are unknown: {error}");
            Vec::new()
        })
        .into_iter()
        .map(|(agent, path)| installed_profile(agent, path))
        .collect();
    *LAST_LOOK.lock().unwrap() = Some((Instant::now(), agents.clone()));
    agents
}

pub(super) async fn dispatch_profile(
    store: &RuntimeStore,
    id: &str,
) -> HostResult<Option<AgentProfile>> {
    let Some(agent) = id.strip_prefix(INSTALLED) else {
        return store.find_agent_profile(id).await.map_err(unavailable);
    };
    Ok(installed_agents(store, Some(agent))
        .await?
        .into_iter()
        .next()
        .map(|(agent, path)| installed_profile(agent, path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(agent: &str) -> AgentProfile {
        installed_profile(agent_descriptor(agent).unwrap(), format!("/bin/{agent}"))
    }

    fn ids(profiles: Vec<AgentProfile>) -> Vec<String> {
        profiles.into_iter().map(|profile| profile.id).collect()
    }

    #[test]
    fn one_saved_profile_leaves_the_other_installed_agents_available() {
        let saved = AgentProfile {
            id: "prof_1".into(),
            agent_type: "antigravity".into(),
            ..installed("agy")
        };
        let found = ["codex", "agy", "claude"].map(installed).to_vec();
        assert_eq!(
            ids(with_installed(vec![saved], found.clone())),
            ["prof_1", "installed:claude", "installed:codex"]
        );
        assert_eq!(
            ids(with_installed(Vec::new(), found)),
            ["installed:claude", "installed:codex", "installed:agy"]
        );
    }

    #[test]
    fn the_tab_of_an_installed_agent_names_no_profile() {
        let launch = ManagedAgentLaunch {
            executable: "claude".into(),
            arguments: Vec::new(),
        };
        let fields = installed_agent_launch(&installed("claude"), Some(&launch)).unwrap();
        assert_eq!(
            Value::Object(fields),
            json!({"agentType":"claude","initialPromptOnce":true,
                "initialManagedAgentLaunch":{"executable":"/bin/claude","arguments":[]}})
        );
        let saved = AgentProfile {
            id: "prof_1".into(),
            ..installed("claude")
        };
        assert!(installed_agent_launch(&saved, Some(&launch)).is_none());
    }

    #[tokio::test]
    async fn an_agent_nobody_knows_is_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open(dir.path()).await.unwrap();
        for id in ["installed:", "installed:cmd", "installed:antigravity", "x"] {
            assert!(
                dispatch_profile(&store, id).await.unwrap().is_none(),
                "{id}"
            );
        }
    }
}
