//! `claude -p` with streamed JSON in both directions, checked with 2.1.120 up to 2.1.358.
//! Requests that are neither a message nor its stream are "control requests".
use super::{
    bounded,
    choices::{Choices, Model},
    claude_tools as tools, initialized, parts, Outbox, Part, Translator, OWN_TURN, SIGNED_OUT,
    TOOLS_FORMER, TOOLS_NEW, WITHDRAW,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const REFUSED: i64 = -32603;
const MAX_CALLS: usize = 512;
const USUAL: &str = "default";
const TOOLS_OF_ALERA: &str = "mcp__alera-management__";
const ARGUMENTS: [&str; 12] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    // Tells when it reads a message that came while it worked.
    "--replay-user-messages",
    "--permission-prompt-tool",
    "stdio",
    // Its questions need a form. Without the tool it asks in the chat.
    "--disallowedTools",
    "AskUserQuestion",
];

/// The editor assistant: of the built-in tools only those that read, and no
/// server, command, skill or rule of the user that could do more.
const READ_ONLY: [&str; 8] = [
    "--tools",
    "Read,Grep,Glob",
    "--strict-mcp-config",
    "--permission-mode",
    "default",
    "--disable-slash-commands",
    "--no-chrome",
    "--add-dir",
];
const PROPOSE: &str = "propose_edit";

/// What an answer of Claude Code is for.
#[derive(Serialize, Deserialize)]
enum Asked {
    Initialize,
    Settings,
    Servers,
    /// Newer tools of Alera, and the earlier ones when those did not start.
    NewTools {
        id: Value,
        servers: Value,
    },
    FormerTools {
        id: Value,
    },
    Model {
        id: Value,
        value: String,
    },
    Effort {
        id: Value,
        value: String,
    },
    Title,
    /// To take back the message with this identity before it is read.
    Withdraw(String),
    Nothing,
}

#[derive(Default, Serialize, Deserialize)]
struct Turn {
    request: Value,
    message: String,
    cancelled: bool,
    spoke: bool,
    /// The program said that it read the message.
    #[serde(default)]
    read: bool,
    /// Something came since the message was sent.
    #[serde(default)]
    heard: bool,
    /// Another message was sent after it before the program read it.
    #[serde(default)]
    followed: bool,
    /// A command, which the program may run without saying that it read it.
    #[serde(default)]
    command: bool,
    /// Stopped while it waited. The program is interrupted once it reads it.
    #[serde(default)]
    stop_when_read: bool,
    /// The program gave it back, so it is never read.
    #[serde(default)]
    withdrawn: bool,
}

#[derive(Serialize, Deserialize)]
struct Question {
    input: Value,
    suggestions: Value,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Claude {
    asked: BTreeMap<String, Asked>,
    /// The request to open a conversation, until it is answered.
    opening: Option<Value>,
    servers: Value,
    /// An editor assistant, which is asked nothing and may only propose.
    #[serde(default)]
    editor: bool,
    session: String,
    fresh: bool,
    choices: Choices,
    probing: bool,
    /// Whether it says what the user may write next, a small extra request.
    suggests: bool,
    turn: Option<Turn>,
    /// Messages the program has but did not read yet, oldest first.
    waiting: VecDeque<Turn>,
    calls: BTreeMap<String, Value>,
    questions: BTreeMap<String, Question>,
    /// Messages whose text already arrived piece by piece.
    streamed: BTreeSet<String>,
    /// The message that arrives right now.
    #[serde(default)]
    writing: Option<String>,
    /// The kind of text that came last, to keep two blocks apart.
    speaking: Option<String>,
    /// The model of the last answer, which may be another than the chosen one.
    answering: String,
    /// Without an account it still lists models, but not those of the user.
    #[serde(default)]
    signed_out: bool,
    /// Servers to exchange, once nothing uses the ones that run.
    #[serde(default)]
    renewal: Option<(Value, Value)>,
    /// It works on something nobody in the chat asked for.
    #[serde(default)]
    on_its_own: bool,
    /// How far that is. It has no request.
    #[serde(default)]
    own: Turn,
    /// This program says that it read a message before it works on it, so
    /// whatever comes earlier belongs to something else.
    #[serde(default)]
    echoes: bool,
    /// Tasks whose call still waits for them, with that call.
    #[serde(default)]
    awaited: BTreeMap<String, String>,
    /// Calls of this turn that have their result.
    #[serde(default)]
    returned: BTreeSet<String>,
}

impl Claude {
    fn ask(&mut self, out: &mut Outbox, request: Value, asked: Asked) {
        let id = uuid::Uuid::new_v4().to_string();
        out.to_agent
            .push(json!({"type":"control_request","request_id":id,"request":request}));
        self.asked.insert(id, asked);
    }

