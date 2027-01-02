//! Review/approval ledger for management actions. A model can propose, but
//! only the authenticated desktop owner can consume an exact reviewed action.
use crate::management_settings::ReviewedChange;
use alera_core::runtime::{Workspace, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(300);
const DELIVERY_TTL: Duration = Duration::from_secs(60);
const MAX_RECORDS: usize = 32;
const MAX_PENDING: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkspaceTarget {
    pub workspace_id: String,
    pub instance_id: String,
    pub project_id: String,
    pub host_id: String,
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
}

impl WorkspaceTarget {
    pub(crate) fn capture(w: &Workspace) -> Result<Self, &'static str> {
        if w.status != WorkspaceStatus::Active
            || w.archived_at.is_some()
            || w.instance_id.is_empty()
            || w.path.is_empty()
        {
            return Err("An exact active workspace is required");
        }
        Ok(Self {
            workspace_id: w.id.clone(),
            instance_id: w.instance_id.clone(),
            project_id: w.project_id.clone(),
            host_id: w.host_id.clone(),
            name: w.name.clone(),
            path: w.path.clone(),
            branch: w.branch.clone(),
        })
    }
    pub(crate) fn matches(&self, w: &Workspace) -> bool {
        Self::capture(w).is_ok_and(|actual| actual == *self)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResumeTarget {
    pub workspace: WorkspaceTarget,
    pub provider: String,
    #[serde(skip)]
    pub account_id: String,
    #[serde(rename = "accountId")]
    pub account_key: String,
    pub account_label: String,
    pub provider_session_id: String,
    pub profile_id: String,
    pub profile_revision: i64,
    pub profile_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<DispatchRequest>,
}

/// Optional dispatch policy inputs carried through manual worker approval.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DispatchRequest {
    pub work_type: Option<String>,
    pub user_message_id: Option<String>,
}

/// A configured Agent that is started for one task in an exact workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkerTarget {
    pub workspace: WorkspaceTarget,
    pub provider: String,
    pub profile_id: String,
    pub profile_revision: i64,
    pub profile_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<DispatchRequest>,
    #[serde(flatten)]
    pub choice: WorkerChoice,
}

/// The model and the thinking level of one launch. Without them a worker runs
/// as its profile says.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkerChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentInputTarget {
    pub workspace: WorkspaceTarget,
    pub session_id: String,
    pub tab_id: String,
    pub session_instance_id: u64,
    pub provider: String,
    pub conversation_id: String,
    pub state_started_at: chrono::DateTime<chrono::Utc>,
}

