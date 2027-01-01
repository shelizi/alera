//! Claude Code can go on with a conversation under a new ID. The transcript it
//! leaves then ends with a record that names the next one. Only that record
//! makes another conversation in the Terminal of a worker the same work.
//!
//! The files are found by their IDs below the configured history folders, never
//! by a path from a Hook, and read in the background.
use super::bot_worker_tracking::WorkerStatus;
use super::{ServerActor, ServerCommand};
use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::{
    discover_exact_native_history, HistoryScanPolicy, ProviderHistoryRoot,
    RegisteredHistoryWorkspace,
};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{BotAssignment, RoomQuestion};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const TAIL_BYTES: u64 = 64 * 1024;
const HEAD_BYTES: u64 = 256 * 1024;
const MAX_HOPS: usize = 8;
const MAX_KNOWN: usize = 256;
const MAX_PARKED: usize = 64;

/// The native IDs of the conversation of the work and of the one seen now.
type Pair = (String, String);

#[derive(Default)]
pub(super) struct ConversationLinks {
    known: HashMap<Pair, bool>,
    /// What is told once it is known whether two conversations are one.
    pub(super) parked: HashMap<Pair, Vec<Parked>>,
}

pub(super) struct Parked {
    assignment: String,
    session: String,
    conversation: String,
    state: AgentPresenceState,
    interrupted: bool,
    was_busy: bool,
    report: Option<String>,
    prompt: Option<String>,
    began: bool,
    questions: Option<Vec<RoomQuestion>>,
    background: Vec<(String, String)>,
    waiting: Vec<String>,
    read_before: Vec<String>,
    failed: bool,
    at: DateTime<Utc>,
}

impl Parked {
    fn new(
        assignment: &str,
        conversation: &str,
        status: WorkerStatus<'_>,
        at: DateTime<Utc>,
    ) -> Self {
        Self {
            assignment: assignment.to_owned(),
            session: status.session.to_owned(),
            conversation: conversation.to_owned(),
            state: status.state,
            interrupted: status.interrupted,
            was_busy: status.was_busy,
            report: status.report,
            prompt: status.prompt.map(str::to_owned),
            began: status.began,
            questions: status.questions,
            background: status.background,
            waiting: status.waiting,
            read_before: status.read_before,
            failed: status.failed,
            at,
        }
    }

    fn status(&self) -> WorkerStatus<'_> {
        WorkerStatus {
            session: &self.session,
            conversation: Some(&self.conversation),
            state: self.state,
            interrupted: self.interrupted,
            was_busy: self.was_busy,
            report: self.report.clone(),
            prompt: self.prompt.as_deref(),
            began: self.began,
            questions: self.questions.clone(),
            background: self.background.clone(),
            waiting: self.waiting.clone(),
            read_before: self.read_before.clone(),
            failed: self.failed,
            beside: false,
        }
    }
}

