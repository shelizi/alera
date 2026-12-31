//! Automatic ACP process lifecycle. A conversation is durable, its adapter is
//! not: idle adapters are closed and the exact conversation is loaded again
//! on the next prompt, so nobody has to start or stop anything by hand.
use super::*;

/// Long enough to keep a back-and-forth conversation warm.
const IDLE_RECLAIM: Duration = Duration::from_secs(10 * 60);
/// How soon a conversation that was not closable is looked at again.
const RECLAIM_RETRY: Duration = Duration::from_secs(60);
/// Agents read their instructions when a conversation is loaded.
pub(super) const RELOAD_AFTER: Duration = Duration::from_secs(1);
const MAX_CHOICE_FILE_BYTES: u64 = 64 * 1024;

impl State {
    /// Only an idle conversation that can be loaded again exactly may be
    /// closed without the user asking. Anything awaiting a decision stays.
    pub(super) fn reclaimable(&self) -> bool {
        self.phase == Phase::Ready
            && self.turn.is_none()
            && self.pending.is_empty()
            && self.held.is_empty()
            && !self.config_change_pending
            && !self.actions.has_active()
            && self.native_bound
            && self.native_session_id.is_some()
            && self.load_session
            && !self.history_error
    }
}

impl ManagementAgent {
    /// Closes the least recently used idle conversation when all slots are
    /// taken. At most one closing adapter overlaps the one being started.
    pub(super) fn make_room(&self) -> Result<(), ManagerError> {
        let occupied = self.occupied_count();
        if occupied < MAX_RUNNING_SESSIONS {
            return Ok(());
        }
        if occupied > MAX_RUNNING_SESSIONS {
            return Err(ManagerError::Busy);
        }
        let closing = self
            .named
            .values()
            .any(|run| !run.task.is_finished() && state(&run.shared).phase == Phase::Stopping);
        if closing {
            return Ok(());
        }
        let oldest = self
            .named
            .values()
            .filter_map(|run| {
                let s = state(&run.shared);
                // The one that should stay open goes last.
                s.reclaimable().then_some(((s.kept, s.last_activity), run))
            })
            .min_by_key(|(at, _)| *at)
            .map(|(_, run)| run)
            .ok_or(ManagerError::Busy)?;
        oldest.request_stop();
        Ok(())
    }

    /// Keeps this conversation open while it is idle, and no other.
    pub fn keep_online(&mut self, id: Option<&str>) {
        for (known, run) in &self.named {
            state(&run.shared).kept = Some(known.as_str()) == id;
        }
        self.kept = id.map(str::to_owned);
    }

    pub fn has_free_slot(&self) -> bool {
        self.occupied_count() < MAX_RUNNING_SESSIONS
    }

    /// Like `active_count`, without one that is only kept open.
    pub fn working_count(&self) -> usize {
        let waits = |run: &&Run| {
            let s = state(&run.shared);
            s.kept
                && matches!(s.phase, Phase::Starting | Phase::Ready)
                && s.turn.is_none()
                && s.pending.is_empty()
                && !s.actions.has_active()
        };
        self.active_count() - self.named.values().filter(waits).count()
    }

    #[cfg(test)]
    pub(crate) fn offer_for_test(
        &self,
        id: &str,
        options: Vec<alera_core::management_acp::ManagementConfigOption>,
        pending: bool,
    ) {
        let mut s = state(&self.named[id].shared);
        s.config_options = options;
        s.config_change_pending = pending;
    }

    #[cfg(test)]
    pub(crate) fn sign_out_for_test(&self, id: &str) {
        state(&self.named[id].shared).signed_out = true;
    }

    #[cfg(test)]
    pub(crate) fn use_context_for_test(&self, id: &str, used: u64, size: u64) {
        state(&self.named[id].shared).reported.usage = json!({"used":used,"size":size});
    }

    #[cfg(test)]
    pub(crate) fn is_kept_online(&self, id: &str) -> bool {
        self.kept.as_deref() == Some(id) && state(&self.named[id].shared).kept
    }

