//! The last finished turn of each Agent, as the Host keeps it for every window
//! and device, and the one list the Agents page draws from it. What an Agent
//! does right now always comes from its live session instead.
use crate::{
    agent_status_visual::{dashboard_status_group, AgentVisualState}, runtime_catalog::RuntimeCatalog,
    terminal::TerminalSession,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// The Host refuses a longer request.
const MAX_MARKED_TURNS: usize = 1000;
/// A relay error does not say why it failed. One is an interruption, several in
/// a row mean that this Host does not keep the activity.
const FAILURES_BEFORE_UNSUPPORTED: u8 = 3;

/// Handle, Workspace and tab of a session.
pub type SessionIdentity = (String, String, String);
/// The completion a person has seen, exactly as the session reports it.
pub type Receipts = HashMap<SessionIdentity, String>;

/// Times are microseconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentActivityEntry {
    pub tab_id: String,
    pub session_id: String,
    pub agent_type: String,
    pub finished_at: i64,
    #[serde(default)]
    pub read_at: i64,
    #[serde(default)]
    pub cleared_at: i64,
    #[serde(default)]
    pub interrupted: bool,
    #[serde(default)]
    pub assigned: bool,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub workspace_id: String,
    #[serde(default)]
    pub title: String,
}

impl AgentActivityEntry {
    pub fn unread(&self) -> bool {
        self.read_at < self.finished_at
    }

    pub fn cleared(&self) -> bool {
        self.cleared_at >= self.finished_at
    }

