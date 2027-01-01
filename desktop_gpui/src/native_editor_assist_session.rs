//! The requests of one worktree. Each runs on a thread of its own, which talks
//! to the Host, and tells this state what it sees.
use super::*;
use alera_gpui_desktop::editor_assist::edit_ask;
use alera_gpui_desktop::editor_assist_queue::{AssistOutcome, AssistQueue};
use alera_gpui_desktop::editor_assist_run::{
    run_assist, start_over, AssistChoice, AssistFailure, AssistJob, AssistLive, AssistProgress,
};

pub(super) struct AssistRequest {
    pub(super) tab_id: String,
    pub(super) instance: u64,
    pub(super) words: String,
    pub(super) context: Option<EditorChatContext>,
    /// Names the block of the change, when the context has a place for it.
    pub(super) edit_id: Option<String>,
    /// A model chosen in the box, for this request only.
    pub(super) model: Option<String>,
    pub(super) restore_draft: Box<dyn FnOnce(&mut App)>,
}

pub(super) struct Running {
    pub(super) tab_id: String,
    pub(super) instance: u64,
    pub(super) cancelled: Arc<AtomicBool>,
}

enum Event {
    Progress(AssistProgress),
    Done(Result<String, AssistFailure>),
}

/// The requests of one worktree, one at a time.
pub(crate) struct AssistSession {
    pub(super) workspace_id: String,
    pub(super) title: String,
    pub(super) relay: ManagementRelay,
    pub(super) bridge: RuntimeCliBridge,
    pub(super) memory: Arc<AssistMemory>,
    pub(super) queue: AssistQueue<AssistRequest>,
    pub(super) running: Option<Running>,
    pub(crate) live: AssistLive,
    /// Requests answered here, so one is never sent twice.
    pub(crate) answered: HashSet<String>,
    pub(crate) conversation: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) missing_model: Option<String>,
    pub(crate) models: Vec<(String, String)>,
    pub(crate) model: Option<String>,
    /// Earlier requests, newest last.
    pub(crate) asked: Vec<String>,
    pub(crate) since: Instant,
}

