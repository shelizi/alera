//! What the usage records of an Agent on this computer say about its prompt
//! cache. Only the counts and times of a request are read, never its words.
use crate::agent_session_history_scan::ProviderHistoryRoot;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// How much of the end is read, until the last request was found.
const TAILS: [u64; 3] = [256 * 1024, 2 * 1024 * 1024, 8 * 1024 * 1024];
const HOUR: i64 = 3600;
const FIVE_MINUTES: i64 = 300;
/// From the documentation of OpenAI. The records of Codex have no time.
const CODEX_SECONDS: i64 = 1800;
/// Days of Codex that are searched for a conversation.
const MAX_DAYS: usize = 90;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CacheReading {
    pub last_request: Option<DateTime<Utc>>,
    /// Both are known or neither is.
    pub expires_at: Option<DateTime<Utc>>,
    pub ttl_seconds: Option<i64>,
    /// The Agent recorded the end itself.
    pub reported: bool,
    pub context_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
    /// Everything the last request sent, from the cache or not.
    pub input_tokens: Option<u64>,
}

impl CacheReading {
    fn lives(mut self, seconds: Option<i64>) -> Self {
        let end = self.last_request.zip(seconds);
        self.expires_at = end.map(|(last, seconds)| last + Duration::seconds(seconds));
        self.ttl_seconds = end.map(|(_, seconds)| seconds);
        self
    }

    /// Whether the last request came from the cache, if that was recorded.
    pub(super) fn hit(&self) -> Option<bool> {
        let (cached, input) = (self.cached_tokens?, self.input_tokens?);
        (input > 0).then(|| cached * 2 >= input)
    }
}

/// The record of one conversation, and what was read of it.
#[derive(Clone, Debug, Default)]
pub(in crate::terminal_host) struct CacheSource {
    pub agent: String,
    pub native: String,
    file: Option<PathBuf>,
    size: u64,
    pub reading: Option<CacheReading>,
}

impl CacheSource {
    pub(super) fn new(agent: &str, native: &str) -> Self {
        Self {
            agent: agent.into(),
            native: native.into(),
            ..Self::default()
        }
    }

    /// Blocking. Anything that cannot be read is unknown.
    pub(super) fn look(mut self, roots: &[ProviderHistoryRoot]) -> Self {
        let known = self.file.take().filter(|file| file.is_file());
        self.file = known.or_else(|| locate(&self.agent, &self.native, roots));
        let Some(file) = &self.file else {
            self.reading = None;
            return self;
        };
        let Ok(size) = file.metadata().map(|data| data.len()) else {
            self.reading = None;
            return self;
        };
        if size == self.size && self.reading.is_some() {
            return self;
        }
        // A shorter file is another one.
        let before = self.reading.take().filter(|_| size > self.size);
        self.size = size;
        self.reading = read_end(file, size, &self.agent, &self.native).map(|reading| {
            // The last write to the cache may be further back than was read.
            let known = before.and_then(|before| before.ttl_seconds);
            match reading.ttl_seconds {
                None if self.agent == "claude" => reading.lives(known),
                _ => reading,
            }
        });
        self
    }
}

fn locate(agent: &str, native: &str, roots: &[ProviderHistoryRoot]) -> Option<PathBuf> {
    // The ID becomes part of a path.
    if uuid::Uuid::parse_str(native).ok()?.to_string() != native {
        return None;
    }
    roots
        .iter()
        .filter(|root| root.provider == agent)
        .find_map(|root| {
            let found = match agent {
                "claude" => folders(&root.path)
                    .into_iter()
                    .map(|folder| folder.join(format!("{native}.jsonl")))
                    .find(|file| file.is_file()),
                "codex" => locate_codex(&root.path, native),
                "copilot" => Some(root.path.join(native).join("events.jsonl")),
                _ => None,
            }?;
            // A link must not lead out of the folder of the Agent.
            let (file, root) = (
                dunce::canonicalize(found).ok()?,
                dunce::canonicalize(&root.path).ok()?,
            );
            (file.is_file() && file.starts_with(root)).then_some(file)
        })
}

fn folders(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found
}

/// The newest days first.
fn locate_codex(root: &Path, native: &str) -> Option<PathBuf> {
    let ending = format!("-{native}.jsonl");
    folders(root)
        .iter()
        .flat_map(|year| folders(year))
        .flat_map(|month| folders(&month))
        .take(MAX_DAYS)
        .find_map(|day| {
            let files = std::fs::read_dir(day).ok()?.flatten();
            let mut files = files.map(|entry| entry.path());
            files.find(|file| {
                let name = file.file_name().and_then(|name| name.to_str());
                name.is_some_and(|name| name.ends_with(&ending))
            })
        })
}

