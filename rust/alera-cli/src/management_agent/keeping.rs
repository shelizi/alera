//! Keeps a conversation going while the Host is replaced. Its program runs in a
//! Worker (`bot_worker`), which also holds the state saved here. The next Host
//! takes both over under the same generation, so apps, open questions and the
//! management MCP of the Agent do not notice more than a pause.
use super::*;
use crate::bot_worker::{self, Attached};
use crate::management_actions::SavedAction;
use crate::management_native::{Kept, Ledger};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Turned off, Bots end with the Host as they did before.
const ENABLED_ENV: &str = "ALERA_BOT_WORKER_PROCESS";
/// Enough for an app to go on reading where it was.
const RECENT_EVENTS: i64 = 128;

fn enabled() -> bool {
    std::env::var(ENABLED_ENV).map_or(true, |value| value != "0")
}

/// Only a conversation that is saved can be found again.
pub(super) fn kept(folder: &Path, persistence: Option<&SessionPersistence>) -> Option<Kept> {
    let persistence = persistence.filter(|_| enabled())?;
    Some(Kept {
        runtime: crate::management_bot_instructions::runtime_of(folder)?.to_owned(),
        session: persistence.id.clone(),
    })
}

/// Tells the time of day of an instant, always the same for the same one.
pub(super) struct Clock(tokio::time::Instant, SystemTime);

impl Default for Clock {
    fn default() -> Self {
        Self(tokio::time::Instant::now(), SystemTime::now())
    }
}

impl Clock {
    fn moment(&self, at: tokio::time::Instant) -> u64 {
        let since = at.saturating_duration_since(self.0).as_millis() as u64;
        let before = self.0.saturating_duration_since(at).as_millis() as u64;
        (millis(self.1) + since).saturating_sub(before)
    }

    fn instant(&self, moment: u64) -> tokio::time::Instant {
        let ago = millis(self.1).saturating_sub(moment);
        let past = self.0.checked_sub(Duration::from_millis(ago));
        past.unwrap_or(self.0)
    }
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

#[derive(Serialize, Deserialize)]
struct SavedState {
    generation: String,
    cancelling: bool,
    config_options: Vec<ManagementConfigOption>,
    #[serde(default)]
    signed_out: bool,
    config_change_pending: bool,
    config_change_error: Option<String>,
    load_session: bool,
    /// It only ever lives in the memory of the Host and of the Worker.
    mcp_token: Option<String>,
    mcp_discovered: bool,
    /// Missing from a Bot that has older tools than this was written down.
    #[serde(default)]
    tools: Option<String>,
    turn: Option<String>,
    answers: Option<String>,
    alone: bool,
    reads: Option<Value>,
    #[serde(default)]
    began: Option<Value>,
    words: String,
    tool: Option<String>,
    #[serde(default)]
    background: background_origin::BackgroundOrigin,
    #[serde(default)]
    echoes: bool,
    waiting: VecDeque<joining::Waiting>,
    #[serde(default)]
    held: VecDeque<joining::HeldPrompt>,
    turn_started: Option<u64>,
    pending: Vec<Permission>,
    tool_reviews: ToolReviewCache,
    actions: Vec<SavedAction>,
    reported: updates::Reported,
    images: bool,
    events: Vec<(u64, Value)>,
    cursor: u64,
    saved_cursor: u64,
    last_activity: u64,
    started_at: u64,
}

impl State {
    fn save(&self) -> SavedState {
        // Every field is named, so a new one has to be thought about here.
        let Self {
            generation,
            management_session_id: _,
            on_change: _,
            announced: _,
            native_problem: _,
            saved_cursor,
            history_error: _,
            native_bound: _,
            provider: _,
            connection: _,
            // Only active during one editor-assistant turn; not kept across handoff.
            devin_editor: _,
            steering: _,
            phase,
            native_session_id: _,
            config_options,
            signed_out,
            config_change_pending,
            config_change_error,
            load_session,
            mcp_token,
            mcp_discovered,
            tools,
            turn,
            answers,
            alone,
            reads,
            began,
            // Told to the group chat right after it was found.
            unsent: _,
            stopped: _,
            words,
            tool,
            background,
            echoes,
            // The Host that takes over cancels what is being cancelled.
            stop_now: _,
            waiting,
            held,
            turn_started,
            suggests_until: _,
            error: _,
            stage: _,
            remote_error_code: _,
            shutdown_outcome: _,
            discarded: _,
            pending,
            tool_reviews,
            actions,
            reported,
            images,
            events,
            event_bytes: _,
            cursor,
            kept_cursor: _,
            last_activity,
            kept: _,
            started_at,
            clock,
        } = self;
        let unsaved = events.iter().filter(|event| event.cursor > *saved_cursor);
        SavedState {
            generation: generation.clone(),
            cancelling: *phase == Phase::Cancelling,
            config_options: config_options.clone(),
            signed_out: *signed_out,
            config_change_pending: *config_change_pending,
            config_change_error: config_change_error.as_deref().map(str::to_owned),
            load_session: *load_session,
            mcp_token: mcp_token.as_ref().map(|token| token.to_string()),
            mcp_discovered: *mcp_discovered,
            tools: tools.has.clone(),
            turn: turn.clone(),
            answers: answers.clone(),
            alone: *alone,
            reads: reads.clone(),
            began: began.clone(),
            words: words.clone(),
            tool: tool.clone(),
            background: background.clone(),
            echoes: *echoes,
            waiting: waiting.clone(),
            held: held.clone(),
            turn_started: turn_started.map(|at| clock.moment(at)),
            pending: pending.clone(),
            tool_reviews: tool_reviews.clone(),
            actions: actions.save(),
            reported: reported.clone(),
            images: *images,
            events: unsaved
                .map(|event| (event.cursor, event.value.clone()))
                .collect(),
            cursor: *cursor,
            saved_cursor: *saved_cursor,
            last_activity: clock.moment(*last_activity),
            started_at: millis(*started_at),
        }
    }

