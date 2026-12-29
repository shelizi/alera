//! The shared document. The cloud checks the same limits
//! (`cloud/src/configuration/bots.rs`).
use alera_core::runtime::{
    is_default_lead_instructions, is_default_lead_name, KeepWarmSettings, LeadAgent, LeadSettings,
};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) const PURPOSE: &str = "purpose";
pub(crate) const AGENT: &str = "agent";
pub(crate) const ASKS_FIRST: &str = "asksFirst";
const NAME: &str = "name";
const AUTOMATIC_CHECKS: &str = "automaticChecks";

/// One line of the review, and where it is in the document.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Item {
    pub id: &'static str,
    pub pointer: &'static str,
}

/// The Agent, its model and its effort are one item, because the model of one
/// Agent means nothing to another.
pub(crate) const ITEMS: [Item; 10] = [
    item(NAME, "/lead/name"),
    item(PURPOSE, "/lead/purpose"),
    item("avatar", "/lead/avatar"),
    item("pinned", "/lead/pinned"),
    item(AGENT, "/lead/agent"),
    item(ASKS_FIRST, "/groupChat/asksFirst"),
    item("undo", "/groupChat/undo"),
    item("liveReplies", "/groupChat/liveReplies"),
    item("wakesADay", "/groupChat/wakesADay"),
    item(AUTOMATIC_CHECKS, "/groupChat/automaticChecks"),
];

const fn item(id: &'static str, pointer: &'static str) -> Item {
    Item { id, pointer }
}

impl Item {
    /// None when it was not shared, or there is no lead.
    pub(crate) fn of<'a>(&self, document: &'a Value) -> Option<&'a Value> {
        document.pointer(self.pointer)
    }

    pub(crate) fn put(&self, document: &mut Value, value: Value) {
        let Some((parent, key)) = self.pointer.rsplit_once('/') else {
            return;
        };
        if let Some(fields) = document.pointer_mut(parent).and_then(Value::as_object_mut) {
            fields.insert(key.to_owned(), value);
        }
    }

    /// The defaults of an app differ only by its language and version.
    pub(crate) fn is_default(&self, value: &Value) -> bool {
        match (self.id, value.as_str()) {
            (NAME, Some(name)) => is_default_lead_name(name),
            (PURPOSE, Some(text)) => is_default_lead_instructions(text),
            _ => false,
        }
    }

    pub(crate) fn same(&self, one: &Value, other: &Value) -> bool {
        if one == other || self.is_default(one) && self.is_default(other) {
            return true;
        }
        match self.id {
            NAME | PURPOSE => one.as_str().map(str::trim) == other.as_str().map(str::trim),
            AUTOMATIC_CHECKS => {
                let read = |value: &Value| checks(value).map(plain);
                matches!((read(one), read(other)), (Some(a), Some(b)) if a == b)
            }
            _ => false,
        }
    }
}

pub(crate) fn checks(value: &Value) -> Option<KeepWarmSettings> {
    KeepWarmSettings::deserialize(value).ok()
}

/// An Agent the user never changed says nothing.
fn plain(mut checks: KeepWarmSettings) -> KeepWarmSettings {
    checks
        .agents
        .retain(|_, agent| agent.enabled.is_some() || agent.minutes.is_some());
    checks
}

pub(crate) fn empty() -> Value {
    json!({"schemaVersion":1,"lead":null,"groupChat":{}})
}

/// The settings of this computer in the same form. `agent` is what the user
/// wants for the lead, which may not be what runs here.
pub(crate) fn of_this_computer(settings: &LeadSettings, agent: Option<&LeadAgent>) -> Value {
    let lead = settings.lead.as_ref().map(|lead| {
        let mut fields = json!({"id":settings.sync_id,"name":lead.name,"purpose":lead.purpose,
            "avatar":lead.avatar,"pinned":lead.pinned});
        if let Some(agent) = agent {
            fields[AGENT] = json!(agent);
        }
        fields
    });
    let mut chat = json!({"undo":settings.undo,"liveReplies":settings.live_replies,
        "wakesADay":settings.wakes_a_day,
        "automaticChecks":plain(settings.automatic_checks.clone())});
    if settings.lead.is_some() {
        chat[ASKS_FIRST] = json!(settings.asks_first);
    }
    json!({"schemaVersion":1,"lead":lead,"groupChat":chat})
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    schema_version: u64,
    lead: Option<Lead>,
    group_chat: GroupChat,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lead {
    id: uuid::Uuid,
    name: Option<String>,
    purpose: Option<String>,
    avatar: Option<String>,
    #[serde(rename = "pinned")]
    _pinned: Option<bool>,
    agent: Option<LeadAgent>,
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
    automatic_checks: Option<Checks>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Checks {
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

fn key(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn line(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.encode_utf16().count() <= max
        && !text.chars().any(char::is_control)
}

impl Lead {
    fn valid(&self) -> bool {
        let choice = |value: &Option<String>| value.as_deref().is_none_or(|text| line(text, 256));
        !self.id.is_nil()
            && self.name.as_deref().is_none_or(|name| line(name, 80))
            && self
                .purpose
                .as_deref()
                .is_none_or(|text| text.encode_utf16().count() <= 500 && !text.contains('\0'))
            && self.avatar.as_deref().is_none_or(key)
            && self.agent.as_ref().is_none_or(|agent| {
                key(&agent.provider) && choice(&agent.model) && choice(&agent.effort)
            })
    }
}

fn has_list(value: &Value) -> bool {
    match value {
        Value::Array(_) => true,
        Value::Object(fields) => fields.values().any(has_list),
        _ => false,
    }
}

/// For both directions, so neither a newer version nor a changed server can
/// put something here that this version does not know.
pub(crate) fn check(document: &Value) -> Result<()> {
    let valid = !has_list(document)
        && Document::deserialize(document).is_ok_and(|document| {
            let chat = &document.group_chat;
            document.schema_version == 1
                && document.lead.as_ref().is_none_or(Lead::valid)
                && chat.wakes_a_day.is_none_or(|n| (10..=1000).contains(&n))
                && chat.automatic_checks.as_ref().is_none_or(|checks| {
                    (1..=24).contains(&checks.idle_hours)
                        && (5..=120).contains(&checks.silent_minutes)
                        && checks.agents.len() <= 64
                        && checks.agents.iter().all(|(agent, checks)| {
                            key(agent) && checks.minutes.is_none_or(|n| (2..=240).contains(&n))
                        })
                })
        });
    ensure!(
        valid,
        "The shared lead settings have something this version does not know. Update Alera on this computer."
    );
    Ok(())
}