    fn open(&mut self, out: &mut Outbox, id: Value, params: &Value) {
        if self.opening.is_some() || !self.session.is_empty() {
            return out.refuse(&id, REFUSED, "A conversation is already open");
        }
        let resumed = params["sessionId"].as_str();
        // It becomes an argument, so nothing but an identity may pass.
        if resumed.is_some_and(|id| uuid::Uuid::parse_str(id).is_err()) {
            return out.refuse(&id, -32602, "Not a Claude Code conversation");
        }
        self.fresh = resumed.is_none();
        self.session = resumed.map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
        self.servers = params["mcpServers"].clone();
        self.choices.model = USUAL.into();
        self.choices.effort = USUAL.into();
        self.opening = Some(id);
        let mut arguments = ARGUMENTS.map(str::to_owned).to_vec();
        arguments.push(
            if self.fresh {
                "--session-id"
            } else {
                "--resume"
            }
            .into(),
        );
        arguments.push(self.session.clone());
        if let Some(root) = tools::editor_root(&self.servers) {
            self.editor = true;
            arguments.extend(READ_ONLY.map(str::to_owned));
            arguments.push(root);
        }
        out.launch = Some(arguments);
        let mut hello = json!({"subtype":"initialize"});
        if self.suggests {
            hello["promptSuggestions"] = json!(true);
        }
        self.ask(out, hello, Asked::Initialize);
    }

    fn opened(&mut self, out: &mut Outbox) {
        if let Some(id) = self.opening.take() {
            out.reply(
                &id,
                json!({"sessionId":self.session,"configOptions":self.choices.options(),
                    "_meta":{SIGNED_OUT:self.signed_out}}),
            );
        }
    }

    /// A call to a server that is taken away would end without an answer.
    fn renew(&mut self, out: &mut Outbox) {
        // One of an earlier Host may still put its former server back.
        let exchanging = self
            .asked
            .values()
            .any(|asked| matches!(asked, Asked::NewTools { .. } | Asked::FormerTools { .. }));
        if exchanging || self.turn.is_some() || self.on_its_own || self.opening.is_some() {
            return;
        }
        if let Some((id, servers)) = self.renewal.take() {
            let wanted = tools::servers(&servers);
            self.ask(
                out,
                json!({"subtype":"mcp_set_servers","servers":wanted}),
                Asked::NewTools { id, servers },
            );
        }
    }

    fn choose(&mut self, out: &mut Outbox, id: Value, option: &str, value: String) {
        if !self.choices.offers(option, &value) {
            return out.refuse(&id, -32602, "Claude Code does not offer this choice");
        }
        if option == "effort" {
            return self.set_effort(out, id, value);
        }
        let model = if value == USUAL {
            Value::Null
        } else {
            json!(value)
        };
        self.ask(
            out,
            json!({"subtype":"set_model","model":model}),
            Asked::Model { id, value },
        );
    }

    fn set_effort(&mut self, out: &mut Outbox, id: Value, value: String) {
        let level = if value == USUAL {
            Value::Null
        } else {
            json!(value)
        };
        self.ask(
            out,
            json!({"subtype":"apply_flag_settings","settings":{"effortLevel":level}}),
            Asked::Effort { id, value },
        );
    }

    fn prompt(&mut self, out: &mut Outbox, id: Value, params: &Value) {
        if self.opening.is_some() || self.session.is_empty() {
            return out.refuse(&id, REFUSED, "No conversation is open");
        }
        let mut said = String::new();
        let content: Vec<Value> = parts(&params["prompt"])
            .into_iter()
            .map(|part| match part {
                Part::Text(text) => {
                    said.push_str(&text);
                    json!({"type":"text","text":text})
                }
                Part::Picture { mime, data } => json!({"type":"image",
                    "source":{"type":"base64","media_type":mime,"data":data}}),
            })
            .collect();
        let message = uuid::Uuid::new_v4().to_string();
        out.to_agent.push(
            json!({"type":"user","uuid":message,"session_id":self.session,
            "parent_tool_use_id":null,"message":{"role":"user","content":content}}),
        );
        let turn = Turn {
            request: id,
            message,
            command: said.trim_start().starts_with('/'),
            ..Turn::default()
        };
        if self.on_its_own {
            self.own.heard = true;
            self.waiting.push_back(turn);
        } else if let Some(active) = self.turn.as_mut() {
            active.followed = true;
            self.waiting.push_back(turn);
        } else {
            self.turn = Some(turn);
        }
        if std::mem::take(&mut self.fresh) {
            let start: String = said.chars().take(1000).collect();
            self.ask(
                out,
                json!({"subtype":"generate_session_title","description":start}),
                Asked::Title,
            );
        }
    }

