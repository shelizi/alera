//! `codex app-server`, checked with 0.145.0 up to 0.178.0.
use super::{
    choices::{Choices, Model},
    codex_approvals::{self, Approval},
    codex_items as items, initialized, line, parts, Outbox, Part, Translator, SIGNED_OUT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const REFUSED: i64 = -32603;
const MAX_CALLS: usize = 512;

/// What an answer of Codex is for.
#[derive(Serialize, Deserialize)]
enum Asked {
    Initialize { id: Value },
    Account { id: Value },
    /// The settings of the user, before a conversation that may only read.
    Limits { id: Value, open: Value },
    /// Of the conversation that opens. Only then its models mean something.
    Owner { id: Value, open: Box<Value> },
    Models { id: Value, open: Box<Value> },
    Open { id: Value, resumed: Option<String> },
    Turn,
    Skills,
    Nothing,
}

/// The message Codex is working on.
#[derive(Default, Serialize, Deserialize)]
struct Turn {
    request: Value,
    id: Option<String>,
    cancelled: bool,
}

/// A message that came while Codex worked.
#[derive(Serialize, Deserialize)]
struct Waiting {
    request: Value,
    key: String,
    input: Vec<Value>,
    told: bool,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Codex {
    version: String,
    next: u64,
    asked: BTreeMap<u64, Asked>,
    thread: String,
    /// Set when the conversation is opened and never taken back.
    #[serde(default)]
    read_only: bool,
    /// Servers of the user, which such a conversation turns off.
    #[serde(default)]
    off: Vec<String>,
    cwd: Value,
    choices: Choices,
    probing: bool,
    turn: Option<Turn>,
    waiting: VecDeque<Waiting>,
    titled: bool,
    /// Calls the Host was told about, with the arguments it was told.
    calls: BTreeMap<String, Value>,
    streamed: BTreeSet<String>,
    approvals: BTreeMap<String, Approval>,
    /// Two messages in a row would otherwise run into each other.
    speaking: Option<String>,
    #[serde(default)]
    signed_out: bool,
}

/// Reading in a sandbox, without questions, a reviewer, the servers, apps,
/// plugins or hooks of the user.
fn limit(request: &mut Value, servers: &[String]) {
    request["approvalPolicy"] = json!("never");
    request["approvalsReviewer"] = json!("user");
    request["sandbox"] = json!("read-only");
    let off: serde_json::Map<String, Value> = servers
        .iter()
        .map(|name| (name.clone(), json!({"enabled":false})))
        .collect();
    request["config"] = json!({"mcp_servers":off,"web_search":"disabled","notify":[],
        "features":{"apps":false,"plugins":false,"remote_plugin":false,"hooks":false,
            "multi_agent":false,"browser_use":false,"computer_use":false,
            "image_generation":false,"memories":false}});
}

impl Codex {
    pub(super) fn new(version: &str) -> Self {
        Self {
            version: version.to_owned(),
            next: 1,
            asked: BTreeMap::new(),
            thread: String::new(),
            read_only: false,
            off: Vec::new(),
            cwd: Value::Null,
            choices: Choices::default(),
            probing: false,
            turn: None,
            waiting: VecDeque::new(),
            titled: false,
            calls: BTreeMap::new(),
            streamed: BTreeSet::new(),
            approvals: BTreeMap::new(),
            speaking: None,
            signed_out: false,
        }
    }

    fn ask(&mut self, out: &mut Outbox, method: &str, params: Value, asked: Asked) {
        let id = self.next;
        self.next += 1;
        self.asked.insert(id, asked);
        out.to_agent
            .push(json!({"id":id,"method":method,"params":params}));
    }

    fn open(&mut self, out: &mut Outbox, id: Value, params: &Value) {
        // The servers of the user have to be named to be turned off.
        if super::read_only_folders(params).is_some() && !self.read_only {
            self.read_only = true;
            let request = json!({"cwd":params["cwd"]});
            let open = params.clone();
            return self.ask(out, "config/read", request, Asked::Limits { id, open });
        }
        let servers: serde_json::Map<String, Value> = params["mcpServers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|server| {
                let env: serde_json::Map<String, Value> = server["env"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| Some((e["name"].as_str()?.to_owned(), e["value"].clone())))
                    .collect();
                Some((
                    server["name"].as_str()?.to_owned(),
                    json!({"command":server["command"],"args":server["args"],"env":env}),
                ))
            })
            .collect();
        // The mode the adapter starts in: work inside its own folder, and
        // anything beyond that is reviewed first.
        let mut request = json!({"cwd":params["cwd"],"approvalPolicy":"on-request",
            "approvalsReviewer":"auto_review","sandbox":"workspace-write",
            "config":{"mcp_servers":servers}});
        if self.read_only {
            limit(&mut request, &self.off);
        }
        let resumed = params["sessionId"].as_str().map(str::to_owned);
        let method = if let Some(thread) = &resumed {
            request["threadId"] = json!(thread);
            request["excludeTurns"] = json!(true);
            "thread/resume"
        } else {
            "thread/start"
        };
        self.cwd = params["cwd"].clone();
        self.titled = resumed.is_some();
        self.ask(out, method, request, Asked::Open { id, resumed });
    }

    fn choose(&mut self, option: &str, value: &str) -> bool {
        if !self.choices.offers(option, value) {
            return false;
        }
        if option == "effort" {
            self.choices.effort = value.to_owned();
            return true;
        }
        self.choices.model = value.to_owned();
        if !self.choices.offers_effort(&self.choices.effort) {
            self.choices.effort = self
                .choices
                .current()
                .map_or_else(String::new, |model| model.usual_effort.clone());
        }
        true
    }

    fn prompt(&mut self, out: &mut Outbox, id: Value, params: &Value) {
        if self.thread.is_empty() {
            return out.refuse(&id, REFUSED, "No conversation is open");
        }
        // The only command of its terminal that makes sense in a chat.
        let compact = params["prompt"][0]["text"].as_str().map(str::trim) == Some("/compact");
        if compact && self.turn.is_none() {
            self.turn = Some(Turn {
                request: id,
                ..Turn::default()
            });
            let request = json!({"threadId":self.thread});
            return self.ask(out, "thread/compact/start", request, Asked::Turn);
        }
        let mut input = Vec::new();
        for part in parts(&params["prompt"]) {
            input.push(match part {
                Part::Text(text) => {
                    // The chat offers skills like commands, as "/$name".
                    let text = match text.strip_prefix('/') {
                        Some(skill) if skill.starts_with('$') => skill.to_owned(),
                        _ => text,
                    };
                    if !self.titled {
                        self.titled = true;
                        out.update(
                            &self.thread,
                            json!({"sessionUpdate":"session_info_update","title":title(&text)}),
                        );
                    }
                    json!({"type":"text","text":text,"text_elements":[]})
                }
                Part::Picture { mime, data } => {
                    json!({"type":"image","url":format!("data:{mime};base64,{data}")})
                }
            });
        }
        if self.turn.is_none() {
            return self.start(out, id, input);
        }
        self.waiting.push_back(Waiting {
            request: id,
            key: uuid::Uuid::new_v4().to_string(),
            input,
            told: false,
        });
        self.steer(out);
    }

    /// Gives the running turn what waits. When Codex refuses, because the turn
    /// just ended or takes nothing, the message starts the next turn.
    fn steer(&mut self, out: &mut Outbox) {
        let turn = self.turn.as_ref().filter(|turn| !turn.cancelled);
        let Some(id) = turn.and_then(|turn| turn.id.clone()) else {
            return;
        };
        let mut requests = Vec::new();
        for waiting in self.waiting.iter_mut().filter(|waiting| !waiting.told) {
            waiting.told = true;
            requests.push(json!({"threadId":self.thread,"expectedTurnId":id,
                "input":waiting.input,"clientUserMessageId":waiting.key}));
        }
        for request in requests {
            self.ask(out, "turn/steer", request, Asked::Nothing);
        }
    }

    /// Codex read a waiting message without ending its turn.
    fn joined(&mut self, out: &mut Outbox, item: &Value) {
        let found = self.waiting.iter().position(|waiting| {
            waiting.told
                && match item["clientId"].as_str() {
                    Some(key) => key == waiting.key,
                    None => {
                        let said = &item["content"][0]["text"];
                        said.is_string() && *said == waiting.input[0]["text"]
                    }
                }
        });
        if let Some(waiting) = found.and_then(|at| self.waiting.remove(at)) {
            self.speaking = None;
            out.reply(&waiting.request, json!({"stopReason":super::JOINED}));
        }
    }

    fn start(&mut self, out: &mut Outbox, id: Value, input: Vec<Value>) {
        let mut request = json!({"threadId":self.thread,"input":input,"summary":"auto"});
        if self.choices.current().is_some() {
            request["model"] = json!(self.choices.model);
            if !self.choices.effort.is_empty() {
                request["effort"] = json!(self.choices.effort);
            }
        }
        if self.read_only {
            request["approvalPolicy"] = json!("never");
            request["sandboxPolicy"] = json!({"type":"readOnly","networkAccess":false});
        }
        self.turn = Some(Turn {
            request: id,
            ..Turn::default()
        });
        self.ask(out, "turn/start", request, Asked::Turn);
    }

    /// Codex names a turn in its answer or, for some, only when it starts.
    fn named(&mut self, out: &mut Outbox, started: &Value) {
        if let (Some(turn), Some(id)) = (&mut self.turn, started["id"].as_str()) {
            if turn.id.is_none() {
                turn.id = Some(id.to_owned());
                self.interrupt(out);
                self.steer(out);
            }
        }
    }

    fn interrupt(&mut self, out: &mut Outbox) {
        // Codex names the turn in its answer, which may still be on its way.
        let Some(id) = self
            .turn
            .as_ref()
            .filter(|turn| turn.cancelled)
            .and_then(|turn| turn.id.clone())
        else {
            return;
        };
        let request = json!({"threadId":self.thread,"turnId":id});
        self.ask(out, "turn/interrupt", request, Asked::Nothing);
    }

    fn finish(&mut self, out: &mut Outbox, status: &str, error: &Value) {
        let Some(turn) = self.turn.take() else { return };
        self.close(out, turn, status, error);
        // Whatever Codex did not read is gone with the turn it was meant for.
        if let Some(next) = self.waiting.pop_front() {
            for waiting in &mut self.waiting {
                waiting.told = false;
            }
            self.start(out, next.request, next.input);
        }
    }

    fn close(&mut self, out: &mut Outbox, turn: Turn, status: &str, error: &Value) {
        self.calls.clear();
        self.streamed.clear();
        self.approvals.clear();
        self.speaking = None;
        if status == "failed" && !turn.cancelled {
            let message = error["message"]
                .as_str()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("Codex could not finish this turn.");
            out.text(
                &self.thread,
                "agent_message_chunk",
                &super::bounded(message),
            );
            let reason = if crate::management_acp_transport::quota_exhausted(error) {
                "quota_exhausted"
            } else {
                "Codex could not finish this turn"
            };
            return out.refuse(&turn.request, REFUSED, reason);
        }
        let reason = if turn.cancelled || status == "interrupted" {
            "cancelled"
        } else {
            "end_turn"
        };
        out.reply(&turn.request, json!({"stopReason":reason}));
    }

    fn answered(&mut self, out: &mut Outbox, message: &Value) {
        let Some(asked) = message["id"].as_u64().and_then(|id| self.asked.remove(&id)) else {
            return;
        };
        let error = message.get("error").filter(|error| !error.is_null());
        let code = error.map(|e| e["code"].as_i64().unwrap_or(REFUSED));
        let result = &message["result"];
        match asked {
            Asked::Initialize { id } => match code {
                Some(code) => out.refuse(&id, code, "Codex could not start"),
                None => {
                    out.to_agent.push(json!({"method":"initialized"}));
                    if self.probing {
                        return self.ask(out, "account/read", json!({}), Asked::Account { id });
                    }
                    out.reply(&id, initialized(None));
                }
            },
            Asked::Account { id } => {
                let sign_in = match result["account"]["type"].as_str() {
                    Some("chatgpt") => Some("subscription"),
                    Some("apiKey") => Some("usage"),
                    Some(_) => Some("provider"),
                    None => None,
                };
                out.reply(&id, initialized(sign_in));
            }
            Asked::Owner { id, open } => {
                self.signed_out = result["requiresOpenaiAuth"] == true && result["account"].is_null();
                self.ask(out, "model/list", json!({}), Asked::Models { id, open });
            }
            // A picker without models is better than no conversation.
            Asked::Models { id, open } => {
                self.choices.models = models(result);
                self.open(out, id, &open);
            }
            Asked::Limits { id, open } => {
                // Without the list a server of the user could stay on.
                if error.is_some() || !result["config"].is_object() {
                    return out.refuse(&id, REFUSED, "Codex could not be limited to reading");
                }
                let servers = result["config"]["mcp_servers"].as_object();
                self.off = servers
                    .map(|servers| servers.keys().cloned().collect())
                    .unwrap_or_default();
                self.open(out, id, &open);
            }
            Asked::Open { id, resumed } => {
                let thread = result["thread"]["id"].as_str().unwrap_or_default();
                if let Some(code) = code {
                    return out.refuse(&id, code, "Codex could not open the conversation");
                }
                if thread.is_empty() || resumed.as_deref().is_some_and(|r| r != thread) {
                    return out.refuse(&id, REFUSED, "Codex opened another conversation");
                }
                self.thread = thread.to_owned();
                self.choices.model = result["model"].as_str().unwrap_or_default().to_owned();
                self.choices.effort = result["reasoningEffort"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| self.choices.current().map(|m| m.usual_effort.clone()))
                    .unwrap_or_default();
                out.reply(
                    &id,
                    json!({"sessionId":thread,"configOptions":self.choices.options(),
                        "_meta":{SIGNED_OUT:self.signed_out}}),
                );
                let request = json!({"cwds":[self.cwd]});
                self.ask(out, "skills/list", request, Asked::Skills);
            }
            Asked::Turn => {
                if error.is_some() {
                    let error = error.cloned().unwrap_or_default();
                    return self.finish(out, "failed", &error);
                }
                self.named(out, &result["turn"]);
            }
            Asked::Skills => out.update(&self.thread, items::commands(result)),
            Asked::Nothing => {}
        }
    }

    fn observed(&mut self, out: &mut Outbox, method: &str, params: &Value) {
        if method == "serverRequest/resolved" {
            self.approvals.remove(&params["requestId"].to_string());
            return;
        }
        // Threads of helpers report here too. Their call is already shown.
        if params["threadId"]
            .as_str()
            .is_some_and(|t| t != self.thread)
        {
            return;
        }
        let thread = self.thread.clone();
        let item = params["itemId"].as_str().unwrap_or_default();
        let delta = params["delta"].as_str().unwrap_or_default();
        match method {
            "item/agentMessage/delta" | "item/plan/delta" => {
                self.say(out, item, "agent_message_chunk", delta);
            }
            "item/reasoning/summaryTextDelta" => {
                self.say(out, item, "agent_thought_chunk", delta);
            }
            "item/reasoning/summaryPartAdded" if self.streamed.contains(item) => {
                self.say(out, item, "agent_thought_chunk", "\n\n");
            }
            "item/started" if params["item"]["type"] == "userMessage" => {
                self.joined(out, &params["item"]);
            }
            "item/started" => self.started(out, &params["item"]),
            "item/completed" => self.completed(out, &params["item"]),
            "turn/plan/updated" => out.update(&thread, items::plan(&params["plan"])),
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                out.update(
                    &thread,
                    json!({"sessionUpdate":"usage_update","used":usage["last"]["totalTokens"],
                        "size":usage["modelContextWindow"]}),
                );
            }
            "thread/name/updated" if params["threadName"].is_string() => out.update(
                &thread,
                json!({"sessionUpdate":"session_info_update","title":params["threadName"]}),
            ),
            "turn/started" => self.named(out, &params["turn"]),
            "turn/completed" => {
                let turn = &params["turn"];
                let ours = self
                    .turn
                    .as_ref()
                    .is_some_and(|t| t.id.is_none() || t.id.as_deref() == turn["id"].as_str());
                if ours {
                    let status = turn["status"].as_str().unwrap_or("failed");
                    self.finish(out, status, &turn["error"]);
                }
            }
            _ => {}
        }
    }

    fn say(&mut self, out: &mut Outbox, item: &str, kind: &str, text: &str) {
        let thread = self.thread.clone();
        if self.streamed.insert(item.to_owned()) && self.speaking.as_deref() == Some(kind) {
            out.text(&thread, kind, "\n\n");
        }
        self.speaking = Some(kind.to_owned());
        out.text(&thread, kind, text);
    }

    fn started(&mut self, out: &mut Outbox, item: &Value) {
        let Some((id, call)) = items::call(item) else {
            return;
        };
        if self.calls.contains_key(&id) || self.calls.len() >= MAX_CALLS {
            return;
        }
        self.speaking = None;
        out.update(&self.thread, call.clone());
        self.calls.insert(id, call);
    }

    fn completed(&mut self, out: &mut Outbox, item: &Value) {
        let id = item["id"].as_str().unwrap_or_default();
        match item["type"].as_str() {
            Some("agentMessage" | "plan") if !self.streamed.contains(id) => {
                let text = item["text"].as_str().unwrap_or_default().to_owned();
                self.say(out, id, "agent_message_chunk", &text);
            }
            _ => {
                self.started(out, item);
                if self.calls.contains_key(id) {
                    out.update(&self.thread, items::result(item));
                }
            }
        }
    }

    fn requested(&mut self, out: &mut Outbox, message: &Value) {
        let (id, params) = (&message["id"], &message["params"]);
        let method = message["method"].as_str().unwrap_or_default();
        let Some(approval) = codex_approvals::approval(method, params, &self.calls) else {
            return out.to_agent.push(codex_approvals::unanswerable(id, method));
        };
        if self.turn.is_none() || self.read_only {
            out.to_agent
                .push(json!({"id":id,"result":approval.withdrawn}));
            return;
        }
        out.to_client.push(json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission",
            "params":{"sessionId":self.thread,"toolCall":approval.call,"options":approval.options}}));
        self.approvals.insert(id.to_string(), approval);
    }
}

