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
    /// A limit of five hours or a day, told with times of day.
    pub short: bool,
    /// The limit of the account that ends first.
    pub soonest: bool,
    pub basis: Option<String>,
    pub previous_period_count: Option<u32>,
    pub accuracy: Option<QuotaAccuracy>,
    pub resets_at: Option<i64>,
    pub runs_out_at: Option<i64>,
    pub early_by_ms: Option<i64>,
    pub left_at_reset_percent: Option<f64>,
    pub ahead_percent: Option<f64>,
    pub daily_target_percent: Option<f64>,
    pub today_used_percent: Option<f64>,
    pub today_left_percent: Option<f64>,
    pub usage_breakdown: Option<QuotaUsageBreakdown>,
    pub five_hour_periods_left: Option<f64>,
    pub use_per_period_percent: Option<f64>,
    pub work_samples_needed: Option<u32>,
    pub work_usage_status: Option<String>,
    pub work_estimate_accuracy: Option<QuotaWorkEstimateAccuracy>,
    pub worker_share_percent: Option<f64>,
    pub usual_work: Vec<QuotaWork>,
}

/// How far off the estimates of a limit were.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaAccuracy {
    pub samples: u32,
    pub error_percent: Option<f64>,
    /// Whether other settings than the built-in ones are in use.
    pub adjusted: bool,
    pub change: Option<String>,
    pub changed_at: Option<i64>,
}