impl ServerActor {
    /// Gives the status back when it can be followed now. None when the
    /// transcripts have to be read first.
    pub(super) async fn park_until_linked<'a>(
        &mut self,
        status: WorkerStatus<'a>,
        now: DateTime<Utc>,
    ) -> Option<WorkerStatus<'a>> {
        match self.unlinked_conversation(&status).await {
            Ok(Some((item, pair))) => self.link_conversation(item, pair, status, now).await,
            Ok(None) => Some(status),
            Err(error) => {
                tracing::warn!("the conversation of a worker was not compared: {error}");
                Some(status)
            }
        }
    }

    /// The work and the native IDs, when only the transcripts can tell. An
    /// Agent can go on with its history under a new ID.
    async fn unlinked_conversation(
        &self,
        status: &WorkerStatus<'_>,
    ) -> Result<Option<(BotAssignment, Pair)>> {
        let Some(seen) = status.conversation.filter(|_| !status.beside) else {
            return Ok(None);
        };
        let Some(item) = self.bot_worker(status.session).await? else {
            return Ok(None);
        };
        let other = item.conversation_id.as_deref().is_some_and(|id| id != seen);
        let store = &self.runtime_store;
        if !other {
            return Ok(None);
        }
        // A message to the work says by itself where the work went. Followed
        // here, so that everything after this sees the same conversation.
        if store.message_awaits_answer(&item).await? {
            store.follow_conversation(&item.id, seen).await?;
            return Ok(None);
        }
        if item.agent_type != "claude" {
            return Ok(None);
        }
        let old = store.assignment_native_conversation(&item.id).await?;
        let new = self
            .native_conversation(status.session, "claude", seen)
            .await?;
        Ok(match (old, new) {
            (Some(old), Some(new)) if old != new => Some((item, (old, new))),
            _ => None,
        })
    }

    async fn link_conversation<'a>(
        &mut self,
        item: BotAssignment,
        pair: Pair,
        status: WorkerStatus<'a>,
        now: DateTime<Utc>,
    ) -> Option<WorkerStatus<'a>> {
        let seen = status.conversation.unwrap_or_default();
        match self.bot_wakes.links.known.get(&pair) {
            Some(true) => {
                if let Err(error) = self.runtime_store.follow_conversation(&item.id, seen).await {
                    tracing::warn!("the work did not follow its conversation: {error}");
                }
                return Some(status);
            }
            Some(false) => return Some(status),
            None => {}
        }
        let parked = Parked::new(&item.id, seen, status, now);
        let waiting = self.bot_wakes.links.parked.entry(pair.clone()).or_default();
        let first = waiting.is_empty();
        if waiting.len() < MAX_PARKED {
            waiting.push(parked);
        }
        if first {
            self.read_conversation_link(item.workspace_id, pair);
        }
        None
    }

    fn read_conversation_link(&self, workspace: String, pair: Pair) {
        let (store, inbox) = (self.runtime_store.clone(), self.inbox.clone());
        tokio::spawn(async move {
            let known = async {
                let found = store.find_workspace(&workspace).await.ok()??;
                let settings = store.agent_quota_settings().await.ok()?;
                let roots = search_roots(&settings).await;
                let known = RegisteredHistoryWorkspace {
                    runtime_instance_id: found.instance_id,
                    project_id: found.project_id,
                    workspace_id: found.id,
                    path: PathBuf::from(found.path),
                };
                Some((roots, known))
            };
            let (old, new) = pair;
            let linked = match known.await {
                Some((roots, known)) => {
                    let (old, new) = (old.clone(), new.clone());
                    tokio::task::spawn_blocking(move || linked(&roots, &known, &old, &new))
                        .await
                        .unwrap_or(false)
                }
                None => false,
            };
            let _ = inbox.send(ServerCommand::ConversationLinkRead { old, new, linked });
        });
    }

    pub(super) async fn handle_conversation_link(
        &mut self,
        old: String,
        new: String,
        linked: bool,
    ) {
        let pair = (old, new);
        let parked = self.bot_wakes.links.parked.remove(&pair);
        if self.bot_wakes.links.known.len() >= MAX_KNOWN {
            self.bot_wakes.links.known.clear();
        }
        self.bot_wakes.links.known.insert(pair, linked);
        let parked = parked.unwrap_or_default();
        if !linked {
            // Keys behind another conversation are used up, as when it is
            // known at once.
            for status in &parked {
                self.rooms.typed.of_status(&status.status());
            }
            return;
        }
        let Some(first) = parked.first() else {
            return;
        };
        // The Terminal may run something else by now.
        let item = match self.bot_worker(&first.session).await {
            Ok(Some(item)) if item.id == first.assignment => item,
            _ => return,
        };
        let followed = self
            .runtime_store
            .follow_conversation(&item.id, &first.conversation)
            .await;
        if let Err(error) = followed {
            tracing::warn!("the work did not follow its conversation: {error}");
            return;
        }
        for status in &parked {
            self.track_bot_worker(status.status(), status.at).await;
        }
        self.keep_work_conversation(&first.session, "claude", &first.conversation)
            .await;
    }
}

/// Whether the transcript of `old` leads to the one of `new`.
fn linked(
    roots: &[ProviderHistoryRoot],
    workspace: &RegisteredHistoryWorkspace,
    old: &str,
    new: &str,
) -> bool {
    let file = |native: &str| {
        let policy = HistoryScanPolicy {
            index_user_text: false,
            max_files: 64,
        };
        let claude: Vec<ProviderHistoryRoot> = roots
            .iter()
            .filter(|root| root.provider == "claude")
            .cloned()
            .collect();
        let workspaces = std::slice::from_ref(workspace);
        discover_exact_native_history(&claude, workspaces, policy, native)
            .source_proofs
            .into_iter()
            .find(|proof| proof.native_session_id == native)
            .map(|proof| proof.canonical_file)
    };
    let mut current = old.to_owned();
    let Some(mut path) = file(&current) else {
        return false;
    };
    for _ in 0..MAX_HOPS {
        let Some(next) = continued_in(&path, &current) else {
            return false;
        };
        let Some(target) = file(&next) else {
            return false;
        };
        // A conversation that was cleared would begin on its own.
        if !shares_history(&path, &target) {
            return false;
        }
        if next == new {
            return true;
        }
        (current, path) = (next, target);
    }
    false
}

/// The conversation the record at the end of a transcript names.
fn continued_in(path: &Path, native: &str) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut tail = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut tail).ok()?;
    tail.split(|byte| *byte == b'\n')
        .rev()
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|record| record["type"] == "continued-in" && record["sessionId"] == native)
        .and_then(|record| record["continuedInSessionId"].as_str().map(str::to_owned))
        .filter(|next| Uuid::parse_str(next).is_ok_and(|id| id.to_string() == *next))
}

fn record_ids(path: &Path) -> HashSet<String> {
    let mut head = Vec::new();
    let read =
        std::fs::File::open(path).and_then(|file| file.take(HEAD_BYTES).read_to_end(&mut head));
    if read.is_err() {
        return HashSet::new();
    }
    head.split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .filter_map(|record| record["uuid"].as_str().map(str::to_owned))
        .collect()
}

/// A conversation that goes on starts with a copy of the records before it.
fn shares_history(old: &Path, new: &Path) -> bool {
    !record_ids(old).is_disjoint(&record_ids(new))
}
