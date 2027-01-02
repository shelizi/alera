//! Non-privileged resume settings derived from the exact local native rollout.
//! Historical metadata never grants permissions, changes account selection,
//! or supplies arbitrary command arguments.
use std::io::{Read, Seek, SeekFrom};

use alera_core::managed_agent_launch::{build_managed_agent_launch, ManagedAgentLaunch};
use serde_json::{json, Value};

use super::codex_resume_identity::open_verified_transcript;

const MAX_TAIL_BYTES: u64 = 512 * 1024;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct CodexResumeSettings {
    model: Option<String>,
    effort: Option<String>,
}

impl CodexResumeSettings {
    /// A bounded read of the same file handle that passed UUID/CWD verification.
    pub(super) fn read(id: &str, path: &str, cwd: &str) -> Self {
        let Some(mut file) = open_verified_transcript(id, path, Some(cwd)) else {
            return Self::default();
        };
        let Ok(len) = file.metadata().map(|meta| meta.len()) else {
            return Self::default();
        };
        let start = len.saturating_sub(MAX_TAIL_BYTES);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Self::default();
        }
        let mut bytes = Vec::with_capacity((len - start) as usize);
        if file.take(len - start).read_to_end(&mut bytes).is_err() {
            return Self::default();
        }
        Self::from_tail(&bytes, start != 0)
    }

    fn from_tail(bytes: &[u8], truncated_start: bool) -> Self {
        // Ignore a partial first line and the last incomplete record.
        let bytes = if truncated_start {
            let Some(newline) = bytes.iter().position(|byte| *byte == b'\n') else {
                return Self::default();
            };
            &bytes[newline + 1..]
        } else {
            bytes
        };
        let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else {
            return Self::default();
        };
        for line in bytes[..end].rsplit(|byte| *byte == b'\n') {
            // Cheap prefilter: avoid parsing large tool output records.
            if !line
                .windows(b"turn_context".len())
                .any(|w| w == b"turn_context")
            {
                continue;
            }
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if record["type"] != "turn_context" {
                continue;
            }
            let payload = &record["payload"];
            return Self {
                model: payload["model"]
                    .as_str()
                    .filter(|v| safe_model(v))
                    .map(str::to_owned),
                effort: payload["effort"]
                    .as_str()
                    .filter(|v| build_managed_agent_launch("codex", &json!({"effort": v})).is_ok())
                    .map(str::to_owned),
            };
        }
        Self::default()
    }
}

fn safe_model(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:/-".contains(&byte))
}

/// Only touch launch arguments after the existing provider resume validation
/// succeeds. Leave sandbox, approval, MCP injection and account flags intact.
pub(super) fn apply_resume_settings(
    launch: &mut ManagedAgentLaunch,
    agent: &str,
    settings: &CodexResumeSettings,
) {
    let args = &mut launch.arguments;
    match agent {
        "claude" => {
            // Claude remembers the native conversation's model; a stale flag
            // would override it. Fresh launches do not use this helper.
            remove_option(args, &["--model"], None);
        }
        "codex" => {
            if let Some(model) = &settings.model {
                if let Ok(override_launch) =
                    build_managed_agent_launch("codex", &json!({"model": model}))
                {
                    if !override_launch.arguments.is_empty() {
                        remove_option(args, &["--model", "-m"], None);
                        insert_before_separator(args, override_launch.arguments);
                    }
                }
            }
            if let Some(effort) = &settings.effort {
                if let Ok(override_launch) =
                    build_managed_agent_launch("codex", &json!({"effort": effort}))
                {
                    if !override_launch.arguments.is_empty() {
                        remove_option(args, &["--config", "-c"], Some("model_reasoning_effort"));
                        insert_before_separator(args, override_launch.arguments);
                    }
                }
            }
        }
        _ => {}
    }
}

pub(super) fn insert_before_separator(args: &mut Vec<String>, tokens: Vec<String>) {
    let at = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    args.splice(at..at, tokens);
}

pub(super) fn remove_option(args: &mut Vec<String>, names: &[&str], config_key: Option<&str>) {
    let matches_value = |value: &str| {
        config_key.is_none_or(|key| {
            value
                .split_once('=')
                .is_some_and(|(name, _)| name.trim() == key)
        })
    };
    let mut i = 0;
    while i < args.len() && args[i] != "--" {
        if names.contains(&args[i].as_str()) {
            if args
                .get(i + 1)
                .is_some_and(|value| value != "--" && matches_value(value))
            {
                args.drain(i..i + 2);
                continue;
            }
        } else if names.iter().any(|name| {
            args[i]
                .strip_prefix(*name)
                .and_then(|value| value.strip_prefix('='))
                .is_some_and(matches_value)
        }) {
            args.remove(i);
            continue;
        }
        i += 1;
    }
}

#[cfg(test)]
#[path = "agent_resume_settings_tests.rs"]
mod tests;
