//! What happens between Send and the prompt appearing in the transcript.
//!
//! The composer empties at once. A message that certainly was not sent goes
//! back to its author; one with an unknown outcome also raises the warning
//! that blocks sending. Neither is ever sent again on its own.
use super::{
    chat_files::DraftFiles,
    chat_project::ChatProject,
    prompt_queue::{Prompt, PromptQueue, PromptRecall},
    text_reveal::TextReveal,
    tool_details::ToolDetails,
    transcript_rows::{turn_end, TranscriptRow},
    *,
};
use std::collections::HashSet;

const SEND_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SendStage {
    /// Waits for a verified, idle session state.
    Waiting,
    /// The Agent is starting for it.
    Starting,
    /// The Host has been asked; its answer is outstanding.
    Handing,
    /// Accepted, and about to show up in the transcript.
    Accepted,
}

pub(super) struct Outgoing {
    pub prompt: Prompt,
    pub stage: SendStage,
    since: Instant,
    /// The newest prompt already in the transcript, which is not this one.
    before: Option<String>,
}

/// Local state of one chat. Nothing here outlives the app.
#[derive(Default)]
pub(super) struct ChatState {
    pub outgoing: Option<Outgoing>,
    pub queue: PromptQueue,
    pub recall: PromptRecall,
    pub reveal: TextReveal,
    pub seen: chat_place::ChatSeen,
    pub rows: Vec<TranscriptRow>,
    /// Whether `rows` were made for a running turn.
    pub rows_live: bool,
    pub open_turns: HashSet<String>,
    pub full_prompts: HashSet<String>,
    pub open_thoughts: HashSet<String>,
    /// Row and key of every message a person wrote.
    pub prompt_rows: Vec<(usize, String)>,
    pub files: DraftFiles,
    /// What the message being written is about.
    pub project: Option<ChatProject>,
    pub details: ToolDetails,
    /// Opened files of the change cards, with the calls that touched them.
    pub open_changes: HashMap<String, Vec<String>>,
    /// Cards that show more than their first files.
    pub all_changes: HashSet<String>,
    /// Workers whose whole report is shown.
    pub open_reports: HashSet<String>,
    /// Finished actions that show what was asked for.
    pub open_actions: HashSet<String>,
    pub tasks_open: bool,
    pub queue_folded: bool,
    /// Permission requests whose whole review is shown.
    pub open_reviews: HashSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubmitRoute {
    Send,
    Queue,
}

pub(super) fn turn_active(phase: &str) -> bool {
    matches!(phase, "running" | "queued" | "cancelling")
}

fn last_prompt_key(messages: &[ManagementMessage]) -> Option<&String> {
    let prompt = messages.iter().rev().find(|m| m.kind == "You")?;
    Some(&prompt.key)
}

/// How the newest turn ended, or None while the transcript shows no end.
pub(super) fn last_turn_end(messages: &[ManagementMessage]) -> Option<&str> {
    messages
        .iter()
        .rev()
        .take_while(|message| !message.starts_turn())
        .find_map(turn_end)
}

impl NativeManagementPanel {
    /// Whether a message written now is sent, queued, or has to wait.
    pub(super) fn submit_route(&self, cx: &Context<Self>) -> Option<SubmitRoute> {
        let id = self.selected.as_ref()?;
        let local = self.local.get(id)?;
        let record = &self.view["record"];
        let draft = local.draft.read(cx);
        let text = draft.query();
        if !self.open
            || !(self.mode == Mode::Chat || self.spreads())
            || record["id"].as_str() != Some(id.as_str())
            || record["archived"] == true
            || local.unknown_prompt
            || draft.composing()
            || local.chat.files.uploading()
            || text.trim().is_empty() && local.chat.files.ready.is_empty()
            || text.len() > 65536
        {
            return None;
        }
        let queue = &local.chat.queue;
        if turn_active(self.phase())
            || local.chat.outgoing.is_some()
            || !queue.is_empty() && !queue.paused
        {
            return (!queue.is_full()).then_some(SubmitRoute::Queue);
        }
        // A request of our own, such as warming the Agent up, only delays it.
        let reachable = self.fresh || self.busy;
        (reachable
            && self.view["live"]["configChangePending"] != true
            && (matches!(self.phase(), "ready" | "starting") || self.startable()))
        .then_some(SubmitRoute::Send)
    }

