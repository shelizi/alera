//! Reviewed settings projection for the global management MCP. The canonical
//! owner is RuntimeStore's shared desktop settings, never raw config files.
use alera_core::desktop_settings_contract::{
    extended_portable, terminal_runtime_preference, valid_extended_portable,
    valid_terminal_runtime_preference,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_CHANGES: usize = 12;

#[derive(Clone, Copy)]
struct Spec {
    path: &'static str,
    description: &'static str,
    value_type: &'static str,
    writable: bool,
    range: Option<(f64, f64)>,
    choices: &'static [&'static str],
}

const fn boolean(path: &'static str, description: &'static str, writable: bool) -> Spec {
    Spec {
        path,
        description,
        value_type: "boolean",
        writable,
        range: None,
        choices: &[],
    }
}
const fn number(
    path: &'static str,
    description: &'static str,
    value_type: &'static str,
    min: f64,
    max: f64,
    writable: bool,
) -> Spec {
    Spec {
        path,
        description,
        value_type,
        writable,
        range: Some((min, max)),
        choices: &[],
    }
}
const fn choice(
    path: &'static str,
    description: &'static str,
    choices: &'static [&'static str],
    writable: bool,
) -> Spec {
    Spec {
        path,
        description,
        value_type: "string",
        writable,
        range: None,
        choices,
    }
}
const fn text(path: &'static str, description: &'static str, writable: bool) -> Spec {
    Spec {
        path,
        description,
        value_type: "string",
        writable,
        range: None,
        choices: &[],
    }
}
const fn read_only(
    path: &'static str,
    description: &'static str,
    value_type: &'static str,
) -> Spec {
    Spec {
        path,
        description,
        value_type,
        writable: false,
        range: None,
        choices: &[],
    }
}

