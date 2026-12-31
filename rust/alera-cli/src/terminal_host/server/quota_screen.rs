//! Detects quota exhaustion, rate limiting, upgrade/model menus, and OSC 7501
//! errors from recent Terminal output. Pure logic shared by first-message
//! checks, room delivery guards, and quota recovery.
use alera_core::runtime::BotQuotaPauseKind;
use chrono::{
    DateTime, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
};
use regex::Regex;
use std::borrow::Cow;
use std::sync::LazyLock;

const MAX_REASON_CHARS: usize = 320;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Osc7501Status {
    pub state: String,
    pub kind: Option<String>,
    pub reason: Option<String>,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct QuotaScreenReading {
    pub kind: BotQuotaPauseKind,
    pub reason: String,
    pub resets_at: Option<DateTime<Utc>>,
    pub reset_text: Option<String>,
    pub menu_open: bool,
}

/// Renders raw PTY bytes through `vt100` into non-empty visible lines and a
/// normalized lowercase single-line summary.
pub(super) fn render_visible_screen(
    raw: &str,
    (cols, rows): (u16, u16),
) -> Option<(Vec<String>, String)> {
    if cols == 0 || rows == 0 || usize::from(cols) * usize::from(rows) > 128 * 1024 {
        return None;
    }
    let mut terminal = vt100::Parser::new(rows, cols, 0);
    terminal.process(raw.as_bytes());
    let screen = terminal.screen();
    let lines: Vec<String> = screen
        .rows(0, cols)
        .map(|row| row.trim().to_owned())
        .filter(|row| !row.is_empty())
        .collect();
    let plain = screen
        .contents()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some((lines, plain))
}

/// Parses the latest complete `\x1b]7501;...` sequence (terminated by BEL or ST).
pub(super) fn parse_osc_7501_latest(raw: &str) -> Option<Osc7501Status> {
    let (_, data) = raw.rsplit_once("\x1b]7501;")?;
    let (status, rest) = data.split_once(['\x07', '\x1b'])?;
    let after = rest.strip_prefix('\\').unwrap_or(rest).to_owned();
    let mut state = None;
    let mut kind = None;
    let mut reason = None;
    for segment in status.split(';') {
        if let Some(value) = parse_field(segment, "state") {
            state = Some(value.to_ascii_lowercase());
        }
        if let Some(value) = parse_field(segment, "kind") {
            kind = Some(value.to_owned());
        }
        for key in ["reason", "message", "msg"] {
            if let Some(value) = parse_field(segment, key) {
                if !value.is_empty() {
                    reason = Some(value.to_owned());
                    break;
                }
            }
        }
    }
    Some(Osc7501Status {
        state: state?,
        kind,
        reason,
        after,
    })
}

fn parse_field<'a>(segment: &'a str, key: &str) -> Option<&'a str> {
    // OSC 7501 fields are colon-separated (`state=blocked:kind=permission`).
    // Reasons may contain colons (for example `6:58 AM`), so stop before the
    // next known key only.
    let prefix = format!("{key}=");
    let start = if segment.starts_with(&prefix) {
        prefix.len()
    } else {
        let needle = format!(":{prefix}");
        segment.find(&needle)? + needle.len()
    };
    let tail = &segment[start..];
    if matches!(key, "reason" | "message" | "msg") {
        let end = [":state=", ":kind=", ":reason=", ":message=", ":msg="]
            .into_iter()
            .filter_map(|marker| tail.find(marker))
            .min()
            .unwrap_or(tail.len());
        return Some(tail[..end].trim());
    }
    let end = tail.find(':').unwrap_or(tail.len());
    Some(tail[..end].trim())
}