    fn answered(&mut self, out: &mut Outbox, response: &Value) {
        let Some(asked) = response["request_id"]
            .as_str()
            .and_then(|id| self.asked.remove(id))
        else {
            return;
        };
        let done = response["subtype"] == "success";
        let result = &response["response"];
        match asked {
            Asked::Initialize => {
                if !done {
                    if let Some(id) = self.opening.take() {
                        out.refuse(&id, REFUSED, "Claude Code could not start");
                    }
                    return;
                }
                if self.probing {
                    if let Some(id) = self.opening.take() {
                        out.reply(&id, initialized(tools::sign_in(&result["account"])));
                    }
                    return;
                }
                self.signed_out = tools::signed_out(&result["account"]);
                self.choices.models = models(&result["models"]);
                if self.choices.current().is_none() {
                    if let Some(first) = self.choices.models.first() {
                        self.choices.model = first.id.clone();
                    }
                }
                out.update(&self.session, tools::commands(&result["commands"]));
                self.ask(out, json!({"subtype":"get_settings"}), Asked::Settings);
            }
            // Without these the conversation works, only without Alera's tools.
            Asked::Servers => {
                if !done || !started(result) {
                    tracing::warn!("Claude Code did not accept the tools of Alera");
                }
            }
            // It ends the earlier server first, so that has to come back.
            Asked::NewTools { id, servers } => {
                if done && started(result) {
                    self.servers = servers;
                    return out.reply(&id, json!({"tools":TOOLS_NEW}));
                }
                let former = tools::servers(&self.servers);
                self.ask(
                    out,
                    json!({"subtype":"mcp_set_servers","servers":former}),
                    Asked::FormerTools { id },
                );
            }
            Asked::FormerTools { id } => {
                let back = done && started(result);
                let now = if back {
                    json!(TOOLS_FORMER)
                } else {
                    Value::Null
                };
                out.reply(&id, json!({"tools":now}));
            }
            Asked::Settings => {
                // Like in a terminal: automatic review unless the person
                // chose a mode of their own.
                let chosen = &result["effective"]["permissions"]["defaultMode"];
                let automatic = self.choices.current().is_some_and(|model| model.automatic);
                if done && chosen.is_null() && automatic && !self.editor {
                    self.ask(
                        out,
                        json!({"subtype":"set_permission_mode","mode":"auto"}),
                        Asked::Nothing,
                    );
                }
                // The program works through these in order. A server that
                // does not answer delays the first message, not the opening.
                let servers = tools::servers(&self.servers);
                if servers.as_object().is_some_and(|s| !s.is_empty()) {
                    self.ask(
                        out,
                        json!({"subtype":"mcp_set_servers","servers":servers}),
                        Asked::Servers,
                    );
                }
                self.opened(out);
            }
            Asked::Model { id, value } => {
                if !done {
                    return out.refuse(&id, REFUSED, "Claude Code did not change the model");
                }
                self.choices.model = value;
                let effort = &self.choices.effort;
                let fits = effort == USUAL || self.choices.offers_effort(effort);
                if fits {
                    out.reply(&id, json!({"configOptions":self.choices.options()}));
                } else {
                    self.set_effort(out, id, USUAL.into());
                }
            }
            Asked::Effort { id, value } => {
                if !done {
                    return out.refuse(&id, REFUSED, "Claude Code did not change the effort");
                }
                self.choices.effort = value;
                out.reply(&id, json!({"configOptions":self.choices.options()}));
            }
            Asked::Title => {
                if let Some(title) = result["title"].as_str().filter(|_| done) {
                    out.update(
                        &self.session,
                        json!({"sessionUpdate":"session_info_update","title":super::line(title)}),
                    );
                }
            }
            Asked::Withdraw(message) => {
                if !done || result["cancelled"] != true {
                    return;
                }
                if self.turn.as_ref().is_some_and(|t| t.message == message) {
                    return self.answer_withdrawn(out);
                }
                let mut waiting = self.waiting.iter_mut();
                if let Some(turn) = waiting.find(|turn| turn.message == message) {
                    turn.withdrawn = true;
                }
            }
            Asked::Nothing => {}
        }
    }

