//! Reviewed, non-secret preferences used by both Classic Flutter and GPUI.
//! This contract is intentionally free of the runtime/sqlite feature so the
//! Native frontend, CLI and Host can all depend on one Rust Core vocabulary.
//! Adding a path requires a Rust owner/validator and Classic migration test.
pub const SHARED_DESKTOP_PATHS: [&str; 61] = [
    "general.language",
    "general.autoGitFetchEnabled",
    "general.autoGitFetchIntervalMinutes",
    "terminal.fontSize",
    "editor.autosaveEnabled",
    "editor.tabSize",
    "editor.twoRowTabs",
    "editor.externalEditor",
    "general.confirmProjectRemoval",
    "general.confirmWorkspaceRemoval",
    "general.autoArchiveWorkspacesAfterDays",
    "agents.defaultAgentProfileId",
    "agents.builtinMcpEnabled",
    "explorer.showHiddenFiles",
    "explorer.showIgnoredFiles",
    "general.showTrayIcon",
    "general.showDockBadge",
    "general.showTrayBadge",
    "terminal.fontFamily",
    "terminal.lineHeight",
    "terminal.cursorShape",
    "terminal.cursorBlink",
    "terminal.themeName",
    "terminal.backgroundOpacity",
    "terminal.fontWeight",
    "terminal.cursorOpacity",
    "terminal.paddingX",
    "terminal.paddingY",
    "terminal.showComposerByDefault",
    "terminal.toolbarCorner",
    "terminal.wordSeparators",
    "terminal.colorOverrides",
    "terminal.loginShell",
    "terminal.hostScrollbackBytes",
    "terminal.outputRefreshFps",
    "terminal.bufferBudgetMegabytes",
    "terminal.hostEmptyShutdownDelaySeconds",
    "terminal.hostDetachedSessionShutdownDelaySeconds",
    "terminal.tuiScrollSensitivity",
    "terminal.clipboardOnSelect",
    "editor.themeName",
    "editor.autosaveDelaySeconds",
    "agents.agentStatusNotificationsEnabled",
    "agents.agentStatusFinishedNotificationsEnabled",
    "agents.showTabTitlesInSidebar",
    "agents.showTaskSummariesInSidebar",
    "editor.quickOpenExcludedDirectories",
    "agents.quotaUnpinnedKeys",
    crate::agent_order::DISPATCH_ORDER_PATH,
    "keyboard.overrides",
    "keyboard.terminalPolicy",
    "aiDictation.enabled",
    "aiDictation.transcriptionEngine",
    "aiDictation.language",
    "aiDictation.rewriteMode",
    "aiDictation.timeoutSeconds",
    crate::whisper_models::LOCAL_MODEL_PATH,
    COMBINE_REPORTS_PATH,
    MERGE_MINUTES_PATH,
    REPORT_COUNT_PATH,
    TODO_REPORTS_NOW_PATH,
];

/// When the lead is told about reports and other notices that can wait.
pub const COMBINE_REPORTS_PATH: &str = "agents.combineWorkerReports";
pub const MERGE_MINUTES_PATH: &str = "agents.leadWakeMergeMinutes";
pub const REPORT_COUNT_PATH: &str = "agents.reportMergeCount";
pub const TODO_REPORTS_NOW_PATH: &str = "agents.sendReportsForWaitingTodos";

pub fn lead_wake_preference(path: &str) -> bool {
    matches!(
        path,
        COMBINE_REPORTS_PATH | MERGE_MINUTES_PATH | REPORT_COUNT_PATH | TODO_REPORTS_NOW_PATH
    )
}

pub fn valid_lead_wake_preference(path: &str, value: &serde_json::Value) -> bool {
    match path {
        COMBINE_REPORTS_PATH | TODO_REPORTS_NOW_PATH => value.is_boolean(),
        MERGE_MINUTES_PATH => value.as_u64().is_some_and(|n| n <= 60),
        REPORT_COUNT_PATH => value.as_u64().is_some_and(|n| (1..=20).contains(&n)),
        _ => false,
    }
}