// Explicit allowlist: secrets, arbitrary paths, model credentials, external
// endpoints and permission bypasses are not management settings. Runtime
// policies that can destroy history, disable confirmations, or alter consent
// remain read-only even where the shared desktop owner supports writing.
const SPECS: &[Spec] = &[
    choice(
        "general.language",
        "Application display language",
        &[
            "system",
            "english",
            "traditionalChinese",
            "simplifiedChinese",
            "japanese",
        ],
        true,
    ),
    boolean(
        "general.autoGitFetchEnabled",
        "Automatically fetch Git remotes",
        true,
    ),
    number(
        "general.autoGitFetchIntervalMinutes",
        "Automatic Git fetch interval (minutes)",
        "integer",
        1.,
        60.,
        true,
    ),
    boolean("general.showTrayIcon", "Show system tray icon", true),
    boolean("general.showDockBadge", "Show dock badge", true),
    boolean("general.showTrayBadge", "Show tray badge", true),
    boolean(
        "general.confirmProjectRemoval",
        "Confirm before project removal",
        false,
    ),
    boolean(
        "general.confirmWorkspaceRemoval",
        "Confirm before workspace removal",
        false,
    ),
    number(
        "general.autoArchiveWorkspacesAfterDays",
        "Workspace auto-archive age (days; zero disables)",
        "integer",
        0.,
        36500.,
        false,
    ),
    number(
        "terminal.fontSize",
        "Terminal font size",
        "number",
        8.,
        48.,
        true,
    ),
    text("terminal.fontFamily", "Terminal font family", true),
    number(
        "terminal.fontWeight",
        "Terminal font weight",
        "integer",
        100.,
        900.,
        true,
    ),
    number(
        "terminal.lineHeight",
        "Terminal line height",
        "number",
        0.8,
        2.4,
        true,
    ),
    choice(
        "terminal.cursorShape",
        "Terminal cursor shape",
        &["block", "bar", "underline"],
        true,
    ),
    boolean("terminal.cursorBlink", "Terminal cursor blinking", true),
    text("terminal.themeName", "Terminal theme name", true),
    number(
        "terminal.backgroundOpacity",
        "Terminal background opacity",
        "number",
        0.,
        1.,
        true,
    ),
    number(
        "terminal.cursorOpacity",
        "Terminal cursor opacity",
        "number",
        0.,
        1.,
        true,
    ),
    number(
        "terminal.paddingX",
        "Terminal horizontal padding",
        "number",
        0.,
        64.,
        true,
    ),
    number(
        "terminal.paddingY",
        "Terminal vertical padding",
        "number",
        0.,
        64.,
        true,
    ),
    boolean(
        "terminal.showComposerByDefault",
        "Show terminal prompt composer by default",
        true,
    ),
    choice(
        "terminal.toolbarCorner",
        "Terminal toolbar corner",
        &["topLeft", "topRight", "bottomLeft", "bottomRight"],
        true,
    ),
    number(
        "terminal.tuiScrollSensitivity",
        "Terminal TUI scrolling sensitivity",
        "integer",
        1.,
        10.,
        true,
    ),
    boolean(
        "terminal.clipboardOnSelect",
        "Copy selected terminal text to clipboard",
        true,
    ),
    read_only(
        "terminal.loginShell",
        "Use login shell (null follows Host defaults)",
        "booleanOrNull",
    ),
    number(
        "terminal.outputRefreshFps",
        "Terminal output refresh rate (FPS)",
        "integer",
        5.,
        120.,
        true,
    ),
    number(
        "terminal.bufferBudgetMegabytes",
        "Terminal buffer memory budget (MiB)",
        "integer",
        0.,
        4096.,
        false,
    ),
    number(
        "terminal.hostScrollbackBytes",
        "Host retained terminal history bytes",
        "integer",
        1_000_000.,
        256_000_000.,
        false,
    ),
    number(
        "terminal.hostEmptyShutdownDelaySeconds",
        "Host idle shutdown delay when empty (seconds)",
        "integer",
        5.,
        3600.,
        false,
    ),
    number(
        "terminal.hostDetachedSessionShutdownDelaySeconds",
        "Host detached session shutdown delay (seconds)",
        "integer",
        5.,
        86400.,
        false,
    ),
    text("editor.themeName", "Editor theme name", true),
    number(
        "editor.tabSize",
        "Editor indentation tab size",
        "integer",
        1.,
        16.,
        true,
    ),
    boolean("editor.autosaveEnabled", "Editor autosave", true),
    number(
        "editor.autosaveDelaySeconds",
        "Editor autosave delay (seconds)",
        "integer",
        1.,
        60.,
        true,
    ),
    boolean("editor.twoRowTabs", "Use two rows of editor tabs", true),
    choice(
        "editor.externalEditor",
        "External editor",
        &["zed", "vscode"],
        true,
    ),
    boolean(
        "explorer.showHiddenFiles",
        "Show hidden files in Explorer",
        true,
    ),
    boolean(
        "explorer.showIgnoredFiles",
        "Show Git-ignored files in Explorer",
        true,
    ),
    choice(
        "keyboard.terminalPolicy",
        "Keyboard shortcut priority",
        &["appFirst", "terminalFirst"],
        true,
    ),
    boolean(
        "agents.agentStatusNotificationsEnabled",
        "Agent status notifications",
        true,
    ),
    boolean(
        "agents.agentStatusFinishedNotificationsEnabled",
        "Agent finished notifications",
        true,
    ),
    boolean(
        "agents.showTabTitlesInSidebar",
        "Show Agent tab titles in sidebar",
        true,
    ),
    boolean(
        "agents.showTaskSummariesInSidebar",
        "Show Agent task summaries in sidebar",
        true,
    ),
    read_only(
        "agents.defaultAgentProfileId",
        "Default coding Agent profile (not the management provider)",
        "stringOrNull",
    ),
    boolean(
        alera_core::desktop_settings_contract::COMBINE_REPORTS_PATH,
        "Combine finished Agent reports before waking the group chat lead",
        true,
    ),
    number(
        alera_core::desktop_settings_contract::MERGE_MINUTES_PATH,
        "Longest wait of a report or reminder for the lead, in minutes",
        "integer",
        0.,
        60.,
        true,
    ),
    number(
        alera_core::desktop_settings_contract::REPORT_COUNT_PATH,
        "Reports that wake the lead at once when so many wait",
        "integer",
        1.,
        20.,
        true,
    ),
    boolean(
        alera_core::desktop_settings_contract::TODO_REPORTS_NOW_PATH,
        "Hand over a report at once when an open todo waits for its work",
        true,
    ),
    Spec {
        path: alera_core::agent_order::DISPATCH_ORDER_PATH,
        description: "Ordered fallback list of Agents for alera.propose_worker when profileId is omitted; each item is {agent, model?, effort?}",
        value_type: "array",
        writable: true,
        range: None,
        choices: &[],
    },
    boolean(
        "agents.builtinMcpEnabled",
        "Built-in Agent MCP integration",
        false,
    ),
    boolean("aiDictation.enabled", "Voice dictation availability", false),
    choice(
        "aiDictation.transcriptionEngine",
        "Voice transcription engine",
        &[
            "localWhisper",
            "codexSubscription",
            "openAiCompatible",
            "systemOnDevice",
            "systemRecognition",
        ],
        false,
    ),
    choice(
        "aiDictation.rewriteMode",
        "Voice text post-processing",
        &["off", "cleanUp", "summarize"],
        true,
    ),
    number(
        "aiDictation.timeoutSeconds",
        "Voice transcription timeout (seconds)",
        "integer",
        5.,
        300.,
        true,
    ),
];

