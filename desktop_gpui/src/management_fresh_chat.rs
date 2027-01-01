//! When the lead goes on in a new conversation. Only a newer Host sends it.
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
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
    }
}
