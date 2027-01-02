//! Host-owned, global ACP conversation. UI connections are observers, not
//! process owners. No Terminal handle or Workspace identity is manufactured.
use crate::management_acp_transport::{AcpError, AcpEvent, AcpProcess, AcpSession, Steering};
use crate::management_actions::{ActionBook, Decision, ManagementAction, Outcome};
use crate::management_native::{find_launch, Launch, NativeProblem, Patience};
use crate::management_permission_review::{self, ToolReviewCache};
use crate::management_tool_access::Caller;
pub(crate) use about_project::AboutProject;
use alera_core::management_acp::{
    self as acp, ManagementConfigOption, ManagementConnection, ManagementProvider,
};
use alera_core::runtime::{ManagementSessionRecord, ManagementStoredEvent, RuntimeStore};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};

mod about_project;
mod actions;
mod adapters;
#[cfg(test)]
mod admission_tests;
mod announcing;
pub(crate) mod attachments;
mod background_origin;
#[cfg(test)]
mod bot_live_probe;
mod conversation;
mod devin_editor;
mod drive;
#[cfg(test)]
mod drive_tests;
pub(crate) mod editor_assistant;
#[cfg(test)]
mod ending_tests;
pub(crate) mod handoff;
mod history;
mod joining;
pub(crate) mod keeping;
pub(crate) mod known_options;
mod launching;
mod lead_approval;
mod lifecycle;
mod newer_tools;
mod next_words;
pub(crate) mod own_turns;
mod requests;
mod said_at;
mod turn_course;
mod updates;

pub(crate) use adapters::{
    adapter_discovery_details, find_installed_program, installed_programs, resolve_preset,
    AdapterFileStamp,
};
use adapters::{valid_preset_path, AdapterProbe};
use conversation::{state, Permission, Phase, RetainedEvent, Shared, State};
use drive::{drive, Command};
pub(crate) use history::history_event;
use history::{
    apply_reported_management_title, bind_opened_management_session, checkpoint_history,
    flush_history, SessionPersistence,
};
#[cfg(test)]
use launching::close_run_admission;
use launching::{
    finish_process, management_mcp_servers, revoke_run_admission, settle_run, FinishGuard, Run,
    RunStartOptions,
};
pub(crate) use requests::ManagementSearchLease;

const COMMAND_CAPACITY: usize = 16;
const MAX_EVENTS: usize = 2048;
const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_EVENT_BYTES: usize = 128 * 1024;
const MAX_PAGE_BYTES: usize = 256 * 1024;
const MAX_PERMISSION_BYTES: usize = 16 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(30);
const ACP_SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// For a provider conversation nobody will open again.
const ACP_DISCARD_GRACE: Duration = Duration::from_secs(1);
const HOST_SHUTDOWN_GRACE: Duration = Duration::from_secs(15);
/// One of them is for the group lead, which stays online.
const MAX_RUNNING_SESSIONS: usize = 5;
const MAX_RESIDENT_SESSIONS: usize = 8;
const CHECKPOINT_INTERVAL: Duration = Duration::from_millis(750);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManagerError {
    #[error("Management agent is already running or stopping")]
    Busy,
    #[error("Management agent generation changed; refresh before retrying")]
    Stale,
    #[error("Management agent is not in the required state")]
    State,
    #[error("Management agent input is invalid")]
    Input,
    #[error("Management agent command queue is unavailable")]
    Queue,
}

#[derive(Default)]
pub struct ManagementAgent {
    run: Option<Run>,
    named: BTreeMap<String, Run>,
    probes: BTreeMap<ManagementProvider, AdapterProbe>,
    /// The conversation that stays open while nobody writes to it.
    kept: Option<String>,
    on_session_changed: Option<Arc<dyn Fn(String) + Send + Sync>>,
    /// What each conversation is, which decides about its tools.
    callers: Mutex<HashMap<String, Caller>>,
    /// The request of each editor assistant.
    editor: HashMap<String, editor_assistant::SharedDraft>,
}

