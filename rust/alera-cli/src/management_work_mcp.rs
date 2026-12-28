//! Tools a Bot steers its workers with: what it sent, what is done, what
//! changed, what was said, and how Alera itself is.
use crate::management_room_mcp::{self as room, RoomLookup};
use alera_core::runtime::BotRequirementState;
use serde_json::{json, Map, Value};

pub(crate) const CHANGES: &str = "alera.get_assignment_changes";
pub(crate) const CLOSE: &str = "alera.close_agent";
pub(crate) const HEALTH: &str = "alera.get_health";
pub(crate) const MODELS: &str = "alera.list_agent_models";
const MAX_REORDERED: usize = 50;

#[derive(Debug, PartialEq)]
pub(crate) enum WorkRequest {
    ListSent {
        assignment_id: Option<String>,
        limit: usize,
    },
    CancelSent {
        message_id: String,
    },
    ReorderSent {
        assignment_id: String,
        message_ids: Vec<String>,
    },
    SetRequirement {
        assignment_id: String,
        requirement_id: String,
        state: BotRequirementState,
        note: Option<String>,
    },
    Changes {
        assignment_id: String,
    },
    CloseAgent {
        workspace_id: String,
        tab_id: String,
        handle: String,
    },
    AgentModels {
        profile_id: String,
        query: Option<String>,
    },
    Health,
    SearchRoom(RoomLookup),
}

/// These read files, so they are answered away from the server actor.
pub(crate) fn is_lookup(name: &str) -> bool {
    matches!(name, CHANGES | CLOSE | HEALTH | MODELS)
}

pub(crate) fn catalog() -> Vec<Value> {
    let id = || json!({"type":"string","format":"uuid"});
    let name = || json!({"type":"string","minLength":1,"maxLength":256});
    let tool = |name: &str, description: &str, props: Value, required: &[&str], read_only: bool| {
        json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":read_only,"destructiveHint":false}})
    };
    vec![
        tool("alera.list_sent_messages","List what this Bot sent to its workers with alera.message_worker. First comes what still waits, in the order it will leave, then the rest, newest first. deliveryStatus is queued, sending, delivered, answered, failed, cancelled or uncertain, and reason says why it waits or failed. An uncertain message may have arrived, so never send it again without looking. Delivered does not mean done.",
            json!({"assignmentId":id(),"limit":{"type":"integer","minimum":1,"maximum":100,"default":50}}),&[],true),
        tool("alera.cancel_sent_message","Take back a message of alera.message_worker that is still queued. One that left already stays, and the answer says so.",
            json!({"messageId":id()}),&["messageId"],false),
        tool("alera.reorder_sent_messages","Change the order in which queued messages of this Bot to one worker leave. messageIds names them in the new order. Messages of the user keep their places. Nothing changes if one of them has left already.",
            json!({"assignmentId":id(),"messageIds":{"type":"array","minItems":2,"maxItems":MAX_REORDERED,"uniqueItems":true,"items":id()}}),
            &["assignmentId","messageIds"],false),
        tool("alera.set_requirement_state","Record how far one requirement of an assignment is. alera.get_assignment lists them: the task and every later message to the worker. Set done only after you checked the result yourself; a report of the worker is not enough, and Alera never sets it.",
            json!({"assignmentId":id(),"requirementId":id(),"state":{"type":"string","enum":["notStarted","inProgress","done"]},"note":{"type":"string","minLength":1,"maxLength":500}}),
            &["assignmentId","requirementId","state"],false),
        tool(CHANGES,"Show what happened in the worktree since an assignment of this Bot began: commits, changed files, what is not committed, and what is not pushed as far as this computer knows. The user or other Agents may have made some of it, and uncommitted changes can be older. Test results are only what the worker reported. Alera does not know what was deployed.",
            json!({"assignmentId":id()}),&["assignmentId"],true),
        tool(CLOSE,"Close an Agent the user asked to close: its program ends and its tab goes away, while its files and its conversation stay. Use the exact values from alera.list_agents or alera.list_assignments, and only for an Agent the user named; never decide yourself which one to close, and ask when it is not clear which one is meant. When the Agent still works or waits for an answer, Alera asks the user in the group chat and closes it only after they agreed. Otherwise it is closed at once, also when its worktree has uncommitted changes, which stay as they are: the answer says how many files, so tell the user. Works only in a chat of the group chat. To only interrupt an Agent use alera.propose_terminal_input instead.",
            json!({"workspaceId":name(),"tabId":name(),"handle":name()}),&["workspaceId","tabId","handle"],false),
        tool(MODELS,"List the models and thinking levels one Agent of alera.list_agent_profiles can be started with, for model and effort of alera.propose_worker. Look here before you name a model, because the lists change. query keeps the models whose id or name contains it. The first look asks the program of the Agent and can take some seconds.",
            json!({"profileId":name(),"query":name()}),&["profileId"],true),
        tool(HEALTH,"Show how Alera itself is: versions, uptime, relay, connected apps and phones, Terminals and Agents, and recent warnings and errors of the Host without private data.",
            json!({}),&[],true),
        room::definition(),
    ]
}

pub(crate) fn argument_names(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "alera.list_sent_messages" => &["assignmentId", "limit"],
        "alera.cancel_sent_message" => &["messageId"],
        "alera.reorder_sent_messages" => &["assignmentId", "messageIds"],
        "alera.set_requirement_state" => &["assignmentId", "requirementId", "state", "note"],
        CHANGES => &["assignmentId"],
        CLOSE => &["workspaceId", "tabId", "handle"],
        HEALTH => &[],
        MODELS => &["profileId", "query"],
        room::SEARCH => room::NAMES,
        _ => return None,
    })
}

