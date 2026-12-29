//! The document of the synchronized Bots. Unlike the settings, its fields are
//! checked here too, because it holds text the user wrote for an Agent.
//! Nothing of it may enter an error or a log.
use super::{valid_envelope, PublishConfiguration, MAX_DOCUMENT_BYTES};
use crate::error::ApiError;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

const SCHEMA_VERSION: u64 = 1;
/// The limits of the apps, which count UTF-16 units.
const MAX_NAME: usize = 80;
const MAX_PURPOSE: usize = 500;
const MAX_KEY: usize = 64;
const MAX_CHOICE: usize = 256;
const MAX_AGENTS: usize = 64;

/// A missing field was not shared. Null is a choice, such as no picture.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BotsDocument {
    schema_version: u64,
    /// One field and not a mark on a Bot, so there is never a second lead.
    lead: Option<Lead>,
    group_chat: GroupChat,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lead {
    /// Of the shared Bot. It is not the ID a computer uses for it.
    id: Uuid,
    name: Option<String>,
    purpose: Option<String>,
    avatar: Option<String>,
    #[serde(rename = "pinned")]
    _pinned: Option<bool>,
    agent: Option<Agent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Agent {
    provider: String,
    model: Option<String>,
    effort: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GroupChat {
    #[serde(rename = "asksFirst")]
    _asks_first: Option<bool>,
    #[serde(rename = "undo")]
    _undo: Option<bool>,
    #[serde(rename = "liveReplies")]
    _live_replies: Option<bool>,
    wakes_a_day: Option<i64>,
    automatic_checks: Option<AutomaticChecks>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AutomaticChecks {
    #[serde(rename = "enabled")]
    _enabled: bool,
    idle_hours: i64,
    silent_minutes: i64,
    agents: BTreeMap<String, AgentChecks>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AgentChecks {
    #[serde(rename = "enabled")]
    _enabled: Option<bool>,
    minutes: Option<i64>,
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A short identifier of Alera, so a path does not fit in.
fn key(text: &str) -> bool {
    (1..=MAX_KEY).contains(&text.len())
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

/// A value an Agent offers, such as the name of a model.
fn choice(text: &str) -> bool {
    !text.trim().is_empty() && units(text) <= MAX_CHOICE && !text.chars().any(char::is_control)
}

impl Lead {
    fn valid(&self) -> bool {
        !self.id.is_nil()
            && self.name.as_deref().is_none_or(|name| {
                !name.trim().is_empty()
                    && units(name) <= MAX_NAME
                    && !name.chars().any(char::is_control)
            })
            && self
                .purpose
                .as_deref()
                .is_none_or(|text| units(text) <= MAX_PURPOSE && !text.contains('\0'))
            && self.avatar.as_deref().is_none_or(key)
            && self.agent.as_ref().is_none_or(|agent| {
                key(&agent.provider)
                    && agent.model.as_deref().is_none_or(choice)
                    && agent.effort.as_deref().is_none_or(choice)
            })
    }
}

impl GroupChat {
    fn valid(&self) -> bool {
        self.wakes_a_day.is_none_or(|n| (10..=1000).contains(&n))
            && self.automatic_checks.as_ref().is_none_or(|checks| {
                (1..=24).contains(&checks.idle_hours)
                    && (5..=120).contains(&checks.silent_minutes)
                    && checks.agents.len() <= MAX_AGENTS
                    && checks.agents.iter().all(|(agent, checks)| {
                        key(agent) && checks.minutes.is_none_or(|n| (2..=240).contains(&n))
                    })
            })
    }
}

/// Nothing in this version is a list, and serde would read one as a struct.
fn has_list(value: &Value) -> bool {
    match value {
        Value::Array(_) => true,
        Value::Object(fields) => fields.values().any(has_list),
        _ => false,
    }
}

pub(super) fn validate_bots(request: &PublishConfiguration) -> Result<(), ApiError> {
    let small = serde_json::to_vec(&request.document)
        .map_err(ApiError::internal)?
        .len()
        <= MAX_DOCUMENT_BYTES;
    let valid = small
        && valid_envelope(request)
        && !has_list(&request.document)
        && BotsDocument::deserialize(&request.document).is_ok_and(|document| {
            document.schema_version == SCHEMA_VERSION
                && document.lead.as_ref().is_none_or(Lead::valid)
                && document.group_chat.valid()
        });
    valid.then_some(()).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_bots_configuration",
            "The synchronized Bots have a field, a value or a version this server does not know. Update the server or Alera.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn check(change: impl FnOnce(&mut Value)) -> Result<(), ApiError> {
        let mut document = json!({"schemaVersion":1,
            "lead":{"id":Uuid::new_v4(),"name":"組長","purpose":"Plan first.\nThen check.",
                "avatar":"bug","pinned":true,
                "agent":{"provider":"codex","model":"gpt-5.2","effort":"high"}},
            "groupChat":{"asksFirst":true,"undo":true,"liveReplies":false,"wakesADay":200,
                "automaticChecks":{"enabled":true,"idleHours":5,"silentMinutes":20,
                    "agents":{"claude":{"enabled":null,"minutes":50}}}}});
        change(&mut document);
        validate_bots(&PublishConfiguration {
            operation_id: Uuid::new_v4(),
            expected_revision: None,
            document,
            device_name: "PC".into(),
            summary: String::new(),
        })
    }

    #[test]
    fn what_was_not_shared_may_be_missing() {
        assert!(check(|_| ()).is_ok());
        assert!(check(|all| all["lead"] = Value::Null).is_ok());
        assert!(check(|all| all["lead"] = json!({"id":Uuid::new_v4()})).is_ok());
        assert!(check(|all| all["groupChat"] = json!({})).is_ok());
        assert!(check(|all| all["lead"]["purpose"] = json!("字".repeat(500))).is_ok());
    }

    #[test]
    fn unknown_fields_and_values_out_of_range_are_refused() {
        type Change = fn(&mut Value);
        let wrong: [Change; 18] = [
            |all| all["schemaVersion"] = json!(2),
            |all| all["bots"] = json!([]),
            |all| all["memory"] = json!("notes"),
            |all| all["groupChat"] = Value::Null,
            |all| all["lead"] = json!([all["lead"], all["lead"]]),
            |all| all["groupChat"] = json!([true, true, true, 200, null]),
            |all| all["lead"]["id"] = json!("lead"),
            |all| all["lead"]["workspacePath"] = json!("/srv"),
            |all| all["lead"]["name"] = json!("  "),
            |all| all["lead"]["name"] = json!("a\nb"),
            |all| all["lead"]["purpose"] = json!("字".repeat(501)),
            |all| all["lead"]["avatar"] = json!("C:\\Users\\me\\a.png"),
            |all| all["lead"]["agent"]["provider"] = json!("/usr/bin/codex"),
            |all| all["lead"]["agent"]["model"] = json!("m".repeat(257)),
            |all| all["groupChat"]["wakesADay"] = json!(5000),
            |all| all["groupChat"]["automaticChecks"]["idleHours"] = json!(0),
            |all| all["groupChat"]["automaticChecks"]["agents"]["claude"]["minutes"] = json!(1),
            |all| all["groupChat"]["mcpAutoApprove"] = json!(true),
        ];
        for (index, change) in wrong.into_iter().enumerate() {
            assert!(check(change).is_err(), "{index}");
        }
    }

    #[test]
    fn an_error_never_repeats_the_text() {
        let error = check(|all| all["lead"]["purpose"] = json!("secret".repeat(200)));
        assert!(!format!("{:?}", error.unwrap_err()).contains("secretsecret"));
    }
}