    /// New instructions only reach an Agent when it loads the conversation, so
    /// one that started earlier is closed as soon as it is idle. The next
    /// message opens it again.
    pub fn reload_instructions(&self, id: &str, changed: std::time::SystemTime) {
        let Some(run) = self.named.get(id).filter(|_| self.named_is_active(id)) else {
            return;
        };
        if state(&run.shared).started_at < changed {
            reclaim_after(&run.shared, &run.commands, RELOAD_AFTER);
        }
    }

    /// Archiving closes an idle adapter first. A live turn is never cut off.
    pub fn close_for_archive(&self, id: &str) -> Result<(), ManagerError> {
        let Some(run) = self.named.get(id).filter(|_| self.named_is_active(id)) else {
            return Ok(());
        };
        {
            let s = state(&run.shared);
            match s.phase {
                Phase::Ready
                    if s.pending.is_empty()
                        && !s.config_change_pending
                        && !s.actions.has_active() => {}
                Phase::Stopping | Phase::Stopped | Phase::Failed => return Ok(()),
                _ => return Err(ManagerError::State),
            }
        }
        run.request_stop();
        Ok(())
    }
}

/// Holds only weak references, so it can never keep a closed run alive.
pub(super) fn reclaim_when_idle(shared: &Shared, commands: &mpsc::Sender<Command>) {
    reclaim_after(shared, commands, IDLE_RECLAIM);
}

pub(super) fn reclaim_after(shared: &Shared, commands: &mpsc::Sender<Command>, idle: Duration) {
    let shared = Arc::downgrade(shared);
    let commands = commands.downgrade();
    tokio::spawn(async move {
        loop {
            let wake = {
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                let mut s = state(&shared);
                if !s.phase.active() || s.phase == Phase::Stopping {
                    return;
                }
                let due = s.last_activity + idle;
                let now = tokio::time::Instant::now();
                if s.kept && idle == IDLE_RECLAIM {
                    now + RECLAIM_RETRY
                } else if due > now {
                    due
                } else if s.reclaimable() {
                    // Reserve delivery before revoking, or a full queue would
                    // leave the conversation stopping forever.
                    let permit = commands
                        .upgrade()
                        .and_then(|commands| commands.try_reserve_owned().ok());
                    if let Some(permit) = permit {
                        s.phase = Phase::Stopping;
                        revoke_run_admission(&mut s);
                        s.shutdown_outcome = Some("pending");
                        permit.send(Command::Stop);
                        return;
                    }
                    now + idle.min(RECLAIM_RETRY)
                } else {
                    now + idle.min(RECLAIM_RETRY)
                }
            };
            tokio::time::sleep_until(wake).await;
        }
    });
}

/// Explicit model and mode choices live beside, not inside, the conversation
/// folder: the Agent works in that folder and must not pick its own mode.
pub(super) fn choice_file(folder: &Path, session: &str) -> Option<PathBuf> {
    Some(
        crate::management_bot_instructions::runtime_of(folder)?
            .join("management-agent-choices")
            .join(format!("management-agent-{session}.json")),
    )
}