fn spec(path: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.path == path)
}

fn row(s: &Spec, snapshot: &Value) -> Result<Value, &'static str> {
    let value = snapshot["values"]
        .get(s.path)
        .ok_or("Shared setting unavailable")?;
    let mut item = json!({"path":s.path,"description":s.description,"sectionId":s.path.split('.').next().unwrap_or_default(),
        "type":s.value_type,"writable":s.writable,"requiresApproval":s.writable,
        "value":value,"saved":snapshot["present"][s.path],"owner":"sharedDesktopSettings"});
    if let Some((min, max)) = s.range {
        item["minimum"] = json!(min);
        item["maximum"] = json!(max);
    }
    if !s.choices.is_empty() {
        item["enum"] = json!(s.choices);
    }
    Ok(item)
}

pub(crate) fn list(snapshot: &Value, query: &str, limit: usize) -> Result<Value, &'static str> {
    if query.len() > 512 || limit == 0 || limit > 100 {
        return Err("Invalid settings query or limit");
    }
    let query = query.to_lowercase();
    let mut rows = Vec::new();
    for s in SPECS {
        if query.is_empty()
            || s.path.to_lowercase().contains(&query)
            || s.description.to_lowercase().contains(&query)
        {
            rows.push(row(s, snapshot)?);
        }
    }
    let total = rows.len();
    rows.truncate(limit);
    Ok(
        json!({"kind":"settings","items":rows,"totalMatches":total,"truncated":total>rows.len(),
        "scope":"sharedDesktopSettings","liveUiApplied":false}),
    )
}

pub(crate) fn get(snapshot: &Value, path: &str) -> Result<Value, &'static str> {
    let s = spec(path).ok_or("Unknown or private management setting")?;
    row(s, snapshot)
}