    /// `open` is what the Agent really has: whether it works on a message, and
    /// how many wait. `asked` are the questions it still wants answered.
    fn restore(
        saved: SavedState,
        record: &ManagementSessionRecord,
        recent: Vec<(u64, Value)>,
        open: (bool, usize),
        asked: &[Value],
    ) -> Self {
        let mut s = Self::new(record.provider);
        s.generation = saved.generation;
        s.management_session_id = Some(record.id.clone());
        s.native_bound = true;
        s.connection = Some(record.connection);
        s.native_session_id = record.native_session_id.clone();
        s.stage = "conversation";
        s.config_options = saved.config_options;
        s.signed_out = saved.signed_out;
        s.config_change_error = saved.config_change_error.map(Into::into);
        if saved.config_change_pending {
            s.config_change_error = Some("Configuration change outcome is unknown.".into());
        }
        s.load_session = saved.load_session;
        s.mcp_token = saved.mcp_token.map(zeroize::Zeroizing::new);
        s.mcp_discovered = saved.mcp_discovered;
        s.tools.has = saved.tools;
        s.turn = saved.turn;
        s.answers = saved.answers;
        s.alone = saved.alone;
        s.reads = saved.reads;
        s.began = saved.began;
        s.words = saved.words;
        s.tool = saved.tool;
        s.background = saved.background;
        s.echoes = saved.echoes;
        s.turn_started = saved.turn_started.map(|at| s.clock.instant(at));
        s.last_activity = s.clock.instant(saved.last_activity);
        s.started_at = UNIX_EPOCH + Duration::from_millis(saved.started_at);
        s.tool_reviews = saved.tool_reviews;
        s.actions = ActionBook::restore(saved.actions);
        s.reported = saved.reported;
        s.images = saved.images;
        s.waiting = saved.waiting;
        // The Agent does not have the rest. One that was stopped must not be
        // sent again, and one that began a turn is in the history already,
        // which alone would read as if it had arrived.
        let dropped = s.waiting.split_off(open.1.min(s.waiting.len()));
        for waiting in dropped {
            if waiting.message.is_empty() {
                continue;
            }
            if waiting.cancelled {
                s.stopped.push(waiting.message);
            } else if waiting.told.is_object() {
                s.unsent.push(waiting.message);
            }
        }
        s.held = saved.held;
        s.pending = saved.pending;
        s.pending.retain(|pending| asked.contains(&pending.id));
        // An answer that was not sent can be given again.
        for pending in &mut s.pending {
            pending.claimed = false;
        }
        // Saved ones first. The last Host may have saved more than it kept.
        let high = recent.last().map_or(0, |(cursor, _)| *cursor);
        s.saved_cursor = saved.saved_cursor.max(high);
        s.cursor = saved.cursor.max(high);
        let unsaved = saved
            .events
            .into_iter()
            .filter(|(cursor, _)| *cursor > high);
        for (cursor, value) in recent.into_iter().chain(unsaved) {
            let bytes = serde_json::to_vec(&value).map_or(0, |raw| raw.len());
            s.event_bytes += bytes;
            s.events.push_back(RetainedEvent {
                cursor,
                bytes,
                value,
            });
        }
        s.kept_cursor = Some(s.cursor);
        s.phase = match (&s.turn, open.0) {
            (Some(_), true) if saved.cancelling => Phase::Cancelling,
            (Some(_), true) => Phase::Running,
            (Some(_), false) if saved.cancelling => {
                s.end_stopped_turn();
                Phase::Ready
            }
            (Some(_), false) => {
                s.lose_turn();
                Phase::Ready
            }
            (None, _) => Phase::Ready,
        };
        s
    }

    fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Queued | Phase::Running | Phase::Cancelling
        ) || !self.pending.is_empty()
            || !self.held.is_empty()
            || self.actions.has_active()
    }
}

/// From here on there is a state worth keeping.
pub(super) async fn begin<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
) -> Result<(), AcpError> {
    // The last Host may have ended before it could say so.
    if state(shared).phase == Phase::Cancelling {
        timeout(WRITE_TIMEOUT, session.cancel())
            .await
            .map_err(|_| AcpError::Timeout)??;
    }
    if let Some(ledger) = session.ledger() {
        ledger.set_direct(false);
        keep(shared, session).await;
    }
    Ok(())
}

/// Whatever was just said to the Agent leaves together with the state after it.
pub(super) async fn follow<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &AcpSession<R, W>,
) {
    if let Some(ledger) = session.ledger() {
        if ledger.is_behind(session.progress().sent) {
            keep(shared, session).await;
        }
    }
}

pub(super) async fn keep<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &AcpSession<R, W>,
) {
    if session.ledger().is_none() {
        return;
    }
    let (busy, saved, cursor) = {
        let s = state(shared);
        (s.is_busy(), json!(s.save()), s.cursor)
    };
    session.keep(busy, saved).await;
    state(shared).kept_cursor = Some(cursor);
}

pub(super) async fn owes_input(ledger: Option<&Ledger>) {
    match ledger {
        Some(ledger) => ledger.owes_input().await,
        None => std::future::pending().await,
    }
}

/// A conversation that went on without a Host.
pub(crate) struct Survivor {
    state: State,
    process: AcpProcess,
}

/// None when it cannot be continued. Its program has then ended, and the
/// conversation opens again with the next message.
pub(crate) async fn survivor(
    record: &ManagementSessionRecord,
    store: &RuntimeStore,
    attached: Attached,
) -> Option<Survivor> {
    if attached.snapshot.is_empty() {
        bot_worker::close(attached.link).await;
        return None;
    }
    let (process, connection, owner) = match AcpProcess::resume(attached) {
        Ok(resumed) => resumed,
        Err(link) => {
            bot_worker::close(link).await;
            return None;
        }
    };
    let session = &process.session;
    let saved = serde_json::from_value::<SavedState>(owner)
        .ok()
        .filter(|saved| {
            !record.archived
                && record.last_generation.as_deref() == Some(&saved.generation)
                && record.connection == connection
                && record.native_session_id.as_deref() == session.session_id()
        });
    let Some(saved) = saved else {
        let _ = process.shutdown_gracefully(ACP_SHUTDOWN_GRACE).await;
        return None;
    };
    let history = store
        .management_history_tail(&record.id, None, RECENT_EVENTS)
        .await
        .unwrap_or_default();
    let recent = history["items"].as_array().into_iter().flatten();
    let recent = recent
        .filter(|item| item["generation"] == saved.generation)
        .filter_map(|item| Some((item["cursor"].as_u64()?, item["event"].clone())))
        .collect();
    let asked = session.pending_permission_ids();
    let mut state = State::restore(saved, record, recent, session.open_prompts(), &asked);
    state.steering = session.steering();
    Some(Survivor { state, process })
}

