//! What is known about work a Bot handed to an Agent, and how it may change.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotAssignmentState {
    Preparing,
    Running,
    NeedsInput,
    /// The worker ended a turn. Nobody has checked the result yet.
    Reported,
    Accepted,
    Failed,
    Stopped,
    Lost,
    /// It is unknown whether the worker started, so it is never started again.
    Uncertain,
}

impl BotAssignmentState {
    /// Whether the worker takes one of the Bot's slots.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Running | Self::NeedsInput | Self::Uncertain
        )
    }

    pub(super) fn has_ended(self) -> bool {
        matches!(
            self,
            Self::Accepted | Self::Failed | Self::Stopped | Self::Lost
        )
    }

    pub(super) fn may_become(self, next: Self) -> bool {
        match self {
            Self::Preparing => matches!(
                next,
                Self::Running | Self::Failed | Self::Stopped | Self::Uncertain
            ),
            Self::Running => matches!(
                next,
                Self::NeedsInput | Self::Reported | Self::Stopped | Self::Lost
            ),
            Self::NeedsInput => matches!(
                next,
                Self::Running | Self::Reported | Self::Stopped | Self::Lost
            ),
            // Further instructions put the same worker back to work.
            // It is stopped when its Agent is closed without a check.
            Self::Reported => matches!(next, Self::Running | Self::Accepted | Self::Stopped),
            Self::Stopped => next == Self::Running,
            // Only a person can tell what happened, and frees the slot.
            Self::Uncertain => next == Self::Stopped,
            Self::Accepted | Self::Failed | Self::Lost => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotAssignmentAccepter {
    Bot,
    User,
}

/// What happened to a worker. Each event leads to exactly one state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotAssignmentEvent {
    Started {
        tab_id: String,
        session_id: String,
        session_instance: u64,
    },
    /// A Bot reads its work. It has no Terminal.
    Begun,
    Resumed,
    NeedsInput,
    Reported {
        report: Option<String>,
    },
    Accepted {
        by: BotAssignmentAccepter,
        evidence: String,
    },
    Failed {
        error: String,
    },
    Stopped,
    Lost {
        error: String,
    },
    Uncertain {
        error: String,
    },
    /// An external Agent claimed the work, or claimed it again after feedback.
    ExternalClaimed,
    ExternalAsked,
    /// Claimed again with the answer.
    ExternalAnswered,
    ExternalReported {
        report: String,
        /// The Agent says it could not do the work.
        failed: bool,
    },
    /// Its lease ran out long ago and nobody claimed it again.
    ExternalAbandoned {
        error: String,
    },
}

impl BotAssignmentEvent {
    pub(super) fn state(&self) -> BotAssignmentState {
        match self {
            Self::Started { .. }
            | Self::Begun
            | Self::Resumed
            | Self::ExternalClaimed
            | Self::ExternalAnswered => BotAssignmentState::Running,
            Self::ExternalAsked => BotAssignmentState::NeedsInput,
            Self::ExternalReported { failed: true, .. } => BotAssignmentState::Failed,
            Self::ExternalReported { .. } => BotAssignmentState::Reported,
            Self::ExternalAbandoned { .. } => BotAssignmentState::Lost,
            Self::NeedsInput => BotAssignmentState::NeedsInput,
            Self::Reported { .. } => BotAssignmentState::Reported,
            Self::Accepted { .. } => BotAssignmentState::Accepted,
            Self::Failed { .. } => BotAssignmentState::Failed,
            Self::Stopped => BotAssignmentState::Stopped,
            Self::Lost { .. } => BotAssignmentState::Lost,
            Self::Uncertain { .. } => BotAssignmentState::Uncertain,
        }
    }
}

/// Owns the workers a person starts from a group chat. Only that person is
/// told about them, so no Bot wakes, and the limits of Bots do not apply.
pub const USER_ASSIGNMENTS: &str = "user";

#[derive(Clone, Debug)]
pub struct NewBotAssignment {
    /// The approved action that starts the worker, which makes a repeated
    /// decision the same assignment.
    pub id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub title: Option<String>,
    pub task: String,
    pub project_id: String,
    pub workspace_id: String,
    pub workspace_instance_id: String,
    pub workspace_name: String,
    pub profile_id: String,
    pub profile_name: String,
    pub agent_type: String,
}

/// Something that still ran when its Agent ended a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTask {
    /// As the Agent names it.
    pub id: String,
    pub kind: String,
    /// When it was first seen, which is at the end of a turn.
    pub since: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotAssignment {
    pub id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub title: String,
    pub task: String,
    pub project_id: String,
    pub workspace_id: String,
    pub workspace_instance_id: String,
    pub workspace_name: String,
    pub profile_id: String,
    pub profile_name: String,
    pub agent_type: String,
    pub tab_id: Option<String>,
    pub session_id: Option<String>,
    pub session_instance: Option<u64>,
    pub conversation_id: Option<String>,
    pub state: BotAssignmentState,
    pub waiting_since: Option<DateTime<Utc>>,
    /// Turns the worker has reported so far.
    pub turn_sequence: i64,
    pub report: Option<String>,
    pub report_truncated: bool,
    pub reported_at: Option<DateTime<Utc>>,
    pub accepted_by: Option<BotAssignmentAccepter>,
    pub accepted_evidence: Option<String>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    /// What still ran at the end of the last turn that said so.
    pub background: Vec<BackgroundTask>,
    /// Set while its Agent waits for that, and until when its last words are
    /// only a step.
    pub background_until: Option<DateTime<Utc>>,
    /// Whether nobody was woken by the last words yet.
    #[serde(skip)]
    pub untold: bool,
    /// The Bot that does the work, when no Agent in a Terminal does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_bot_id: Option<String>,
    /// Kept for when work can be handed on. No app reads it.
    #[serde(skip)]
    pub chain: super::bot_lead_work_store::WorkChain,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotDispatchState {
    pub consecutive_failures: i64,
    pub paused_reason: Option<String>,
}
