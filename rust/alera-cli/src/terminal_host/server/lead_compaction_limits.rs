//! Where an Agent program compacts by itself, as far as its own settings say.
//! The files are only read, Alera never changes them. Names and sources are
//! listed in `docs/lead-new-conversation.md`.
use crate::login_shell_environment::login_shell_variables_with_process_overrides;
use alera_core::management_acp::ManagementProvider;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Compaction {
    pub automatic: bool,
    /// In tokens. None when the settings do not name one.
    pub limit: Option<u64>,
}

impl Default for Compaction {
    fn default() -> Self {
        Self {
            automatic: true,
            limit: None,
        }
    }
}

fn claude(variables: &BTreeMap<String, String>, settings: &Value) -> Compaction {
    let variable = |name: &str| {
        settings["env"][name]
            .as_str()
            .map(str::to_owned)
            .or_else(|| variables.get(name).cloned())
            .filter(|value| !value.is_empty())
    };
    let on = |name: &str| variable(name).is_some_and(|value| value != "0" && value != "false");
    let off = on("DISABLE_AUTO_COMPACT")
        || on("DISABLE_COMPACT")
        || settings["autoCompactEnabled"] == false;
    let window = variable("CLAUDE_CODE_AUTO_COMPACT_WINDOW")
        .and_then(|value| value.parse::<u64>().ok())
        .or_else(|| settings["autoCompactWindow"].as_u64())
        .filter(|window| *window > 0);
    let percent = variable("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|percent| (1..=100).contains(percent));
    Compaction {
        automatic: !off,
        limit: window.map(|window| window.saturating_mul(percent.unwrap_or(100)) / 100),
    }
}

fn codex(config: &str) -> Compaction {
    let limit = config
        .parse::<toml_edit::DocumentMut>()
        .ok()
        .and_then(|config| config.get("model_auto_compact_token_limit")?.as_integer())
        .and_then(|limit| u64::try_from(limit).ok())
        .filter(|limit| *limit > 0);
    Compaction {
        limit,
        ..Compaction::default()
    }
}

/// Only Claude Code and Codex tell Alera about their compactions.
pub(super) async fn read(provider: ManagementProvider) -> Compaction {
    let (folder, variable, file) = match provider {
        ManagementProvider::Claude => (".claude", "CLAUDE_CONFIG_DIR", "settings.json"),
        ManagementProvider::Codex => (".codex", "CODEX_HOME", "config.toml"),
        _ => return Compaction::default(),
    };
    let variables = login_shell_variables_with_process_overrides().await;
    let path = variables
        .get(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| crate::user_home::home_dir().map(|home| home.join(folder)))
        .map(|folder| folder.join(file));
    let text = match path {
        Some(path) => tokio::fs::read_to_string(path).await.unwrap_or_default(),
        None => String::new(),
    };
    if provider == ManagementProvider::Codex {
        codex(&text)
    } else {
        claude(
            &variables,
            &serde_json::from_str(&text).unwrap_or(Value::Null),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_settings_of_the_programs_are_understood() {
        let none = BTreeMap::new();
        assert_eq!(claude(&none, &Value::Null), Compaction::default());
        assert!(!claude(&none, &json!({"autoCompactEnabled":false})).automatic);
        assert!(!claude(&none, &json!({"env":{"DISABLE_AUTO_COMPACT":"1"}})).automatic);
        let set =
            json!({"autoCompactWindow":400_000,"env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":"50"}});
        assert_eq!(claude(&none, &set).limit, Some(200_000));
        let config = "model_auto_compact_token_limit = 120000\n";
        assert_eq!(codex(config).limit, Some(120_000));
        assert_eq!(codex("").limit, None);
    }
}