fn uuid(value: Option<&Value>) -> Result<String, &'static str> {
    value
        .and_then(Value::as_str)
        .filter(|value| uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == *value))
        .map(str::to_owned)
        .ok_or("Expected a canonical UUID")
}

impl WorkRequest {
    /// The names of the arguments were checked before.
    pub(crate) fn parse(name: &str, args: &Map<String, Value>) -> Result<Self, &'static str> {
        let assignment_id = || uuid(args.get("assignmentId"));
        let exact = |key: &str| {
            args.get(key)
                .and_then(Value::as_str)
                .filter(|value| {
                    !value.trim().is_empty()
                        && value.len() <= 256
                        && !value.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .ok_or("Required exact management identifier is missing")
        };
        Ok(match name {
            "alera.list_sent_messages" => Self::ListSent {
                assignment_id: args
                    .get("assignmentId")
                    .map(|id| uuid(Some(id)))
                    .transpose()?,
                limit: match args.get("limit") {
                    None => 50,
                    Some(value) => value
                        .as_u64()
                        .filter(|n| (1..=100).contains(n))
                        .ok_or("Invalid message limit")?
                        as usize,
                },
            },
            "alera.cancel_sent_message" => Self::CancelSent {
                message_id: uuid(args.get("messageId"))?,
            },
            "alera.reorder_sent_messages" => {
                let ids = args.get("messageIds").and_then(Value::as_array);
                let message_ids = ids
                    .filter(|ids| (2..=MAX_REORDERED).contains(&ids.len()))
                    .ok_or("Expected 2-50 message IDs")?
                    .iter()
                    .map(|id| uuid(Some(id)))
                    .collect::<Result<Vec<_>, _>>()?;
                Self::ReorderSent {
                    assignment_id: assignment_id()?,
                    message_ids,
                }
            }
            "alera.set_requirement_state" => Self::SetRequirement {
                assignment_id: assignment_id()?,
                requirement_id: uuid(args.get("requirementId"))?,
                state: args
                    .get("state")
                    .and_then(|state| serde_json::from_value(state.clone()).ok())
                    .ok_or("Expected notStarted, inProgress or done")?,
                note: args
                    .get("note")
                    .map(|note| {
                        note.as_str()
                            .map(str::trim)
                            .filter(|note| !note.is_empty() && note.chars().count() <= 500)
                            .map(str::to_owned)
                            .ok_or("Expected a note of 1-500 characters")
                    })
                    .transpose()?,
            },
            CLOSE => Self::CloseAgent {
                workspace_id: exact("workspaceId")?,
                tab_id: exact("tabId")?,
                handle: exact("handle")?,
            },
            MODELS => Self::AgentModels {
                profile_id: exact("profileId")?,
                query: args.get("query").map(|_| exact("query")).transpose()?,
            },
            CHANGES => Self::Changes {
                assignment_id: assignment_id()?,
            },
            HEALTH => Self::Health,
            room::SEARCH => Self::SearchRoom(RoomLookup::parse(args)?),
            _ => return Err("Unknown management tool"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_mcp::ExtraRequest;

    #[test]
    fn every_tool_checks_its_arguments() {
        const ID: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";
        let ok = |name: &str, args: Value| ExtraRequest::parse(name, &args).is_ok();
        for tool in catalog() {
            let name = tool["name"].as_str().unwrap();
            let names = argument_names(name).unwrap();
            let props = tool["inputSchema"]["properties"].as_object().unwrap();
            assert_eq!(props.len(), names.len(), "{name}");
            assert!(names.iter().all(|key| props.contains_key(*key)), "{name}");
            assert!(!ok(name, json!({"command":"dir"})), "{name}");
        }
        assert!(ok("alera.list_sent_messages", json!({})));
        assert!(ok(HEALTH, json!({})));
        assert!(ok(MODELS, json!({"profileId":"p","query":"gpt"})));
        assert!(!ok(MODELS, json!({"query":"gpt"})));
        assert!(!ok(MODELS, json!({"profileId":"p","query":""})));
        assert!(ok(CHANGES, json!({"assignmentId":ID})));
        assert!(!ok(room::SEARCH, json!({})));
        assert!(!ok(room::SEARCH, json!({"limit":5})));
        assert!(!ok(room::SEARCH, json!({"text":"a","limit":51})));
        assert!(!ok(room::SEARCH, json!({"from":"yesterday"})));
        assert!(!ok(
            room::SEARCH,
            json!({"author":"user","agentType":"codex"})
        ));
        assert!(ok(
            room::SEARCH,
            json!({"author":"worker","agentType":"codex","from":"2026-01-31T00:00:00+08:00"})
        ));
        assert!(!ok(CHANGES, json!({"assignmentId":"x"})));
        assert!(ok("alera.cancel_sent_message", json!({"messageId":ID})));
        let order = |ids: Value| json!({"assignmentId":ID,"messageIds":ids});
        assert!(ok(
            "alera.reorder_sent_messages",
            order(json!([ID, ID.replace('2', "3")]))
        ));
        assert!(!ok("alera.reorder_sent_messages", order(json!([ID]))));
        let set = |state: &str| json!({"assignmentId":ID,"requirementId":ID,"state":state});
        assert!(ok("alera.set_requirement_state", set("inProgress")));
        assert!(!ok("alera.set_requirement_state", set("reported")));
    }
}
