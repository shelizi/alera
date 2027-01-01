//! What a conversation is at one moment, and what its observers read of it.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Starting,
    Ready,
    Queued,
    Running,
    Cancelling,
    Stopping,
    Stopped,
    Failed,
}

impl Phase {
    fn wire(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Cancelling => "cancelling",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }

    pub(super) fn active(self) -> bool {
        !matches!(self, Self::Stopped | Self::Failed)
    }
}

pub(super) struct RetainedEvent {
    pub(super) cursor: u64,
    pub(super) bytes: usize,
    pub(super) value: Value,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Permission {
    pub(super) key: String,
    pub(super) id: Value,
    pub(super) params: Value,
    pub(super) review: Value,
    pub(super) claimed: bool,
    pub(super) since: chrono::DateTime<chrono::Utc>,
}

pub(super) struct State {
    pub(super) generation: String,
    pub(super) management_session_id: Option<String>,
    pub(super) on_change: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub(super) announced: announcing::Announced,
    pub(super) saved_cursor: u64,
    pub(super) history_error: bool,
    pub(super) native_bound: bool,
    pub(super) provider: ManagementProvider,
    pub(super) connection: Option<ManagementConnection>,
    /// How an ACP Agent takes a message while it works.
    pub(super) steering: Steering,
    pub(super) phase: Phase,
    pub(super) native_session_id: Option<String>,
    pub(super) config_options: Vec<ManagementConfigOption>,
    pub(super) signed_out: bool,
    pub(super) config_change_pending: bool,
    pub(super) config_change_error: Option<std::borrow::Cow<'static, str>>,
    pub(super) load_session: bool,
    pub(super) mcp_token: Option<zeroize::Zeroizing<String>>,
    pub(super) mcp_discovered: bool,
    pub(super) tools: newer_tools::ToolsOfAgent,
    pub(super) turn: Option<String>,
    /// The message of the group chat that began this turn.
    pub(super) answers: Option<String>,
    /// This turn is a command, so nothing may join it.
    pub(super) alone: bool,
    /// The last message it read, whoever wrote it.
    pub(super) reads: Option<Value>,
    /// The message that began this turn, whatever it read since.
    pub(super) began: Option<Value>,
    /// Messages of the group chat the Agent certainly never got, found by the
    /// Host that took over.
    pub(super) unsent: Vec<String>,
    /// Those the user stopped before they reached it. They are not sent again.
    pub(super) stopped: Vec<String>,
    /// What it said since the last tool, and the tool it uses.
    pub(super) words: String,
    pub(super) tool: Option<String>,
    /// Whose work comes back when a turn of the program itself begins.
    pub(super) background: background_origin::BackgroundOrigin,
    /// The program says when it reads a message, before it works on it.
    pub(super) echoes: bool,
    /// The turn that begins was stopped while it waited.
    pub(super) stop_now: bool,
    pub(super) waiting: VecDeque<joining::Waiting>,
    pub(super) held: VecDeque<joining::HeldPrompt>,
    pub(super) turn_started: Option<tokio::time::Instant>,
    /// Until when the Agent may still say what the user could write next.
    pub(super) suggests_until: Option<tokio::time::Instant>,
    pub(super) error: Option<String>,
    pub(super) native_problem: Option<NativeProblem>,
    pub(super) stage: &'static str,
    pub(super) remote_error_code: Option<i64>,
    pub(super) shutdown_outcome: Option<&'static str>,
    pub(super) discarded: bool,
    pub(super) pending: Vec<Permission>,
    pub(super) tool_reviews: ToolReviewCache,
    pub(super) unasked: super::editor_assistant::Unasked,
    pub(super) actions: ActionBook,
    pub(super) reported: updates::Reported,
    pub(super) images: bool,
    pub(super) events: VecDeque<RetainedEvent>,
    pub(super) event_bytes: usize,
    pub(super) cursor: u64,
    /// The last event the next Host would know. Only those are saved, so an
    /// event cannot get another number after the Host was replaced.
    pub(super) kept_cursor: Option<u64>,
    pub(super) last_activity: tokio::time::Instant,
    /// Stays open while nobody writes to it.
    pub(super) kept: bool,
    pub(super) started_at: std::time::SystemTime,
    pub(super) clock: keeping::Clock,
}

impl State {
    pub(super) fn new(provider: ManagementProvider) -> Self {
        Self {
            generation: uuid::Uuid::new_v4().to_string(),
            management_session_id: None,
            on_change: None,
            announced: Default::default(),
            saved_cursor: 0,
            history_error: false,
            native_bound: false,
            provider,
            connection: None,
            steering: Steering::default(),
            phase: Phase::Starting,
            native_session_id: None,
            config_options: Vec::new(),
            signed_out: false,
            config_change_pending: false,
            config_change_error: None,
            load_session: false,
            mcp_token: None,
            mcp_discovered: false,
            tools: Default::default(),
            turn: None,
            answers: None,
            alone: false,
            reads: None,
            began: None,
            unsent: Vec::new(),
            stopped: Vec::new(),
            words: String::new(),
            tool: None,
            background: Default::default(),
            echoes: false,
            stop_now: false,
            waiting: VecDeque::new(),
            held: VecDeque::new(),
            suggests_until: None,
            turn_started: None,
            error: None,
            native_problem: None,
            stage: "adapterInitialize",
            remote_error_code: None,
            shutdown_outcome: None,
            discarded: false,
            pending: Vec::new(),
            tool_reviews: ToolReviewCache::default(),
            unasked: Default::default(),
            actions: ActionBook::default(),
            reported: updates::Reported::default(),
            images: false,
            events: VecDeque::new(),
            event_bytes: 0,
            cursor: 0,
            kept_cursor: None,
            last_activity: tokio::time::Instant::now(),
            kept: false,
            started_at: std::time::SystemTime::now(),
            clock: keeping::Clock::default(),
        }
    }