/// Reports like "You've used 91% of your weekly limit" are usage reminders,
/// not an exhausted quota. Anything below 100% is masked before matching so
/// the period words ("weekly limit", "5-hour limit", a model name) cannot
/// trigger a pause. A full report still counts as used up.
fn mask_sub_limit_usage_reports(text: &str) -> Cow<'_, str> {
    static USAGE_REPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\bused\s+(\d+(?:\.\d+)?)\s*%\s+of\s+your\s+(?:[a-z0-9][a-z0-9_.-]*\s+){0,6}?limit\b",
        )
        .unwrap()
    });
    USAGE_REPORT.replace_all(text, |caps: &regex::Captures<'_>| {
        let pct: f64 = caps[1].parse().unwrap_or(f64::MAX);
        if pct < 100.0 {
            " ".repeat(caps[0].len())
        } else {
            caps[0].to_string()
        }
    })
}

/// A finished report pauses for quota only when the whole message is the
/// short quota error itself — its first line names the limit and there are
/// only a few short lines. A real report that merely quotes or mentions the
/// wording, or leftover screen text, must not stop the work.
const MAX_QUOTA_STOP_LINES: usize = 3;
const MAX_QUOTA_STOP_CHARS: usize = 256;

pub(super) fn report_is_quota_stop(text: &str) -> bool {
    let mut first = None;
    let mut lines = 0usize;
    let mut chars = 0usize;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        first.get_or_insert(line);
        lines += 1;
        chars += line.trim().chars().count();
    }
    lines <= MAX_QUOTA_STOP_LINES
        && chars <= MAX_QUOTA_STOP_CHARS
        && first.is_some_and(|line| classify_quota_text(line).is_some())
}

pub(super) fn classify_quota_text(text: &str) -> Option<BotQuotaPauseKind> {
    let lowered = text.to_ascii_lowercase();
    let scrubbed = mask_sub_limit_usage_reports(&lowered);
    let lower = scrubbed.as_ref();
    let quota_words = [
        "quota limit",
        "quota exceeded",
        "exceeded your current quota",
        "exceeded your quota",
        "insufficient_quota",
        "out of quota",
        "out of credits",
        "usage limit",
        "plan limit",
        "limit reached",
        "5-hour limit",
        "5 hour limit",
        "weekly limit",
        "reached your",
        "hit your",
    ];
    let has_quota = quota_words.iter().any(|word| lower.contains(word))
        && ((!(lower.contains("reached your") || lower.contains("hit your")))
            || lower.contains("quota")
            || lower.contains("limit")
            || lower.contains("credit"));
    if has_quota {
        return Some(BotQuotaPauseKind::QuotaExhausted);
    }
    let rate_words = [
        "rate limit",
        "rate-limit",
        "rate_limit",
        "too many requests",
        "429 too many",
        "http 429",
        "status 429",
        "error 429",
        "throttl",
    ];
    if rate_words.iter().any(|word| lower.contains(word))
        || (lower.contains("overloaded")
            && (lower.contains("retry") || lower.contains("try again") || lower.contains("limit")))
    {
        return Some(BotQuotaPauseKind::RateLimited);
    }
    None
}

/// True when the visible screen shows an upgrade, purchase, or model-switch
/// menu triggered by a quota/rate-limit stop.
pub(super) fn has_quota_menu(plain: &str) -> bool {
    let unmistakable_upgrade = [
        "upgrade to ai ultra",
        "upgrade to pro",
        "upgrade your plan",
        "upgrade plan",
        "buy extra usage",
        "add more credits",
    ];
    if unmistakable_upgrade.iter().any(|word| plain.contains(word)) {
        return true;
    }
    if classify_quota_text(plain).is_none() {
        return false;
    }
    let menu_markers = [
        "upgrade to ",
        "add credits",
        "add funds",
        "buy credits",
        "buy more",
        "manage plan",
        "purchase",
        "switch model",
        "choose a model",
        "select a model",
        "select an option",
        "↑/↓",
        "enter confirm",
        "enter to confirm",
        "› 1.",
        "> 1.",
        "> upgrade",
        "› upgrade",
    ];
    menu_markers.iter().any(|marker| plain.contains(marker))
}

pub(super) fn raw_has_quota_menu(raw: &str, dims: (u16, u16)) -> bool {
    render_visible_screen(raw, dims).is_some_and(|(_, plain)| has_quota_menu(&plain))
}