/// Exact live Terminal identity with any observed Agent state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalInputTarget {
    pub workspace: WorkspaceTarget,
    pub session_id: String,
    pub tab_id: String,
    pub session_instance_id: u64,
    pub provider: Option<String>,
    pub agent_state: Option<String>,
    pub conversation_id: Option<String>,
    pub state_started_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TerminalInputMode {
    Type,
    Submit,
    Interrupt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ManagementAction {
    Settings {
        changes: Vec<ReviewedChange>,
    },
    OpenTerminal {
        workspace: WorkspaceTarget,
    },
    ResumeSession {
        target: ResumeTarget,
    },
    StartWorker {
        target: WorkerTarget,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        text: String,
    },
    AgentMessage {
        target: AgentInputTarget,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        text: String,
    },
    TerminalInput {
        target: TerminalInputTarget,
        mode: TerminalInputMode,
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Phase {
    Pending,
    Applying,
    Queued,
    Delivered,
    Applied,
    Declined,
    Expired,
    Failed,
    Uncertain,
}
impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pendingApproval",
            Self::Applying => "applying",
            Self::Queued => "queued",
            Self::Delivered => "delivered",
            Self::Applied => "applied",
            Self::Declined => "declined",
            Self::Expired => "expired",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }
    fn active(self) -> bool {
        matches!(self, Self::Pending | Self::Applying | Self::Queued)
    }
}

#[derive(Debug)]
struct Entry {
    id: String,
    turn: String,
    action: ManagementAction,
    created: Instant,
    queued_at: Option<Instant>,
    phase: Phase,
    result: Option<Value>,
    authorization_source: Option<&'static str>,
    dispatch_instructions: Option<String>,
}

impl Entry {
    fn delivery_timed_out(&self) -> bool {
        self.phase == Phase::Queued
            && self
                .queued_at
                .is_some_and(|at| at.elapsed() >= DELIVERY_TTL)
    }
    fn wire(&self) -> Value {
        let phase = if self.phase == Phase::Pending && self.created.elapsed() >= TTL {
            Phase::Expired
        } else if self.delivery_timed_out() {
            Phase::Uncertain
        } else {
            self.phase
        };
        let result = if self.delivery_timed_out() {
            Some(
                json!({"message":"PTY write acknowledgment timed out; delivery may have occurred. Inspect before retrying.","verifyBeforeRetry":true,"agentCompleted":false}),
            )
        } else {
            self.result.clone()
        };
        let mut value = json!({"actionId":self.id,"turnId":self.turn,"status":phase.as_str(),"action":self.action,
            "expiresInSeconds":if phase==Phase::Pending{TTL.saturating_sub(self.created.elapsed()).as_secs()}else{0},
            "result":result,"requiresDesktopApproval":self.authorization_source!=Some("automaticMcp"),
            "authorizationSource":self.authorization_source});
        if let Some(instructions) = &self.dispatch_instructions {
            if let Some(action) = value.get_mut("action").and_then(Value::as_object_mut) {
                action.insert("dispatchInstructions".to_owned(), json!(instructions));
            }
        }
        value
    }
}

#[derive(Default)]
pub(crate) struct ActionBook {
    entries: VecDeque<Entry>,
}

pub(crate) enum Decision {
    Apply(ManagementAction),
    Declined(Value),
}
pub(crate) enum Outcome {
    Applied(Value),
    Queued(Value),
    Delivered(Value),
    Failed(Value),
    Uncertain(Value),
}

/// An entry for the next Host, whose clock starts anew.
#[derive(Serialize, Deserialize)]
pub(crate) struct SavedAction {
    id: String,
    turn: String,
    action: ManagementAction,
    created_ago_ms: u64,
    phase: Phase,
    result: Option<Value>,
    automatic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dispatch_instructions: Option<String>,
}

impl ActionBook {
    pub(crate) fn save(&self) -> Vec<SavedAction> {
        let entries = self.entries.iter();
        entries
            .map(|e| SavedAction {
                id: e.id.clone(),
                turn: e.turn.clone(),
                action: e.action.clone(),
                created_ago_ms: e.created.elapsed().as_millis() as u64,
                phase: e.phase,
                result: e.result.clone(),
                automatic: e.authorization_source.map(|s| s == "automaticMcp"),
                dispatch_instructions: e.dispatch_instructions.clone(),
            })
            .collect()
    }

    /// An open question can still be answered. What was being done when the
    /// Host ended may have happened, so it is never done again.
    pub(crate) fn restore(saved: Vec<SavedAction>) -> Self {
        let now = Instant::now();
        let entries = saved.into_iter().map(|saved| {
            let interrupted = matches!(saved.phase, Phase::Applying | Phase::Queued);
            // The account of a resumed session is not part of what was saved.
            let incomplete = saved.phase == Phase::Pending
                && matches!(saved.action, ManagementAction::ResumeSession { .. });
            let age = Duration::from_millis(saved.created_ago_ms);
            let created = now.checked_sub(age);
            Entry {
                id: saved.id,
                turn: saved.turn,
                action: saved.action,
                created: created.unwrap_or(now),
                queued_at: None,
                phase: if interrupted {
                    Phase::Uncertain
                } else if incomplete || created.is_none() && saved.phase == Phase::Pending {
                    Phase::Expired
                } else {
                    saved.phase
                },
                result: if interrupted {
                    Some(json!({"message":"Alera was replaced meanwhile. Inspect the target before retrying.",
                        "verifyBeforeRetry":true,"agentCompleted":false}))
                } else {
                    saved.result
                },
                authorization_source: saved
                    .automatic
                    .map(|yes| if yes { "automaticMcp" } else { "userReview" }),
                dispatch_instructions: saved.dispatch_instructions,
            }
        });
        Self {
            entries: entries.collect(),
        }
    }

    fn expire(&mut self) {
        for e in &mut self.entries {
            if e.phase == Phase::Pending && e.created.elapsed() >= TTL {
                e.phase = Phase::Expired;
            }
            if e.delivery_timed_out() {
                e.phase = Phase::Uncertain;
                e.result = Some(
                    json!({"message":"PTY delivery acknowledgment timed out; inspect the target before retrying.","verifyBeforeRetry":true,"agentCompleted":false}),
                );
            }
        }
    }
    pub(crate) fn invalidate_pending(&mut self) {
        for e in &mut self.entries {
            if e.phase == Phase::Pending {
                e.phase = Phase::Expired;
            }
        }
    }
    /// True while a proposal awaits a decision or its outcome is in flight.
    pub(crate) fn has_active(&self) -> bool {
        self.entries.iter().any(|e| {
            e.phase.active()
                && !(e.phase == Phase::Pending && e.created.elapsed() >= TTL)
                && !e.delivery_timed_out()
        })
    }
    pub(crate) fn status(&self, id: &str) -> Option<Value> {
        self.entries.iter().find(|e| e.id == id).map(Entry::wire)
    }
    pub(crate) fn all(&self) -> Vec<Value> {
        self.entries.iter().map(Entry::wire).collect()
    }
    pub(crate) fn propose(
        &mut self,
        turn: &str,
        action: ManagementAction,
    ) -> Result<Value, &'static str> {
        self.expire();
        // Same turn and exact content are idempotent, including after denial.
        if let Some(old) = self
            .entries
            .iter()
            .find(|e| e.turn == turn && e.action == action)
        {
            return Ok(old.wire());
        }
        if self.entries.iter().filter(|e| e.phase.active()).count() >= MAX_PENDING {
            return Err("Too many pending management actions");
        }
        if self.entries.len() >= MAX_RECORDS {
            let position = self
                .entries
                .iter()
                .position(|e| !e.phase.active())
                .ok_or("Management action ledger is full")?;
            self.entries.remove(position);
        }
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            turn: turn.to_owned(),
            action,
            created: Instant::now(),
            queued_at: None,
            phase: Phase::Pending,
            result: None,
            authorization_source: None,
            dispatch_instructions: None,
        };
        let result = entry.wire();
        self.entries.push_back(entry);
        Ok(result)
    }
    pub(crate) fn set_dispatch_instructions(&mut self, id: &str, instructions: Option<String>) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.dispatch_instructions = instructions;
        }
    }

    pub(crate) fn decide(
        &mut self,
        id: &str,
        turn: &str,
        approved: bool,
    ) -> Result<Decision, &'static str> {
        self.decide_with_source(id, turn, approved, "userReview")
    }

    pub(crate) fn decide_with_source(
        &mut self,
        id: &str,
        turn: &str,
        approved: bool,
        authorization_source: &'static str,
    ) -> Result<Decision, &'static str> {
        self.expire();
        let e = self
            .entries
            .iter_mut()
            .find(|e| e.id == id && e.turn == turn)
            .ok_or("Unknown management action")?;
        if e.phase != Phase::Pending {
            return Err("Management action is no longer pending");
        }
        e.authorization_source = Some(authorization_source);
        if approved {
            e.phase = Phase::Applying;
            Ok(Decision::Apply(e.action.clone()))
        } else {
            e.phase = Phase::Declined;
            Ok(Decision::Declined(e.wire()))
        }
    }
    pub(crate) fn settle(&mut self, id: &str, outcome: Outcome) -> Result<Value, &'static str> {
        let e = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("Unknown management action")?;
        let valid = match &outcome {
            Outcome::Queued(_) => {
                e.phase == Phase::Applying
                    && matches!(
                        &e.action,
                        ManagementAction::AgentMessage { .. }
                            | ManagementAction::TerminalInput { .. }
                    )
            }
            Outcome::Delivered(_) => e.phase == Phase::Queued,
            Outcome::Uncertain(_) => matches!(e.phase, Phase::Applying | Phase::Queued),
            _ => e.phase == Phase::Applying,
        };
        if !valid {
            return Err("Management action was not claimed");
        }
        let (phase, result) = match outcome {
            Outcome::Applied(v) => (Phase::Applied, v),
            Outcome::Queued(v) => (Phase::Queued, v),
            Outcome::Delivered(v) => (Phase::Delivered, v),
            Outcome::Failed(v) => (Phase::Failed, v),
            Outcome::Uncertain(v) => (Phase::Uncertain, v),
        };
        e.phase = phase;
        if phase == Phase::Queued {
            e.queued_at = Some(Instant::now());
        }
        e.result = Some(result);
        Ok(e.wire())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_settings::ReviewedChange;
    fn action() -> ManagementAction {
        ManagementAction::Settings {
            changes: vec![ReviewedChange {
                path: "editor.tabSize".into(),
                expected_value: json!(4),
                value: json!(2),
            }],
        }
    }
    #[test]
    fn action_is_one_time_exact_turn_and_idempotent() {
        let mut book = ActionBook::default();
        let first = book.propose("turn", action()).unwrap();
        let id = first["actionId"].as_str().unwrap();
        assert_eq!(book.propose("turn", action()).unwrap()["actionId"], id);
        assert!(book.decide(id, "other", true).is_err());
        assert!(matches!(
            book.decide(id, "turn", true).unwrap(),
            Decision::Apply(_)
        ));
        assert!(book.decide(id, "turn", true).is_err());
        assert_eq!(
            book.settle(id, Outcome::Applied(json!({"stored":true})))
                .unwrap()["status"],
            "applied"
        );
        assert_eq!(book.propose("turn", action()).unwrap()["status"], "applied");
    }
    #[test]
    fn rejected_expired_and_cancelled_actions_cannot_apply() {
        let mut book = ActionBook::default();
        let first = book.propose("one", action()).unwrap();
        let id = first["actionId"].as_str().unwrap();
        assert!(matches!(
            book.decide(id, "one", false).unwrap(),
            Decision::Declined(_)
        ));
        assert!(book.decide(id, "one", true).is_err());
        let second = book.propose("two", action()).unwrap();
        let second_id = second["actionId"].as_str().unwrap();
        book.invalidate_pending();
        assert_eq!(book.status(second_id).unwrap()["status"], "expired");
        assert!(book.decide(second_id, "two", true).is_err());
        let third = book.propose("three", action()).unwrap();
        book.entries.back_mut().unwrap().created = Instant::now() - TTL;
        assert!(book
            .decide(third["actionId"].as_str().unwrap(), "three", true)
            .is_err());
    }
}
