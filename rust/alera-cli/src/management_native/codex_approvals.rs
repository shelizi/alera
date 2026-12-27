//! Questions of Codex that a person decides.
use super::{codex_items, line};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub(super) struct Approval {
    pub(super) call: Value,
    pub(super) options: Vec<Value>,
    /// The answer behind each option, by its position.
    answers: Vec<Value>,
    /// For a question nobody will answer any more.
    pub(super) withdrawn: Value,
}

impl Approval {
    fn new(call: Value, withdrawn: Value) -> Self {
        Self {
            call,
            options: Vec::new(),
            answers: Vec::new(),
            withdrawn,
        }
    }

    fn offer(&mut self, kind: &str, name: &str, answer: Value) {
        let id = format!("choice-{}", self.answers.len());
        self.options
            .push(json!({"optionId":id,"name":name,"kind":kind}));
        self.answers.push(answer);
    }

    /// Anything but an offered option withdraws the question.
    pub(super) fn answer(&self, outcome: &Value) -> Value {
        self.options
            .iter()
            .position(|o| outcome["outcome"] == "selected" && o["optionId"] == outcome["optionId"])
            .map_or_else(|| self.withdrawn.clone(), |at| self.answers[at].clone())
    }
}

/// The call as the Host knows it, or everything it needs to show a new one.
fn shown(calls: &BTreeMap<String, Value>, id: &str, reason: &Value, new: Value) -> Value {
    let mut call = if calls.contains_key(id) {
        json!({"toolCallId":id})
    } else {
        new
    };
    if reason.as_str().is_some_and(|r| !r.trim().is_empty()) {
        call["_meta"] = json!({"alera/reason":reason});
    }
    call
}

pub(super) fn approval(
    method: &str,
    params: &Value,
    calls: &BTreeMap<String, Value>,
) -> Option<Approval> {
    let item = params["itemId"].as_str().unwrap_or_default();
    match method {
        "item/commandExecution/requestApproval" => Some(command(params, item, calls)),
        "item/fileChange/requestApproval" => {
            let new = json!({"toolCallId":item,"title":"Edit files","kind":"edit",
                "rawInput":{"grantRoot":params["grantRoot"]}});
            let mut approval = Approval::new(
                shown(calls, item, &params["reason"], new),
                json!({"decision":"cancel"}),
            );
            for decision in ["accept", "acceptForSession", "decline"] {
                decide(&mut approval, &json!(decision));
            }
            Some(approval)
        }
        "item/permissions/requestApproval" => {
            let call = json!({"toolCallId":format!("{item}:permissions"),
                "title":"Additional permissions","kind":"other",
                "rawInput":{"permissions":params["permissions"],"cwd":params["cwd"]}});
            let none = json!({"permissions":{},"scope":"turn"});
            let mut approval =
                Approval::new(shown(calls, "", &params["reason"], call), none.clone());
            let grant = |scope: &str| json!({"permissions":params["permissions"],"scope":scope});
            approval.offer("allow_once", "Allow Once", grant("turn"));
            approval.offer("allow_always", "Allow for This Chat", grant("session"));
            approval.offer("reject_once", "Reject", none);
            Some(approval)
        }
        "mcpServer/elicitation/request"
            if params["_meta"]["codex_approval_kind"] == "mcp_tool_call" =>
        {
            Some(tool(params, calls))
        }
        _ => None,
    }
}

fn decide(approval: &mut Approval, decision: &Value) {
    let answer = json!({"decision":decision});
    match decision.as_str() {
        Some("accept") => approval.offer("allow_once", "Allow Once", answer),
        Some("acceptForSession") => {
            approval.offer("allow_always", "Allow for This Chat", answer);
        }
        Some("decline") => approval.offer("reject_once", "Reject", answer),
        Some("cancel") => approval.offer("reject_once", "Reject and Stop", answer),
        _ => {
            if decision.get("acceptWithExecpolicyAmendment").is_some() {
                approval.offer("allow_always", "Always Allow This Command", answer);
            } else if let Some(change) = decision.get("applyNetworkPolicyAmendment") {
                let change = &change["network_policy_amendment"];
                let host = line(change["host"].as_str().unwrap_or("this host"));
                if change["action"] == "allow" {
                    approval.offer("allow_always", &format!("Always Allow {host}"), answer);
                } else {
                    approval.offer("reject_always", &format!("Always Block {host}"), answer);
                }
            }
        }
    }
}

