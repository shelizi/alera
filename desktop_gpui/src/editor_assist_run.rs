//! One request of the editor assistant, from finding its conversation to the
//! answer. It blocks while it waits for the Host, so it runs on a thread of its
//! own.
use crate::editor_assist::{conversation_id, conversation_sent_key};
use crate::editor_assist_hunks::EditProposal;
use crate::editor_chat_context::EditorChatContext;
use crate::editor_sent::SentText;
use crate::management_center::{ManagementCache, ManagementMessage};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(400);
/// Polls without any more of the turn being saved, about 16 seconds.
const SAVE_STALL_POLLS: u32 = 40;
const NOT_SAVED: &str = "Some live history has not been saved.";
const TOO_MANY: &str = "Too many archived editor assistant conversations.";

pub type Relay<'a> = dyn Fn(&str, Value) -> std::io::Result<Value> + 'a;

/// Which Agent, model and thinking level a request should use.
#[derive(Clone, Debug, Default)]
pub struct AssistChoice {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    /// The model is for one request, after which the earlier one comes back.
    pub once: bool,
}

pub struct AssistJob {
    pub workspace_id: String,
    /// For a conversation that has to be made, in the language of the app.
    pub title: String,
    pub words: String,
    /// What the editor showed when the request was made, with what is asked.
    pub context: Option<EditorChatContext>,
    /// The text of the file when the request was made.
    pub file: Option<String>,
    pub choice: AssistChoice,
}

/// What the requests of one worktree share.
#[derive(Default)]
pub struct AssistMemory {
    /// The option and model to give back after a request that borrowed it.
    borrowed: Mutex<Option<(String, String)>>,
    sent: Arc<SentText>,
    /// Held while the conversation is opened, so a request waits for a box
    /// that already opens it.
    opening: Mutex<()>,
    requests: AtomicU64,
}

impl AssistMemory {
    /// Shares what was sent with the chat.
    pub fn app() -> Self {
        Self {
            borrowed: Default::default(),
            sent: SentText::app(),
            opening: Default::default(),
            requests: Default::default(),
        }
    }
}

/// What the Agent said, and the change it proposed.
#[derive(Debug)]
pub struct AssistAnswer {
    pub reply: String,
    pub proposal: Option<EditProposal>,
    /// Why there is no change although one was meant.
    pub problem: Option<String>,
}

pub enum AssistProgress {
    Conversation(String),
    Models {
        offered: Vec<(String, String)>,
        current: String,
        missing: Option<String>,
        /// Those of `offered` that cost nothing.
        free: Vec<String>,
    },
}

pub enum AssistFailure {
    Cancelled,
    MissingManagementAgent,
    /// An English source string of the app, or what the Host said.
    Said(String),
}

impl From<std::io::Error> for AssistFailure {
    fn from(error: std::io::Error) -> Self {
        Self::Said(error.to_string())
    }
}

struct Run<'a> {
    relay: &'a Relay<'a>,
    memory: &'a AssistMemory,
    cancelled: &'a AtomicBool,
    report: &'a dyn Fn(AssistProgress),
}

