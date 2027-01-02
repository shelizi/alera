//! How long the provider still has a conversation in its prompt cache, and when
//! the Host asks so that it stays there.
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheBasis {
    Reported,
    Estimated,
    /// The user entered the time. Nobody found it out.
    Configured,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cache {
    /// None when nobody knows.
    pub expires_at: Option<DateTime<Utc>>,
    pub basis: CacheBasis,
    /// The size of the conversation.
    pub tokens: Option<u64>,
    /// Whether the Host asks before it ends, or else why not.
    pub keeping: bool,
    pub stopped: Option<String>,
}

impl Cache {
    pub fn read(value: &Value) -> Option<Self> {
        value.as_object()?;
        let at = value["expiresAt"].as_str();
        Some(Self {
            expires_at: at.and_then(|at| at.parse().ok()),
            basis: match value["basis"].as_str() {
                Some("reported") => CacheBasis::Reported,
                Some("configured") => CacheBasis::Configured,
                _ => CacheBasis::Estimated,
            },
            tokens: value["contextTokens"].as_u64(),
            keeping: value["keeping"] == true,
            stopped: value["stopped"].as_str().map(str::to_owned),
        })
    }

    /// Zero once it is over.
    pub fn left(&self, now: DateTime<Utc>) -> Option<Duration> {
        let left = self.expires_at?.signed_duration_since(now);
        Some(left.to_std().unwrap_or_default())
    }

    /// What the sign says about it, one line for each.
    pub fn about(&self, over: bool) -> Vec<&'static str> {
        let mut lines = Vec::new();
        if self.expires_at.is_some() {
            lines.push(if over {
                "The provider has probably dropped this conversation from its cache."
            } else {
                "Time until the provider drops this conversation from its cache."
            });
            lines.push(match self.basis {
                CacheBasis::Configured => "By your setting, not found out.",
                CacheBasis::Reported => "Reported by the Agent.",
                CacheBasis::Estimated => "Estimated.",
            });
        }
        lines.extend(match self.stopped.as_deref() {
            _ if self.keeping => Some("Alera asks before it ends."),
            Some("missed") => {
                Some("Not kept alive: the last request did not come from the cache.")
            }
            Some("idleUser") => Some("Not kept alive: you wrote nothing for a while."),
            Some("noOpenWork") => Some("Not kept alive: no work is open."),
            Some("off") => Some("Not kept alive: switched off in the settings."),
            _ => None,
        });
        lines
    }
}