pub(super) fn read_choices(path: &Path) -> BTreeMap<String, String> {
    std::fs::metadata(path)
        .ok()
        .filter(|meta| meta.len() <= MAX_CHOICE_FILE_BYTES)
        .and_then(|_| std::fs::read(path).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

pub(super) async fn remember_choice(persistence: &SessionPersistence, id: &str, value: &str) {
    let Some(path) = persistence.choices.clone() else {
        return;
    };
    let (id, value) = (id.to_owned(), value.to_owned());
    let saved = tokio::task::spawn_blocking(move || save_choice(&path, &id, &value)).await;
    if !matches!(saved, Ok(Ok(()))) {
        tracing::warn!("management session choice was not saved");
    }
}

pub(super) fn save_choice(path: &Path, id: &str, value: &str) -> std::io::Result<()> {
    let mut choices = read_choices(path);
    choices.insert(id.to_owned(), value.to_owned());
    if let Some(parent) = path.parent() {
        alera_core::runtime::prepare_private_runtime_directory(parent)?;
    }
    std::fs::write(path, serde_json::to_vec(&choices)?)
}

/// Reapplies a Bot's frozen defaults when advertised. Stale per-chat picks are
/// ignored, while a stale Bot default makes the chat fail to start.
pub(super) async fn restore_choices<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    session: &mut AcpSession<R, W>,
    persistence: &SessionPersistence,
) -> Result<Vec<Value>, AcpError> {
    let Some(path) = persistence.choices.clone() else {
        return Ok(Vec::new());
    };
    let mut choices = tokio::task::spawn_blocking(move || read_choices(&path))
        .await
        .unwrap_or_default();
    let bots = persistence
        .store
        .management_bots()
        .await
        .map_err(|_| AcpError::Storage)?;
    let bot = bots.owner(&persistence.id);
    let bot_model = bot.and_then(|bot| bot.model.as_deref());
    let bot_effort = bot.and_then(|bot| bot.effort.as_deref());
    let saved_effort_id = session
        .config_options()
        .iter()
        .find(|option| option.category == "thought_level")
        .map(|option| option.id.clone());
    let bot_effort_required = bot_effort.is_some()
        && !saved_effort_id
            .as_ref()
            .is_some_and(|id| choices.contains_key(id));
    let mut bot_model_required = false;
    if let Some(model) = bot_model {
        let option = session
            .config_options()
            .iter()
            .find(|option| known_options::is_model(option))
            .ok_or(AcpError::InvalidState)?;
        if !choices.contains_key(&option.id) {
            if !option.options.iter().any(|choice| choice.value == model) {
                return Err(AcpError::InvalidState);
            }
            choices.insert(option.id.clone(), model.to_owned());
            bot_model_required = true;
        }
    }
    let mut updates = Vec::new();
    // Another model may offer other choices, so it comes first.
    let models = session.config_options().iter();
    let models: Vec<_> = models
        .filter(|option| known_options::is_model(option))
        .map(|option| option.id.clone())
        .collect();
    let (first, rest): (Vec<_>, Vec<_>) =
        choices.into_iter().partition(|(id, _)| models.contains(id));
    for (id, value) in first.into_iter().chain(rest) {
        let differs = session
            .config_options()
            .iter()
            .any(|option| option.id == id && option.current_value != value);
        if !differs {
            continue;
        }
        if !acp::management_config_allows(session.config_options(), &id, &value) {
            if bot_model_required
                && session
                    .config_options()
                    .iter()
                    .any(|option| known_options::is_model(option) && option.id == id)
            {
                return Err(AcpError::InvalidState);
            }
            continue;
        }
        match session.set_config_option(&id, &value).await {
            Ok((_, more)) => updates.extend(more),
            Err(AcpError::InvalidState) if bot_model_required => {
                return Err(AcpError::InvalidState);
            }
            Err(AcpError::InvalidState) => {}
            Err(error) => return Err(error),
        }
    }
    if let Some(effort) = bot_effort.filter(|_| bot_effort_required) {
        let (option_id, current_value, supports_effort) = session
            .config_options()
            .iter()
            .find(|option| option.category == "thought_level")
            .map(|option| {
                (
                    option.id.clone(),
                    option.current_value.clone(),
                    option.options.iter().any(|choice| choice.value == effort),
                )
            })
            .ok_or(AcpError::InvalidState)?;
        if !supports_effort {
            return Err(AcpError::InvalidState);
        }
        if current_value != effort {
            let (_, more) = session.set_config_option(&option_id, effort).await?;
            updates.extend(more);
        }
    }
    Ok(updates)
}

#[cfg(test)]
impl ManagementAgent {
    /// An idle conversation whose adapter is the returned receiver.
    pub(crate) fn test_idle(&mut self, id: &str) -> TestAdapter {
        let mut initial = State::new(ManagementProvider::Claude);
        initial.management_session_id = Some(id.into());
        initial.phase = Phase::Ready;
        let (commands, receiver) = mpsc::channel(4);
        let shared = Arc::new(Mutex::new(initial));
        self.named.insert(
            id.into(),
            Run {
                shared: shared.clone(),
                commands,
                task: tokio::spawn(std::future::pending()),
                persistence: None,
            },
        );
        TestAdapter { shared, receiver }
    }
}

#[cfg(test)]
pub(crate) struct TestAdapter {
    shared: Shared,
    receiver: mpsc::Receiver<Command>,
}

#[cfg(test)]
impl TestAdapter {
    pub(crate) fn prompt(&mut self) -> Option<String> {
        match self.receiver.try_recv() {
            Ok(Command::Prompt { text, .. }) => Some(text),
            _ => None,
        }
    }
    pub(crate) fn finish(&self) {
        let mut s = state(&self.shared);
        s.turn = None;
        s.phase = Phase::Ready;
    }
    pub(crate) fn stop(&self) {
        state(&self.shared).phase = Phase::Stopped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_run(id: &str) -> (Run, mpsc::Receiver<Command>) {
        let mut initial = State::new(ManagementProvider::Claude);
        initial.management_session_id = Some(id.into());
        initial.phase = Phase::Ready;
        initial.native_session_id = Some(format!("native-{id}"));
        initial.native_bound = true;
        initial.load_session = true;
        let (commands, receiver) = mpsc::channel(4);
        (
            Run {
                shared: Arc::new(Mutex::new(initial)),
                commands,
                task: tokio::spawn(std::future::pending()),
                persistence: None,
            },
            receiver,
        )
    }

    #[tokio::test]
    async fn idle_conversation_closes_itself_but_a_working_one_does_not() {
        let (idle, mut idle_rx) = idle_run("idle");
        let (busy, mut busy_rx) = idle_run("busy");
        {
            let mut s = state(&busy.shared);
            s.phase = Phase::Running;
            s.turn = Some("turn".into());
        }
        let window = Duration::from_millis(200);
        reclaim_after(&idle.shared, &idle.commands, window);
        reclaim_after(&busy.shared, &busy.commands, window);
        tokio::task::yield_now().await;
        assert!(idle_rx.try_recv().is_err());
        let stopped = timeout(Duration::from_secs(10), idle_rx.recv()).await;
        assert!(matches!(stopped, Ok(Some(Command::Stop))));
        tokio::time::sleep(window * 2).await;
        assert_eq!(state(&idle.shared).phase, Phase::Stopping);
        assert!(busy_rx.try_recv().is_err());
        assert_eq!(state(&busy.shared).phase, Phase::Running);
    }

    #[tokio::test]
    async fn full_host_closes_only_the_least_recent_idle_conversation() {
        let mut owner = ManagementAgent::default();
        let mut receivers = Vec::new();
        let start = tokio::time::Instant::now();
        for (age, id) in ["lead", "a", "b", "c", "d"].into_iter().enumerate() {
            let (run, receiver) = idle_run(id);
            state(&run.shared).last_activity = start + Duration::from_secs(age as u64);
            owner.named.insert(id.into(), run);
            receivers.push(receiver);
        }
        // The oldest stays online while there is another to close.
        owner.keep_online(Some("lead"));
        assert_eq!((owner.active_count(), owner.working_count()), (5, 4));
        // The next one is waiting for the user, so the next oldest is closed.
        state(&owner.named["a"].shared).phase = Phase::Running;
        owner.make_room().unwrap();
        assert_eq!(state(&owner.named["b"].shared).phase, Phase::Stopping);
        assert_eq!(state(&owner.named["c"].shared).phase, Phase::Ready);
        // One is already closing: do not close another for the same slot.
        owner.make_room().unwrap();
        assert_eq!(state(&owner.named["c"].shared).phase, Phase::Ready);
        for id in ["c", "d"] {
            state(&owner.named[id].shared).phase = Phase::Running;
        }
        state(&owner.named["lead"].shared).phase = Phase::Running;
        assert_eq!(owner.working_count(), 5);
        state(&owner.named["b"].shared).phase = Phase::Running;
        assert!(matches!(owner.make_room(), Err(ManagerError::Busy)));
    }

    #[tokio::test]
    async fn archive_closes_idle_and_refuses_a_live_turn() {
        let mut owner = ManagementAgent::default();
        let (idle, _idle_rx) = idle_run("idle");
        let (busy, _busy_rx) = idle_run("busy");
        state(&busy.shared).phase = Phase::Running;
        owner.named.insert("idle".into(), idle);
        owner.named.insert("busy".into(), busy);
        owner.close_for_archive("idle").unwrap();
        assert_eq!(state(&owner.named["idle"].shared).phase, Phase::Stopping);
        assert!(owner.close_for_archive("busy").is_err());
        assert_eq!(state(&owner.named["busy"].shared).phase, Phase::Running);
        owner.close_for_archive("unknown").unwrap();
    }

    #[test]
    fn choices_are_kept_outside_the_agent_folder() {
        let root = tempfile::tempdir().unwrap();
        let conversation = root.path().join("management-agent-x");
        let path = choice_file(&conversation, "x").unwrap();
        let shared = root.path().join("bots").join("some-bot");
        assert_eq!(choice_file(&shared, "x").unwrap(), path);
        assert!(!path.starts_with(&conversation));
        assert!(read_choices(&path).is_empty());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, br#"{"model":"fast"}"#).unwrap();
        assert_eq!(read_choices(&path)["model"], "fast");
        std::fs::write(&path, b"broken").unwrap();
        assert!(read_choices(&path).is_empty());
    }

    #[tokio::test]
    async fn a_new_bot_chat_applies_its_model_and_thinking_level() {
        use crate::management_acp_transport::AcpWire;
        use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn read_rpc<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Value {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).await.unwrap() > 0);
            serde_json::from_str(&line).unwrap()
        }
        async fn write_rpc<W: AsyncWrite + Unpin>(writer: &mut W, message: Value) {
            writer
                .write_all(format!("{}\n", message).as_bytes())
                .await
                .unwrap();
        }
        fn options(model: &str, effort: &str) -> Value {
            json!([
                {"id":"model","name":"Model","category":"model","type":"select",
                    "currentValue":model,"options":[{"value":"m1","name":"One"},{"value":"m2","name":"Two"}]},
                {"id":"effort","name":"Thinking Level","category":"thought_level","type":"select",
                    "currentValue":effort,"options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}
            ])
        }

        let directory = tempfile::tempdir().unwrap();
        let store = alera_core::runtime::RuntimeStore::open_for_test(directory.path())
            .await
            .unwrap();
        let bot_id = uuid::Uuid::new_v4().to_string();
        let session_id = uuid::Uuid::new_v4().to_string();
        store
            .edit_management_bots(None, |all| {
                all.bots.push(alera_core::runtime::ManagementBot {
                    id: bot_id,
                    name: "Review Bot".into(),
                    session_ids: vec![session_id.clone()],
                    model: Some("m2".into()),
                    effort: Some("high".into()),
                    ..Default::default()
                });
                Ok(())
            })
            .await
            .unwrap();
        let persistence = SessionPersistence {
            store,
            id: session_id,
            gate: Arc::new(tokio::sync::Mutex::new(())),
            choices: Some(directory.path().join("choices.json")),
            folder: directory.path().to_owned(),
        };

        let (client, adapter) = duplex(65536);
        let (read, write) = split(client);
        let (adapter_read, mut adapter_write) = split(adapter);
        let mut adapter_read = BufReader::new(adapter_read);
        let mock = tokio::spawn(async move {
            let init = read_rpc(&mut adapter_read).await;
            write_rpc(
                &mut adapter_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let open = read_rpc(&mut adapter_read).await;
            assert_eq!(open["method"], "session/new");
            write_rpc(
                &mut adapter_write,
                json!({"jsonrpc":"2.0","id":open["id"],"result":{
                    "sessionId":"bot-native","configOptions":options("m1","low")
                }}),
            )
            .await;
            let model = read_rpc(&mut adapter_read).await;
            assert_eq!(model["method"], "session/set_config_option");
            assert_eq!(model["params"]["configId"], "model");
            assert_eq!(model["params"]["value"], "m2");
            write_rpc(
                &mut adapter_write,
                json!({"jsonrpc":"2.0","id":model["id"],"result":{
                    "configOptions":options("m2","low")
                }}),
            )
            .await;
            let effort = read_rpc(&mut adapter_read).await;
            assert_eq!(effort["method"], "session/set_config_option");
            assert_eq!(effort["params"]["configId"], "effort");
            assert_eq!(effort["params"]["value"], "high");
            write_rpc(
                &mut adapter_write,
                json!({"jsonrpc":"2.0","id":effort["id"],"result":{
                    "configOptions":options("m2","high")
                }}),
            )
            .await;
        });
        let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        session.open(directory.path(), &[], None).await.unwrap();
        restore_choices(&mut session, &persistence).await.unwrap();
        mock.await.unwrap();
        assert_eq!(session.config_options()[0].current_value, "m2");
        assert_eq!(session.config_options()[1].current_value, "high");
    }
}