/// Extracts an explicit reset timestamp from quota/rate-limit wording.
/// Returns `None` when no reset time is written; never guesses.
pub(super) fn parse_reset_time(text: &str, now: DateTime<Utc>) -> Option<(DateTime<Utc>, String)> {
    let offset = *Local::now().offset();
    parse_reset_time_with_offset(text, now, offset)
}

pub(super) fn parse_reset_time_with_offset(
    text: &str,
    now: DateTime<Utc>,
    local_offset: FixedOffset,
) -> Option<(DateTime<Utc>, String)> {
    static RFC3339_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:resets?(?:\s+at)?|until|after)\s+(\d{4}-\d{2}-\d{2}t\d{2}:\d{2}(?::\d{2})?(?:\.\d+)?(?:z|[+-]\d{2}:?\d{2}))").unwrap()
    });
    if let Some(caps) = RFC3339_RE.captures(text) {
        let raw_ts = caps.get(1)?.as_str();
        if let Ok(parsed) = DateTime::parse_from_rfc3339(raw_ts) {
            return Some((parsed.with_timezone(&Utc), raw_ts.to_owned()));
        }
    }

    static RELATIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:resets?|try\s+again|retry)\s+in\s+((?:\d+\s*(?:d|days?|h|hr|hrs|hours?|m|min|mins|minutes?|s|sec|secs|seconds?)\s*,?\s*(?:and\s+)?)+)").unwrap()
    });
    static UNIT_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(\d+)\s*(d|days?|h|hr|hrs|hours?|m|min|mins|minutes?|s|sec|secs|seconds?)")
            .unwrap()
    });
    if let Some(caps) = RELATIVE_RE.captures(text) {
        let snippet = caps.get(1)?.as_str().trim();
        let mut secs: i64 = 0;
        for part in UNIT_RE.captures_iter(snippet) {
            let value: i64 = part.get(1)?.as_str().parse().ok()?;
            let unit = part.get(2)?.as_str().to_ascii_lowercase();
            let mult = if unit.starts_with('d') {
                86_400
            } else if unit.starts_with('h') {
                3_600
            } else if unit.starts_with('m') {
                60
            } else {
                1
            };
            secs = secs.checked_add(value.checked_mul(mult)?)?;
        }
        if secs > 0 && secs <= 30 * 86_400 {
            return Some((now + Duration::seconds(secs), format!("in {snippet}")));
        }
    }

    static MONTH_CLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)resets?(?:\s+at|\s+on)?\s+(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\s+(\d{1,2}),?\s+(\d{1,2}):(\d{2})\s*(am|pm)?(?:\s*(utc|gmt|z))?").unwrap()
    });
    if let Some(caps) = MONTH_CLOCK_RE.captures(text) {
        let month = parse_month(caps.get(1)?.as_str())?;
        let day: u32 = caps.get(2)?.as_str().parse().ok()?;
        let time = parse_clock_time(
            caps.get(3)?.as_str(),
            caps.get(4)?.as_str(),
            caps.get(5).map(|m| m.as_str()),
        )?;
        let is_utc = caps.get(6).is_some();
        let ref_local = if is_utc {
            now.naive_utc().date()
        } else {
            now.with_timezone(&local_offset).date_naive()
        };
        let year = {
            let y = chrono::Datelike::year(&ref_local);
            let candidate = NaiveDate::from_ymd_opt(y, month, day)?;
            if candidate < ref_local {
                y + 1
            } else {
                y
            }
        };
        let naive = NaiveDateTime::new(NaiveDate::from_ymd_opt(year, month, day)?, time);
        let dt = if is_utc {
            Utc.from_utc_datetime(&naive)
        } else {
            local_offset
                .from_local_datetime(&naive)
                .earliest()?
                .with_timezone(&Utc)
        };
        let raw_match = caps.get(0)?.as_str().trim().to_owned();
        return Some((dt, raw_match));
    }

    static CLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)resets?(?:\s+at)?\s+(\d{1,2}):(\d{2})\s*(am|pm)?(?:\s*(utc|gmt|z))?")
            .unwrap()
    });
    if let Some(caps) = CLOCK_RE.captures(text) {
        let time = parse_clock_time(
            caps.get(1)?.as_str(),
            caps.get(2)?.as_str(),
            caps.get(3).map(|m| m.as_str()),
        )?;
        let is_utc = caps.get(4).is_some();
        let dt = if is_utc {
            let today = now.naive_utc().date();
            let candidate = Utc.from_utc_datetime(&NaiveDateTime::new(today, time));
            if candidate > now {
                candidate
            } else {
                candidate + Duration::days(1)
            }
        } else {
            let local_now = now.with_timezone(&local_offset);
            let today = local_now.date_naive();
            let candidate = local_offset
                .from_local_datetime(&NaiveDateTime::new(today, time))
                .earliest()?
                .with_timezone(&Utc);
            if candidate > now {
                candidate
            } else {
                let tomorrow = today.succ_opt()?;
                local_offset
                    .from_local_datetime(&NaiveDateTime::new(tomorrow, time))
                    .earliest()?
                    .with_timezone(&Utc)
            }
        };
        let snippet = caps
            .get(0)?
            .as_str()
            .trim()
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .to_owned();
        return Some((dt, snippet));
    }
    None
}

