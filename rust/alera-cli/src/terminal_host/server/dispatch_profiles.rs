//! The Agents that can be given work: the saved profiles and every CLI that is
//! installed on this computer. Without the second part
//! only users who had written a profile could hand work to Claude or Codex.
use super::mobile_agent_terminal_requests::installed_agents;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::managed_agent_launch::ManagedAgentLaunch;
use alera_core::agent_descriptor::AgentDescriptor;
use alera_core::runtime::{AgentProfile, AgentProfileLaunchMode, RuntimeStore};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Marks the installed CLI itself. Saved profiles have generated ids.
const INSTALLED: &str = "installed:";
/// The description of an installed CLI whose executable the user chose in the
/// settings. Saved profiles never count as one, whatever they say.
const CUSTOM_EXECUTABLE: &str = "A custom executable chosen in the settings.";
/// The Agent for work when the user names none.
const USUAL: &str = "claude";
const LOOK_AGAIN: Duration = Duration::from_secs(15);
static INSTALLED_LOOK: InstalledLook = InstalledLook::new();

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
fn installed_profile(agent: &AgentDescriptor, executable: String, custom: bool) -> AgentProfile {
    AgentProfile {
        id: format!("{INSTALLED}{}", agent.id),
        name: agent.display_name.into(),
        sort_order: 0,
        agent_type: agent.id.into(),
        command: executable,
        launch_mode: AgentProfileLaunchMode::Managed,
        managed_config: Some(json!({})),
        custom_prompt: String::new(),
        description: if custom {
            CUSTOM_EXECUTABLE.into()
        } else {
            String::new()
        },
        quota_group: None,
        revision: 0,
        created_at: DateTime::<Utc>::UNIX_EPOCH,
        updated_at: DateTime::<Utc>::UNIX_EPOCH,
    }
}

/// The executable of an installed CLI that is not the one found on PATH but
/// the one the user chose, which may be any wrapper.
pub(crate) fn custom_executable(profile: &AgentProfile) -> Option<&str> {
    (profile.id.starts_with(INSTALLED) && profile.description == CUSTOM_EXECUTABLE)
        .then_some(profile.command.as_str())
}

/// Whether the user made this profile. It is how that kind of Agent runs unless
/// someone asks for the plain CLI.
pub(super) fn is_saved(profile: &AgentProfile) -> bool {
    !profile.id.starts_with(INSTALLED)
}

/// The saved profiles come first.
fn with_installed(
    mut saved: Vec<AgentProfile>,
    mut installed: Vec<AgentProfile>,
) -> Vec<AgentProfile> {
    installed.sort_by_key(|agent| agent.agent_type != USUAL);
    saved.extend(installed);
    saved
}

fn unavailable<E>(_: E) -> HostError {
    HostError::state("Agent profiles unavailable.")
}

/// The list apps show. It never waits for a look through the path once there
/// was one, so the installed part may be one look behind.
pub(super) async fn dispatch_profiles(store: &RuntimeStore) -> HostResult<Vec<AgentProfile>> {
    let saved = store.list_agent_profiles().await.map_err(unavailable)?;
    let owned = store.clone();
    let installed = INSTALLED_LOOK
        .recent(move || look_through_path(owned))
        .await;
    Ok(with_installed(saved, installed))
}

/// The list work is chosen from, which waits for an old look to be redone.
pub(crate) async fn dispatch_profiles_now(store: &RuntimeStore) -> HostResult<Vec<AgentProfile>> {
    let saved = store.list_agent_profiles().await.map_err(unavailable)?;
    let owned = store.clone();
    let installed = INSTALLED_LOOK
        .current(move || look_through_path(owned))
        .await;
    Ok(with_installed(saved, installed))
}

/// The first look, so that no app has to wait for it.
pub(super) async fn look_for_installed_agents(store: RuntimeStore) {
    INSTALLED_LOOK
        .current(move || look_through_path(store))
        .await;
}

/// None when the installation could not be read.
async fn look_through_path(store: RuntimeStore) -> Option<Vec<AgentProfile>> {
    let found = installed_agents(&store, None)
        .await
        .inspect_err(|error| tracing::warn!("the installed Agents are unknown: {error}"))
        .ok()?;
    Some(
        found
            .into_iter()
            .map(|(agent, path, custom)| installed_profile(agent, path, custom))
            .collect(),
    )
}

/// The last look for installed CLIs, and the right to look again. Apps read the
/// list every second and each look goes through the whole path, so only one
/// runs at a time. A launch looks for itself.
struct InstalledLook {
    last: Mutex<Option<(Instant, Vec<AgentProfile>)>>,
    looking: tokio::sync::Mutex<()>,
}

impl InstalledLook {
    const fn new() -> Self {
        Self {
            last: Mutex::new(None),
            looking: tokio::sync::Mutex::const_new(()),
        }
    }