fn read_end(file: &Path, size: u64, agent: &str, native: &str) -> Option<CacheReading> {
    let mut best = None;
    for tail in TAILS {
        let start = size.saturating_sub(tail);
        let mut bytes = Vec::new();
        let mut open = std::fs::File::open(file).ok()?;
        open.seek(SeekFrom::Start(start)).ok()?;
        open.take(size - start).read_to_end(&mut bytes).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        // The first line is cut unless the file begins there, and the last
        // one may still be written. Neither parses.
        let lines = text.lines().rev();
        best = match agent {
            "claude" => claude(lines, native),
            "codex" => codex(lines),
            "copilot" => copilot(lines),
            _ => None,
        };
        let complete = best
            .as_ref()
            .is_some_and(|found| agent != "claude" || found.ttl_seconds.is_some());
        if complete || start == 0 {
            break;
        }
    }
    best
}

fn at(value: &Value) -> Option<DateTime<Utc>> {
    let time = DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
    Some(time.with_timezone(&Utc))
}

fn with<'a>(
    lines: impl Iterator<Item = &'a str> + 'a,
    word: &'static str,
) -> impl Iterator<Item = Value> + 'a {
    lines
        .filter(move |line| line.contains(word))
        .filter_map(|line| serde_json::from_str(line).ok())
}

fn claude<'a>(lines: impl Iterator<Item = &'a str> + 'a, native: &str) -> Option<CacheReading> {
    let mut last: Option<CacheReading> = None;
    for line in with(lines, "\"usage\"") {
        let usage = &line["message"]["usage"];
        let count = |key: &str| usage[key].as_u64().unwrap_or_default();
        let cached = count("cache_read_input_tokens");
        let input = count("input_tokens") + count("cache_creation_input_tokens") + cached;
        // Subagents have a cache of their own.
        if line["type"] != "assistant"
            || line["isSidechain"] == true
            || line["sessionId"].as_str().is_some_and(|id| id != native)
            || input == 0
        {
            continue;
        }
        let Some(time) = at(&line["timestamp"]) else {
            continue;
        };
        let last = last.get_or_insert_with(|| CacheReading {
            last_request: Some(time),
            context_tokens: Some(input + count("output_tokens")),
            cached_tokens: Some(cached),
            input_tokens: Some(input),
            ..CacheReading::default()
        });
        let wrote = |key: &str| usage["cache_creation"][key].as_u64().unwrap_or_default() > 0;
        // The long part comes first in a request and is most of it.
        let seconds = if wrote("ephemeral_1h_input_tokens") {
            HOUR
        } else if wrote("ephemeral_5m_input_tokens") {
            FIVE_MINUTES
        } else {
            continue;
        };
        return Some(last.clone().lives(Some(seconds)));
    }
    last
}

fn codex<'a>(lines: impl Iterator<Item = &'a str> + 'a) -> Option<CacheReading> {
    let mut found: Option<(Value, CacheReading)> = None;
    for line in with(lines, "\"token_count\"") {
        let info = &line["payload"]["info"];
        let usage = &info["last_token_usage"];
        let (Some(input), Some(time)) = (usage["input_tokens"].as_u64(), at(&line["timestamp"]))
        else {
            continue;
        };
        if line["payload"]["type"] != "token_count" || input == 0 {
            continue;
        }
        // The same counts are written again when only the limits changed, so
        // the oldest of them is the request.
        let total = info["total_token_usage"].clone();
        if found.as_ref().is_some_and(|(known, _)| *known != total) {
            break;
        }
        let output = usage["output_tokens"].as_u64().unwrap_or_default();
        let reading = CacheReading {
            last_request: Some(time),
            context_tokens: usage["total_tokens"].as_u64().or(Some(input + output)),
            cached_tokens: usage["cached_input_tokens"].as_u64(),
            input_tokens: Some(input),
            ..CacheReading::default()
        };
        let known = !total.is_null();
        found = Some((total, reading));
        if !known {
            break;
        }
    }
    found.map(|(_, reading)| reading.lives(Some(CODEX_SECONDS)))
}

fn copilot<'a>(lines: impl Iterator<Item = &'a str> + 'a) -> Option<CacheReading> {
    let line = with(lines, "\"session.usage_checkpoint\"")
        .find(|line| line["type"] == "session.usage_checkpoint")?;
    let rows = |key: &str| line["data"][key].as_array().into_iter().flatten();
    let models = rows("promptCacheBreakState")
        .filter_map(|state| state["models"].as_object())
        .flat_map(|models| models.values());
    let model = models.max_by_key(|model| at(&model["cache_expires_at"]));
    let end = rows("modelCacheState")
        .filter_map(|state| {
            Some((
                at(&state["cacheExpiresAt"])?,
                state["cacheTtlSeconds"].as_i64()?,
            ))
        })
        .filter(|(_, seconds)| *seconds > 0)
        .max();
    let count = |key: &str| model.and_then(|model| model[key].as_u64());
    Some(CacheReading {
        last_request: end
            .map(|(end, seconds)| end - Duration::seconds(seconds))
            .or_else(|| at(&line["timestamp"])),
        expires_at: end.map(|(end, _)| end),
        ttl_seconds: end.map(|(_, seconds)| seconds),
        reported: end.is_some(),
        context_tokens: count("prompt_tokens"),
        cached_tokens: count("cache_read"),
        input_tokens: count("prompt_tokens"),
    })
}

#[cfg(test)]
#[path = "agent_cache_reading_tests.rs"]
mod agent_cache_reading_tests;