pub(crate) fn valid_writable_value(path: &str, value: &Value) -> bool {
    let Some(s) = spec(path) else { return false };
    if !s.writable {
        return false;
    }
    // Share the same typed validation as the actual owner. Explicit older
    // basic fields below mirror the small non-extended owner contract.
    if path == alera_core::agent_order::DISPATCH_ORDER_PATH {
        return alera_core::agent_order::validate_agent_order_json(value);
    }
    if alera_core::desktop_settings_contract::lead_wake_preference(path) {
        return alera_core::desktop_settings_contract::valid_lead_wake_preference(path, value);
    }
    if terminal_runtime_preference(path) {
        return valid_terminal_runtime_preference(path, value);
    }
    if extended_portable(path) {
        return valid_extended_portable(path, value);
    }
    match path {
        "general.language" | "editor.externalEditor" => {
            value.as_str().is_some_and(|v| s.choices.contains(&v))
        }
        "general.autoGitFetchEnabled"
        | "editor.autosaveEnabled"
        | "editor.twoRowTabs"
        | "explorer.showHiddenFiles"
        | "explorer.showIgnoredFiles" => value.is_boolean(),
        "general.autoGitFetchIntervalMinutes" => {
            value.as_u64().is_some_and(|n| (1..=60).contains(&n))
        }
        "terminal.fontSize" => value
            .as_f64()
            .is_some_and(|n| n.is_finite() && (8.0..=48.0).contains(&n)),
        "editor.tabSize" => value.as_u64().is_some_and(|n| (1..=16).contains(&n)),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RequestedChange {
    pub path: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewedChange {
    pub path: String,
    pub expected_value: Value,
    pub value: Value,
}

pub(crate) fn validate_requested(changes: &[RequestedChange]) -> Result<(), &'static str> {
    if changes.is_empty() || changes.len() > MAX_CHANGES {
        return Err("Expected 1 to 12 distinct setting changes");
    }
    let mut seen = std::collections::HashSet::new();
    for c in changes {
        if !seen.insert(c.path.as_str()) {
            return Err("Duplicate setting path");
        }
        if !valid_writable_value(&c.path, &c.value) {
            return Err("Unknown, read-only or invalid management setting");
        }
    }
    Ok(())
}

fn equal(path: &str, a: &Value, b: &Value) -> bool {
    if path == "terminal.fontSize" {
        a.as_f64() == b.as_f64()
    } else {
        a == b
    }
}

pub(crate) fn review(
    snapshot: &Value,
    changes: &[RequestedChange],
) -> Result<Vec<ReviewedChange>, &'static str> {
    validate_requested(changes)?;
    let mut reviewed = Vec::new();
    for change in changes {
        let prior = snapshot["values"]
            .get(&change.path)
            .ok_or("Shared setting unavailable")?;
        if !valid_writable_value(&change.path, prior) {
            return Err("Current setting is invalid or unavailable");
        }
        if !equal(&change.path, prior, &change.value) {
            reviewed.push(ReviewedChange {
                path: change.path.clone(),
                expected_value: prior.clone(),
                value: change.value.clone(),
            });
        }
    }
    Ok(reviewed)
}

pub(crate) fn readback(
    snapshot: &Value,
    changes: &[ReviewedChange],
) -> Result<Value, &'static str> {
    let mut items = Vec::new();
    for change in changes {
        let actual = snapshot["values"]
            .get(&change.path)
            .ok_or("Setting readback unavailable")?;
        if !equal(&change.path, actual, &change.value) {
            return Err("Setting readback differs from requested value");
        }
        items
            .push(json!({"path":change.path,"previousValue":change.expected_value,"value":actual}));
    }
    Ok(
        json!({"kind":"settingsApplied","items":items,"stored":true,"liveUiApplied":false,
        "note":"Shared settings committed and read back; desktop rendering acknowledgement is separate."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_settings_are_reviewed_shared_paths_and_have_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for s in SPECS {
            assert!(
                alera_core::desktop_settings_contract::SHARED_DESKTOP_PATHS.contains(&s.path),
                "{}",
                s.path
            );
            assert!(seen.insert(s.path));
            if s.writable {
                assert!(alera_core::desktop_settings_contract::CLI_WRITABLE_PATHS.contains(&s.path));
            }
        }
        assert!(!valid_writable_value(
            "general.confirmProjectRemoval",
            &json!(false)
        ));
        assert!(!valid_writable_value(
            "agents.builtinMcpEnabled",
            &json!(true)
        ));
        assert!(!valid_writable_value(
            "aiDictation.transcriptionEngine",
            &json!("openAiCompatible")
        ));
        assert!(!valid_writable_value("agents.apiKey", &json!("secret")));
        assert!(valid_writable_value("terminal.fontSize", &json!(16.5)));
        assert!(!valid_writable_value("terminal.fontSize", &json!(100)));
        assert!(valid_writable_value("editor.tabSize", &json!(2)));
        assert!(!valid_writable_value("editor.tabSize", &json!(2.5)));
        assert!(valid_writable_value(
            alera_core::agent_order::DISPATCH_ORDER_PATH,
            &json!([{"agent":"claude","model":"sonnet"},{"agent":"codex"}])
        ));
        assert!(!valid_writable_value(
            alera_core::agent_order::DISPATCH_ORDER_PATH,
            &json!([{"agent":"claude"},{"agent":"claude"}])
        ));
    }
    #[test]
    fn review_records_actual_prior_values_and_elides_no_ops() {
        let snapshot = json!({"values":{"terminal.fontSize":13.0,"editor.tabSize":4}});
        let changes = vec![
            RequestedChange {
                path: "terminal.fontSize".into(),
                value: json!(13),
            },
            RequestedChange {
                path: "editor.tabSize".into(),
                value: json!(2),
            },
        ];
        let reviewed = review(&snapshot, &changes).unwrap();
        assert_eq!(reviewed.len(), 1);
        assert_eq!(reviewed[0].expected_value, 4);
        assert_eq!(reviewed[0].value, 2);
        assert!(readback(&snapshot, &reviewed).is_err());
        assert!(readback(&json!({"values":{"editor.tabSize":2}}), &reviewed).is_ok());
        assert!(validate_requested(&[changes[0].clone(), changes[0].clone()]).is_err());
    }
}
