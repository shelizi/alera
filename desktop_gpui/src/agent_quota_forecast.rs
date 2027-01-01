//! The words and the chart of the forecast that the Host sends with a quota
//! row. Nothing is counted here: every figure comes from the Host.
use crate::native_i18n::{tr, UiLocale};
use serde::Deserialize;

const HOUR_MS: i64 = 3_600_000;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaForecast {
    pub conclusion: String,
    pub period_label: String,
    pub resets_at: Option<i64>,
    pub runs_out_at: Option<i64>,
    pub early_by_ms: Option<i64>,
    pub left_at_reset_percent: Option<f64>,
    pub ahead_percent: Option<f64>,
    pub five_hour_periods_left: Option<f64>,
    pub use_per_period_percent: Option<f64>,
    pub work_samples_needed: Option<u32>,
    pub usual_work: Vec<QuotaWork>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaWork {
    pub model: String,
    pub effort: String,
    pub week_percent: Option<f64>,
    pub five_hour_percent: Option<f64>,
    pub more_until_reset: Option<i64>,
    pub more_now: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaHistory {
    pub from: i64,
    pub to: i64,
    pub even_use: bool,
    pub resets_at: Option<i64>,
    pub points: Vec<QuotaHistoryPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaHistoryPoint {
    pub at: i64,
    pub remaining_percent: f64,
}

impl QuotaHistory {
    /// Points as shares of the width and of the height, from the bottom.
    pub fn shares(&self) -> Vec<(f32, f32)> {
        let span = (self.to - self.from).max(1) as f64;
        self.points
            .iter()
            .map(|point| {
                (
                    ((point.at - self.from) as f64 / span).clamp(0.0, 1.0) as f32,
                    (point.remaining_percent / 100.0).clamp(0.0, 1.0) as f32,
                )
            })
            .collect()
    }
}

/// A date and time as the computer of the user writes them.
pub fn forecast_date(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .map(|date| {
            date.with_timezone(&chrono::Local)
                .format("%-m/%-d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn filled(locale: UiLocale, source: &str, values: &[(&str, String)]) -> String {
    values
        .iter()
        .fold(tr(locale, source), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
}

fn span_text(locale: UiLocale, millis: i64) -> String {
    let rounded = |unit: i64| (millis + unit / 2) / unit;
    let (one, many, count) = if millis >= 48 * HOUR_MS {
        ("1 day", "{count} days", rounded(24 * HOUR_MS))
    } else if millis >= HOUR_MS {
        ("1 hour", "{count} hours", rounded(HOUR_MS))
    } else {
        ("1 minute", "{count} minutes", rounded(60_000).max(1))
    };
    let source = if count == 1 { one } else { many };
    filled(locale, source, &[("count", count.to_string())])
}

fn percent(value: f64) -> String {
    format!("{}", value.round() as i64)
}

impl QuotaForecast {
    /// Whether the quota ends before it is given again.
    pub fn is_warning(&self) -> bool {
        matches!(self.conclusion.as_str(), "runsOut" | "usedUp")
    }

    /// The one line below the quota.
    pub fn conclusion_text(&self, locale: UiLocale) -> String {
        match (
            self.conclusion.as_str(),
            self.runs_out_at,
            self.early_by_ms,
            self.left_at_reset_percent,
        ) {
            ("runsOut", Some(at), Some(early), _) => filled(
                locale,
                "At this pace it runs out around {date}, {span} before the reset",
                &[
                    ("date", forecast_date(at)),
                    ("span", span_text(locale, early)),
                ],
            ),
            ("runsOut", Some(at), None, _) => filled(
                locale,
                "At this pace it runs out around {date}",
                &[("date", forecast_date(at))],
            ),
            ("enough", _, _, Some(left)) => filled(
                locale,
                "Enough until the reset, with about {percent}% left",
                &[("percent", percent(left))],
            ),
            ("enough", _, _, None) => tr(locale, "Enough at this pace"),
            ("usedUp", ..) => tr(locale, "This quota is used up"),
            _ => tr(locale, "Not enough data to estimate yet"),
        }
    }

    /// What the line opens to, all of it estimates.
    pub fn detail_lines(&self, locale: UiLocale) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(ahead) = self.ahead_percent {
            let size = percent(ahead.abs());
            lines.push(if size == "0" {
                tr(locale, "On an even pace")
            } else if ahead > 0.0 {
                filled(
                    locale,
                    "{percent}% ahead of an even pace",
                    &[("percent", size)],
                )
            } else {
                filled(
                    locale,
                    "{percent}% behind an even pace",
                    &[("percent", size)],
                )
            });
        }
        if let Some(count) = self.five_hour_periods_left {
            lines.push(filled(
                locale,
                "Five-hour periods until the reset: {count}",
                &[("count", count.to_string())],
            ));
        }
        if let Some(share) = self.use_per_period_percent {
            lines.push(filled(
                locale,
                "Use about {percent}% of each five-hour period",
                &[("percent", percent(share))],
            ));
        }
        for work in &self.usual_work {
            let mut name = if work.model == "unknown" {
                tr(locale, "Unknown model")
            } else {
                work.model.clone()
            };
            if work.effort != "unknown" && !work.effort.is_empty() {
                name = format!("{name} ({})", work.effort);
            }
            if let Some(share) = work.week_percent {
                lines.push(filled(
                    locale,
                    "{name}: one piece of work takes about {percent}% of the week",
                    &[("name", name.clone()), ("percent", share.to_string())],
                ));
            }
            if let Some(count) = work.more_now {
                lines.push(filled(
                    locale,
                    "{name}: about {count} more fit now",
                    &[("name", name.clone()), ("count", count.to_string())],
                ));
            }
            if let Some(count) = work.more_until_reset {
                lines.push(filled(
                    locale,
                    "{name}: about {count} more fit until the reset",
                    &[("name", name), ("count", count.to_string())],
                ));
            }
        }
        if self.work_samples_needed.is_some() {
            lines.push(tr(
                locale,
                "Not enough finished work to tell what one piece takes",
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forecast(value: serde_json::Value) -> QuotaForecast {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn each_conclusion_has_its_own_line() {
        let early = forecast(serde_json::json!({
            "conclusion": "runsOut",
            "runsOutAt": 1_800_000_000_000_i64,
            "earlyByMs": 72 * HOUR_MS,
        }));
        assert!(early.is_warning());
        assert!(early
            .conclusion_text(UiLocale::English)
            .ends_with("3 days before the reset"));
        assert!(early
            .conclusion_text(UiLocale::TraditionalChinese)
            .contains("3 天"));
        let enough = forecast(serde_json::json!({
            "conclusion": "enough",
            "leftAtResetPercent": 20.4,
        }));
        assert!(!enough.is_warning());
        assert_eq!(
            enough.conclusion_text(UiLocale::English),
            "Enough until the reset, with about 20% left"
        );
        let unknown = forecast(serde_json::json!({"conclusion": "unknown"}));
        assert_eq!(
            unknown.conclusion_text(UiLocale::English),
            "Not enough data to estimate yet"
        );
        assert!(unknown.detail_lines(UiLocale::English).is_empty());
    }

    #[test]
    fn chart_points_are_shares_of_the_week() {
        let history: QuotaHistory = serde_json::from_value(serde_json::json!({
            "from": 0,
            "to": 100,
            "points": [{"at": 50, "remainingPercent": 25.0}],
        }))
        .unwrap();
        assert_eq!(history.shares(), vec![(0.5, 0.25)]);
        assert!(!history.even_use);
    }
}