impl Run<'_> {
    fn call(&self, method: &str, payload: Value) -> Result<Value, AssistFailure> {
        Ok((self.relay)(method, payload)?)
    }

    fn check(&self) -> Result<(), AssistFailure> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(AssistFailure::Cancelled);
        }
        Ok(())
    }

    fn status(&self, id: &str) -> Result<Value, AssistFailure> {
        self.call("sessionStatus", json!({"managementSessionId":id}))
    }

    /// Waits while the conversation is in one of `during`.
    fn wait(&self, id: &str, during: &[&str]) -> Result<Value, AssistFailure> {
        loop {
            let live = self.status(id)?["live"].clone();
            self.check()?;
            if !during.contains(&live["phase"].as_str().unwrap_or_default()) {
                return Ok(live);
            }
            std::thread::sleep(POLL);
        }
    }

    /// The Host saves a turn shortly after it ended, and refuses to be asked
    /// to while the conversation lives. `ended` is the status that showed the
    /// end, so its latest event is the last one of the answer.
    fn wait_until_saved(&self, id: &str, ended: Value) -> Result<(), AssistFailure> {
        let latest = ended["latestCursor"].as_u64().unwrap_or(0);
        let generation = ended["generation"].clone();
        let mut live = ended;
        let (mut best, mut stalled) = (0, 0);
        loop {
            let saved = live["historySavedThroughCursor"].as_u64().unwrap_or(0);
            // A new run only starts after the earlier one was saved.
            if saved >= latest || live["generation"] != generation {
                return Ok(());
            }
            if saved > best {
                (best, stalled) = (saved, 0);
            } else if stalled >= SAVE_STALL_POLLS {
                return Err(AssistFailure::Said(NOT_SAVED.into()));
            }
            stalled += 1;
            std::thread::sleep(POLL);
            live = self.status(id)?["live"].clone();
            self.check()?;
        }
    }

    /// The saved answer to `text`, reading back until the request is found.
    fn answer(&self, id: &str, text: &str) -> Result<String, AssistFailure> {
        let mut cache = ManagementCache::default();
        let mut before = None;
        loop {
            let mut payload = json!({"managementSessionId":id,"limit":128});
            if let Some(before) = before {
                payload["beforeSequence"] = json!(before);
            }
            let page = self.call("sessionHistory", payload)?;
            cache.append_tail(id, &page, before)?;
            self.check()?;
            let messages = cache.messages();
            before = cache.before();
            if asked_at(text, &messages).is_some()
                || !cache.has_older
                || cache.local_limit
                || before.is_none()
            {
                return Ok(answer_to(text, &messages));
            }
        }
    }

    fn give_back(&self, id: &str, generation: &str) {
        let Ok(mut borrowed) = self.memory.borrowed.lock() else {
            return;
        };
        let Some((option, model)) = borrowed.clone() else {
            return;
        };
        let payload = json!({"managementSessionId":id,"generation":generation,"configId":option,"value":model});
        // Refused while a turn runs. The next request gives it back.
        if (self.relay)("setConfigOption", payload).is_ok() {
            *borrowed = None;
        }
    }

    fn choose(
        &self,
        id: &str,
        generation: &str,
        live: &Value,
        choice: &AssistChoice,
    ) -> Result<(), AssistFailure> {
        for option in live["configOptions"].as_array().into_iter().flatten() {
            let is_model = option["category"] == "model" || option["id"] == "model";
            if !is_model && option["category"] != "thought_level" {
                continue;
            }
            let Some(option_id) = option["id"].as_str() else {
                continue;
            };
            let offered: Vec<(String, String)> = option["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|one| {
                    let value = one["value"].as_str()?;
                    Some((
                        value.to_owned(),
                        one["name"].as_str().unwrap_or(value).to_owned(),
                    ))
                })
                .collect();
            let mut current = option["currentValue"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let mut wanted = if is_model {
                choice.model.clone()
            } else {
                choice.thinking.clone()
            };
            // A model that was borrowed and could not be given back yet.
            if is_model {
                if let Ok(mut borrowed) = self.memory.borrowed.lock() {
                    if let Some((_, model)) = borrowed.clone() {
                        wanted = wanted.or(Some(model));
                        if !choice.once {
                            *borrowed = None;
                        }
                    }
                }
            }
            let mut missing = None;
            if let Some(wanted) = wanted.filter(|wanted| *wanted != current) {
                if offered.iter().any(|(value, _)| *value == wanted) {
                    if is_model && choice.once {
                        if let Ok(mut borrowed) = self.memory.borrowed.lock() {
                            borrowed.get_or_insert((option_id.to_owned(), current.clone()));
                        }
                    }
                    self.call(
                        "setConfigOption",
                        json!({"managementSessionId":id,"generation":generation,"configId":option_id,"value":wanted}),
                    )?;
                    current = wanted;
                } else if is_model {
                    missing = Some(wanted);
                }
            }
            if is_model {
                (self.report)(AssistProgress::Models {
                    offered,
                    current,
                    missing,
                    free: Vec::new(),
                });
            }
        }
        Ok(())
    }

    /// Gets the editor assistant conversation ready to be asked.
    fn open(
        &self,
        workspace_id: &str,
        title: &str,
        file: Option<&str>,
        choice: &AssistChoice,
    ) -> Result<Opened, AssistFailure> {
        let wanted = match &choice.provider {
            Some(provider) => {
                let rows = self.call("providers", json!({}))?;
                let available = rows["items"].as_array().is_some_and(|rows| {
                    rows.iter()
                        .any(|row| row["provider"] == provider.as_str() && row["available"] == true)
                });
                available.then(|| provider.clone())
            }
            None => None,
        };
        let (id, record) = find(self.relay, workspace_id)?;
        self.check()?;
        if record.is_none() {
            let answer = self.call("preferences", json!({}))?;
            let preferences = if answer["preferences"].is_object() {
                &answer["preferences"]
            } else {
                &answer
            };
            let provider = wanted
                .clone()
                .or_else(|| preferences["defaultProvider"].as_str().map(str::to_owned))
                .ok_or(AssistFailure::MissingManagementAgent)?;
            self.check()?;
            self.call(
                "createSession",
                json!({"managementSessionId":id,"provider":provider,"title":title,
                    // Its only way to propose a change.
                    "mcpEnabled":true}),
            )?;
        }
        self.check()?;
        (self.report)(AssistProgress::Conversation(id.clone()));
        // A turn that was started in the chat comes first.
        self.wait(
            &id,
            &["starting", "stopping", "queued", "running", "cancelling"],
        )?;
        if let (Some(record), Some(wanted)) = (&record, &wanted) {
            if record["provider"] != wanted.as_str() {
                // The history stays, and nothing is lost when the change fails.
                let record = self.status(&id)?["record"].clone();
                self.check()?;
                self.call(
                    "switchAgent",
                    json!({"managementSessionId":id,"expectedRevision":record["revision"],"provider":wanted}),
                )?;
                self.wait(&id, &["stopping"])?;
            }
        }
        // Refused by a Host or an Agent that cannot limit it, and then nothing
        // is asked. It also stops a program that was started with more.
        let mut request = json!({"managementSessionId":id,"workspaceId":workspace_id});
        if let Some(file) = file {
            request["file"] = json!(file);
        }
        // Devin takes its model when its program starts. A model configured
        // for another Agent is not one of its own.
        let agent = wanted.as_deref().or_else(|| {
            record
                .as_ref()
                .and_then(|record| record["provider"].as_str())
        });
        let own = choice.once || choice.provider.as_deref() == Some("devin");
        if let Some(model) = choice
            .model
            .as_deref()
            .filter(|_| own && agent == Some("devin"))
        {
            request["model"] = json!(model);
        }
        let limited = self.call("editorAssistant", request)?;
        // The Host knows which Agent it is when the configured one is not used.
        let devin = limited["model"].as_str();
        if let Some(current) = devin {
            let models = limited["models"].as_array().into_iter().flatten();
            let (mut offered, mut free) = (Vec::new(), Vec::new());
            for one in models {
                let Some(value) = one["value"].as_str() else {
                    continue;
                };
                let name = one["name"].as_str().unwrap_or(value);
                offered.push((value.to_owned(), name.to_owned()));
                if one["free"] == true {
                    free.push(value.to_owned());
                }
            }
            (self.report)(AssistProgress::Models {
                offered,
                current: current.to_owned(),
                missing: None,
                free,
            });
        }
        let mut live = self.wait(&id, &["stopping"])?;
        if live["phase"] != "ready" {
            self.call("startSession", json!({"managementSessionId":id}))?;
            live = self.wait(&id, &["starting", "stopping", "queued", "running"])?;
        }
        let generation = live["generation"].as_str().map(str::to_owned);
        let Some(generation) = generation.filter(|_| live["phase"] == "ready") else {
            return Err(AssistFailure::Said(
                live["error"]
                    .as_str()
                    .unwrap_or("Management Agent did not become ready")
                    .to_owned(),
            ));
        };
        Ok(Opened {
            id,
            generation,
            live,
            devin: devin.is_some(),
        })
    }

    fn send(&self, mut job: AssistJob) -> Result<AssistAnswer, AssistFailure> {
        self.memory.requests.fetch_add(1, Ordering::SeqCst);
        let opened = {
            let _opening = self.memory.opening.lock();
            self.open(
                &job.workspace_id,
                &job.title,
                job.file.as_deref(),
                &job.choice,
            )?
        };
        let Opened {
            id,
            generation,
            live,
            devin,
        } = opened;
        // Devin cannot read the file. The text of one that looks like a secret
        // only goes when the context already carries it.
        if devin {
            if let (Some(context), Some(file)) = (&mut job.context, &job.file) {
                if !context.secret_file && context.content.is_empty() {
                    context.content = file.clone();
                    context.content_state = "full".to_owned();
                }
            }
        }
        let result = self.turn(&id, &generation, &live, devin, job);
        // On every way out, a failed cancel too.
        self.give_back(&id, &generation);
        result
    }

    fn turn(
        &self,
        id: &str,
        generation: &str,
        live: &Value,
        devin: bool,
        job: AssistJob,
    ) -> Result<AssistAnswer, AssistFailure> {
        self.choose(id, generation, live, &job.choice)?;
        self.check()?;

        let key = conversation_sent_key(id, generation);
        let text = self.compose(&job.words, job.context, &key);
        let turn = match self.call(
            "prompt",
            json!({"managementSessionId":id,"generation":generation,"text":text}),
        ) {
            Ok(sent) => sent["turnId"].as_str().map(str::to_owned),
            Err(error) => {
                self.memory.sent.forget(&key);
                return Err(error);
            }
        };
        let ended = match self.wait(id, &["queued", "running", "cancelling"]) {
            Ok(live) => live,
            Err(AssistFailure::Cancelled) => {
                // Only the turn that this request started is ended.
                self.memory.sent.forget(&key);
                if let Some(turn) = turn {
                    let stopped = self.call(
                        "cancel",
                        json!({"managementSessionId":id,"generation":generation,"turnId":turn}),
                    );
                    // Also after a failed cancel: a turn that ends by itself
                    // lets the borrowed model be given back.
                    for _ in 0..25 {
                        let Ok(status) = self.status(id) else {
                            break;
                        };
                        let phase = status["live"]["phase"].as_str();
                        if !matches!(phase, Some("queued" | "running" | "cancelling")) {
                            break;
                        }
                        std::thread::sleep(POLL);
                    }
                    stopped?;
                }
                return Err(AssistFailure::Cancelled);
            }
            Err(error) => return Err(error),
        };
        let proposal = EditProposal::read(&ended["editorProposal"]);
        let problem = ended["editorProblem"].as_str().map(str::to_owned);
        // The Host stops a Devin that left Ask mode, and that has to be told.
        if devin && ended["phase"] == "failed" {
            let error = ended["error"].as_str();
            return Err(AssistFailure::Said(
                error
                    .unwrap_or("Management agent stopped unexpectedly")
                    .to_owned(),
            ));
        }
        self.wait_until_saved(id, ended)?;
        let reply = self.answer(id, &text)?;
        Ok(AssistAnswer {
            reply,
            proposal,
            problem,
        })
    }

    fn compose(&self, words: &str, context: Option<EditorChatContext>, key: &str) -> String {
        match context {
            Some(context) => self.memory.sent.message(words, Some(key), context, 65536),
            None => {
                // A command such as `/compact` may make the Agent forget.
                if words.starts_with('/') {
                    self.memory.sent.forget(key);
                }
                words.to_owned()
            }
        }
    }
}