impl ManagementAgent {
    pub(crate) fn set_on_session_changed(
        &mut self,
        listener: impl Fn(String) + Send + Sync + 'static,
    ) {
        self.on_session_changed = Some(Arc::new(listener));
    }

    pub(crate) fn session_id_of(&self, generation: &str) -> Option<String> {
        self.named
            .iter()
            .find(|(_, run)| state(&run.shared).generation == generation)
            .map(|(id, _)| id.clone())
    }

    #[cfg(test)]
    pub(crate) fn test_events(&self, generation: &str) -> Vec<Value> {
        let run = self.exact(generation).unwrap();
        let s = state(&run.shared);
        s.events.iter().map(|item| item.value.clone()).collect()
    }

    #[cfg(test)]
    pub(crate) fn test_capability(&mut self) -> (String, String) {
        self.test_scoped_capability(None)
    }

    #[cfg(test)]
    pub(crate) fn test_named_capability(&mut self, id: &str) -> (String, String) {
        self.test_scoped_capability(Some(id))
    }

    #[cfg(test)]
    fn test_scoped_capability(&mut self, id: Option<&str>) -> (String, String) {
        let mut initial = State::new(ManagementProvider::Claude);
        initial.management_session_id = id.map(str::to_owned);
        initial.phase = Phase::Ready;
        let generation = initial.generation.clone();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        initial.mcp_token = Some(zeroize::Zeroizing::new(token.clone()));
        let shared = Arc::new(Mutex::new(initial));
        let (commands, mut sent) = mpsc::channel(8);
        let run = Run {
            shared,
            commands,
            // Takes every command like an Agent that never answers.
            task: tokio::spawn(async move {
                while sent.recv().await.is_some() {}
                std::future::pending::<()>().await
            }),
            persistence: None,
        };
        if let Some(id) = id {
            self.named.insert(id.to_owned(), run);
        } else {
            self.run = Some(run);
        }
        (generation, token)
    }

    pub fn is_active(&self) -> bool {
        self.active_count() > 0 || self.probes.values().any(AdapterProbe::running)
    }

    pub fn active_count(&self) -> usize {
        self.run
            .iter()
            .chain(self.named.values())
            .filter(|r| state(&r.shared).phase.active())
            .count()
    }

    fn occupied_count(&self) -> usize {
        self.probes.values().filter(|p| p.running()).count()
            + self
                .run
                .iter()
                .chain(self.named.values())
                .filter(|r| !r.task.is_finished() || state(&r.shared).phase.active())
                .count()
    }

    pub fn named_status(&self, id: &str) -> Option<Value> {
        self.named.get(id).map(|r| state(&r.shared).status())
    }

    pub fn named_is_active(&self, id: &str) -> bool {
        self.named
            .get(id)
            .is_some_and(|r| !r.task.is_finished() || state(&r.shared).phase.active())
    }

    pub fn matches_scope(&self, id: Option<&str>, generation: &str) -> bool {
        match id {
            Some(id) => self
                .named
                .get(id)
                .is_some_and(|r| state(&r.shared).generation == generation),
            None => self
                .run
                .as_ref()
                .is_some_and(|r| state(&r.shared).generation == generation),
        }
    }