impl QuotaAccuracy {
    fn lines(&self, locale: UiLocale) -> Vec<String> {
        let mut lines = vec![match self.error_percent {
            Some(error) => filled(
                locale,
                "Recent {count} estimates were off by {percent}% on average",
                &[
                    ("count", self.samples.to_string()),
                    ("percent", percent(error)),
                ],
            ),
            None => tr(locale, "Still gathering records"),
        }];
        let change = match self.change.as_deref() {
            Some("adjusted") => Some("Estimates were adjusted on {date}"),
            Some("reverted") => Some("Estimates went back to the defaults on {date}"),
            Some("restored") => Some("Defaults were restored on {date}"),
            _ => None,
        };
        if let (Some(change), Some(at)) = (change, self.changed_at) {
            lines.push(filled(locale, change, &[("date", forecast_date(at))]));
        }
        lines
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaUsageBreakdown {
    pub estimated: bool,
    pub lead_percent: Option<f64>,
    pub workers_percent: Option<f64>,
    pub other_percent: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaWorkEstimateAccuracy {
    pub samples: u32,
    pub mean_abs_error_percent: Option<f64>,
    pub within_p80_percent: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaWork {
    pub model: String,
    pub effort: String,
    pub week_percent: Option<f64>,
    pub p50_week_percent: Option<f64>,
    pub p80_week_percent: Option<f64>,
    pub five_hour_percent: Option<f64>,
    pub more_until_reset: Option<i64>,
    pub more_until_reset_capped: bool,
    pub more_now: Option<i64>,
    pub more_now_capped: bool,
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

fn forecast_time(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .map(|date| {
            date.with_timezone(&chrono::Local)
                .format("%H:%M")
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

fn span_text(locale: UiLocale, millis: i64, short: bool) -> String {
    let rounded = |unit: i64| (millis + unit / 2) / unit;
    // Rounding to hours would say too little about a limit of five.
    let hours_from = if short { 2 * HOUR_MS } else { HOUR_MS };
    let (one, many, count) = if millis >= 48 * HOUR_MS {
        ("1 day", "{count} days", rounded(24 * HOUR_MS))
    } else if millis >= hours_from {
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

fn plain(value: f64) -> String {
    if (value - value.round()).abs() < f64::EPSILON {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.1}")
    }
}

fn plain_work(value: f64) -> String {
    if (value - value.round()).abs() < f64::EPSILON {
        format!("{}", value.round() as i64)
    } else if (value - (value * 10.0).round() / 10.0).abs() < 0.005 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

fn percent_or_dash(value: Option<f64>) -> String {
    value
        .map(|v| format!("{}%", plain(v)))
        .unwrap_or_else(|| "-".to_string())
}

impl QuotaForecast {
    /// Whether the quota ends before it is given again.
    pub fn is_warning(&self) -> bool {
        matches!(self.conclusion.as_str(), "runsOut" | "usedUp")
    }

    fn when(&self, at: i64) -> String {
        if self.short {
            forecast_time(at)
        } else {
            forecast_date(at)
        }
    }

    /// The line of this limit, named where the account has more than one.
    pub fn line_text(&self, locale: UiLocale, named: bool) -> String {
        let mut text = self.conclusion_text(locale);
        if named || self.short {
            text = format!("{}: {text}", tr(locale, &self.period_label));
        }
        if self.soonest {
            text = format!("{} · {text}", tr(locale, "Runs Out First"));
        }
        if let Some(count) = self
            .previous_period_count
            .filter(|count| *count > 0 && self.basis.as_deref() == Some("previousPeriods"))
        {
            let basis = filled(
                locale,
                "Estimated from {count} previous periods",
                &[("count", count.to_string())],
            );
            text = format!("{text} · {basis}");
        }
        text
    }

    /// The one line below the quota.
    pub fn conclusion_text(&self, locale: UiLocale) -> String {
        // A time that has passed says nothing any more.
        let now = chrono::Utc::now().timestamp_millis();
        if self.conclusion == "runsOut" && self.runs_out_at.is_none_or(|at| at <= now) {
            return tr(locale, "At this pace it is about to run out");
        }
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
                    ("date", self.when(at)),
                    ("span", span_text(locale, early, self.short)),
                ],
            ),
            ("runsOut", Some(at), None, _) => filled(
                locale,
                "At this pace it runs out around {date}",
                &[("date", self.when(at))],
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
        match (
            self.daily_target_percent,
            self.today_used_percent,
            self.today_left_percent,
        ) {
            (Some(target), Some(used), Some(left)) => lines.push(filled(
                locale,
                "Today: {used}% used, {left}% left (target {target}%)",
                &[
                    ("used", plain(used)),
                    ("left", plain(left)),
                    ("target", plain(target)),
                ],
            )),
            (Some(target), _, _) => lines.push(filled(
                locale,
                "Daily target: about {target}%",
                &[("target", plain(target))],
            )),
            _ => {}
        }
        if let Some(breakdown) = &self.usage_breakdown {
            lines.push(filled(
                locale,
                "Usage (estimate): Lead {lead}, Workers {workers}, Other {other}",
                &[
                    ("lead", percent_or_dash(breakdown.lead_percent)),
                    ("workers", percent_or_dash(breakdown.workers_percent)),
                    ("other", percent_or_dash(breakdown.other_percent)),
                ],
            ));
        }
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
            let p50 = work.p50_week_percent.or(work.week_percent);
            if let (Some(p50), Some(p80)) = (p50, work.p80_week_percent) {
                if (p80 - p50).abs() > 0.005 {
                    lines.push(filled(
                        locale,
                        "{name}: median {p50}% of the week (p80 {p80}%)",
                        &[
                            ("name", name.clone()),
                            ("p50", plain_work(p50)),
                            ("p80", plain_work(p80)),
                        ],
                    ));
                } else {
                    lines.push(filled(
                        locale,
                        "{name}: one piece of work takes about {percent}% of the week",
                        &[("name", name.clone()), ("percent", plain_work(p50))],
                    ));
                }
            } else if let Some(share) = p50 {
                lines.push(filled(
                    locale,
                    "{name}: one piece of work takes about {percent}% of the week",
                    &[("name", name.clone()), ("percent", plain_work(share))],
                ));
            }
            if let Some(count) = work.more_now {
                let text = if work.more_now_capped {
                    format!("{count}+")
                } else {
                    count.to_string()
                };
                lines.push(filled(
                    locale,
                    "{name}: about {count} more fit now",
                    &[("name", name.clone()), ("count", text)],
                ));
            }
            if let Some(count) = work.more_until_reset {
                let text = if work.more_until_reset_capped {
                    format!("{count}+")
                } else {
                    count.to_string()
                };
                lines.push(filled(
                    locale,
                    "{name}: about {count} more fit until the reset",
                    &[("name", name), ("count", text)],
                ));
            }
        }
        if self.work_usage_status.as_deref() == Some("noData") {
            lines.push(tr(locale, "No token usage data for this Agent"));
        } else if self.work_samples_needed.is_some() {
            lines.push(tr(
                locale,
                "Not enough finished work to tell what one piece takes",
            ));
        }
        if let Some(acc) = &self.work_estimate_accuracy {
            if let (Some(err), Some(within)) = (acc.mean_abs_error_percent, acc.within_p80_percent)
            {
                lines.push(filled(
                    locale,
                    "Recent {count} work estimates were off by {percent}% on average ({within}% within p80)",
                    &[
                        ("count", acc.samples.to_string()),
                        ("percent", plain_work(err)),
                        ("within", percent(within)),
                    ],
                ));
            }
        }
        if let Some(accuracy) = &self.accuracy {
            lines.extend(accuracy.lines(locale));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soon() -> i64 {
        chrono::Utc::now().timestamp_millis() + HOUR_MS
    }

    fn forecast(value: serde_json::Value) -> QuotaForecast {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn each_conclusion_has_its_own_line() {
        let early = forecast(serde_json::json!({
            "conclusion": "runsOut",
            "runsOutAt": soon(),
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
    fn previous_period_basis_is_optional_and_localized() {
        let carried = forecast(serde_json::json!({
            "conclusion": "enough",
            "basis": "previousPeriods",
            "previousPeriodCount": 3,
        }));
        assert!(carried
            .line_text(UiLocale::TraditionalChinese, false)
            .contains("依前 3 個週期估計"));
        let older = forecast(serde_json::json!({"conclusion": "enough"}));
        assert_eq!(
            older.line_text(UiLocale::English, false),
            "Enough at this pace"
        );
    }

    #[test]
    fn a_five_hour_limit_is_told_by_the_time_of_day() {
        let early = forecast(serde_json::json!({
            "conclusion": "runsOut",
            "periodLabel": "5 Hour",
            "short": true,
            "soonest": true,
            "runsOutAt": soon(),
            "earlyByMs": 90 * 60_000,
        }));
        let text = early.line_text(UiLocale::English, false);
        assert!(text.starts_with("Runs Out First · 5 Hour: "));
        assert!(text.ends_with("90 minutes before the reset"));
        assert!(!text.contains('/'));
    }

    #[test]
    fn a_time_that_has_passed_is_not_shown() {
        let past = forecast(serde_json::json!({"conclusion": "runsOut", "runsOutAt": 1}));
        assert_eq!(
            past.conclusion_text(UiLocale::English),
            "At this pace it is about to run out"
        );
    }

    #[test]
    fn the_details_say_how_far_off_estimates_were() {
        let few = forecast(serde_json::json!({"accuracy": {"samples": 1}}));
        assert_eq!(
            few.detail_lines(UiLocale::English),
            vec!["Still gathering records"]
        );
        let known = forecast(serde_json::json!({
            "accuracy": {"samples": 12, "errorPercent": 6.2},
        }));
        assert_eq!(
            known.detail_lines(UiLocale::English),
            vec!["Recent 12 estimates were off by 6% on average"]
        );
    }

    #[test]
    fn details_include_daily_target_and_usage_breakdown() {
        let full = forecast(serde_json::json!({
            "dailyTargetPercent": 20.0,
            "todayUsedPercent": 8.5,
            "todayLeftPercent": 11.5,
            "usageBreakdown": {
                "estimated": true,
                "leadPercent": 4.0,
                "workersPercent": 10.5,
                "otherPercent": 5.5,
            },
        }));
        assert_eq!(
            full.detail_lines(UiLocale::English),
            vec![
                "Today: 8.5% used, 11.5% left (target 20%)",
                "Usage (estimate): Lead 4%, Workers 10.5%, Other 5.5%",
            ]
        );
        let partial = forecast(serde_json::json!({
            "dailyTargetPercent": 15.0,
            "usageBreakdown": {
                "estimated": true,
                "workersPercent": 6.0,
                "otherPercent": 9.0,
            },
        }));
        assert_eq!(
            partial.detail_lines(UiLocale::English),
            vec![
                "Daily target: about 15%",
                "Usage (estimate): Lead -, Workers 6%, Other 9%",
            ]
        );
        let no_data = forecast(serde_json::json!({
            "workUsageStatus": "noData",
            "usualWork": [{
                "model": "opus",
                "effort": "high",
                "p50WeekPercent": 0.15,
                "p80WeekPercent": 0.79,
                "moreUntilReset": 99,
                "moreUntilResetCapped": true,
            }],
        }));
        assert_eq!(
            no_data.detail_lines(UiLocale::English),
            vec![
                "opus (high): median 0.15% of the week (p80 0.79%)",
                "opus (high): about 99+ more fit until the reset",
                "No token usage data for this Agent",
            ]
        );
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