/// The first conversation of this worktree that is not archived.
pub fn find(relay: &Relay<'_>, workspace_id: &str) -> std::io::Result<(String, Option<Value>)> {
    let sessions = relay("sessions", json!({"includeArchived":true}))?;
    let records: HashMap<&str, &Value> = sessions["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| Some((item["record"]["id"].as_str()?, &item["record"])))
        .collect();
    for n in 0..1000 {
        let id = conversation_id(workspace_id, n);
        let record = records.get(id.as_str());
        if record.is_none_or(|record| record["archived"] != true) {
            let record = record.map(|record| (*record).clone());
            return Ok((id, record));
        }
    }
    Err(std::io::Error::other(TOO_MANY))
}

/// The next request begins a conversation without the old one.
pub fn start_over(relay: &Relay<'_>, workspace_id: &str) -> std::io::Result<()> {
    // The Host refuses to archive a conversation that works, which a cancelled
    // turn or a starting Agent still does for a moment.
    for _ in 0..75 {
        let (id, record) = find(relay, workspace_id)?;
        if record.is_none() {
            return Ok(());
        }
        let status = relay("sessionStatus", json!({"managementSessionId":id}));
        let busy = status.is_ok_and(|status| {
            matches!(
                status["live"]["phase"].as_str(),
                Some("starting" | "stopping" | "queued" | "running" | "cancelling")
            )
        });
        if !busy {
            break;
        }
        std::thread::sleep(POLL);
    }
    if let (_, Some(record)) = find(relay, workspace_id)? {
        relay(
            "updateSession",
            json!({"managementSessionId":record["id"],"expectedRevision":record["revision"],
                "title":record["title"],"pinned":record["pinned"] == true,"archived":true}),
        )?;
    }
    Ok(())
}

/// Where the message of this request is.
fn asked_at(text: &str, messages: &[ManagementMessage]) -> Option<usize> {
    let tag = text.find("alera-edit:").map(|at| {
        let id = &text[at + "alera-edit:".len()..];
        let length = id
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(id.len());
        &text[at..at + "alera-edit:".len() + length]
    });
    messages.iter().rposition(|message| {
        message.kind == "You" && tag.map_or(message.text == text, |tag| message.text.contains(tag))
    })
}

/// What the Agent said to `text`, not to what was typed in the chat after it.
fn answer_to(text: &str, messages: &[ManagementMessage]) -> String {
    let from = asked_at(text, messages);
    // The request may be further back than what was read.
    if from.is_none() && messages.iter().any(|message| message.kind == "You") {
        return String::new();
    }
    messages
        .iter()
        .skip(from.map_or(0, |from| from + 1))
        .take_while(|message| message.kind != "You")
        .filter(|message| message.kind == "Agent")
        .map(|message| message.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

struct Opened {
    id: String,
    generation: String,
    live: Value,
    devin: bool,
}

/// What [`warm_assist`] needs, taken when the box opens.
pub struct WarmJob {
    pub workspace_id: String,
    pub title: String,
    pub file: Option<String>,
    pub choice: AssistChoice,
    /// [`AssistMemory::requests`] at that time.
    pub seen: u64,
}

impl AssistMemory {
    /// How many requests were begun.
    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::SeqCst)
    }
}

/// Opens the conversation before anything is asked, so the first answer does
/// not wait for it. A request that began meanwhile opens it itself, and a
/// failure is told by the request.
pub fn warm_assist(
    relay: &Relay<'_>,
    job: WarmJob,
    memory: &AssistMemory,
    report: &dyn Fn(AssistProgress),
) {
    let _opening = memory.opening.lock();
    if memory.requests() != job.seen {
        return;
    }
    let cancelled = AtomicBool::new(false);
    let run = Run {
        relay,
        memory,
        cancelled: &cancelled,
        report,
    };
    let _ = run.open(
        &job.workspace_id,
        &job.title,
        job.file.as_deref(),
        &job.choice,
    );
}

/// Runs `job` to its end or until `cancelled` is set.
pub fn run_assist(
    relay: &Relay<'_>,
    job: AssistJob,
    memory: &AssistMemory,
    cancelled: &AtomicBool,
    report: &dyn Fn(AssistProgress),
) -> Result<AssistAnswer, AssistFailure> {
    Run {
        relay,
        memory,
        cancelled,
        report,
    }
    .send(job)
}

#[cfg(test)]
#[path = "editor_assist_run_tests.rs"]
mod tests;