    /// What was found, and whether that was just now.
    fn last(&self) -> Option<(bool, Vec<AgentProfile>)> {
        let last = self.last.lock().unwrap();
        let (at, agents) = last.as_ref()?;
        Some((at.elapsed() < LOOK_AGAIN, agents.clone()))
    }

    /// An old answer is returned at once and looked up again beside the caller.
    /// Only the very first caller waits.
    async fn recent<L, F>(&'static self, look: L) -> Vec<AgentProfile>
    where
        L: FnOnce() -> F + Send + 'static,
        F: Future<Output = Option<Vec<AgentProfile>>> + Send + 'static,
    {
        let Some((fresh, agents)) = self.last() else {
            return self.current(look).await;
        };
        if !fresh {
            if let Ok(turn) = self.looking.try_lock() {
                tokio::spawn(async move {
                    self.keep(look().await);
                    drop(turn);
                });
            }
        }
        agents
    }

    /// An answer no older than `LOOK_AGAIN`.
    async fn current<L, F>(&self, look: L) -> Vec<AgentProfile>
    where
        L: FnOnce() -> F,
        F: Future<Output = Option<Vec<AgentProfile>>>,
    {
        if let Some((true, agents)) = self.last() {
            return agents;
        }
        let _turn = self.looking.lock().await;
        if let Some((true, agents)) = self.last() {
            return agents;
        }
        let found = look().await;
        self.keep(found)
    }

    /// A look that failed keeps what was known.
    fn keep(&self, found: Option<Vec<AgentProfile>>) -> Vec<AgentProfile> {
        let mut last = self.last.lock().unwrap();
        let agents = found
            .or_else(|| last.take().map(|(_, agents)| agents))
            .unwrap_or_default();
        *last = Some((Instant::now(), agents.clone()));
        agents
    }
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
        .map(|(agent, path, custom)| installed_profile(agent, path, custom)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::agent_descriptor::agent_descriptor;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn installed(agent: &str) -> AgentProfile {
        installed_profile(
            agent_descriptor(agent).unwrap(),
            format!("/bin/{agent}"),
            false,
        )
    }

    fn ids(profiles: Vec<AgentProfile>) -> Vec<String> {
        profiles.into_iter().map(|profile| profile.id).collect()
    }

    #[test]
    fn saved_profiles_come_before_every_installed_agent() {
        let saved = AgentProfile {
            id: "prof_1".into(),
            agent_type: "antigravity".into(),
            ..installed("agy")
        };
        let found = ["codex", "agy", "claude"].map(installed).to_vec();
        assert_eq!(
            ids(with_installed(vec![saved], found.clone())),
            [
                "prof_1",
                "installed:claude",
                "installed:codex",
                "installed:agy"
            ]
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
    async fn an_old_look_is_answered_at_once_and_redone_only_once() {
        static LOOK: InstalledLook = InstalledLook::new();
        let old = Instant::now().checked_sub(LOOK_AGAIN).unwrap();
        *LOOK.last.lock().unwrap() = Some((old, vec![installed("claude")]));
        let looks = Arc::new(AtomicUsize::new(0));
        let (release, held) = tokio::sync::oneshot::channel::<()>();

        let counted = looks.clone();
        let first = LOOK
            .recent(move || async move {
                counted.fetch_add(1, Ordering::SeqCst);
                held.await.ok()?;
                Some(vec![installed("codex")])
            })
            .await;
        assert_eq!(ids(first), ["installed:claude"]);
        let second = LOOK.recent(|| async { Some(vec![installed("agy")]) }).await;
        assert_eq!(ids(second), ["installed:claude"]);

        // Work is chosen from what the running look finds.
        let waiting = tokio::spawn(LOOK.current(|| async { Some(vec![installed("agy")]) }));
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        release.send(()).unwrap();
        assert_eq!(ids(waiting.await.unwrap()), ["installed:codex"]);
        assert_eq!(looks.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_first_caller_waits_and_a_failed_look_keeps_what_was_known() {
        static LOOK: InstalledLook = InstalledLook::new();
        let first = LOOK
            .recent(|| async { Some(vec![installed("claude")]) })
            .await;
        assert_eq!(ids(first), ["installed:claude"]);
        let old = Instant::now().checked_sub(LOOK_AGAIN).unwrap();
        LOOK.last.lock().unwrap().as_mut().unwrap().0 = old;
        let after = LOOK.current(|| async { None }).await;
        assert_eq!(ids(after), ["installed:claude"]);
    }

    #[tokio::test]
    async fn an_agent_nobody_knows_is_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        for id in ["installed:", "installed:cmd", "installed:antigravity", "x"] {
            assert!(
                dispatch_profile(&store, id).await.unwrap().is_none(),
                "{id}"
            );
        }
    }
}
