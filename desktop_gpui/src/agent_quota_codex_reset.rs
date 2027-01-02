//! Codex rate-limit reset credits: what the Host reports and the words of
//! Classic for what happened when one was used.
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexResetCredits {
    #[serde(default)]
    pub available_count: i64,
    #[serde(default)]
    pub next_expires_at: Option<i64>,
    #[serde(default)]
    pub offer_revision: String,
    #[serde(default)]
    pub can_consume: bool,
}

/// One use at a time, and the same request ID for an offer until the Host
/// answered for it, so that a repeated try cannot spend a second credit.
#[derive(Default)]
pub struct CodexResetUse {
    busy: bool,
    ids: HashMap<String, String>,
}

impl CodexResetUse {
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// The request ID, or nothing while another use is still running.
    pub fn begin(&mut self, revision: &str, new_id: impl FnOnce() -> String) -> Option<String> {
        if self.busy {
            return None;
        }
        self.busy = true;
        Some(
            self.ids
                .entry(revision.to_owned())
                .or_insert_with(new_id)
                .clone(),
        )
    }

    pub fn finish(&mut self, revision: &str, answered: bool) {
        self.busy = false;
        if answered {
            self.ids.remove(revision);
        }
    }
}

/// The sentence of Classic for the answer of the Host, and whether it was applied.
pub fn outcome_message(answer: &serde_json::Value) -> (&'static str, bool) {
    if answer["status"] != "consumed" {
        return match answer["reason"].as_str() {
            Some("offerChanged") => (
                "Codex reset offer changed. Review the updated credits.",
                false,
            ),
            _ => ("No Codex reset credit is available.", false),
        };
    }
    match answer["outcome"].as_str() {
        Some("reset") => ("Codex rate limit reset applied.", true),
        Some("nothingToReset") => ("Codex has no active rate limit to reset.", false),
        Some("noCredit") => ("No Codex reset credit is available.", false),
        Some("alreadyRedeemed") => ("This Codex reset was already applied.", false),
        _ => ("Codex reset result was unavailable.", false),
    }
}

pub fn expiry_text(next_expires_at: Option<i64>, now_millis: i64) -> Option<String> {
    let remaining = next_expires_at?.saturating_sub(now_millis);
    if remaining <= 0 {
        return Some("Next reset expired".to_owned());
    }
    let minutes = remaining / 60_000;
    let (hours, days) = (minutes / 60, minutes / 1_440);
    Some(if days > 0 {
        format!("Next reset expires in {days}d {}h", hours % 24)
    } else if hours > 0 {
        format!("Next reset expires in {hours}h {}m", minutes % 60)
    } else {
        format!("Next reset expires in {}m", minutes.clamp(1, 59))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_use_at_a_time_and_the_same_id_until_the_host_answers() {
        let mut state = CodexResetUse::default();
        assert_eq!(state.begin("a", || "1".into()).as_deref(), Some("1"));
        assert_eq!(state.begin("a", || "2".into()), None);
        state.finish("a", false);
        assert_eq!(state.begin("a", || "3".into()).as_deref(), Some("1"));
        state.finish("a", true);
        assert_eq!(state.begin("a", || "4".into()).as_deref(), Some("4"));
    }

    #[test]
    fn says_what_classic_says() {
        assert_eq!(
            outcome_message(&json!({"status": "consumed", "outcome": "reset"})),
            ("Codex rate limit reset applied.", true)
        );
        assert_eq!(
            outcome_message(&json!({"status": "rejected", "reason": "offerChanged"})).0,
            "Codex reset offer changed. Review the updated credits."
        );
        assert_eq!(
            expiry_text(Some(0), 1).as_deref(),
            Some("Next reset expired")
        );
        assert_eq!(
            expiry_text(Some(90_000_000), 0).as_deref(),
            Some("Next reset expires in 1d 1h")
        );
        assert_eq!(
            expiry_text(Some(1), 0).as_deref(),
            Some("Next reset expires in 1m")
        );
        assert_eq!(expiry_text(None, 0), None);
    }
}