/// CLI/Agent-facing writes stay narrower than owner-backed Classic Settings.
/// An Agent cannot silently disable destructive confirmation switches.
pub const CLI_WRITABLE_PATHS: [&str; 58] = [
    "general.language",
    "general.autoGitFetchEnabled",
    "general.autoGitFetchIntervalMinutes",
    "terminal.fontSize",
    "editor.autosaveEnabled",
    "editor.tabSize",
    "editor.twoRowTabs",
    "editor.externalEditor",
    "agents.defaultAgentProfileId",
    "agents.builtinMcpEnabled",
    "explorer.showHiddenFiles",
    "explorer.showIgnoredFiles",
    "general.showTrayIcon",
    "general.showDockBadge",
    "general.showTrayBadge",
    "terminal.fontFamily",
    "terminal.lineHeight",
    "terminal.cursorShape",
    "terminal.cursorBlink",
    "terminal.themeName",
    "terminal.backgroundOpacity",
    "terminal.fontWeight",
    "terminal.cursorOpacity",
    "terminal.paddingX",
    "terminal.paddingY",
    "terminal.showComposerByDefault",
    "terminal.toolbarCorner",
    "terminal.wordSeparators",
    "terminal.colorOverrides",
    "terminal.loginShell",
    "terminal.hostScrollbackBytes",
    "terminal.outputRefreshFps",
    "terminal.bufferBudgetMegabytes",
    "terminal.hostEmptyShutdownDelaySeconds",
    "terminal.hostDetachedSessionShutdownDelaySeconds",
    "terminal.tuiScrollSensitivity",
    "terminal.clipboardOnSelect",
    "editor.themeName",
    "editor.autosaveDelaySeconds",
    "agents.agentStatusNotificationsEnabled",
    "agents.agentStatusFinishedNotificationsEnabled",
    "agents.showTabTitlesInSidebar",
    "agents.showTaskSummariesInSidebar",
    "editor.quickOpenExcludedDirectories",
    "agents.quotaUnpinnedKeys",
    crate::agent_order::DISPATCH_ORDER_PATH,
    "keyboard.overrides",
    "keyboard.terminalPolicy",
    "aiDictation.enabled",
    "aiDictation.transcriptionEngine",
    "aiDictation.language",
    "aiDictation.rewriteMode",
    "aiDictation.timeoutSeconds",
    crate::whisper_models::LOCAL_MODEL_PATH,
    COMBINE_REPORTS_PATH,
    MERGE_MINUTES_PATH,
    REPORT_COUNT_PATH,
    TODO_REPORTS_NOW_PATH,
];

pub const HOST_SCROLLBACK_PATH: &str = "terminal.hostScrollbackBytes";
pub const OUTPUT_REFRESH_FPS_PATH: &str = "terminal.outputRefreshFps";
pub const DEFAULT_HOST_SCROLLBACK_BYTES: u64 = 10_000_000;
pub const DEFAULT_OUTPUT_REFRESH_FPS: u64 = 20;
pub const TERMINAL_MEMORY_BUDGET_PATH: &str = "terminal.bufferBudgetMegabytes";
pub const DEFAULT_TERMINAL_MEMORY_BUDGET_MB: u64 = 256;
pub const HOST_EMPTY_SHUTDOWN_PATH: &str = "terminal.hostEmptyShutdownDelaySeconds";
pub const HOST_DETACHED_SHUTDOWN_PATH: &str = "terminal.hostDetachedSessionShutdownDelaySeconds";
pub const DEFAULT_HOST_EMPTY_SHUTDOWN_SECONDS: u64 = 30;
pub const DEFAULT_HOST_DETACHED_SHUTDOWN_SECONDS: u64 = 3600;

pub fn terminal_runtime_preference(path: &str) -> bool {
    matches!(path, HOST_SCROLLBACK_PATH | OUTPUT_REFRESH_FPS_PATH | TERMINAL_MEMORY_BUDGET_PATH | HOST_EMPTY_SHUTDOWN_PATH | HOST_DETACHED_SHUTDOWN_PATH)
}