    pub(super) fn submit_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(route) = self.submit_route(cx) else {
            return;
        };
        let id = self.selected.clone().unwrap();
        let draft = self.local[&id].draft.clone();
        if !draft.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            return;
        }
        let words = draft.read(cx).query().to_owned();
        // Only a running Agent is known to keep what it was sent.
        let key = self
            .view_scope()
            .filter(|_| matches!(self.phase(), "ready" | "queued" | "running"))
            .map(|scope| alera_gpui_desktop::editor_assist::conversation_sent_key(&id, &scope.generation));
        let text = self.with_shown_editor(&words, key.as_deref(), 65536, cx);
        draft.update(cx, |input, cx| input.set_query("", cx));
        let chat = &mut self.local.get_mut(&id).unwrap().chat;
        chat.recall = PromptRecall::default();
        let files = std::mem::take(&mut chat.files.ready);
        let project = chat.project.take();
        let prompt = Prompt { text, files, project };
        match route {
            SubmitRoute::Queue => {
                chat.queue.push(prompt);
                self.hand_over(cx);
            }
            SubmitRoute::Send => self.begin_send(prompt, cx),
        }
        cx.notify();
    }

    pub(super) fn begin_send(&mut self, prompt: Prompt, cx: &mut Context<Self>) {
        let before = last_prompt_key(&self.messages).cloned();
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        local.chat.outgoing = Some(Outgoing {
            prompt,
            stage: SendStage::Waiting,
            since: Instant::now(),
            before,
        });
        self.follow = true;
        self.dispatch_outgoing(cx);
        cx.notify();
    }

    fn set_stage(&mut self, id: &str, stage: SendStage) {
        if let Some(outgoing) = self
            .local
            .get_mut(id)
            .and_then(|local| local.chat.outgoing.as_mut())
        {
            outgoing.stage = stage;
        }
    }

    fn dispatch_outgoing(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let waiting = self
            .selected_chat()
            .and_then(|chat| chat.outgoing.as_ref())
            .is_some_and(|outgoing| outgoing.stage == SendStage::Waiting);
        if !waiting || self.busy || !self.fresh {
            return;
        }
        let phase = self.phase().to_owned();
        if phase == "ready" {
            if let Some(scope) = self.scope() {
                self.send_prompt(scope, cx);
            }
        } else if phase == "starting" {
            if let Some(scope) = self.scope() {
                self.set_stage(&id, SendStage::Starting);
                self.pending_send = Some(PendingSend {
                    session: id,
                    generation: scope.generation,
                    started: Instant::now(),
                });
            }
        } else if turn_active(&phase) {
            // Another client began a turn first.
            let chat = &mut self.local.get_mut(&id).unwrap().chat;
            if let Some(outgoing) = chat.outgoing.take() {
                let paused = chat.queue.paused;
                chat.queue.restore(outgoing.prompt);
                chat.queue.paused = paused;
            }
        } else if self.can_start() {
            self.start_for_outgoing(id, cx);
        } else {
            self.cancel_outgoing(&id, cx);
            self.error = Some("Agent did not become ready; draft retained.".into());
        }
    }

    fn start_for_outgoing(&mut self, id: String, cx: &mut Context<Self>) {
        self.set_stage(&id, SendStage::Starting);
        let epoch = self.epoch.wrapping_add(1);
        self.request(
            "startSession",
            json!({"managementSessionId":id}),
            move |panel, result, cx| {
                let current = panel.open
                    && panel.epoch == epoch
                    && panel.selected.as_deref() == Some(id.as_str());
                // Cancelled while the Agent was starting.
                let wanted = panel.local.get(&id).is_some_and(|local| {
                    local
                        .chat
                        .outgoing
                        .as_ref()
                        .is_some_and(|outgoing| outgoing.stage == SendStage::Starting)
                });
                if !wanted {
                    return;
                }
                let generation = result.as_ref().ok().and_then(|status| {
                    let generation = status["generation"].as_str()?;
                    (status["managementSessionId"].as_str() == Some(id.as_str())
                        && uuid::Uuid::parse_str(generation)
                            .is_ok_and(|u| u.to_string() == generation))
                    .then(|| generation.to_owned())
                });
                match generation {
                    Some(generation) if current => {
                        panel.pending_send = Some(PendingSend {
                            session: id,
                            generation,
                            started: Instant::now(),
                        });
                    }
                    _ => {
                        panel.cancel_outgoing(&id, cx);
                        if result.is_ok() && current {
                            panel.error =
                                Some("Agent startup identity changed; draft retained.".into());
                        }
                    }
                }
            },
            cx,
        );
    }

    fn maybe_send_pending(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_send.take() else {
            return;
        };
        let valid = self.open
            && self.selected.as_deref() == Some(pending.session.as_str())
            && self
                .scope()
                .is_some_and(|s| s.generation == pending.generation)
            && self.view["record"]["archived"] != true
            && self.local.get(&pending.session).is_some_and(|local| {
                !local.unknown_prompt
                    && local
                        .chat
                        .outgoing
                        .as_ref()
                        .is_some_and(|outgoing| outgoing.stage == SendStage::Starting)
            });
        if !valid || pending.started.elapsed() >= SEND_TIMEOUT {
            self.cancel_outgoing(&pending.session, cx);
            self.error = Some("Automatic send cancelled; draft retained.".into());
            return;
        }
        match self.phase() {
            "ready" => {
                // Kept until the settings change it raced with is confirmed.
                if self.view["live"]["configChangePending"] == true {
                    self.pending_send = Some(pending);
                    return;
                }
                self.send_prompt(
                    ManagementScope {
                        session_id: pending.session,
                        generation: pending.generation,
                    },
                    cx,
                );
            }
            "starting" => self.pending_send = Some(pending),
            _ => {
                self.cancel_outgoing(&pending.session, cx);
                self.error = Some("Agent did not become ready; draft retained.".into());
            }
        }
    }

    fn send_prompt(&mut self, scope: ManagementScope, cx: &mut Context<Self>) {
        if self.busy
            || self.scope().as_ref() != Some(&scope)
            || self.phase() != "ready"
            || self.view["live"]["configChangePending"] == true
        {
            return;
        }
        let Some(local) = self.local.get(&scope.session_id) else {
            return;
        };
        let Some(outgoing) = local.chat.outgoing.as_ref() else {
            return;
        };
        if local.unknown_prompt
            || matches!(outgoing.stage, SendStage::Handing | SendStage::Accepted)
        {
            return;
        }
        let payload = scope.payload(outgoing.prompt.request());
        let id = scope.session_id;
        self.set_stage(&id, SendStage::Handing);
        self.request(
            "prompt",
            payload,
            move |panel, result, cx| {
                if result.as_ref().is_ok_and(|r| r["accepted"] == true) {
                    panel.set_stage(&id, SendStage::Accepted);
                } else if let Some(local) = panel.local.get_mut(&id) {
                    local.unknown_prompt = true;
                    if let Some(outgoing) = local.chat.outgoing.take() {
                        panel.return_prompt(&id, outgoing.prompt, cx);
                    }
                }
            },
            cx,
        );
    }

    /// Takes back a message the Host was not asked to deliver yet.
    pub(super) fn cancel_outgoing(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.pending_send.as_ref().is_some_and(|p| p.session == id) {
            self.pending_send = None;
        }
        let Some(local) = self.local.get_mut(id) else {
            return;
        };
        let unsent = local
            .chat
            .outgoing
            .take_if(|out| matches!(out.stage, SendStage::Waiting | SendStage::Starting));
        if let Some(outgoing) = unsent {
            self.return_prompt(id, outgoing.prompt, cx);
        }
    }

    pub(super) fn cancel_selected_outgoing(&mut self, cx: &mut Context<Self>) {
        self.pending_send = None;
        if let Some(id) = self.selected.clone() {
            self.cancel_outgoing(&id, cx);
        }
    }

    /// Never overwrites something written in the meantime.
    fn return_prompt(&mut self, id: &str, prompt: Prompt, cx: &mut Context<Self>) {
        self.forget_sent_editor(id);
        let Some(local) = self.local.get_mut(id) else {
            return;
        };
        local.chat.queue.pause();
        let input = local.draft.read(cx);
        if input.query().is_empty() && !input.composing() && local.chat.files.is_empty() {
            // Restoring is not writing, so it does not start the Agent again.
            self.warm_started = Some(id.to_owned());
            local.fill_draft(prompt, cx);
        } else {
            local.chat.queue.restore(prompt);
        }
        cx.notify();
    }

    pub(super) fn expire_outgoing(&mut self, cx: &mut Context<Self>) {
        let waiting = |outgoing: &Outgoing| {
            outgoing.stage == SendStage::Waiting && outgoing.since.elapsed() >= SEND_TIMEOUT
        };
        if self
            .pending_send
            .as_ref()
            .is_some_and(|pending| pending.started.elapsed() >= SEND_TIMEOUT)
            || self
                .selected_chat()
                .and_then(|chat| chat.outgoing.as_ref())
                .is_some_and(waiting)
        {
            self.cancel_selected_outgoing(cx);
            self.error = Some("Automatic send timed out; draft retained.".into());
            cx.notify();
        }
    }

    /// Runs after each verified poll. `complete` says the transcript has caught
    /// up with the reported state.
    pub(super) fn advance_sending(&mut self, complete: bool, cx: &mut Context<Self>) {
        let newest = last_prompt_key(&self.messages).cloned();
        let active = turn_active(self.phase());
        if let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) {
            local.chat.outgoing.take_if(|out| {
                out.stage == SendStage::Accepted && (out.before != newest || complete && !active)
            });
        }
        self.maybe_send_pending(cx);
        self.dispatch_outgoing(cx);
        if complete {
            self.send_next_queued(cx);
        }
    }

    /// Stops the turn, or takes back a message that still waits for its Agent.
    pub(super) fn stop_turn(&mut self, cx: &mut Context<Self>) {
        let turn = field(&self.view["live"], "turnId");
        match self.scope() {
            Some(scope) if turn_active(self.phase()) && !turn.is_empty() => {
                self.scoped(scope, "cancel", json!({"turnId":turn}), cx);
            }
            _ => self.cancel_selected_outgoing(cx),
        }
        cx.notify();
    }

    /// Stop replaces Send while something runs that can be stopped.
    pub(super) fn stoppable(&self) -> bool {
        if matches!(self.phase(), "running" | "queued") {
            return self.fresh && !self.busy;
        }
        self.selected_chat()
            .and_then(|chat| chat.outgoing.as_ref())
            .is_some_and(|out| matches!(out.stage, SendStage::Waiting | SendStage::Starting))
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_reads_only_the_newest_turn_end() {
    let row = |kind, text: &str| ManagementMessage {
        key: text.into(),
        kind,
        text: text.into(),
        ..Default::default()
    };
    let mut messages = vec![
        row("You", "a"),
        row("Status", "Turn: end_turn"),
        row("Status", "Management action: applied"),
    ];
    assert_eq!(last_turn_end(&messages), Some("end_turn"));
    messages.push(row("You", "b"));
    assert_eq!(last_turn_end(&messages), None);
    messages.push(row("Status", "Prompt rejected"));
    assert_eq!(last_turn_end(&messages), Some("rejected"));
    assert_eq!(last_prompt_key(&messages).map(String::as_str), Some("b"));
}