    fn requested(&mut self, out: &mut Outbox, message: &Value) {
        let (id, request) = (&message["request_id"], &message["request"]);
        let answer = |response: Value| {
            json!({"type":"control_response","response":
                {"subtype":"success","request_id":id,"response":response}})
        };
        // Nobody began a turn of its own, so only the tools of Alera, which
        // have rules of their own, get further there.
        let of_alera = request["tool_name"]
            .as_str()
            .is_some_and(|name| name.starts_with(TOOLS_OF_ALERA));
        let open = match &self.turn {
            _ if self.on_its_own => !self.own.cancelled && of_alera,
            turn => turn.as_ref().is_some_and(|turn| !turn.cancelled),
        };
        match request["subtype"].as_str() {
            Some("can_use_tool") if open => {}
            Some("can_use_tool") => {
                return out.to_agent.push(answer(tools::denied(
                    "Nobody is here to approve this. Ask in your next answer.",
                    false,
                )))
            }
            Some("elicitation") => return out.to_agent.push(answer(json!({"action":"decline"}))),
            _ => {
                return out
                    .to_agent
                    .push(json!({"type":"control_response","response":
                    {"subtype":"error","request_id":id,"error":"Not supported by Alera"}}))
            }
        }
        let Some(key) = id.as_str() else { return };
        let (name, input) = (
            request["tool_name"].as_str().unwrap_or_default(),
            &request["input"],
        );
        // It proposes, or it is refused. Nothing is put to the user.
        if self.editor {
            let proposes = name
                .strip_prefix(TOOLS_OF_ALERA)
                .is_some_and(|tool| tool.ends_with(PROPOSE));
            return out.to_agent.push(answer(if proposes {
                json!({"behavior":"allow","updatedInput":input})
            } else {
                tools::denied(
                    "Only the current file can be changed here, with propose_edit. For anything else, tell the user to press Continue in Chat.",
                    false,
                )
            }));
        }
        let call = request["tool_use_id"].as_str().unwrap_or(key);
        let mut shown = if self.calls.contains_key(call) {
            json!({"toolCallId":call})
        } else {
            tools::call(call, name, input, "tool_call_update")
        };
        // Its input may have been changed by a hook after it was announced.
        if self
            .calls
            .get(call)
            .is_some_and(|known| known["rawInput"] != *input)
        {
            shown = tools::call(&format!("{call}:changed"), name, input, "tool_call_update");
        }
        if let Some(fields) = shown.as_object_mut() {
            fields.remove("sessionUpdate");
            fields.remove("status");
        }
        if let Some(reason) = request["decision_reason"].as_str() {
            shown["_meta"] = json!({"alera/reason":super::line(reason)});
        }
        let suggestions = &request["permission_suggestions"];
        out.to_client.push(json!({"jsonrpc":"2.0","id":key,"method":"session/request_permission",
            "params":{"sessionId":self.session,"toolCall":shown,"options":tools::options(suggestions)}}));
        self.questions.insert(
            key.to_owned(),
            Question {
                input: input.clone(),
                suggestions: suggestions.clone(),
            },
        );
    }

    fn decided(&mut self, out: &mut Outbox, id: &Value, outcome: &Value) {
        let Some(question) = id.as_str().and_then(|id| self.questions.remove(id)) else {
            return;
        };
        let response = match outcome["optionId"].as_str() {
            Some("allow") => json!({"behavior":"allow","updatedInput":question.input}),
            Some("always") => json!({"behavior":"allow","updatedInput":question.input,
                "updatedPermissions":question.suggestions}),
            Some("reject") => tools::denied("The person rejected this.", false),
            _ => tools::denied("The person stopped this turn.", true),
        };
        out.to_agent
            .push(json!({"type":"control_response","response":
            {"subtype":"success","request_id":id,"response":response}}));
    }

    fn say(&mut self, out: &mut Outbox, kind: &str, text: &str) {
        let turn = match &mut self.turn {
            Some(turn) => turn,
            None => &mut self.own,
        };
        turn.spoke |= kind == "agent_message_chunk" && !text.is_empty();
        self.speaking = Some(kind.to_owned());
        out.text(&self.session, kind, text);
    }

    fn separate(&mut self, out: &mut Outbox, kind: &str) {
        if self.speaking.as_deref() == Some(kind) {
            out.text(&self.session, kind, "\n\n");
        }
    }