/// What a survivor certainly got before the last Host ended. Its snapshot is
/// stored together with every input, so anything else never arrived.
pub(crate) struct Heard {
    /// Messages of the group chat.
    pub(crate) messages: std::collections::HashSet<String>,
    /// Those it certainly did not get, although the history may name them.
    pub(crate) unsent: std::collections::HashSet<String>,
    /// Stopped before they reached it.
    pub(crate) stopped: std::collections::HashSet<String>,
    pub(crate) turn: Option<HeardTurn>,
}

/// The turn it works on, and the message that began or joined it.
pub(crate) struct HeardTurn {
    pub(crate) generation: String,
    pub(crate) id: String,
    /// Milliseconds since 1970.
    pub(crate) began: u64,
    pub(crate) read: Value,
}

impl Survivor {
    pub(crate) fn heard(&self) -> Heard {
        let s = &self.state;
        let read = s.events.iter().map(|event| &event.value["message"]);
        let messages = read.filter_map(Value::as_str).map(str::to_owned);
        let waiting = s.waiting.iter().map(|waiting| waiting.message.clone());
        let waiting = waiting.filter(|message| !message.is_empty());
        // A turn of its own only came before the message that was sent.
        let postponed = s.waiting.front().filter(|next| next.told.is_object());
        let turn = match postponed {
            Some(next) => Some(next.turn.clone()).zip(Some(next.told.clone())),
            None => s.turn.clone().zip(s.reads.clone()),
        };
        let turn = turn.zip(s.turn_started);
        let turn = turn.map(|((id, read), began)| ((id, began), read));
        Heard {
            messages: messages.chain(waiting).chain(s.answers.clone()).collect(),
            unsent: s.unsent.iter().cloned().collect(),
            stopped: s.stopped.iter().cloned().collect(),
            turn: turn.map(|((id, began), read)| HeardTurn {
                generation: s.generation.clone(),
                id,
                began: s.clock.moment(began),
                read,
            }),
        }
    }
}

impl ManagementAgent {
    pub(crate) fn take_over(
        &mut self,
        record: &ManagementSessionRecord,
        store: RuntimeStore,
        folder: PathBuf,
        survivor: Survivor,
        on_finished: impl FnOnce() + Send + 'static,
    ) {
        let Survivor { mut state, process } = survivor;
        state.kept = self.kept.as_ref() == Some(&record.id);
        state.tools.caller = self.tool_caller(&record.id);
        state.on_change = self.on_session_changed.clone();
        // One from before this was asked for may still read it in its file.
        state.reported.reply.on |= crate::management_bot_instructions::is_of_a_bot(&folder);
        let shared = Arc::new(Mutex::new(state));
        let (commands, receiver) = mpsc::channel(COMMAND_CAPACITY);
        let guard = FinishGuard {
            shared: shared.clone(),
            notify: Some(Box::new(on_finished)),
        };
        let persistence = SessionPersistence {
            store,
            id: record.id.clone(),
            gate: Arc::new(tokio::sync::Mutex::new(())),
            choices: lifecycle::choice_file(&folder, &record.id),
            folder,
        };
        let quiet = newer_tools::REOPEN_AFTER;
        newer_tools::reopen_when_quiet(&shared, &commands, &persistence, quiet);
        let task = tokio::spawn(go_on(
            shared.clone(),
            process,
            receiver,
            persistence.clone(),
            guard,
        ));
        lifecycle::reclaim_when_idle(&shared, &commands);
        let run = Run {
            shared,
            commands,
            task,
            persistence: Some(persistence),
        };
        self.named.insert(record.id.clone(), run);
    }
}

#[cfg(test)]
#[path = "keeping_restore_tests.rs"]
mod restore_tests;
#[cfg(test)]
#[path = "keeping_tests.rs"]
mod tests;

async fn go_on(
    shared: Shared,
    mut process: AcpProcess,
    receiver: mpsc::Receiver<Command>,
    persistence: SessionPersistence,
    _guard: FinishGuard,
) {
    let result = drive(&shared, &mut process.session, receiver, Some(&persistence)).await;
    finish_process(&shared, process, &result).await;
    settle_run(&shared, &result, Some(&persistence)).await;
}
