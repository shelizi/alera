//! Display-safe profile totals from the authenticated local App route.
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageProvider {
    Claude,
    Codex,
    Grok,
}

impl UsageProvider {
    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Grok => "grok",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Grok => "Grok Build",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageProfileStatus {
    Ok,
    Partial,
    Missing,
    Unavailable,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsageProfileRow {
    pub provider: UsageProvider,
    pub slot: u8,
    pub status: UsageProfileStatus,
    pub tokens: u64,
    pub known_cost_usd: f64,
    pub unpriced_records: u64,
    pub sessions: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsageProfiles {
    version: u8,
    pub since_day: String,
    pub until_day: String,
    pub profiles: Vec<UsageProfileRow>,
    pub models: Option<Vec<UsageModelRow>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageModelFamily {
    ClaudeHaiku,
    ClaudeOpus,
    ClaudeSonnet,
    Gpt5,
    Gpt5Codex,
    Grok4,
    Other,
}

impl UsageModelFamily {
    fn allowed_for(self, provider: UsageProvider) -> bool {
        use UsageModelFamily::*;
        matches!(
            (provider, self),
            (_, Other)
                | (
                    UsageProvider::Claude,
                    ClaudeHaiku | ClaudeOpus | ClaudeSonnet
                )
                | (UsageProvider::Codex, Gpt5 | Gpt5Codex)
                | (UsageProvider::Grok, Grok4)
        )
    }

    pub fn label(self, locale: crate::native_i18n::UiLocale) -> String {
        match self {
            Self::ClaudeHaiku => "Claude Haiku".into(),
            Self::ClaudeOpus => "Claude Opus".into(),
            Self::ClaudeSonnet => "Claude Sonnet".into(),
            Self::Gpt5 => "GPT-5".into(),
            Self::Gpt5Codex => "GPT-5 Codex".into(),
            Self::Grok4 => "Grok 4".into(),
            Self::Other => crate::native_i18n::tr(locale, "Other or Unknown Model"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsageModelRow {
    pub provider: UsageProvider,
    pub family: UsageModelFamily,
    pub tokens: u64,
    pub known_cost_usd: f64,
    pub unpriced_records: u64,
}

pub fn parse_usage_profiles(value: Value, days: u8) -> Result<UsageProfiles, &'static str> {
    let error = "Invalid local usage profile summary";
    if !matches!(days, 7 | 30 | 90) {
        return Err(error);
    }
    let data: UsageProfiles = serde_json::from_value(value).map_err(|_| error)?;
    let date = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| error);
    let start = date(&data.since_day)?;
    let end = date(&data.until_day)?;
    let mut slots = HashSet::new();
    let mut families = HashSet::new();
    if !matches!(
        (data.version, data.models.is_some()),
        (1, false) | (2, true)
    ) || data.profiles.len() > 128
        || (end - start).num_days() != i64::from(days) - 1
        || data.profiles.iter().any(|r| {
            r.slot > 128
                || !slots.insert((r.provider, r.slot))
                || !(r.known_cost_usd.is_finite() && r.known_cost_usd >= 0.)
                || (r.status == UsageProfileStatus::Missing
                    && (r.tokens != 0
                        || r.sessions != 0
                        || r.known_cost_usd != 0.
                        || r.unpriced_records != 0))
        })
    {
        return Err(error);
    }
    if let Some(models) = &data.models {
        // Claude: 3 known + other, Codex: 2 + other, Grok: 1 + other.
        if models.len() > 9
            || models.iter().any(|row| {
                !row.family.allowed_for(row.provider)
                    || !families.insert((row.provider, row.family))
                    || !(row.known_cost_usd.is_finite() && row.known_cost_usd >= 0.)
            })
        {
            return Err(error);
        }
    }
    Ok(data)
}

/// The panel is transient: a close/period change invalidates its request
/// even when a later panel opens on the same period.
#[derive(Debug, Default)]
pub struct UsageProfilePanel {
    pub state: UsageProfilePanelState,
    epoch: u64,
}

#[derive(Debug, Default)]
pub enum UsageProfilePanelState {
    #[default]
    Closed,
    Loading,
    Loaded(UsageProfiles),
    Unavailable,
}

impl UsageProfilePanel {
    pub fn open(&mut self) -> u64 {
        self.epoch = self.epoch.wrapping_add(1);
        self.state = UsageProfilePanelState::Loading;
        self.epoch
    }

    pub fn close(&mut self) {
        self.state = UsageProfilePanelState::Closed;
    }

    pub fn finish(&mut self, epoch: u64, result: Option<UsageProfiles>) -> bool {
        if self.epoch != epoch || !matches!(self.state, UsageProfilePanelState::Loading) {
            return false;
        }
        self.state = result.map_or(
            UsageProfilePanelState::Unavailable,
            UsageProfilePanelState::Loaded,
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        json!({
            "version":1, "sinceDay":"2026-12-12", "untilDay":"2026-12-18",
            "profiles":[{"provider":"claude","slot":1,"status":"ok","tokens":0,"knownCostUsd":0,"unpricedRecords":0,"sessions":0}]
        })
    }

    #[test]
    fn local_usage_profiles_reject_unexpected_sensitive_fields_and_wrong_period() {
        assert!(parse_usage_profiles(fixture(), 7).is_ok());
        assert!(parse_usage_profiles(fixture(), 30).is_err());
        let mut response = fixture();
        response["profiles"][0]["accountId"] = json!("synthetic-id");
        assert!(parse_usage_profiles(response, 7).is_err());
        let mut response = fixture();
        let copy = response["profiles"][0].clone();
        response["profiles"].as_array_mut().unwrap().push(copy);
        assert!(parse_usage_profiles(response, 7).is_err());
    }

    #[test]
    fn local_usage_models_keep_v1_compatibility_and_reject_unknown_wire_fields() {
        assert!(parse_usage_profiles(fixture(), 7).unwrap().models.is_none());
        let mut response = fixture();
        response["version"] = json!(2);
        assert!(parse_usage_profiles(response.clone(), 7).is_err());
        response["models"] = json!([
            {"provider":"claude","family":"claudeSonnet","tokens":48,"knownCostUsd":0.5,"unpricedRecords":2},
            {"provider":"codex","family":"other","tokens":7,"knownCostUsd":0,"unpricedRecords":1},
        ]);
        assert_eq!(
            parse_usage_profiles(response.clone(), 7)
                .unwrap()
                .models
                .unwrap()
                .len(),
            2
        );
        let mut invalid = response.clone();
        invalid["models"][0]["family"] = json!("CUSTOM-PRIVATE-MODEL");
        assert!(parse_usage_profiles(invalid, 7).is_err());
        let mut invalid = response.clone();
        invalid["models"][0]["provider"] = json!("grok");
        assert!(parse_usage_profiles(invalid, 7).is_err());
        let mut invalid = response.clone();
        invalid["models"][0]["sessions"] = json!(1);
        assert!(parse_usage_profiles(invalid, 7).is_err());
        let mut invalid = response.clone();
        let copy = invalid["models"][0].clone();
        invalid["models"].as_array_mut().unwrap().push(copy);
        assert!(parse_usage_profiles(invalid, 7).is_err());
        response["version"] = json!(1);
        assert!(parse_usage_profiles(response, 7).is_err());
    }

    #[test]
    fn local_usage_profiles_controls_are_translated_in_all_four_locales() {
        use crate::native_i18n::{tr, UiLocale};
        for text in [
            "Load Usage Profiles",
            "Hide Usage Profiles",
            "Loading Usage Profiles",
            "Local usage profiles unavailable",
            "Numbers follow the local profile order for this result.",
            "No local usage profiles",
            "Default Usage Profile",
            "Usage Profile",
            "Profile data unavailable",
            "Usage Tokens",
            "Known Estimated Cost",
            "Unpriced Records",
            "Profile data is incomplete",
            "Model Usage",
            "Other or Unknown Model",
            "No recorded model usage",
            "Model totals may be incomplete",
        ] {
            for locale in UiLocale::ALL {
                let translated = tr(locale, text);
                assert!(!translated.is_empty());
                if locale != UiLocale::English {
                    assert_ne!(translated, text, "{locale:?}: {text}");
                }
            }
        }
    }

    #[test]
    fn local_usage_profiles_discard_closed_or_reopened_response() {
        let mut panel = UsageProfilePanel::default();
        let old = panel.open();
        panel.close();
        assert!(!panel.finish(old, None));
        let current = panel.open();
        assert!(!panel.finish(old, parse_usage_profiles(fixture(), 7).ok()));
        assert!(panel.finish(current, parse_usage_profiles(fixture(), 7).ok()));
        let UsageProfilePanelState::Loaded(data) = &panel.state else {
            panic!("expected real data")
        };
        assert_eq!(data.profiles[0].tokens, 0);
    }
}