    fn streaming(&mut self, out: &mut Outbox, message: &Value) {
        let event = &message["event"];
        let part = |value: &Value| match value["type"].as_str() {
            Some("text" | "text_delta") => Some(("agent_message_chunk", "text")),
            Some("thinking" | "thinking_delta") => Some(("agent_thought_chunk", "thinking")),
            _ => None,
        };
        let (value, first) = match event["type"].as_str() {
            Some("message_start") => {
                self.writing = event["message"]["id"].as_str().map(str::to_owned);
                return;
            }
            Some("content_block_start") => (&event["content_block"], true),
            Some("content_block_delta") => (&event["delta"], false),
            _ => return,
        };
        let Some((kind, field)) = part(value) else {
            return;
        };
        // Older versions name the message only where it starts.
        let id = message["api_message_id"]
            .as_str()
            .or(self.writing.as_deref());
        if let Some(id) = id {
            self.streamed.insert(id.to_owned());
        }
        if first {
            self.separate(out, kind);
        }
        let text = value[field].as_str().unwrap_or_default();
        if !text.is_empty() {
            self.say(out, kind, text);
        }
    }

    fn wrote(&mut self, out: &mut Outbox, message: &Value) {
        if let Some(model) = message["model"].as_str() {
            self.answering = model.to_owned();
        }
        let streamed = message["id"]
            .as_str()
            .is_some_and(|id| self.streamed.contains(id));
        for block in message["content"].as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") if !streamed => {
                    self.separate(out, "agent_message_chunk");
                    let text = block["text"].as_str().unwrap_or_default().to_owned();
                    self.say(out, "agent_message_chunk", &text);
                }
                Some("tool_use") => {
                    let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str())
                    else {
                        continue;
                    };
                    if self.calls.contains_key(id) || self.calls.len() >= MAX_CALLS {
                        continue;
                    }
                    if let Some(plan) = tools::plan(name, &block["input"]) {
                        out.update(&self.session, plan);
                    }
                    let call = tools::call(id, name, &block["input"], "tool_call");
                    out.update(&self.session, call.clone());
                    self.calls.insert(id.to_owned(), call);
                    self.speaking = None;
                }
                _ => {}
            }
        }
    }

    /// Whether nothing the program was told explains that it works now.
    fn works_unasked(&self) -> bool {
        self.turn.as_ref().is_none_or(|turn| {
            let stopped = turn.cancelled && !turn.stop_when_read;
            self.echoes && !turn.read && !turn.heard && !turn.command && !stopped
        })
    }

    /// A message that was not read yet waits for the end of this turn.
    fn begin_own(&mut self, out: &mut Outbox) {
        self.on_its_own = true;
        self.own = Turn::default();
        self.speaking = None;
        if let Some(turn) = self.turn.take() {
            self.waiting.push_front(turn);
        }
        if self.opening.is_none() {
            out.update(
                &self.session,
                json!({"sessionUpdate":OWN_TURN,"state":"began"}),
            );
        }
    }

    /// The program says that it reads a message now.
    fn seen(&mut self, out: &mut Outbox, message: &Value) {
        match self.turn.as_mut().filter(|turn| *message == turn.message) {
            Some(turn) => {
                let sure = !self.echoes && !turn.heard && !turn.followed;
                turn.read = true;
                if sure {
                    self.echoes = true;
                    self.tell(out, json!({"state":"echoes"}));
                }
                self.stop_if_unwanted(out);
            }
            None => {
                let mut waiting = self.waiting.iter();
                let unwanted = waiting.any(|w| *message == w.message && w.cancelled);
                self.joined(out, message);
                if unwanted {
                    self.interrupt(out);
                }
            }
        }
    }

    fn tell(&self, out: &mut Outbox, mut what: Value) {
        if self.opening.is_none() {
            what["sessionUpdate"] = json!(OWN_TURN);
            out.update(&self.session, what);
        }
    }

    /// Ends what the program works on now.
    fn interrupt(&mut self, out: &mut Outbox) {
        let own = self.on_its_own.then_some(&mut self.own);
        let turn = own.or(self.turn.as_mut());
        if let Some(turn) = turn.filter(|turn| !turn.cancelled) {
            turn.cancelled = true;
            self.ask(out, json!({"subtype":"interrupt"}), Asked::Nothing);
        }
    }

    /// Before the program read a message, an interrupt would not reach it.
    fn stop_if_unwanted(&mut self, out: &mut Outbox) {
        let turn = self.turn.as_mut().filter(|turn| turn.stop_when_read);
        if let Some(turn) = turn {
            turn.stop_when_read = false;
            self.ask(out, json!({"subtype":"interrupt"}), Asked::Nothing);
        }
    }

    /// `target` names the request to stop, or is null for a turn of its own.
    /// What runs may have changed since the Host decided.
    fn cancel(&mut self, out: &mut Outbox, target: Option<&Value>) {
        let runs = target.is_none_or(|target| match &self.turn {
            _ if self.on_its_own => target.is_null(),
            turn => turn.as_ref().is_some_and(|turn| turn.request == *target),
        });
        if runs {
            return self.interrupt(out);
        }
        let mut waiting = self.waiting.iter_mut();
        let found = waiting.find(|turn| Some(&turn.request) == target && !turn.cancelled);
        if let Some(turn) = found {
            (turn.cancelled, turn.stop_when_read) = (true, true);
            let message = turn.message.clone();
            self.withdraw(out, message);
        }
    }

    fn withdraw(&mut self, out: &mut Outbox, message: String) {
        self.ask(
            out,
            json!({"subtype":"cancel_async_message","message_uuid":message}),
            Asked::Withdraw(message),
        );
    }

    /// Goes on with the oldest message that the program will still read.
    fn advance(&mut self, out: &mut Outbox) {
        self.turn = self.waiting.pop_front();
        if self.turn.as_ref().is_some_and(|turn| turn.withdrawn) {
            self.answer_withdrawn(out);
        }
    }

    fn answer_withdrawn(&mut self, out: &mut Outbox) {
        if let Some(turn) = self.turn.take() {
            self.end(out, &turn.request, Ok("cancelled"));
        }
        self.advance(out);
    }

    /// Follows what the program leaves running, so that the Host knows whose
    /// work comes back. A task whose call waits for it is part of the turn, and
    /// one that nothing here called belongs to another task.
    fn follow_tasks(&mut self, out: &mut Outbox, message: &Value) {
        let task = message["task_id"].as_str();
        match (message["subtype"].as_str(), task) {
            (Some("task_started"), Some(task)) => {
                let call = message["tool_use_id"].as_str();
                let call = call.filter(|call| self.calls.contains_key(*call));
                let Some(call) = call else { return };
                if self.returned.contains(call) {
                    self.tell(out, json!({"state":"left","task":task}));
                } else {
                    self.awaited.insert(task.to_owned(), call.to_owned());
                }
            }
            (Some("task_notification"), Some(task)) if self.awaited.remove(task).is_none() => {
                self.tell(out, json!({"state":"back","task":task}));
            }
            _ => {}
        }
    }

    /// The calls that `returns` accepts wait for their tasks no longer.
    fn leave_tasks(&mut self, out: &mut Outbox, returns: impl Fn(&str) -> bool) {
        type Tasks = BTreeMap<String, String>;
        let (left, awaited): (Tasks, Tasks) = std::mem::take(&mut self.awaited)
            .into_iter()
            .partition(|(_, call)| returns(call));
        self.awaited = awaited;
        for task in left.keys() {
            self.tell(out, json!({"state":"left","task":task}));
        }
    }

    /// The program read a waiting message without ending its turn.
    fn joined(&mut self, out: &mut Outbox, message: &Value) {
        let found = self.waiting.iter().position(|w| *message == w.message);
        if let Some(turn) = found.and_then(|at| self.waiting.remove(at)) {
            // The first sign may be a message that joined, and the Host takes
            // every turn as unsure until it was told.
            if !std::mem::replace(&mut self.echoes, true) {
                self.tell(out, json!({"state":"echoes"}));
            }
            self.speaking = None;
            out.reply(&turn.request, json!({"stopReason":super::JOINED}));
        }
    }

    fn results(&mut self, out: &mut Outbox, message: &Value) {
        let blocks = message["message"]["content"].as_array();
        for block in blocks.into_iter().flatten() {
            let Some(call) = block["tool_use_id"]
                .as_str()
                .filter(|_| block["type"] == "tool_result")
                .and_then(|id| self.calls.get(id))
            else {
                continue;
            };
            out.update(
                &self.session,
                tools::result(call, block, &message["tool_use_result"]),
            );
            if let Some(id) = block["tool_use_id"].as_str() {
                self.returned.insert(id.to_owned());
                self.leave_tasks(out, |call| call == id);
            }
        }
    }

    fn finished(&mut self, out: &mut Outbox, result: &Value) {
        if let Some(usage) = tools::usage(result, &self.answering) {
            out.update(&self.session, usage);
        }
        // Work in the background can start turns of its own.
        if std::mem::take(&mut self.on_its_own) {
            // Older versions name only one message.
            let messages = result["user_message_uuids"].as_array();
            let one = Some(&result["user_message_uuid"]);
            for message in messages.into_iter().flatten().chain(one) {
                self.joined(out, message);
            }
            let own = std::mem::take(&mut self.own);
            self.close(out, own, result);
            return self.advance(out);
        }
        let ours = self.turn.as_ref().is_some_and(|turn| {
            match result["user_message_uuids"]
                .as_array()
                .filter(|u| !u.is_empty())
            {
                Some(messages) => messages.iter().any(|m| *m == turn.message),
                None => result["user_message_uuid"]
                    .as_str()
                    .map_or(result["origin"].is_null(), |m| m == turn.message),
            }
        });
        if !ours {
            // The interrupt ended this, and the message is still to be read.
            let missed = |turn: &&mut Turn| !turn.read && turn.cancelled;
            if let Some(turn) = self.turn.as_mut().filter(missed) {
                (turn.heard, turn.followed) = (false, false);
                (turn.spoke, turn.stop_when_read) = (false, true);
                let message = turn.message.clone();
                self.withdraw(out, message);
            }
            // The words so far were no answer to a message it did not read.
            let unread = self.turn.as_mut();
            if let Some(turn) = unread.filter(|turn| !turn.read && !turn.cancelled) {
                (turn.spoke, turn.heard, turn.followed) = (false, false, false);
                self.streamed.clear();
                self.speaking = None;
                self.end(out, &Value::Null, Ok("end_turn"));
            }
            return;
        }
        for message in result["user_message_uuids"]
            .as_array()
            .into_iter()
            .flatten()
        {
            self.joined(out, message);
        }
        let Some(turn) = self.turn.take() else { return };
        self.close(out, turn, result);
        // The program goes on with what still waits by itself.
        self.advance(out);
    }

    /// A turn of its own has no request that could be answered.
    fn end(&self, out: &mut Outbox, request: &Value, how: Result<&str, &str>) {
        let own = request.is_null();
        let mut ended = json!({"sessionUpdate":OWN_TURN,"state":"ended"});
        match how {
            Ok(reason) if !own => return out.reply(request, json!({"stopReason":reason})),
            Err(why) if !own => return out.refuse(request, REFUSED, why),
            Ok(reason) => ended["stopReason"] = json!(reason),
            Err(why) => ended["error"] = json!({"code":REFUSED,"message":why}),
        }
        out.update(&self.session, ended);
    }

    fn close(&mut self, out: &mut Outbox, turn: Turn, result: &Value) {
        self.leave_tasks(out, |_| true);
        self.returned.clear();
        self.calls.clear();
        self.questions.clear();
        self.streamed.clear();
        self.speaking = None;
        if turn.cancelled {
            return self.end(out, &turn.request, Ok("cancelled"));
        }
        if result["subtype"] == "success" && result["is_error"] != true {
            if let Some(text) = result["result"].as_str().filter(|_| !turn.spoke) {
                out.text(&self.session, "agent_message_chunk", &bounded(text));
            }
            return self.end(out, &turn.request, Ok("end_turn"));
        }
        if !turn.spoke {
            let text = result["result"]
                .as_str()
                .or_else(|| result["errors"][0].as_str())
                .filter(|text| !text.trim().is_empty())
                .unwrap_or("Claude Code could not finish this turn.");
            out.text(&self.session, "agent_message_chunk", &bounded(text));
        }
        let why = if crate::management_acp_transport::quota_exhausted(result) {
            "quota_exhausted"
        } else {
            "Claude Code could not finish this turn"
        };
        self.end(out, &turn.request, Err(why));
    }
}