pub fn valid_terminal_runtime_preference(path: &str, value: &serde_json::Value) -> bool {
    match path {
        HOST_SCROLLBACK_PATH => value.as_u64().is_some_and(|n| (1_000_000..=256_000_000).contains(&n)),
        OUTPUT_REFRESH_FPS_PATH => value.as_u64().is_some_and(|n| (5..=120).contains(&n)),
        TERMINAL_MEMORY_BUDGET_PATH => value.as_u64().is_some_and(|n| n <= 4096),
        HOST_EMPTY_SHUTDOWN_PATH => value.as_u64().is_some_and(|n| (5..=3600).contains(&n)),
        HOST_DETACHED_SHUTDOWN_PATH => value.as_u64().is_some_and(|n| (5..=86400).contains(&n)),
        _ => false,
    }
}

/// Already-Classic-portable, reviewed non-secret UI fields.
/// Classic's quota pin key format. Account identifiers are opaque and are
/// never interpreted as executable paths or authentication tokens.
pub fn valid_quota_unpinned_keys(value: &serde_json::Value) -> bool {
    let Some(keys) = value.as_array() else {
        return false;
    };
    if keys.len() > 128 {
        return false;
    }
    let mut seen = std::collections::HashSet::new();
    keys.iter().all(|entry| {
        let Some(key) = entry.as_str() else {
            return false;
        };
        let supported = matches!(
            key,
            "codex" | "kimi" | "grok" | "cursor" | "agy" | "minimax" | "zai" | "devin"
        ) || ["claude:", "codex:", "opencode:"]
            .iter()
            .any(|prefix| key.strip_prefix(prefix).is_some_and(|id| !id.is_empty()));
        supported
            && key.len() <= 300
            && key == key.trim()
            && !key.chars().any(char::is_control)
            && seen.insert(key)
    })
}

/// These existing Classic portable preferences contain no audio, endpoints,
/// credentials, consent, or device-specific installed model state.
pub fn shared_dictation_preference(path: &str) -> bool {
    matches!(path,
        "aiDictation.enabled" | "aiDictation.transcriptionEngine" |
        "aiDictation.language" | "aiDictation.rewriteMode" | "aiDictation.timeoutSeconds")
}

/// Appearance preferences already present in Classic's portable terminal model.
pub fn shared_terminal_appearance_preference(path: &str) -> bool {
    matches!(path, "terminal.fontWeight" | "terminal.cursorOpacity" | "terminal.paddingX" | "terminal.paddingY" | "terminal.toolbarCorner" | "terminal.wordSeparators" | "terminal.colorOverrides")
}

pub fn extended_portable(path: &str) -> bool {
    if shared_dictation_preference(path) || shared_terminal_appearance_preference(path) || path == "terminal.showComposerByDefault" { return true; }
    matches!(
        path,
        "general.showTrayIcon"
            | "general.showDockBadge"
            | "general.showTrayBadge"
            | "terminal.fontFamily"
            | "terminal.lineHeight"
            | "terminal.cursorShape"
            | "terminal.cursorBlink"
            | "terminal.themeName"
            | "terminal.backgroundOpacity"
            | "terminal.tuiScrollSensitivity"
            | "terminal.clipboardOnSelect"
            | "editor.themeName"
            | "editor.autosaveDelaySeconds"
            | "agents.agentStatusNotificationsEnabled"
            | "agents.agentStatusFinishedNotificationsEnabled"
            | "agents.showTabTitlesInSidebar"
            | "agents.showTaskSummariesInSidebar"
            | "editor.quickOpenExcludedDirectories"
            | "keyboard.overrides"
            | "keyboard.terminalPolicy"
    )
}

pub const TERMINAL_COLOR_FIELDS:[&str;4]=["foreground","background","cursor","selection"];

/// Classic accepts six-digit RGB with an optional leading #. Canonicalize
/// missing/null fields so older sparse maps compare equal to new full maps.
pub fn normalize_terminal_hex_color(text:&str)->Option<String>{
    let text=text.trim();
    let hex=text.strip_prefix('#').unwrap_or(text);
    (hex.len()==6 && hex.bytes().all(|b|b.is_ascii_hexdigit()))
        .then(||format!("#{}",hex.to_ascii_lowercase()))
}