impl Translator for Codex {
    fn save(&self) -> Value {
        json!(self)
    }

    fn restored(&mut self) {
        self.next += super::STRAY_REQUESTS;
    }

    fn probe(&mut self) {
        self.probing = true;
    }

    fn client(&mut self, message: Value, out: &mut Outbox) {
        let (id, params) = (message["id"].clone(), &message["params"]);
        match message["method"].as_str() {
            Some("initialize") => {
                out.launch = Some(vec!["app-server".into()]);
                let info = json!({"clientInfo":{"name":"alera","title":"Alera","version":self.version},
                    "capabilities":{"experimentalApi":true}});
                self.ask(out, "initialize", info, Asked::Initialize { id });
            }
            Some("session/new" | "session/load") => {
                let open = Box::new(params.clone());
                self.ask(out, "account/read", json!({}), Asked::Owner { id, open });
            }
            Some("session/set_config_option") => {
                let text = |key: &str| params[key].as_str().unwrap_or_default().to_owned();
                if self.choose(&text("configId"), &text("value")) {
                    out.reply(&id, json!({"configOptions":self.choices.options()}));
                } else {
                    out.refuse(&id, -32602, "Codex does not offer this choice");
                }
            }
            Some("session/prompt") => self.prompt(out, id, params),
            Some("session/cancel") => {
                if let Some(turn) = self.turn.as_mut().filter(|turn| !turn.cancelled) {
                    turn.cancelled = true;
                    self.interrupt(out);
                }
            }
            Some(_) if !id.is_null() => out.refuse(&id, -32601, "Not supported"),
            Some(_) => {}
            None => {
                if let Some(approval) = self.approvals.remove(&id.to_string()) {
                    let answer = approval.answer(&message["result"]["outcome"]);
                    out.to_agent.push(json!({"id":id,"result":answer}));
                }
            }
        }
    }