impl Translator for Claude {
    fn save(&self) -> Value {
        json!(self)
    }

    fn restored(&mut self) {
        // An earlier Host let a message begin during a turn of its own.
        if self.on_its_own {
            if let Some(mut turn) = self.turn.take() {
                turn.stop_when_read = turn.cancelled;
                self.waiting.push_front(turn);
            }
        }
    }

    fn probe(&mut self) {
        self.probing = true;
    }
    fn client(&mut self, message: Value, out: &mut Outbox) {
        let (id, params) = (message["id"].clone(), &message["params"]);
        match message["method"].as_str() {
            // The program needs to know its conversation when it starts.
            Some("initialize") if !self.probing => out.reply(&id, initialized(None)),
            Some("initialize") => {
                self.opening = Some(id);
                let mut arguments = ARGUMENTS.map(str::to_owned).to_vec();
                // A test leaves no conversation and runs nobody's commands.
                arguments.push("--no-session-persistence".into());
                arguments.push("--settings".into());
                arguments.push(r#"{"disableAllHooks":true}"#.into());
                out.launch = Some(arguments);
                self.ask(out, json!({"subtype":"initialize"}), Asked::Initialize);
            }
            Some("session/new" | "session/load") => self.open(out, id, params),
            Some("session/set_config_option") => {
                let text = |key: &str| params[key].as_str().unwrap_or_default().to_owned();
                self.choose(out, id, &text("configId"), text("value"));
            }
            Some("session/prompt") => self.prompt(out, id, params),
            Some("session/cancel" | WITHDRAW) => self.cancel(out, params.get("requestId")),
            Some(super::SUGGEST) => self.suggests = true,
            Some(super::RENEW_TOOLS) => {
                self.renewal = Some((id, params["mcpServers"].clone()));
                self.renew(out);
            }
            Some(_) if !id.is_null() => out.refuse(&id, -32601, "Not supported"),
            Some(_) => {}
            None => self.decided(out, &id, &message["result"]["outcome"]),
        }
    }

    fn agent(&mut self, message: Value, out: &mut Outbox) {
        // What a helper says and does belongs to the call that started it.
        let helper = !message["parent_tool_use_id"].is_null();
        let speaks = matches!(message["type"].as_str(), Some("stream_event" | "assistant"));
        if speaks && !helper && !self.on_its_own {
            if self.works_unasked() {
                self.begin_own(out);
            } else if let Some(turn) = &mut self.turn {
                turn.heard = true;
                self.stop_if_unwanted(out);
            }
        }
        match message["type"].as_str() {
            Some("control_response") => {
                self.answered(out, &message["response"]);
                self.renew(out);
            }
            Some("control_request") => self.requested(out, &message),
            Some("control_cancel_request") => {
                if let Some(id) = message["request_id"].as_str() {
                    self.questions.remove(id);
                }
            }
            Some("stream_event") if !helper => self.streaming(out, &message),
            Some("assistant") if !helper => self.wrote(out, &message["message"]),
            Some("user") if message["isReplay"] == true => self.seen(out, &message["uuid"]),
            Some("user") if !helper => self.results(out, &message),
            Some("system") if !helper && message["subtype"] == "compact_boundary" => {
                // Stream messages and stored transcripts spell these differently.
                let about = &message["compact_metadata"];
                let about = if about.is_null() {
                    &message["compactMetadata"]
                } else {
                    about
                };
                let pre = about["pre_tokens"].as_u64().or(about["preTokens"].as_u64());
                let update = json!({"sessionUpdate":super::COMPACTED,
                    "manual":about["trigger"] == "manual","preTokens":pre});
                out.update(&self.session, update);
            }
            Some("system") => self.follow_tasks(out, &message),
            Some("result") => {
                self.finished(out, &message);
                self.renew(out);
            }
            Some("prompt_suggestion") if self.suggests => out.update(
                &self.session,
                crate::management_acp_transport::suggestion_update(&message["suggestion"]),
            ),
            _ => {}
        }
    }

    fn ended(&mut self, out: &mut Outbox) {
        if let Some(id) = self.opening.take() {
            // It says why on its error output only, most often that it no
            // longer has the conversation.
            out.refuse(&id, -32002, "Claude Code could not open the conversation");
        }
        for (_, asked) in std::mem::take(&mut self.asked) {
            if let Asked::Model { id, .. } | Asked::Effort { id, .. } = asked {
                out.refuse(&id, REFUSED, "Claude Code ended");
            }
        }
    }
}

/// Whether every server that was set runs.
fn started(result: &Value) -> bool {
    result["errors"].as_object().is_none_or(|e| e.is_empty())
}

fn models(list: &Value) -> Vec<Model> {
    let model = |model: &Value| {
        let levels = model["supportedEffortLevels"].as_array();
        let mut efforts: Vec<String> = levels
            .into_iter()
            .flatten()
            .filter_map(|e| e.as_str().map(str::to_owned))
            .collect();
        if !efforts.is_empty() {
            efforts.insert(0, USUAL.into());
        }
        Some(Model {
            id: model["value"].as_str()?.to_owned(),
            name: model["displayName"].as_str()?.to_owned(),
            automatic: model["supportsAutoMode"] == true,
            usual_effort: USUAL.into(),
            efforts,
        })
    };
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(model)
        .collect()
}