pub fn normalize_terminal_color_overrides(value:&serde_json::Value)->Option<serde_json::Value>{
    use serde_json::{Map,Value};
    let object=value.as_object()?;
    if object.keys().any(|key|!TERMINAL_COLOR_FIELDS.contains(&key.as_str())){return None;}
    let mut normalized=Map::new();
    for field in TERMINAL_COLOR_FIELDS{
        let color=match object.get(field){
            None|Some(Value::Null)=>Value::Null,
            Some(Value::String(text))=>Value::String(normalize_terminal_hex_color(text)?),
            _=>return None,
        };
        normalized.insert(field.to_owned(),color);
    }
    Some(Value::Object(normalized))
}

/// Readback contract is available to Native even without the SQLite runtime.
pub fn valid_extended_portable(path: &str, value: &serde_json::Value) -> bool {
    match path {
        "aiDictation.enabled" => value.is_boolean(),
        "aiDictation.transcriptionEngine" => value.as_str().is_some_and(|v|matches!(v,
            "localWhisper"|"codexSubscription"|"openAiCompatible"|"systemOnDevice"|"systemRecognition")),
        "aiDictation.language" => value.is_null() || value.as_str().is_some_and(|v|
            !v.is_empty() && v.len()<=64 && v.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'))),
        "aiDictation.rewriteMode" => value.as_str().is_some_and(|v|matches!(v,"off"|"cleanUp"|"summarize")),
        "aiDictation.timeoutSeconds" => value.as_u64().is_some_and(|v|(5..=300).contains(&v)),
        "keyboard.overrides" => valid_keyboard_overrides(value),
        "keyboard.terminalPolicy" => value
            .as_str()
            .is_some_and(|policy| matches!(policy, "appFirst" | "terminalFirst")),
        "editor.quickOpenExcludedDirectories" => value.as_array().is_some_and(|items| {
            items.len() <= 128 && {
                let mut seen = std::collections::HashSet::new();
                items.iter().all(|item| {
                    item.as_str().is_some_and(|name| {
                        valid_excluded_directory_name(name) && seen.insert(name.to_lowercase())
                    })
                })
            }
        }),
        "general.showTrayIcon"
        | "general.showDockBadge"
        | "general.showTrayBadge"
        | "terminal.cursorBlink"
        | "terminal.clipboardOnSelect"
        | "terminal.showComposerByDefault"
        | "agents.agentStatusNotificationsEnabled"
        | "agents.agentStatusFinishedNotificationsEnabled"
        | "agents.showTabTitlesInSidebar"
        | "agents.showTaskSummariesInSidebar" => value.is_boolean(),
        "terminal.lineHeight" => value
            .as_f64()
            .is_some_and(|v| v.is_finite() && (0.8..=2.4).contains(&v)),
        "terminal.fontWeight" => value.as_u64().is_some_and(|v| (100..=900).contains(&v)),
        "terminal.paddingX" | "terminal.paddingY" => value.as_f64()
            .is_some_and(|v| v.is_finite() && (0.0..=64.0).contains(&v)),
        "terminal.backgroundOpacity" | "terminal.cursorOpacity" => value
            .as_f64()
            .is_some_and(|v| v.is_finite() && (0.0..=1.0).contains(&v)),
        "terminal.tuiScrollSensitivity" => value.as_u64().is_some_and(|v| (1..=10).contains(&v)),
        "editor.autosaveDelaySeconds" => value.as_u64().is_some_and(|v| (1..=60).contains(&v)),
        "terminal.colorOverrides" => normalize_terminal_color_overrides(value).is_some(),
        "terminal.wordSeparators" => value.is_null() || value.as_str().is_some_and(|v|v.len()<=1024 && !v.chars().any(char::is_control)),
        "terminal.toolbarCorner" => value.as_str().is_some_and(|v| matches!(v, "topLeft" | "topRight" | "bottomLeft" | "bottomRight")),
        "terminal.cursorShape" => value
            .as_str()
            .is_some_and(|v| matches!(v, "block" | "bar" | "underline")),
        "terminal.fontFamily" | "terminal.themeName" | "editor.themeName" => {
            value.as_str().is_some_and(|v| {
                !v.trim().is_empty() && v.len() <= 128 && !v.chars().any(char::is_control)
            })
        }
        _ => false,
    }
}

/// Match Classic's portable keyboard map shape. Unknown action names and
/// chord strings are retained verbatim; the UI parses only supported chords.
/// Never interpret an arbitrary settings object or command as a binding.
pub fn valid_keyboard_overrides(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|overrides| {
        overrides.values().all(|chords| {
            chords
                .as_array()
                .is_some_and(|items| items.iter().all(serde_json::Value::is_string))
        })
    })
}