    // The unscoped panel is an interim view until it migrates to explicit IDs.
    // Never redirect its actions to the selected named conversation.
    pub fn start_named(
        &mut self,
        record: &ManagementSessionRecord,
        store: RuntimeStore,
        executable: Option<PathBuf>,
        cwd: PathBuf,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Value, ManagerError> {
        if record.archived
            || (record.launch_attempted && record.native_session_id.is_none())
            || (record.native_session_id.is_some() && !record.load_session)
        {
            return Err(ManagerError::State);
        }
        if self.named_is_active(&record.id) {
            return Err(ManagerError::Busy);
        }
        if self.named.get(&record.id).is_some_and(|r| {
            let s = state(&r.shared);
            s.history_error || s.saved_cursor < s.cursor
        }) {
            return Err(ManagerError::State);
        }
        if !self.named.contains_key(&record.id) && self.named.len() >= MAX_RESIDENT_SESSIONS {
            let evict = self
                .named
                .iter()
                .find(|(_, r)| {
                    r.task.is_finished() && {
                        let s = state(&r.shared);
                        !s.phase.active() && !s.history_error && s.saved_cursor == s.cursor
                    }
                })
                .map(|(id, _)| id.clone())
                .ok_or(ManagerError::Busy)?;
            self.named.remove(&evict);
        }
        self.make_room()?;
        let choices = lifecycle::choice_file(&cwd, &record.id);
        let folder = cwd.clone();
        let editor = self.editor_draft(&record.id);
        let run = Self::spawn_run(
            RunStartOptions {
                editor,
                provider: record.provider,
                executable,
                cwd,
                resume: record
                    .native_session_id
                    .clone()
                    .map(|id| (id, record.connection)),
                enable_mcp: record.mcp_enabled,
                persistence: Some(SessionPersistence {
                    store,
                    id: record.id.clone(),
                    gate: Arc::new(tokio::sync::Mutex::new(())),
                    choices,
                    folder,
                }),
                on_session_changed: self.on_session_changed.clone(),
                tool_caller: self.tool_caller(&record.id),
            },
            on_finished,
        )?;
        state(&run.shared).kept = self.kept.as_ref() == Some(&record.id);
        lifecycle::reclaim_when_idle(&run.shared, &run.commands);
        let status = state(&run.shared).status();
        self.named.insert(record.id.clone(), run);
        Ok(status)
    }

    pub fn status(&self) -> Value {
        self.run.as_ref().map_or_else(
            || json!({"phase":"stopped","mcpConnected":false,"latestCursor":0}),
            |r| state(&r.shared).status(),
        )
    }

    pub fn start(
        &mut self,
        provider: ManagementProvider,
        executable: Option<PathBuf>,
        cwd: PathBuf,
        resume: Option<String>,
        enable_mcp: bool,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Value, ManagerError> {
        if self.run.as_ref().is_some_and(|r| !r.task.is_finished())
            || self.occupied_count() >= MAX_RUNNING_SESSIONS
        {
            return Err(ManagerError::Busy);
        }
        self.run = Some(Self::spawn_run(
            RunStartOptions {
                provider,
                executable,
                cwd,
                resume: resume.map(|id| (id, ManagementConnection::Acp)),
                enable_mcp,
                persistence: None,
                on_session_changed: None,
                tool_caller: Caller::default(),
                editor: Default::default(),
            },
            on_finished,
        )?);
        Ok(self.status())
    }

    fn exact(&self, generation: &str) -> Result<&Run, ManagerError> {
        self.run
            .iter()
            .chain(self.named.values())
            .find(|r| state(&r.shared).generation == generation)
            .ok_or(ManagerError::Stale)
    }

    pub async fn shutdown(&mut self) {
        self.probes.clear();
        let mut runs = std::mem::take(&mut self.named)
            .into_values()
            .collect::<Vec<_>>();
        runs.extend(self.run.take());
        // Revoke every generation before awaiting any child or database I/O.
        for run in &runs {
            run.request_stop();
        }
        let deadline = tokio::time::Instant::now() + HOST_SHUTDOWN_GRACE;
        for mut run in runs {
            if !run.task.is_finished()
                && tokio::time::timeout_at(deadline, &mut run.task)
                    .await
                    .is_err()
            {
                {
                    let mut s = state(&run.shared);
                    if s.shutdown_outcome == Some("pending") {
                        s.shutdown_outcome = Some("forcedHostDeadline");
                    }
                }
                run.task.abort();
                let _ = timeout(Duration::from_secs(2), &mut run.task).await;
            }
            if let Some(p) = &run.persistence {
                let _ = timeout(Duration::from_secs(3), flush_history(&run.shared, p)).await;
            }
        }
    }
}
