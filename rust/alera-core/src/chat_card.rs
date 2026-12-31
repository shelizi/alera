//! The `alera-card` block of a chat: what an Agent wrote, checked before it is
//! drawn. The Dart apps check the same way; `chat_card/cases.json` holds them to
//! it. Every string is plain text.

use serde_json::{Map, Value};

mod words;
pub use words::words;

pub const LANGUAGE: &str = "alera-card";
pub const MAX_PER_MESSAGE: usize = 8;
const MAX_BYTES: usize = 8 * 1024;
/// Longer blocks are not even read.
const MAX_READ: usize = 64 * 1024;
const SHORT: usize = 200;
const LONG: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    Ok,
    Warn,
    Error,
    #[default]
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub label: String,
    /// 0 to 100.
    pub value: f64,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compared {
    pub label: String,
    pub values: Vec<String>,
    pub best: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stat {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub label: String,
    pub detail: Option<String>,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Progress(Vec<Progress>),
    Compare {
        options: Vec<String>,
        rows: Vec<Compared>,
    },
    Stats(Vec<Stat>),
    Steps(Vec<Step>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Card {
        title: Option<String>,
        body: Body,
    },
    /// A card that cannot be drawn: its words, and the source on demand.
    Fallback {
        title: Option<String>,
        text: Option<String>,
    },
    /// Not a card at all; an ordinary code block.
    Code,
}

pub fn is_card_fence(language: &str) -> bool {
    language.trim().eq_ignore_ascii_case(LANGUAGE)
}

/// How a progress value is written.
pub fn percent(value: f64) -> String {
    if value.fract() == 0. {
        format!("{value:.0}%")
    } else {
        format!("{value:.1}%")
    }
}

pub fn read(source: &str) -> Block {
    if source.len() > MAX_READ {
        return Block::Code;
    }
    let Ok(Value::Object(card)) = serde_json::from_str::<Value>(source) else {
        return Block::Code;
    };
    let title = optional(&card, "title", SHORT);
    let text = string(card.get("text"), LONG);
    // `1.0` is one too: a browser cannot tell them apart.
    let fits = source.len() <= MAX_BYTES && card.get("v").and_then(Value::as_f64) == Some(1.);
    match (fits, &title, &text, body(&card)) {
        (true, Some(title), Some(_), Some(body)) => Block::Card {
            title: title.clone(),
            body,
        },
        _ => Block::Fallback {
            title: title.flatten(),
            text,
        },
    }
}

fn string(value: Option<&Value>, most: usize) -> Option<String> {
    let text = value?.as_str()?;
    (text.chars().count() <= most).then(|| text.to_owned())
}

/// `None` is a wrong value; `Some(None)` says there is none.
fn optional(object: &Map<String, Value>, key: &str, most: usize) -> Option<Option<String>> {
    match object.get(key) {
        None | Some(Value::Null) => Some(None),
        value => string(value, most).map(Some),
    }
}

fn state(object: &Map<String, Value>) -> Option<State> {
    match object.get("state") {
        None | Some(Value::Null) => Some(State::None),
        Some(value) => match value.as_str()? {
            "ok" => Some(State::Ok),
            "warn" => Some(State::Warn),
            "error" => Some(State::Error),
            "none" => Some(State::None),
            _ => None,
        },
    }
}

/// An array of at least `least` and at most `most` entries, all of them good.
fn list<T>(
    value: Option<&Value>,
    least: usize,
    most: usize,
    entry: impl Fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    let values = value?.as_array()?;
    if values.len() < least || values.len() > most {
        return None;
    }
    values.iter().map(entry).collect()
}

fn items<T>(
    card: &Map<String, Value>,
    most: usize,
    item: impl Fn(&Map<String, Value>) -> Option<T>,
) -> Option<Vec<T>> {
    list(card.get("items"), 1, most, |value| item(value.as_object()?))
}

fn body(card: &Map<String, Value>) -> Option<Body> {
    let short = |value: &Value| string(Some(value), SHORT);
    let label = |item: &Map<String, Value>| string(item.get("label"), SHORT);
    Some(match card.get("type")?.as_str()? {
        "table" => {
            let columns = list(card.get("columns"), 1, 8, short)?;
            let rows = list(card.get("rows"), 0, 50, |row| {
                list(Some(row), columns.len(), columns.len(), short)
            })?;
            Body::Table { columns, rows }
        }
        "progress" => Body::Progress(items(card, 12, |item| {
            Some(Progress {
                label: label(item)?,
                value: item
                    .get("value")?
                    .as_f64()
                    .filter(|value| (0. ..=100.).contains(value))?,
                state: state(item)?,
            })
        })?),
        "compare" => {
            let options = list(card.get("options"), 1, 4, short)?;
            let rows = list(card.get("rows"), 1, 20, |row| {
                let row = row.as_object()?;
                let best = match row.get("best") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(
                        value
                            .as_f64()
                            .filter(|best| best.fract() == 0. && *best >= 0.)
                            .map(|best| best as usize)
                            .filter(|best| *best < options.len())?,
                    ),
                };
                Some(Compared {
                    label: label(row)?,
                    values: list(row.get("values"), options.len(), options.len(), short)?,
                    best,
                })
            })?;
            Body::Compare { options, rows }
        }
        "stats" => Body::Stats(items(card, 12, |item| {
            Some(Stat {
                label: label(item)?,
                value: string(item.get("value"), SHORT)?,
                note: optional(item, "note", SHORT)?,
                state: state(item)?,
            })
        })?),
        "steps" => Body::Steps(items(card, 30, |item| {
            Some(Step {
                label: label(item)?,
                detail: optional(item, "detail", LONG)?,
                state: state(item)?,
            })
        })?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_cases_are_read_as_the_apps_read_them() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("chat_card/cases.json")).unwrap();
        assert!(cases.len() > 25);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let outcome = match read(case["source"].as_str().unwrap()) {
                Block::Card { .. } => "card",
                Block::Fallback { title, text } => {
                    assert_eq!(title.as_deref(), case["title"].as_str(), "{name}");
                    assert_eq!(text.as_deref(), case["text"].as_str(), "{name}");
                    "fallback"
                }
                Block::Code => "code",
            };
            assert_eq!(outcome, case["outcome"].as_str().unwrap(), "{name}");
        }
    }

    #[test]
    fn progress_is_written_without_needless_digits() {
        assert_eq!(percent(60.), "60%");
        assert_eq!(percent(33.34), "33.3%");
    }
}
