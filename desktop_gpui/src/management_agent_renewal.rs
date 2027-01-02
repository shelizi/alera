//! When an Agent of the lead goes on in a new conversation. The Host decides
//! and does everything, only a newer one sends any of this.
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenewalSettings {
    /// `off`, `remind` or `auto`.
    pub mode: String,
    pub content_tokens: u64,
    pub compactions: u64,
    pub jobs: u64,
    pub hours: u64,
}

impl RenewalSettings {
    pub fn read(value: &Value) -> Option<Self> {
        let number = |key: &str| value[key].as_u64().unwrap_or_default();
        Some(Self {
            mode: value["mode"].as_str()?.to_owned(),
            content_tokens: number("contentTokens"),
            compactions: number("compactions"),
            jobs: number("jobs"),
            hours: number("hours"),
        })
    }
}

/// What the Host says about the conversation of one worker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Renewal {
    /// `usable`, `expiring`, `due` or `afterDone`.
    pub state: String,
    pub reason: Option<String>,
    /// Why it went on in a new conversation the last time.
    pub renewed_reason: Option<String>,
}

impl Renewal {
    pub fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| value[key].as_str().map(str::to_owned);
        Some(Self {
            state: text("state")?,
            reason: text("reason"),
            renewed_reason: text("renewedReason"),
        })
    }
}

pub fn reason_words(reason: Option<&str>) -> &'static str {
    match reason {
        Some("expired") => "cache expired",
        Some("compactions") => "compacted many times",
        Some("jobs") => "many jobs",
        _ => "open too long",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_older_host_says_nothing_about_renewal() {
        assert_eq!(RenewalSettings::read(&Value::Null), None);
        assert_eq!(Renewal::read(&Value::Null), None);
        let read = Renewal::read(&json!({"state":"afterDone","reason":"expired"})).unwrap();
        assert_eq!(reason_words(read.reason.as_deref()), "cache expired");
    }
}