    pub(super) fn push(&mut self, mut value: Value) {
        self.mark_unsure(&mut value);
        said_at::stamp(&mut value);
        let mut bytes = serde_json::to_vec(&value).map_or(usize::MAX, |v| v.len());
        if bytes > MAX_EVENT_BYTES {
            value = json!({"kind":"omitted","reason":"eventTooLarge","originalBytes":bytes});
            bytes = serde_json::to_vec(&value).map_or(0, |v| v.len());
        }
        self.follow_words(&value);
        self.last_activity = tokio::time::Instant::now();
        self.cursor += 1;
        self.event_bytes += bytes;
        self.events.push_back(RetainedEvent {
            cursor: self.cursor,
            bytes,
            value,
        });
        while self.events.len() > MAX_EVENTS || self.event_bytes > MAX_HISTORY_BYTES {
            if let Some(old) = self.events.pop_front() {
                self.event_bytes -= old.bytes;
            }
        }
    }

    pub(super) fn status(&self) -> Value {
        let mut status = json!({
            "generation": self.generation, "provider": self.provider,
            "connection": self.connection,
            "managementSessionId": self.management_session_id,
            "historySavedThroughCursor": self.saved_cursor,
            "historyError": self.history_error,
            "phase": self.phase.wire(), "sessionId": self.native_session_id,
            "configOptions": self.config_options,
            "signedOut": self.signed_out,
            "takesMore": self.takes_more(), "takesProject": true, "unread": self.unread(),
            "configChangePending": self.config_change_pending,
            "configChangeError": self.config_change_error,
            "loadSession": self.load_session, "turnId": self.turn,
            "turnElapsedMs": self.turn_elapsed_ms(),
            "error": self.error, "nativeProblem": self.native_problem.map(NativeProblem::details), "failureStage": if self.phase == Phase::Failed { Some(self.stage) } else { None },
            "remoteErrorCode": self.remote_error_code, "shutdownOutcome": self.shutdown_outcome, "latestCursor": self.cursor,
            "firstCursor": self.events.front().map_or(self.cursor+1, |e| e.cursor),
            "permissions": self.pending.iter().map(|p| json!({
                "key": p.key, "params": p.params, "review": p.review, "submitted": p.claimed
            })).collect::<Vec<_>>(),
            "actions": self.actions.all(),
            "mcpEnabled": self.mcp_token.is_some(),
            "mcpConnected": self.phase.active() && self.phase != Phase::Stopping && self.mcp_discovered,
        });
        self.report(&mut status);
        self.report_unasked(&mut status);
        status
    }

    pub(super) fn page(&self, after: u64, limit: usize) -> Result<Value, ManagerError> {
        if after > self.cursor || limit == 0 || limit > 256 {
            return Err(ManagerError::Input);
        }
        let first = self.events.front().map_or(self.cursor + 1, |e| e.cursor);
        let gap = after.saturating_add(1) < first;
        let mut next = after.max(first.saturating_sub(1));
        let mut bytes = 0;
        let mut items = Vec::new();
        let start = next;
        for event in self.events.iter().filter(|e| e.cursor > start).take(limit) {
            if bytes + event.bytes > MAX_PAGE_BYTES {
                break;
            }
            bytes += event.bytes;
            items.push(json!({"cursor":event.cursor,"event":event.value}));
            next = event.cursor;
        }
        Ok(
            json!({"generation":self.generation,"items":items,"historyGap":gap,
            "firstCursor":first,"nextCursor":next,"latestCursor":self.cursor,
            "hasMore":next < self.cursor}),
        )
    }

    /// Milliseconds the current turn has run. A duration, so clients on other
    /// machines need no clock agreement.
    pub(super) fn turn_elapsed_ms(&self) -> Option<u64> {
        self.turn.as_ref()?;
        let started = self.turn_started?;
        Some(started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
    }

    pub(super) fn queued_permission_choice(
        &self,
        turn: &str,
        key: &str,
        id: &Value,
        option: Option<&str>,
    ) -> Option<Option<String>> {
        if self.turn.as_deref() != Some(turn) {
            return None;
        }
        let pending = self
            .pending
            .iter()
            .find(|p| p.key == key && &p.id == id && p.claimed)?;
        Some(
            option
                .filter(|id| {
                    self.phase == Phase::Running
                        && management_permission_review::permits(&pending.review, id)
                })
                .map(str::to_owned),
        )
    }

    pub(super) fn observe_tool_review(&mut self, update: &Value) {
        if self.phase != Phase::Running
            || self.turn.is_none()
            || self.tool_reviews.observe(update).is_none()
        {
            return;
        }
        for pending in &mut self.pending {
            if pending.review["reason"] == "ready"
                && self.tool_reviews.review(&pending.params) != pending.review
            {
                pending.review["reason"] = json!("toolEvidenceChanged");
                pending.review["selectableOptionIds"] = json!([]);
            }
        }
    }
}

pub(super) type Shared = Arc<Mutex<State>>;

pub(super) fn state(shared: &Shared) -> MutexGuard<'_, State> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
#[path = "conversation_tests.rs"]
mod tests;
