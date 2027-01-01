//! When the lead goes on in a new conversation. Only a newer Host sends it.
use serde_json::Value;

/// A lasting rule the user gave the lead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeadRule {
    pub id: String,
    pub topic: String,
    pub text: String,
    /// The message of the user it comes from.
    pub source_message_id: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FreshChat {
    /// `off`, `remind` or `auto`.
    pub mode: String,
    pub compactions: u64,
    pub growth_percent: u64,
    pub fill_percent: u64,
    /// Compactions of the conversation so far.
    pub count: u64,
    /// `compactions` or `growth`, with the number that made it due.
    pub due: Option<(String, u64)>,
    /// The user agreed, and the Host waits for a suitable moment.
    pub approved: bool,
    /// What the Host still waits for before it does it by itself.
    pub waits_for: Vec<String>,
    /// What even the button has to wait for.
    pub blocked_now: Vec<String>,
    /// Why the last automatic attempt failed.
    pub failure: Option<String>,
    /// The Host tries no more by itself.
    pub stopped: bool,
    /// The rules in force.
    pub rules: Vec<LeadRule>,
}

impl LeadRule {
    fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        Some(Self {
            id: value["id"].as_str()?.to_owned(),
            topic: text("topic"),
            text: text("text"),
            source_message_id: text("sourceMessageId"),
            created_at: text("createdAt"),
        })
    }
}

impl FreshChat {
    pub fn read(value: &Value) -> Option<Self> {
        let words = |key: &str| {
            let list = value[key].as_array().into_iter().flatten();
            list.filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let number = |key: &str| value[key].as_u64().unwrap_or_default();
        let due = &value["due"];
        Some(Self {
            mode: value["mode"].as_str()?.to_owned(),
            compactions: number("compactions"),
            growth_percent: number("growthPercent"),
            fill_percent: number("fillPercent"),
            count: number("count"),
            due: due["kind"]
                .as_str()
                .map(|kind| (kind.to_owned(), due["value"].as_u64().unwrap_or_default())),
            approved: value["approved"] == true,
            waits_for: words("waitsFor"),
            blocked_now: words("blockedNow"),
            failure: value["failure"].as_str().map(str::to_owned),
            stopped: value["stopped"] == true,
            rules: value["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(LeadRule::read)
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_a_host_says_about_a_new_conversation() {
        assert_eq!(FreshChat::read(&Value::Null), None);
        let read = FreshChat::read(&json!({"mode":"remind","count":20,
            "due":{"kind":"compactions","value":20},"waitsFor":["notFull"]}))
        .unwrap();
        assert_eq!(read.due, Some(("compactions".to_owned(), 20)));
        assert_eq!(read.waits_for, ["notFull"]);
        assert!(!read.approved);
        assert!(read.rules.is_empty());
    }

    #[test]
    fn reads_the_rules_in_force() {
        let read = FreshChat::read(&json!({"mode":"remind","rules":[
            {"id":"r","topic":"Pushing","text":"Ask first.","sourceMessageId":"m",
             "createdAt":"2026-12-31T08:00:00Z"},{"topic":"no id"}]}))
        .unwrap();
        assert_eq!(read.rules.len(), 1);
        assert_eq!(read.rules[0].source_message_id, "m");
    }
}