impl AssistSession {
    pub(crate) fn busy(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| !running.cancelled.load(Ordering::SeqCst))
    }

    /// The request of the Agent that waits for an answer.
    pub(crate) fn open_permission(&self) -> Option<&serde_json::Value> {
        self.live.permissions.iter().find(|one| {
            let key = one["key"].as_str().unwrap_or_default();
            !self.answered.contains(key)
        })
    }

    pub(crate) fn answer_permission(
        &mut self,
        key: String,
        option: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(conversation), Some(turn)) = (self.conversation.clone(), &self.live.turn) else {
            return;
        };
        if !self.answered.insert(key.clone()) {
            return;
        }
        let payload = serde_json::json!({"managementSessionId":conversation,
            "generation":self.live.generation,"turnId":turn,"permissionKey":key,
            "optionId":option});
        let relay = self.relay.clone();
        cx.notify();
        cx.spawn(async move |session, cx| {
            let waiting = key.clone();
            let failed = cx
                .background_spawn(async move {
                    let error = relay.request("permission", payload).err()?;
                    // Refused because the chat answered it first is no failure.
                    let status = relay.request(
                        "sessionStatus",
                        serde_json::json!({"managementSessionId":conversation}),
                    );
                    let still = status.map_or(true, |status| {
                        status["live"]["permissions"].as_array().is_some_and(|all| {
                            all.iter().any(|one| {
                                one["key"] == waiting.as_str() && one["submitted"] != true
                            })
                        })
                    });
                    still.then_some(error)
                })
                .await;
            if let Some(error) = failed {
                let _ = session.update(cx, |session, cx| {
                    session.answered.remove(&key);
                    session.error = Some(error.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn tab_waits(&self, tab_id: &str) -> bool {
        self.queue.waiting().any(|request| request.tab_id == tab_id)
    }

    /// Whether the running request is the one of `tab_id`.
    pub(crate) fn runs_for(&self, tab_id: &str) -> bool {
        self.busy()
            && self
                .running
                .as_ref()
                .is_some_and(|running| running.tab_id == tab_id)
    }

    pub(crate) fn waiting_words(&self) -> Vec<String> {
        self.queue
            .waiting()
            .map(|request| request.words.clone())
            .collect()
    }

    pub(crate) fn cancel_waiting(&mut self, index: usize, cx: &mut Context<Self>) {
        self.queue.remove(index);
        cx.notify();
    }

    /// Stops the running request. The next one begins when that one has ended.
    pub(crate) fn cancel_current(&mut self, cx: &mut Context<Self>) {
        if let Some(running) = &self.running {
            running.cancelled.store(true, Ordering::SeqCst);
        }
        self.live.permissions.clear();
        cx.notify();
    }

    /// Cancels first: the Host does not archive a conversation that works.
    pub(crate) fn clear_and_start_over(&mut self, cx: &mut Context<Self>) {
        self.cancel_current(cx);
        self.error = None;
        if self.queue.clear() {
            self.archive(cx);
        }
    }

    fn archive(&mut self, cx: &mut Context<Self>) {
        let (relay, workspace) = (self.relay.clone(), self.workspace_id.clone());
        cx.spawn(async move |session, cx| {
            let result = cx
                .background_spawn(async move {
                    start_over(
                        &|method, payload| relay.request(method, payload),
                        &workspace,
                    )
                })
                .await;
            let _ = session.update(cx, |session, cx| {
                match result {
                    Ok(()) => {
                        session.conversation = None;
                        session.missing_model = None;
                        session.model = None;
                        session.models.clear();
                    }
                    Err(error) => session.error = Some(error.to_string()),
                }
                session.queue.cleared();
                session.start_next(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn ask(&mut self, request: AssistRequest, cx: &mut Context<Self>) {
        self.asked.retain(|words| *words != request.words);
        self.asked.push(request.words.clone());
        let tab_id = request.tab_id.clone();
        self.queue.push(&tab_id, request);
        self.start_next(cx);
        cx.notify();
    }

    fn start_next(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.queue.start() else {
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        self.running = Some(Running {
            tab_id: request.tab_id.clone(),
            instance: request.instance,
            cancelled: cancelled.clone(),
        });
        (self.error, self.missing_model) = (None, None);
        self.live = AssistLive::default();
        self.answered.clear();
        self.since = Instant::now();
        let (events, received) = async_channel::unbounded();
        let (relay, bridge, memory) =
            (self.relay.clone(), self.bridge.clone(), self.memory.clone());
        let (workspace_id, title) = (self.workspace_id.clone(), self.title.clone());
        let mut restore_draft = Some(request.restore_draft);
        std::thread::spawn(move || {
            let (choice, instructions) = configured_choice(&bridge, request.model);
            let mut context = request.context;
            if let (Some(context), Some(edit_id)) = (&mut context, &request.edit_id) {
                context.ask = edit_ask(edit_id, instructions.trim());
            }
            let job = AssistJob {
                workspace_id,
                title,
                words: request.words,
                context,
                choice,
            };
            let result = run_assist(
                &|method, payload| relay.request(method, payload),
                job,
                &memory,
                &cancelled,
                &|progress| {
                    let _ = events.send_blocking(Event::Progress(progress));
                },
            );
            let _ = events.send_blocking(Event::Done(result));
        });
        let tab_id = request.tab_id;
        cx.spawn(async move |session, cx| {
            while let Ok(event) = received.recv().await {
                let done = matches!(event, Event::Done(_));
                if session
                    .update(cx, |session, cx| {
                        session.take(event, &tab_id, &mut restore_draft, cx)
                    })
                    .is_err()
                    || done
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn take(
        &mut self,
        event: Event,
        tab_id: &str,
        restore_draft: &mut Option<Box<dyn FnOnce(&mut App)>>,
        cx: &mut Context<Self>,
    ) {
        let cancelled = self
            .running
            .as_ref()
            .is_some_and(|running| running.cancelled.load(Ordering::SeqCst));
        match event {
            Event::Progress(_) if cancelled => return,
            Event::Progress(AssistProgress::Conversation(id)) => self.conversation = Some(id),
            Event::Progress(AssistProgress::Live(live)) => self.live = live,
            Event::Progress(AssistProgress::Models {
                offered,
                current,
                missing,
            }) => {
                self.models = offered;
                self.model = Some(current);
                self.missing_model = missing;
            }
            Event::Done(result) => {
                let outcome = match result {
                    Ok(reply) if !cancelled => AssistOutcome::Reply(reply),
                    Err(AssistFailure::MissingManagementAgent) if !cancelled => {
                        if let Some(restore) = restore_draft.take() {
                            restore(cx);
                        }
                        AssistOutcome::Failed("Choose a management Agent.".into())
                    }
                    // Also when stopping the turn failed. What waits goes on.
                    Err(AssistFailure::Said(error)) => AssistOutcome::Failed(error),
                    _ => AssistOutcome::Stopped,
                };
                self.running = None;
                self.live.permissions.clear();
                if self.queue.finish(tab_id, outcome) {
                    self.archive(cx);
                } else {
                    self.start_next(cx);
                }
            }
        }
        cx.notify();
    }
}

/// The Editor Assistant row of AI Assist, otherwise what AI Assist uses for
/// everything. Without settings the Host's default Agent is used.
fn configured_choice(bridge: &RuntimeCliBridge, once: Option<String>) -> (AssistChoice, String) {
    use alera_core::native_ai_assist_contract::NativeAiAssistOperation::EditorAssist;
    let Ok(snapshot) = bridge.ai_assist_settings() else {
        let choice = AssistChoice {
            once: once.is_some(),
            model: once,
            ..Default::default()
        };
        return (choice, String::new());
    };
    let row = snapshot.operations.get(&EditorAssist);
    let agent = snapshot.effective_operation_agent(EditorAssist).to_owned();
    let model = once
        .clone()
        .or_else(|| {
            snapshot
                .effective_operation_model(EditorAssist)
                .map(str::to_owned)
        })
        .filter(|model| !model.is_empty());
    let thinking = model.as_ref().and_then(|model| {
        row.and_then(|row| row.thinking_by_model.get(model))
            .filter(|level| !level.trim().is_empty())
            .or_else(|| snapshot.selected_thinking_by_model.get(model))
            .cloned()
    });
    let choice = AssistChoice {
        provider: Some(agent).filter(|agent| EditorAssist.allows_agent(agent)),
        model,
        thinking,
        once: once.is_some(),
    };
    (
        choice,
        row.map(|row| row.instructions.clone()).unwrap_or_default(),
    )
}