fn parse_month(name: &str) -> Option<u32> {
    Some(match &name.to_ascii_lowercase()[..3] {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    })
}

fn parse_clock_time(hour_s: &str, min_s: &str, ampm: Option<&str>) -> Option<NaiveTime> {
    let mut hour: u32 = hour_s.parse().ok()?;
    let min: u32 = min_s.parse().ok()?;
    if min >= 60 {
        return None;
    }
    if let Some(period) = ampm {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour %= 12;
        if period.eq_ignore_ascii_case("pm") {
            hour += 12;
        }
    } else if hour >= 24 {
        return None;
    }
    NaiveTime::from_hms_opt(hour, min, 0)
}

fn best_reason_line(lines: &[String], osc_reason: Option<&str>, extra: Option<&str>) -> String {
    if let Some(text) = osc_reason.filter(|s| classify_quota_text(s).is_some()) {
        return clamp(text);
    }
    if let Some(text) = extra.filter(|s| classify_quota_text(s).is_some()) {
        return clamp(text);
    }
    if let Some(line) = lines
        .iter()
        .rev()
        .find(|l| classify_quota_text(l).is_some())
    {
        return clamp(line);
    }
    osc_reason
        .or(extra)
        .filter(|s| !s.trim().is_empty())
        .map(clamp)
        .unwrap_or_else(|| "Quota or rate limit reached.".to_owned())
}