/// Limit each JSON argument to leave room for both escaped CAS arguments
/// in Windows' process command line. Larger Classic maps remain readable
/// and intact; Native must not truncate them to perform an edit.
pub const MAX_KEYBOARD_CLI_VALUE_BYTES: usize = 7 * 1024;

/// A Quick Open exclusion is one directory *name*, never a filesystem path.
pub fn valid_excluded_directory_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
}

/// Match the Classic editor's first-run exclusion catalog.
pub const QUICK_OPEN_DEFAULT_EXCLUDED_DIRECTORIES: &[&str] = &[
    "node_modules",
    ".dart_tool",
    "vendor",
    "vendor-bin",
    ".phpunit.cache",
    "coverage",
    "Pods",
    ".gradle",
    ".venv",
    "venv",
    ".tox",
    "__pypackages__",
    "bower_components",
    "jspm_packages",
    ".pnpm-store",
    ".pub-cache",
    "target",
    "bin",
    "obj",
    ".vs",
    "packages",
    "TestResults",
    "BenchmarkDotNet.Artifacts",
    "artifacts",
];

pub fn quick_open_default_excluded_directories_json() -> serde_json::Value {
    serde_json::json!(QUICK_OPEN_DEFAULT_EXCLUDED_DIRECTORIES)
}

pub fn cli_writable(path: &str) -> bool {
    CLI_WRITABLE_PATHS.contains(&path)
}

