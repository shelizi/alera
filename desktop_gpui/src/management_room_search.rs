//! What the user looks for in the group chat, as the Host is asked for it.
use chrono::{DateTime, Days, Local, NaiveDate, SecondsFormat, TimeZone, Utc};
use serde_json::{json, Value};

/// The Host refuses more.
const MAX_WORDS: usize = 200;

/// Whose messages: of one Bot, or of the workers of one kind of Agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchAuthor {
    User,
    Bot(String),
    /// None for all of them.
    Worker(Option<String>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchTime {
    #[default]
    Any,
    Today,
    Week,
    Month,
    Dates,
}

impl SearchTime {
    pub const ALL: [Self; 5] = [Self::Any, Self::Today, Self::Week, Self::Month, Self::Dates];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any Time",
            Self::Today => "Today",
            Self::Week => "Last 7 Days",
            Self::Month => "Last 30 Days",
            Self::Dates => "Choose Dates…",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomQuery {
    pub text: String,
    pub author: Option<SearchAuthor>,
    pub project: Option<String>,
    pub time: SearchTime,
    /// As `2026-12-27`, the last day included. Only with [SearchTime::Dates].
    pub from: String,
    pub until: String,
    pub fuzzy: bool,
    pub search_snapshot: Option<i64>,
    pub search_offset: Option<usize>,
}

/// The beginning of a day here, as the Host reads it.
fn starts(day: NaiveDate) -> Option<String> {
    let start = day.and_hms_opt(0, 0, 0)?;
    let start = Local.from_local_datetime(&start).earliest()?;
    let start = start.with_timezone(&Utc);
    Some(start.to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub fn read_day(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()
}

impl RoomQuery {
    /// None while nothing is asked for.
    pub fn request(&self, now: DateTime<Local>, before: Option<i64>) -> Option<Value> {
        let today = now.date_naive();
        let back = |days| today.checked_sub_days(Days::new(days));
        let (from, until) = match self.time {
            SearchTime::Any => (None, None),
            SearchTime::Today => (Some(today), None),
            SearchTime::Week => (back(6), None),
            SearchTime::Month => (back(29), None),
            SearchTime::Dates => {
                let last = read_day(&self.until);
                let after = last.and_then(|day| day.checked_add_days(Days::new(1)));
                (read_day(&self.from), after)
            }
        };
        let mut request = json!({});
        let text: String = self.text.trim().chars().take(MAX_WORDS).collect();
        if !text.is_empty() {
            request["text"] = json!(text);
        }
        if let Some(author) = &self.author {
            request["author"] = match author {
                SearchAuthor::User => json!({"kind":"user"}),
                SearchAuthor::Bot(id) => json!({"kind":"bot","id":id}),
                SearchAuthor::Worker(None) => json!({"kind":"worker"}),
                SearchAuthor::Worker(Some(agent)) => json!({"kind":"worker","agentType":agent}),
            };
        }
        if let Some(project) = &self.project {
            request["projectId"] = json!(project);
        }
        if let Some(from) = from.and_then(starts) {
            request["from"] = json!(from);
        }
        if let Some(until) = until.and_then(starts) {
            request["until"] = json!(until);
        }
        if request == json!({}) {
            return None;
        }
        if let Some(before) = before.filter(|_| !self.fuzzy || text.is_empty()) {
            request["beforeSequence"] = json!(before);
        }
        if self.fuzzy && !text.is_empty() {
            request["fuzzy"] = json!(true);
            if let Some(snapshot) = self.search_snapshot {
                request["searchSnapshot"] = json!(snapshot);
            }
            if let Some(offset) = self.search_offset {
                request["searchOffset"] = json!(offset);
            }
        }
        Some(request)
    }
}

#[cfg(test)]
#[test]
fn management_room_search_asks_only_for_what_was_chosen() {
    let now = Local.with_ymd_and_hms(2026, 12, 27, 15, 30, 0).unwrap();
    let empty = RoomQuery {
        text: "  ".into(),
        ..Default::default()
    };
    assert_eq!(empty.request(now, Some(3)), None);
    let words = RoomQuery {
        text: " login ".into(),
        author: Some(SearchAuthor::Worker(Some("codex".into()))),
        project: Some("p".into()),
        ..Default::default()
    };
    assert_eq!(
        words.request(now, Some(7)).unwrap(),
        json!({"text":"login","author":{"kind":"worker","agentType":"codex"},
            "projectId":"p","beforeSequence":7})
    );
    let days = |time, from: &str, until: &str| {
        let query = RoomQuery {
            time,
            from: from.into(),
            until: until.into(),
            ..Default::default()
        };
        let request = query.request(now, None)?;
        let day = |key: &str| {
            let at = DateTime::parse_from_rfc3339(request[key].as_str()?).ok()?;
            Some(at.with_timezone(&Local).format("%m-%d %H:%M").to_string())
        };
        Some((day("from"), day("until")))
    };
    let at = |text: &str| Some(text.to_owned());
    assert_eq!(days(SearchTime::Any, "", ""), None);
    assert_eq!(
        days(SearchTime::Today, "", ""),
        Some((at("12-27 00:00"), None))
    );
    assert_eq!(
        days(SearchTime::Week, "", ""),
        Some((at("12-21 00:00"), None))
    );
    // The last chosen day belongs to it.
    assert_eq!(
        days(SearchTime::Dates, "2026-12-01", "2026-12-24"),
        Some((at("12-01 00:00"), at("12-25 00:00")))
    );
    assert_eq!(days(SearchTime::Dates, "yesterday", "2026-13-01"), None);
    let long = RoomQuery {
        text: "字".repeat(300),
        ..Default::default()
    };
    let long = long.request(now, None).unwrap();
    assert_eq!(long["text"].as_str().unwrap().chars().count(), MAX_WORDS);
}

#[cfg(test)]
#[test]
fn management_room_fuzzy_search_uses_a_stable_ranked_cursor() {
    let now = Local.with_ymd_and_hms(2026, 12, 27, 15, 30, 0).unwrap();
    let query = RoomQuery {
        text: "  rls  ".into(),
        fuzzy: true,
        search_snapshot: Some(42),
        search_offset: Some(20),
        ..Default::default()
    };
    assert_eq!(
        query.request(now, Some(9)).unwrap(),
        json!({"text":"rls","fuzzy":true,"searchSnapshot":42,"searchOffset":20})
    );
    let exact = RoomQuery {
        fuzzy: false,
        search_snapshot: None,
        search_offset: None,
        ..query
    };
    assert_eq!(
        exact.request(now, Some(9)).unwrap(),
        json!({"text":"rls","beforeSequence":9})
    );
}