fn command(params: &Value, item: &str, calls: &BTreeMap<String, Value>) -> Approval {
    // One command can ask several times, each time for another part of it.
    let id = match params["approvalId"].as_str() {
        Some(part) => format!("{item}:{part}"),
        None => item.to_owned(),
    };
    let network = &params["networkApprovalContext"];
    let (title, kind, mut input) = codex_items::command(
        params["command"].as_str().unwrap_or_default(),
        &params["cwd"],
        &params["commandActions"],
    );
    let title = if title.is_empty() {
        line(&format!(
            "Network access to {}",
            network["host"].as_str().unwrap_or("an unknown host")
        ))
    } else {
        title
    };
    if !network.is_null() {
        input["network"] = network.clone();
    }
    // The call alone would hide that this question is about the network.
    let new = json!({"toolCallId":id,"title":title,"kind":kind,"rawInput":input});
    let known = if network.is_null() { id.as_str() } else { "" };
    let new = if network.is_null() {
        new
    } else {
        let mut new = new;
        new["toolCallId"] = json!(format!("{id}:network"));
        new
    };
    let mut approval = Approval::new(
        shown(calls, known, &params["reason"], new),
        json!({"decision":"cancel"}),
    );
    let usual = json!(["accept", "acceptForSession", "decline"]);
    let offered = params["availableDecisions"]
        .as_array()
        .filter(|decisions| !decisions.is_empty())
        .or(usual.as_array());
    for decision in offered.into_iter().flatten() {
        decide(&mut approval, decision);
    }
    approval
}

fn tool(params: &Value, calls: &BTreeMap<String, Value>) -> Approval {
    let meta = &params["_meta"];
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let title = format!(
        "mcp__{}__{}",
        text(&params["serverName"]),
        text(&meta["tool_name"])
    );
    let input = if meta["tool_params"].is_null() {
        json!({})
    } else {
        meta["tool_params"].clone()
    };
    // The question does not name its call. Only one with the same tool and the
    // same arguments may stand for it.
    let id = calls
        .iter()
        .find(|(_, call)| call["title"] == title && call["rawInput"] == input)
        .map_or_else(
            || format!("approval:{}", uuid::Uuid::new_v4()),
            |(id, _)| id.clone(),
        );
    let new = json!({"toolCallId":id,"title":title,"kind":"other","rawInput":input});
    let mut approval = Approval::new(
        shown(calls, &id, &Value::Null, new),
        json!({"action":"cancel"}),
    );
    let accept = |meta: Value| json!({"action":"accept","content":null,"_meta":meta});
    let persist = |scope: &str| {
        meta["persist"] == scope
            || meta["persist"]
                .as_array()
                .is_some_and(|scopes| scopes.iter().any(|s| s == scope))
    };
    approval.offer("allow_once", "Allow Once", accept(Value::Null));
    if persist("session") {
        approval.offer(
            "allow_always",
            "Allow for This Chat",
            accept(json!({"persist":"session"})),
        );
    }
    if persist("always") {
        approval.offer(
            "allow_always",
            "Always Allow This Tool",
            accept(json!({"persist":"always"})),
        );
    }
    approval.offer("reject_once", "Reject", json!({"action":"decline"}));
    approval
}

/// Forms, links and sign-in requests have no place in the chat. Codex is told
/// so at once instead of waiting for somebody.
pub(super) fn unanswerable(id: &Value, method: &str) -> Value {
    match method {
        "mcpServer/elicitation/request" => json!({"id":id,"result":{"action":"decline"}}),
        "item/tool/requestUserInput" => json!({"id":id,"result":{"answers":{}}}),
        _ => json!({"id":id,"error":{"code":-32601,"message":"Not supported by Alera"}}),
    }
}