/// CLI only accepts scalars and specifically reviewed structured preferences.
/// Never broaden arbitrary shared Settings or credential writes.
pub fn cli_set_value_allowed(path: &str, value: &serde_json::Value) -> bool {
    if !cli_writable(path) {
        return false;
    }
    if lead_wake_preference(path) {
        valid_lead_wake_preference(path, value)
    } else if path == "editor.externalEditor" {
        value
            .as_str()
            .is_some_and(|editor| matches!(editor, "zed" | "vscode"))
    } else if path == "terminal.colorOverrides" {
        normalize_terminal_color_overrides(value).is_some()
    } else if terminal_runtime_preference(path) {
        valid_terminal_runtime_preference(path, value)
    } else if path == "terminal.loginShell" {
        value.is_null() || value.is_boolean()
    } else if path == "agents.builtinMcpEnabled" {
        value.is_boolean()
    } else if path == "agents.quotaUnpinnedKeys" {
        valid_quota_unpinned_keys(value)
    } else if path == crate::agent_order::DISPATCH_ORDER_PATH {
        crate::agent_order::validate_agent_order_json(value)
    } else if path == "keyboard.overrides" {
        valid_keyboard_overrides(value)
            && serde_json::to_vec(value)
                .is_ok_and(|bytes| bytes.len() <= MAX_KEYBOARD_CLI_VALUE_BYTES)
    } else if path == crate::whisper_models::LOCAL_MODEL_PATH {
        crate::whisper_models::valid_model_selection(value)
    } else if path == "keyboard.terminalPolicy" || shared_dictation_preference(path) {
        valid_extended_portable(path, value)
    } else {
        !value.is_array() && !value.is_object()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn terminal_runtime_setting_bounds_and_ownership() {
        use serde_json::json;
        assert!(cli_set_value_allowed(TERMINAL_MEMORY_BUDGET_PATH,&json!(0)));
        assert!(cli_set_value_allowed(TERMINAL_MEMORY_BUDGET_PATH,&json!(4096)));
        assert!(!cli_set_value_allowed(TERMINAL_MEMORY_BUDGET_PATH,&json!(4097)));
        assert!(!cli_set_value_allowed(TERMINAL_MEMORY_BUDGET_PATH,&json!(-1)));
        assert!(!extended_portable(TERMINAL_MEMORY_BUDGET_PATH));
        for (path,min,max) in [(HOST_SCROLLBACK_PATH,1_000_000u64,256_000_000u64),(OUTPUT_REFRESH_FPS_PATH,5,120),(HOST_EMPTY_SHUTDOWN_PATH,5,3600),(HOST_DETACHED_SHUTDOWN_PATH,5,86400)] {
            assert!(terminal_runtime_preference(path));
            assert!(!extended_portable(path));
            for n in [min,max] { assert!(cli_set_value_allowed(path,&json!(n))); }
            for n in [min-1,max+1] { assert!(!cli_set_value_allowed(path,&json!(n))); }
            assert!(!cli_set_value_allowed(path,&json!("20")));
        }
    }

    #[test]
    fn classic_terminal_appearance_bounds() {
        use serde_json::json;
        assert!(cli_set_value_allowed("terminal.colorOverrides",&json!({"foreground":" ABCDEF ","cursor":null})));
        assert_eq!(normalize_terminal_color_overrides(&json!({"foreground":" ABCDEF "})).unwrap(),
            json!({"foreground":"#abcdef","background":null,"cursor":null,"selection":null}));
        for invalid in [json!({"foreground":"#123"}),json!({"background":"#11223344"}),json!({"cursor":3}),json!({"path":"secret"}),json!(null)]{
            assert!(!cli_set_value_allowed("terminal.colorOverrides",&invalid));
        }
        assert!(cli_set_value_allowed("terminal.loginShell",&serde_json::Value::Null));
        assert!(cli_set_value_allowed("terminal.loginShell",&json!(true)));
        assert!(!cli_set_value_allowed("terminal.loginShell",&json!("bash")));
        assert!(!extended_portable("terminal.loginShell"));
        assert!(cli_writable("terminal.wordSeparators"));
        assert!(valid_extended_portable("terminal.wordSeparators",&serde_json::Value::Null));
        assert!(valid_extended_portable("terminal.wordSeparators",&json!(":中文-")));
        assert!(!valid_extended_portable("terminal.wordSeparators",&json!("\n")));
        assert!(!valid_extended_portable("terminal.wordSeparators",&json!("x".repeat(1025))));
        assert!(cli_writable("terminal.toolbarCorner"));
        for corner in ["topLeft","topRight","bottomLeft","bottomRight"] {
            assert!(valid_extended_portable("terminal.toolbarCorner",&json!(corner)));
        }
        assert!(!valid_extended_portable("terminal.toolbarCorner",&json!("center")));
        assert!(!valid_extended_portable("terminal.toolbarCorner",&json!(true)));
        for path in ["terminal.fontWeight", "terminal.cursorOpacity", "terminal.paddingX", "terminal.paddingY"] {
            assert!(cli_writable(path) && shared_terminal_appearance_preference(path));
        }
        assert!(valid_extended_portable("terminal.fontWeight", &json!(700)));
        assert!(!valid_extended_portable("terminal.fontWeight", &json!(99)));
        assert!(!valid_extended_portable("terminal.fontWeight", &json!(400.5)));
        assert!(valid_extended_portable("terminal.cursorOpacity", &json!(0.0)));
        assert!(!valid_extended_portable("terminal.cursorOpacity", &json!(1.01)));
        for path in ["terminal.paddingX","terminal.paddingY"] {
            assert!(valid_extended_portable(path,&json!(0)));
            assert!(valid_extended_portable(path,&json!(64.0)));
            assert!(!valid_extended_portable(path,&json!(64.1)));
        }
    }

    #[test]
    fn keyboard_projection_accepts_classic_three_states_and_preserves_future_action_names() {
        use serde_json::json;
        let value =
            json!({"newTerminalTab": ["Mod+T"], "closeTab": [], "futureAction": ["FutureKey"]});
        assert!(valid_extended_portable("keyboard.overrides", &value));
        assert!(cli_set_value_allowed("keyboard.overrides", &value));
        assert!(cli_set_value_allowed("keyboard.overrides", &json!({})));
        for invalid in [
            json!([]),
            json!({"closeTab": null}),
            json!({"closeTab": "Mod+W"}),
            json!({"closeTab": [42]}),
        ] {
            assert!(!valid_extended_portable("keyboard.overrides", &invalid));
            assert!(!cli_set_value_allowed("keyboard.overrides", &invalid));
        }
        let large = json!({"futureAction": ["x".repeat(MAX_KEYBOARD_CLI_VALUE_BYTES)]});
        assert!(valid_keyboard_overrides(&large));
        assert!(!cli_set_value_allowed("keyboard.overrides", &large));
        assert!(cli_set_value_allowed(
            "keyboard.terminalPolicy",
            &json!("terminalFirst")
        ));
        assert!(!cli_set_value_allowed(
            "keyboard.terminalPolicy",
            &json!("unknown")
        ));
        assert!(!cli_set_value_allowed("general.language", &value));
    }

    #[test]
    fn cli_set_accepts_only_validated_quota_pin_arrays_not_arbitrary_objects_or_lists() {
        let valid = serde_json::json!(["claude:default", "agy", "codex:work"]);
        assert!(cli_set_value_allowed("agents.quotaUnpinnedKeys", &valid));
        assert!(cli_set_value_allowed(
            "agents.quotaUnpinnedKeys",
            &serde_json::json!([])
        ));
        assert!(!cli_set_value_allowed(
            "agents.quotaUnpinnedKeys",
            &serde_json::json!(["agy", "agy"])
        ));
        assert!(!cli_set_value_allowed(
            "agents.quotaUnpinnedKeys",
            &serde_json::json!(true)
        ));
        assert!(!cli_set_value_allowed(
            "agents.quotaUnpinnedKeys",
            &serde_json::json!({"tokens":"secret"})
        ));
        assert!(!cli_set_value_allowed("general.language", &valid));
        assert!(!cli_set_value_allowed(
            "editor.twoRowTabs",
            &serde_json::json!({"enabled":true})
        ));
        assert!(cli_set_value_allowed(
            "general.language",
            &serde_json::json!("system")
        ));
        assert!(cli_set_value_allowed(
            "editor.twoRowTabs",
            &serde_json::json!(true)
        ));
        assert!(!cli_set_value_allowed(
            "agents.executablePath",
            &serde_json::json!("private")
        ));
    }

    #[test]
    fn safe_cli_writes_are_only_a_subset_of_shared_rust_settings() {
        let unique: HashSet<_> = SHARED_DESKTOP_PATHS.into_iter().collect();
        assert_eq!(unique.len(), SHARED_DESKTOP_PATHS.len());
        assert!(CLI_WRITABLE_PATHS.iter().all(|path| unique.contains(path)));
        assert!(cli_writable("editor.twoRowTabs"));
        assert!(cli_writable("editor.externalEditor"));
        assert!(!extended_portable("editor.externalEditor"));
        assert!(cli_set_value_allowed(
            "editor.externalEditor",
            &serde_json::json!("zed")
        ));
        assert!(cli_set_value_allowed(
            "editor.externalEditor",
            &serde_json::json!("vscode")
        ));
        assert!(!cli_set_value_allowed(
            "editor.externalEditor",
            &serde_json::json!("cmd.exe")
        ));
        assert!(!cli_set_value_allowed(
            "editor.externalEditor",
            &serde_json::json!({"path":"C:/unsafe.exe"})
        ));
        assert!(cli_writable("agents.quotaUnpinnedKeys"));
        assert!(cli_writable(crate::agent_order::DISPATCH_ORDER_PATH));
        assert!(cli_set_value_allowed(
            crate::agent_order::DISPATCH_ORDER_PATH,
            &serde_json::json!([{"agent": "claude", "model": "sonnet"}]),
        ));
        assert!(!cli_set_value_allowed(
            crate::agent_order::DISPATCH_ORDER_PATH,
            &serde_json::json!([{"agent": "unknown"}]),
        ));
        assert!(cli_writable("agents.showTaskSummariesInSidebar"));
        assert!(valid_extended_portable(
            "agents.showTaskSummariesInSidebar",
            &serde_json::json!(true),
        ));
        assert!(!valid_extended_portable(
            "agents.showTaskSummariesInSidebar",
            &serde_json::json!("true"),
        ));
        assert!(!extended_portable("editor.twoRowTabs"));
        assert!(!cli_writable("general.confirmProjectRemoval"));
        assert!(!cli_writable("general.confirmWorkspaceRemoval"));
        assert!(!cli_writable("general.autoArchiveWorkspacesAfterDays"));
        assert!(!cli_writable("agents.executablePath"));
        assert!(extended_portable("terminal.cursorBlink"));
        assert!(valid_extended_portable(
            "terminal.cursorShape",
            &serde_json::json!("underline")
        ));
        assert!(!valid_extended_portable(
            "terminal.cursorShape",
            &serde_json::json!("untrusted")
        ));
        assert!(!valid_extended_portable(
            "editor.autosaveDelaySeconds",
            &serde_json::json!(0)
        ));
        assert!(!valid_extended_portable(
            "terminal.fontFamily",
            &serde_json::json!("\n")
        ));
        assert!(valid_extended_portable(
            "editor.quickOpenExcludedDirectories",
            &quick_open_default_excluded_directories_json()
        ));
        assert!(!valid_extended_portable(
            "editor.quickOpenExcludedDirectories",
            &serde_json::json!(["target", "TARGET"])
        ));
        assert!(!valid_extended_portable(
            "editor.quickOpenExcludedDirectories",
            &serde_json::json!(["../escape"])
        ));
    }

    #[test]
    fn dictation_preferences_are_exactly_reviewed_nonsecret_portable_fields() {
        use serde_json::json;
        for (path,value) in [
            ("aiDictation.enabled",json!(true)),
            ("aiDictation.transcriptionEngine",json!("systemOnDevice")),
            ("aiDictation.transcriptionEngine",json!("openAiCompatible")),
            ("aiDictation.language",json!("zh-Hant-TW")),
            ("aiDictation.language",json!(null)),
            ("aiDictation.rewriteMode",json!("cleanUp")),
            ("aiDictation.timeoutSeconds",json!(300)),
        ] {
            assert!(SHARED_DESKTOP_PATHS.contains(&path));
            assert!(extended_portable(path));
            assert!(cli_set_value_allowed(path,&value));
        }
        for (path,value) in [
            ("aiDictation.enabled",json!("true")),
            ("aiDictation.transcriptionEngine",json!("custom")),
            ("aiDictation.language",json!("../secret")),
            ("aiDictation.language",json!("")),
            ("aiDictation.rewriteMode",json!("execute")),
            ("aiDictation.timeoutSeconds",json!(301)),
        ] { assert!(!cli_set_value_allowed(path,&value)); }
        assert!(cli_set_value_allowed(crate::whisper_models::LOCAL_MODEL_PATH,&json!("whisper-small")));
        assert!(!extended_portable(crate::whisper_models::LOCAL_MODEL_PATH));
        assert!(!cli_set_value_allowed(crate::whisper_models::LOCAL_MODEL_PATH,&json!("../private")));
        for path in ["aiDictation.remoteConsentVersion","aiDictation.systemRecognitionConsentVersion",
            "aiDictation.remoteBaseUrl","aiDictation.apiToken","aiDictation.audioPath"] {
            assert!(!shared_dictation_preference(path));
            assert!(!cli_writable(path));
            assert!(!SHARED_DESKTOP_PATHS.contains(&path));
        }
    }

    #[test]
    fn quota_pin_keys_accept_classic_account_ids_and_reject_duplicates_or_controls() {
        assert!(valid_quota_unpinned_keys(&serde_json::json!([
            "claude:default",
            "codex",
            "codex:secondary-profile",
            "agy",
            "opencode:go"
        ])));
        assert!(!valid_quota_unpinned_keys(&serde_json::json!([
            "claude:", "unknown"
        ])));
        assert!(!valid_quota_unpinned_keys(&serde_json::json!([
            "agy", "agy"
        ])));
        assert!(!valid_quota_unpinned_keys(&serde_json::json!([
            "codex:bad\nname"
        ])));
    }
}
