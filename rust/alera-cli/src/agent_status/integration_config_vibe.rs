use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use toml_edit::{value, ArrayOfTables, DocumentMut, Item, Table};

use super::{home_dir, MANAGED_MARKER};

const TIMEOUT_SECONDS: f64 = 5.0;

/// Vibe's hook events with their `match` filter. `main` keeps subagent turns
/// from ending or restarting the tab's turn. `turn_completed` is left out on
/// purpose: notification hooks run in the background, so it could land after
/// the next prompt already started, and `post_agent` reports the same thing in
/// order.
const HOOKS: &[(&str, Option<&str>)] = &[
    ("session_start", None),
    ("pre_agent", Some("main")),
    // A denied tool may run no post_tool, so the next model call is what ends
    // the approval wait.
    ("pre_llm", Some("main")),
    ("pre_tool", None),
    ("post_tool", None),
    (
        "notification",
        Some("re:approval_requested|question_asked|turn_failed"),
    ),
    ("post_agent", Some("main")),
    ("session_end", None),
];

/// Installs or removes Alera's entries in the user's Vibe `hooks.toml`.
pub(super) fn reconcile(
    script: &Path,
    environment: &BTreeMap<String, String>,
    enabled: bool,
) -> anyhow::Result<()> {
    let path = vibe_home(environment)?.join("hooks.toml");
    let source = match std::fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if !enabled {
                return Ok(());
            }
            String::new()
        }
        Err(error) => return Err(error.into()),
    };
    let updated = updated_hooks(&source, enabled.then_some(script))?;
    // The file belongs to the user and this runs on every terminal launch.
    if updated == source {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, updated)?;
    Ok(())
}

fn vibe_home(environment: &BTreeMap<String, String>) -> anyhow::Result<PathBuf> {
    let home = home_dir()?;
    let Some(configured) = environment
        .get("VIBE_HOME")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return Ok(home.join(".vibe"));
    };
    Ok(match configured.strip_prefix('~') {
        Some("") => home,
        Some(rest) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
        _ => PathBuf::from(configured),
    })
}

/// Returns `source` with Alera's entries matching `script`, or with none of
/// them when `script` is absent. User entries and comments are preserved.
fn updated_hooks(source: &str, script: Option<&Path>) -> anyhow::Result<String> {
    if script.is_none() && !source.contains(MANAGED_MARKER) {
        return Ok(source.to_string());
    }
    let mut document = source
        .parse::<DocumentMut>()
        .map_err(|error| anyhow::anyhow!("Failed to parse Vibe hooks.toml: {error}"))?;
    let desired = script.map(managed_entries).unwrap_or_default();
    let hooks = document
        .entry("hooks")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or_else(|| anyhow::anyhow!("Vibe hooks.toml key `hooks` is not a [[hooks]] list"))?;
    let current = hooks.iter().filter(|entry| is_managed(entry));
    if current
        .map(entry_identity)
        .eq(desired.iter().map(entry_identity))
    {
        return Ok(source.to_string());
    }
    hooks.retain(|entry| !is_managed(entry));
    for entry in desired {
        hooks.push(entry);
    }
    if hooks.is_empty() {
        document.remove("hooks");
    }
    Ok(document.to_string())
}

fn managed_entries(script: &Path) -> Vec<Table> {
    HOOKS
        .iter()
        .map(|(event, matcher)| {
            let mut entry = Table::new();
            entry["name"] = value(format!("alera-{}", event.replace('_', "-")));
            entry["type"] = value(*event);
            if let Some(matcher) = matcher {
                entry["match"] = value(*matcher);
            }
            entry["command"] = value(managed_command(script, event));
            entry["timeout"] = value(TIMEOUT_SECONDS);
            entry["description"] = value("Report agent status to Alera");
            entry.decor_mut().set_prefix("\n");
            entry
        })
        .collect()
}

fn is_managed(entry: &Table) -> bool {
    entry
        .get("command")
        .and_then(Item::as_str)
        .is_some_and(|command| command.contains(MANAGED_MARKER))
}

fn entry_identity(entry: &Table) -> [Option<String>; 4] {
    ["name", "type", "match", "command"]
        .map(|key| entry.get(key).and_then(Item::as_str).map(str::to_string))
}

#[cfg(not(windows))]
fn managed_command(script: &Path, event: &str) -> String {
    super::managed_command(script, "vibe", event)
}

/// Vibe runs hooks through Git Bash when it finds one and PowerShell otherwise,
/// so the command has to parse in both. A bare path does; a quoted one is only
/// a string expression in PowerShell, which is why an unusual path goes through
/// an explicit PowerShell call instead.
#[cfg(windows)]
fn managed_command(script: &Path, event: &str) -> String {
    let path = script.display().to_string().replace('\\', "/");
    if path
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '/' | ':' | '.' | '_' | '-'))
    {
        return format!("{path} vibe {event}");
    }
    let quoted = alera_core::process_shell::powershell_single_quoted(&path);
    format!(
        "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command \"& {quoted} vibe {event}\""
    )
}

#[cfg(test)]
#[path = "integration_config_vibe_tests.rs"]
mod tests;