    /// What the Host makes of `mark` for a turn that ended at `at`.
    fn apply(&mut self, mark: AgentActivityMark, at: i64) {
        let seen = at.min(self.finished_at);
        match mark {
            AgentActivityMark::Read => self.read_at = self.read_at.max(seen),
            AgentActivityMark::Unread => {
                if at == self.finished_at && !self.unread() {
                    self.read_at = self.finished_at - 1;
                }
            }
            AgentActivityMark::Clear => {
                self.read_at = self.read_at.max(seen);
                self.cleared_at = self.cleared_at.max(seen);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentActivityMark {
    Read,
    Unread,
    Clear,
}

impl AgentActivityMark {
    /// Method of the native management bridge.
    pub fn method(self) -> &'static str {
        match self {
            Self::Read => "markAgentActivityRead",
            Self::Unread => "markAgentActivityUnread",
            Self::Clear => "clearAgentActivity",
        }
    }
}

/// Tab and finish time.
pub type AgentTurn = (String, i64);

pub fn mark_payload(turns: &[AgentTurn]) -> Value {
    json!({"items": turns.iter()
        .map(|(tab, at)| json!({"tabId": tab, "finishedAt": at}))
        .collect::<Vec<_>>()})
}

struct PendingMark {
    ticket: u64,
    mark: AgentActivityMark,
    turns: Vec<AgentTurn>,
}

#[derive(Default)]
pub struct AgentActivityStore {
    /// None while the Host is not known to keep the activity.
    stored: Option<HashMap<String, AgentActivityEntry>>,
    /// The stored turns with the changes the Host has not confirmed yet.
    shown: HashMap<String, AgentActivityEntry>,
    pending: Vec<PendingMark>,
    ticket: u64,
    /// Rises whenever a change starts or ends, so that a list read before it
    /// can be recognized as old.
    revision: u64,
    failures: u8,
    /// The Host refused a change. Wait for a fresh list before the next one
    /// that nobody asked for.
    unconfirmed: bool,
}

impl AgentActivityStore {
    pub fn entries(&self) -> Option<&HashMap<String, AgentActivityEntry>> {
        self.stored.as_ref().map(|_| &self.shown)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Takes a list that was requested at `revision`. Returns false when it is
    /// older than a change made here, and must be read again.
    pub fn apply_list(&mut self, reply: &Value, revision: u64, receipts: &mut Receipts) -> bool {
        if revision != self.revision || !self.pending.is_empty() {
            return false;
        }
        let Some(items) = reply["items"].as_array() else {
            self.fail();
            return true;
        };
        let next: HashMap<_, _> = items
            .iter()
            .filter_map(|item| AgentActivityEntry::deserialize(item).ok())
            .map(|entry| (entry.tab_id.clone(), entry))
            .collect();
        // Another device took "read" back. A turn that was never read before is
        // different: this window may have seen it moments ago.
        receipts.retain(|(handle, _, tab), _| {
            let (Some(before), Some(now)) = (self.shown.get(tab), next.get(tab)) else {
                return true;
            };
            !(now.session_id == *handle
                && now.finished_at == before.finished_at
                && now.unread()
                && !before.unread())
        });
        self.failures = 0;
        self.unconfirmed = false;
        self.shown = next.clone();
        self.stored = Some(next);
        true
    }

    pub fn fail(&mut self) {
        self.failures = self.failures.saturating_add(1);
        if self.stored.is_some() && self.failures >= FAILURES_BEFORE_UNSUPPORTED {
            self.stored = None;
            self.shown.clear();
        }
    }

    /// Shows the change at once. The Host confirms it with `finish_mark`.
    pub fn begin_mark(&mut self, mark: AgentActivityMark, turns: Vec<AgentTurn>) -> u64 {
        self.ticket += 1;
        self.revision += 1;
        self.pending.push(PendingMark {
            ticket: self.ticket,
            mark,
            turns,
        });
        self.show_pending();
        self.ticket
    }

    pub fn finish_mark(&mut self, ticket: u64, saved: bool) {
        let Some(index) = self
            .pending
            .iter()
            .position(|change| change.ticket == ticket)
        else {
            return;
        };
        let change = self.pending.remove(index);
        self.revision += 1;
        if !saved {
            self.unconfirmed = true;
        } else if let Some(stored) = &mut self.stored {
            apply_mark(stored, change.mark, &change.turns);
        }
        self.show_pending();
    }

    fn show_pending(&mut self) {
        self.shown = self.stored.clone().unwrap_or_default();
        for change in &self.pending {
            apply_mark(&mut self.shown, change.mark, &change.turns);
        }
    }

    /// Makes both sides agree. What the Host calls read gets a receipt, and the
    /// returned turns were seen in this window but are unknown to the Host.
    pub fn reconcile_receipts(
        &self,
        sessions: &[TerminalSession],
        completion: impl Fn(&TerminalSession) -> Option<&str>,
        receipts: &mut Receipts,
    ) -> Vec<AgentTurn> {
        let Some(entries) = self.entries() else {
            return Vec::new();
        };
        let mut seen = Vec::new();
        for session in sessions.iter().filter(|session| session.running) {
            let Some(epoch) = completion(session) else {
                continue;
            };
            let Some(entry) = entries.get(&session.tab_id) else {
                continue;
            };
            // The live state may be ahead of the list by a moment.
            if entry.session_id != session.handle || Some(entry.finished_at) != micros(epoch) {
                continue;
            }
            let identity = (
                session.handle.clone(),
                session.workspace_id.clone(),
                session.tab_id.clone(),
            );
            let receipt = receipts.get(&identity).is_some_and(|seen| seen == epoch);
            if !entry.unread() && !receipt {
                receipts.insert(identity, epoch.to_owned());
            } else if entry.unread() && receipt && !self.unconfirmed {
                seen.push((entry.tab_id.clone(), entry.finished_at));
            }
        }
        seen.truncate(MAX_MARKED_TURNS);
        seen
    }
}

fn apply_mark(
    entries: &mut HashMap<String, AgentActivityEntry>,
    mark: AgentActivityMark,
    turns: &[AgentTurn],
) {
    for (tab, at) in turns {
        if let Some(entry) = entries.get_mut(tab) {
            entry.apply(mark, *at);
        }
    }
}

pub fn mark_batches(turns: Vec<AgentTurn>) -> Vec<Vec<AgentTurn>> {
    turns
        .chunks(MAX_MARKED_TURNS)
        .map(<[AgentTurn]>::to_vec)
        .collect()
}

/// The Host stores microseconds, so the fraction below them is dropped here.
fn micros(time: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|time| time.timestamp_micros())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentFeedGroup {
    NeedsYou,
    Working,
    /// It runs, but it has not said what it does.
    Unknown,
    Finished,
}

impl AgentFeedGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs You",
            Self::Working => "Working",
            Self::Unknown => "State Unknown",
            Self::Finished => "Finished",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFeedRow {
    pub group: AgentFeedGroup,
    pub project_id: String,
    pub project: String,
    pub workspace_id: String,
    pub workspace: String,
    pub tab_id: String,
    /// The running session. None once the Agent has ended.
    pub handle: Option<String>,
    pub agent_type: String,
    pub title: String,
    pub text: String,
    pub at: i64,
    pub unread: bool,
    pub interrupted: bool,
    pub assigned: bool,
    /// The finished turn to mark, when the Host has one for this row.
    pub finished_at: Option<i64>,
}

impl AgentFeedRow {
    pub fn wants_attention(&self) -> bool {
        self.group == AgentFeedGroup::NeedsYou || self.unread
    }

    pub fn clearable(&self) -> Option<AgentTurn> {
        self.turn()
            .filter(|_| self.group == AgentFeedGroup::Finished)
    }

    pub fn turn(&self) -> Option<AgentTurn> {
        self.finished_at.map(|at| (self.tab_id.clone(), at))
    }

    /// `query` is lowercase.
    pub fn matches(&self, query: &str) -> bool {
        let text = format!(
            "{} {} {} {} {}",
            self.project, self.workspace, self.title, self.agent_type, self.text
        )
        .to_lowercase();
        query.split_whitespace().all(|term| text.contains(term))
    }
}

/// One row per tab: what its Agent does now, or else its last finished turn.
pub fn project_agent_feed(
    catalog: Option<&RuntimeCatalog>,
    sessions: &[TerminalSession],
    entries: &HashMap<String, AgentActivityEntry>,
    title: impl Fn(&TerminalSession) -> Option<String>,
    seen_here: impl Fn(&TerminalSession) -> bool,
) -> Vec<AgentFeedRow> {
    let mut rows = Vec::new();
    let mut live = std::collections::HashSet::new();
    for session in sessions.iter().filter(|session| session.running) {
        let state = AgentVisualState::for_session(session, true);
        let (Some(agent_type), Some(_)) = (&session.agent_type, state) else {
            continue;
        };
        live.insert(session.tab_id.as_str());
        let Some((project_id, project, workspace)) = place(catalog, &session.workspace_id, true)
        else {
            continue;
        };
        let group = match dashboard_status_group(session.shown_state(), session.shown_interrupted()).0 {
            0 | 1 => AgentFeedGroup::NeedsYou,
            2 => AgentFeedGroup::Working,
            5 => AgentFeedGroup::Unknown,
            _ => AgentFeedGroup::Finished,
        };
        let finished = group == AgentFeedGroup::Finished;
        let since = session
            .agent_state_started_at
            .as_deref()
            .or(session.agent_updated_at.as_deref())
            .and_then(micros)
            .unwrap_or_default();
        let entry = entries.get(&session.tab_id);
        // The live state may be ahead of the list by a moment.
        let turn = entry.filter(|entry| !finished || entry.finished_at >= since);
        if finished && turn.is_some_and(AgentActivityEntry::cleared) {
            continue;
        }
        // What it did last is all there is to tell about a silent one.
        let unknown = group == AgentFeedGroup::Unknown;
        let turn = turn.filter(|turn| !unknown || !turn.cleared());
        let context = session.agent_context.as_ref();
        let goal = context
            .map(|context| context.goal.trim())
            .unwrap_or_default();
        let progress = context
            .map(|context| context.progress.trim())
            .unwrap_or_default();
        let preview = turn.map(|turn| turn.preview.trim()).unwrap_or_default();
        let candidates = if finished || unknown {
            [preview, progress, goal]
        } else {
            [goal, progress, ""]
        };
        rows.push(AgentFeedRow {
            group,
            project_id,
            project,
            workspace_id: session.workspace_id.clone(),
            workspace,
            tab_id: session.tab_id.clone(),
            handle: Some(session.handle.clone()),
            agent_type: agent_type.clone(),
            title: title(session)
                .or_else(|| entry.map(|entry| entry.title.clone()))
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| agent_type.clone()),
            text: candidates
                .iter()
                .find(|text| !text.is_empty())
                .unwrap_or(&"")
                .to_string(),
            at: match turn {
                Some(turn) if unknown => turn.finished_at,
                _ => since,
            },
            unread: match turn {
                Some(turn) => turn.unread(),
                None => finished && !session.interrupted && !seen_here(session),
            },
            interrupted: session.interrupted,
            assigned: entry
                .is_some_and(|entry| entry.assigned && entry.session_id == session.handle),
            finished_at: turn.map(|turn| turn.finished_at),
        });
    }
    for entry in entries.values() {
        if entry.cleared() || live.contains(entry.tab_id.as_str()) {
            continue;
        }
        let Some((project_id, project, workspace)) = place(catalog, &entry.workspace_id, false)
        else {
            continue;
        };
        rows.push(AgentFeedRow {
            group: AgentFeedGroup::Finished,
            project_id,
            project,
            workspace_id: entry.workspace_id.clone(),
            workspace,
            tab_id: entry.tab_id.clone(),
            handle: sessions
                .iter()
                .find(|session| session.running && session.tab_id == entry.tab_id)
                .map(|session| session.handle.clone()),
            agent_type: entry.agent_type.clone(),
            title: if entry.title.trim().is_empty() {
                entry.agent_type.clone()
            } else {
                entry.title.clone()
            },
            text: entry.preview.trim().to_owned(),
            at: entry.finished_at,
            unread: entry.unread(),
            interrupted: entry.interrupted,
            assigned: entry.assigned,
            finished_at: Some(entry.finished_at),
        });
    }
    rows.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then(b.at.cmp(&a.at))
            .then_with(|| a.tab_id.cmp(&b.tab_id))
    });
    rows
}

/// Project id, project and Workspace names. A running Agent is never hidden
/// because its Workspace is not listed yet.
fn place(
    catalog: Option<&RuntimeCatalog>,
    workspace_id: &str,
    running: bool,
) -> Option<(String, String, String)> {
    let known = catalog.and_then(|catalog| {
        let workspace = catalog
            .workspaces
            .iter()
            .find(|row| row.id == workspace_id)?;
        let project = catalog
            .projects
            .iter()
            .find(|row| row.id == workspace.project_id)?;
        Some((workspace, project))
    });
    match known {
        Some((workspace, _)) if workspace.is_archived => None,
        Some((workspace, project)) => Some((
            project.id.clone(),
            project.name.clone(),
            workspace.name.clone(),
        )),
        None => running.then(|| {
            let short: String = workspace_id.chars().take(8).collect();
            (String::new(), String::new(), format!("Worktree {short}"))
        }),
    }
}

#[cfg(test)]
#[path = "agent_activity_tests.rs"]
mod tests;