/// Until the shown time changes: once a minute, near the end more often.
pub fn next_change(left: Duration) -> Option<Duration> {
    let step = if left < Duration::from_secs(300) { 10_000 } else { 60_000 };
    let rest = left.as_millis() as u64 % step;
    (!left.is_zero()).then(|| Duration::from_millis(rest + 20))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeepWarm {
    pub enabled: bool,
    /// Without a message of the user for so long, nothing is kept alive.
    pub idle_hours: u64,
    /// Silent work of a Bot is looked at after so long.
    pub silent_minutes: u64,
    pub checks_today: u64,
    pub agents: Vec<KeepWarmAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeepWarmAgent {
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    /// None until somebody entered any.
    pub minutes: Option<u64>,
    /// Whether the time its cache lives was found out.
    pub known: bool,
}

impl KeepWarm {
    pub fn read(value: &Value) -> Option<Self> {
        value.as_object()?;
        let agents = value["agents"].as_array().into_iter().flatten();
        Some(Self {
            enabled: value["enabled"] == true,
            idle_hours: value["idleHours"].as_u64().unwrap_or(5),
            silent_minutes: value["silentMinutes"].as_u64().unwrap_or(20),
            checks_today: value["checksToday"].as_u64().unwrap_or(0),
            agents: agents
                .filter_map(|agent| {
                    let kind = agent["agentType"].as_str()?;
                    Some(KeepWarmAgent {
                        kind: kind.to_owned(),
                        name: agent["name"].as_str().unwrap_or(kind).to_owned(),
                        enabled: agent["enabled"] == true,
                        minutes: agent["minutes"].as_u64(),
                        known: agent["known"] == true,
                    })
                })
                .collect(),
        })
    }
}

/// A number that can be entered.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CheckNumber {
    WakesADay,
    RemindMinutes,
    MergeMinutes,
    ReportCount,
    /// After how many minutes this kind of Agent is asked.
    Agent(String),
    IdleHours,
    SilentMinutes,
}

impl CheckNumber {
    /// What the Host takes. What does not fit goes to the nearest that does.
    fn range(&self) -> (u64, u64) {
        match self {
            Self::WakesADay => (10, 1000),
            Self::RemindMinutes => (5, 240),
            Self::MergeMinutes => (0, 60),
            Self::ReportCount => (1, 20),
            Self::Agent(_) => (2, 240),
            Self::IdleHours => (1, 24),
            Self::SilentMinutes => (5, 120),
        }
    }

    /// What is meant by this text. Only the minutes of an Agent may be empty,
    /// which brings back their default.
    pub fn entered(&self, text: &str, before: Option<u64>) -> Option<u64> {
        let digits = text.chars().filter(char::is_ascii_digit).collect::<String>();
        let (least, most) = self.range();
        match digits.parse::<u64>() {
            Ok(number) => Some(number.clamp(least, most)),
            Err(_) if digits.is_empty() && matches!(self, Self::Agent(_)) => None,
            Err(_) if digits.is_empty() => before,
            Err(_) => Some(most),
        }
    }

    pub fn request(&self, value: Option<u64>) -> (&'static str, Value) {
        match self {
            Self::WakesADay => ("setBotWakesADay", json!({"limit":value})),
            Self::RemindMinutes => ("setRoomReminder", json!({"minutes":value})),
            Self::MergeMinutes => ("setLeadReportDelay", json!({"mergeMinutes":value})),
            Self::ReportCount => ("setLeadReportDelay", json!({"reportCount":value})),
            Self::Agent(kind) => {
                ("setRoomKeepWarm", json!({"agents":{kind:{"minutes":value}}}))
            }
            Self::IdleHours => ("setRoomKeepWarm", json!({"idleHours":value})),
            Self::SilentMinutes => ("setRoomKeepWarm", json!({"silentMinutes":value})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_cache_counts_down_only_to_a_known_end() {
        let now = "2026-12-28T10:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let cache = |at: Value| Cache::read(&json!({"expiresAt":at,"contextTokens":186_000}));
        let left = |at| cache(at).unwrap().left(now);
        let minutes = |count: u64| Duration::from_secs(count * 60);
        assert_eq!(left(json!("2026-12-28T10:42:00Z")), Some(minutes(42)));
        assert_eq!(left(json!("2026-12-28T09:00:00Z")), Some(Duration::ZERO));
        assert_eq!(left(Value::Null), None);
        assert!(cache(Value::Null).unwrap().about(false).is_empty());
        assert_eq!(Cache::read(&Value::Null), None);
        let ms = Duration::from_millis;
        assert_eq!(next_change(ms(42 * 60_000 + 5_000)), Some(ms(5_020)));
        assert_eq!(next_change(ms(64_000)), Some(ms(4_020)));
        assert_eq!(next_change(Duration::ZERO), None);
    }

    #[test]
    fn management_cache_says_where_its_time_comes_from() {
        let about = |more: Value| {
            let mut cache = json!({"expiresAt":"2026-12-28T10:00:00Z"});
            for (key, value) in more.as_object().unwrap() {
                cache[key] = value.clone();
            }
            Cache::read(&cache).unwrap().about(false)[1..].to_vec()
        };
        let asks = "Alera asks before it ends.";
        assert_eq!(about(json!({"keeping":true})), ["Estimated.", asks]);
        assert_eq!(
            about(json!({"basis":"configured","stopped":"noOpenWork"})),
            ["By your setting, not found out.", "Not kept alive: no work is open."]
        );
        assert_eq!(about(json!({"basis":"reported","stopped":"new"})), ["Reported by the Agent."]);
    }

    #[test]
    fn management_checks_take_only_numbers_that_the_host_takes() {
        let grok = CheckNumber::Agent("grok".into());
        assert_eq!(grok.entered(" 40 ", None), Some(40));
        assert_eq!(grok.entered("1", None), Some(2));
        assert_eq!(grok.entered("", Some(40)), None);
        assert_eq!(CheckNumber::WakesADay.entered("", Some(200)), Some(200));
        assert_eq!(CheckNumber::WakesADay.entered("99999999999999999999999", None), Some(1000));
        assert_eq!(
            grok.request(None),
            ("setRoomKeepWarm", json!({"agents":{"grok":{"minutes":null}}}))
        );
        let limit = CheckNumber::WakesADay.request(Some(300));
        assert_eq!(limit, ("setBotWakesADay", json!({"limit":300})));
        assert_eq!(CheckNumber::RemindMinutes.entered("2", Some(10)), Some(5));
        assert_eq!(CheckNumber::MergeMinutes.entered("90", Some(5)), Some(60));
        let count = CheckNumber::ReportCount.request(Some(3));
        assert_eq!(count, ("setLeadReportDelay", json!({"reportCount":3})));
        let remind = CheckNumber::RemindMinutes.request(Some(15));
        assert_eq!(remind, ("setRoomReminder", json!({"minutes":15})));
    }
}