    fn agent(&mut self, message: Value, out: &mut Outbox) {
        match (message["method"].as_str(), message.get("id")) {
            (Some(_), Some(_)) => self.requested(out, &message),
            (Some(method), None) => self.observed(out, method, &message["params"]),
            (None, _) => self.answered(out, &message),
        }
    }

    fn ended(&mut self, out: &mut Outbox) {
        for (_, asked) in std::mem::take(&mut self.asked) {
            if let Asked::Initialize { id }
            | Asked::Account { id }
            | Asked::Owner { id, .. }
            | Asked::Models { id, .. }
            | Asked::Open { id, .. } = asked
            {
                out.refuse(&id, REFUSED, "Codex ended");
            }
        }
    }
}

fn title(text: &str) -> String {
    let title = line(text);
    if title.chars().count() <= 60 {
        return title;
    }
    title.chars().take(59).chain(['…']).collect()
}

fn models(result: &Value) -> Vec<Model> {
    result["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|model| model["hidden"] != true)
        .filter_map(|model| {
            Some(Model {
                id: model["model"].as_str()?.to_owned(),
                name: model["displayName"].as_str()?.to_owned(),
                usual_effort: model["defaultReasoningEffort"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                efforts: model["supportedReasoningEfforts"]
                    .as_array()?
                    .iter()
                    .filter_map(|e| e["reasoningEffort"].as_str().map(str::to_owned))
                    .collect(),
                ..Model::default()
            })
        })
        .collect()
}