fn clamp(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MAX_REASON_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Inspects the recent PTY stream (plus optional hook report text) for a quota
/// exhaustion or rate-limit stop.
pub(super) fn inspect_terminal_quota(
    raw: &str,
    dims: (u16, u16),
    now: DateTime<Utc>,
    extra_text: Option<&str>,
) -> Option<QuotaScreenReading> {
    let osc = parse_osc_7501_latest(raw);
    let (lines, plain) = render_visible_screen(raw, dims).unwrap_or_default();
    let osc_reason = osc.as_ref().and_then(|s| s.reason.as_deref());
    let osc_kind = osc.as_ref().and_then(|s| s.kind.as_deref());
    let osc_is_error = osc.as_ref().is_some_and(|s| s.state == "error");
    let kind_from_osc = osc_kind.and_then(|k| match k.to_ascii_lowercase().as_str() {
        "quota" | "quota_exhausted" | "quotaexhausted" => Some(BotQuotaPauseKind::QuotaExhausted),
        "rate_limit" | "ratelimit" | "rate-limit" | "429" => Some(BotQuotaPauseKind::RateLimited),
        _ => None,
    });
    let kind = kind_from_osc
        .or_else(|| osc_reason.and_then(classify_quota_text))
        .or_else(|| extra_text.and_then(classify_quota_text))
        .or_else(|| {
            // Look at visible screen lines, matching real error banners/dialogs.
            lines
                .iter()
                .rev()
                .find_map(|line| classify_quota_text(line))
        })?;
    // Ignore stale wording inside an older unrelated turn when OSC says the
    // Agent is actively working unless a quota menu is visible on screen.
    let menu_open = has_quota_menu(&plain);
    if osc.as_ref().is_some_and(|s| s.state == "working") && !menu_open && !osc_is_error {
        return None;
    }
    let reset = osc_reason
        .and_then(|t| parse_reset_time(t, now))
        .or_else(|| extra_text.and_then(|t| parse_reset_time(t, now)))
        .or_else(|| parse_reset_time(&plain, now));
    let reason = best_reason_line(&lines, osc_reason, extra_text);
    Some(QuotaScreenReading {
        kind,
        reason,
        resets_at: reset.as_ref().map(|(dt, _)| *dt),
        reset_text: reset.map(|(_, text)| text),
        menu_open,
    })
}

/// Checks whether a stopped Terminal screen is free of quota menus, dialogs,
/// unresolved OSC 7501 blocks/errors, and incomplete paints before auto-resume.
pub(super) fn screen_is_safe_to_resume(raw: &str, dims: (u16, u16)) -> bool {
    if raw_has_quota_menu(raw, dims) {
        return false;
    }
    if super::first_agent_message::check_prompt_blockers(raw, dims).is_err() {
        return false;
    }
    if let Some(osc) = parse_osc_7501_latest(raw) {
        if matches!(osc.state.as_str(), "blocked" | "waiting" | "error") {
            let redrawn = !osc.after.trim().is_empty()
                && !raw_has_quota_menu(&osc.after, dims)
                && super::first_agent_message::check_prompt_blockers(&osc.after, dims).is_ok();
            if !redrawn {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-30T02:15:00+08:00")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn detects_antigravity_quota_limit_and_upgrade_menu() {
        let screen = "You've reached your Google AI Pro quota limit. Resets 6:58 AM\r\n\r\n> Upgrade to AI Ultra\r\n  Exit\r\n↑/↓ Navigate · enter Confirm";
        let reading = inspect_terminal_quota(screen, (80, 24), fixed_now(), None).unwrap();
        assert_eq!(reading.kind, BotQuotaPauseKind::QuotaExhausted);
        assert!(reading.menu_open);
        assert!(reading.reason.contains("Google AI Pro quota limit"));
        assert!(raw_has_quota_menu(screen, (80, 24)));
        assert!(!screen_is_safe_to_resume(screen, (80, 24)));
        // Verify deterministic local offset parsing (+08:00 -> 2026-12-29T22:58:00Z).
        let offset = FixedOffset::east_opt(8 * 3600).unwrap();
        let (reset, raw) = parse_reset_time_with_offset(screen, fixed_now(), offset).unwrap();
        assert_eq!(reset.to_rfc3339(), "2026-12-29T22:58:00+00:00");
        assert_eq!(raw, "6:58 AM");
    }

    #[test]
    fn unknown_reset_time_returns_none_instead_of_guessing() {
        let screen = "Rate limit exceeded. Please wait before retrying.";
        let reading = inspect_terminal_quota(screen, (80, 24), fixed_now(), None).unwrap();
        assert_eq!(reading.kind, BotQuotaPauseKind::RateLimited);
        assert!(reading.resets_at.is_none());
        assert!(!reading.menu_open);
    }

    #[test]
    fn parses_devin_osc_7501_error_and_relative_retry() {
        let raw = "\x1b]7501;state=error:kind=rate_limit:reason=429 too many requests, try again in 15 minutes\x07";
        let osc = parse_osc_7501_latest(raw).unwrap();
        assert_eq!(osc.state, "error");
        assert_eq!(osc.kind.as_deref(), Some("rate_limit"));
        let reading = inspect_terminal_quota(raw, (80, 24), fixed_now(), None).unwrap();
        assert_eq!(reading.kind, BotQuotaPauseKind::RateLimited);
        assert_eq!(reading.resets_at, Some(fixed_now() + Duration::minutes(15)));
        assert!(!screen_is_safe_to_resume(raw, (80, 24)));
    }

    #[test]
    fn wraps_past_clock_time_to_next_day() {
        let offset = FixedOffset::east_opt(8 * 3600).unwrap();
        let evening = DateTime::parse_from_rfc3339("2026-12-30T23:00:00+08:00")
            .unwrap()
            .with_timezone(&Utc);
        let (reset, _) = parse_reset_time_with_offset("Resets 6:58 AM", evening, offset).unwrap();
        assert_eq!(reset.to_rfc3339(), "2026-12-30T22:58:00+00:00");
    }

    #[test]
    fn safe_to_resume_after_menu_is_cleared_and_idle() {
        let menu = "You've reached your quota limit. Resets 6:58 AM\n> Upgrade to AI Ultra";
        assert!(!screen_is_safe_to_resume(menu, (80, 24)));
        let cleared = format!("{menu}\x1b[2J\x1b[1;1H> ");
        assert!(screen_is_safe_to_resume(&cleared, (80, 24)));
    }

    #[test]
    fn usage_reminders_below_full_are_not_quota_exhaustion() {
        for text in [
            "You've used 91% of your weekly limit  resets 11am (Asia/Taipei)  Run /usage",
            "you've used 99% of your weekly limit",
            "you've used 80% of your 5-hour limit",
            "used 50% of your Opus weekly limit",
            "used 42% of your limit",
        ] {
            assert_eq!(classify_quota_text(text), None, "{text}");
        }
        for text in [
            "you've used 100% of your weekly limit",
            "you've used 100.0% of your 5-hour limit",
        ] {
            assert_eq!(
                classify_quota_text(text),
                Some(BotQuotaPauseKind::QuotaExhausted),
                "{text}"
            );
        }
    }

    #[test]
    fn genuine_exhaustion_still_wins_next_to_a_usage_reminder() {
        for text in [
            "You've used 91% of your weekly limit. You've hit your weekly limit.",
            "used 91% of your weekly limit and hit your weekly limit",
            "used 99% of your 5-hour limit. Weekly limit reached.",
        ] {
            assert_eq!(
                classify_quota_text(text),
                Some(BotQuotaPauseKind::QuotaExhausted),
                "{text}"
            );
        }
    }

    #[test]
    fn exhaustion_wording_still_classifies() {
        for (text, kind) in [
            (
                "You've hit your weekly limit",
                BotQuotaPauseKind::QuotaExhausted,
            ),
            (
                "weekly limit reached",
                BotQuotaPauseKind::QuotaExhausted,
            ),
            (
                "5-hour limit reached",
                BotQuotaPauseKind::QuotaExhausted,
            ),
            ("quota exceeded", BotQuotaPauseKind::QuotaExhausted),
            (
                "rate limit exceeded",
                BotQuotaPauseKind::RateLimited,
            ),
        ] {
            assert_eq!(classify_quota_text(text), Some(kind), "{text}");
        }
    }

    #[test]
    fn claude_usage_reminder_does_not_pause_or_open_a_menu() {
        let screen = "You've used 91% of your weekly limit  resets 11am (Asia/Taipei)  Run /usage\n> ";
        assert!(inspect_terminal_quota(screen, (80, 24), fixed_now(), None).is_none());
        assert!(!raw_has_quota_menu(screen, (80, 24)));
        assert!(screen_is_safe_to_resume(screen, (80, 24)));
    }

    #[test]
    fn reminder_and_real_stop_on_one_screen_still_pause() {
        let screen = "You've used 91% of your weekly limit\nYou've hit your weekly limit\n> Upgrade to Pro";
        let reading = inspect_terminal_quota(screen, (80, 24), fixed_now(), None).unwrap();
        assert_eq!(reading.kind, BotQuotaPauseKind::QuotaExhausted);
        assert!(reading.menu_open);
        assert!(!screen_is_safe_to_resume(screen, (80, 24)));
    }
}
