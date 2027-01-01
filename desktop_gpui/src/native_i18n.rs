//! Shared Native translation boundary.
//! Texts are taken from the Classic Alera localization vocabulary by
//! tool/generate_settings_locales.py. New pages can reuse tr() and UiLocale.
//!
//! Locale is passed explicitly to avoid global-state cross-window leaks;
//! when GPUI Kit owns more of the surface, synchronize component-level locale
//! separately and notify/repaint the owning view.

mod messages;
#[cfg(test)]
mod source_literals;
#[cfg(test)]
mod source_text_check;
pub use messages::tr_message;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiLocale {
    #[default]
    English,
    TraditionalChinese,
    SimplifiedChinese,
    Japanese,
}

impl UiLocale {
    pub fn from_preference(raw: &str) -> Self {
        match raw {
            "english" => Self::English,
            "traditionalChinese" => Self::TraditionalChinese,
            "simplifiedChinese" => Self::SimplifiedChinese,
            "japanese" => Self::Japanese,
            "system" => Self::from_tag(&system_locale_name()),
            _ => Self::English,
        }
    }

    pub const ALL: [Self; 4] = [
        Self::English,
        Self::TraditionalChinese,
        Self::SimplifiedChinese,
        Self::Japanese,
    ];

    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::TraditionalChinese => "zh-TW",
            Self::SimplifiedChinese => "zh-CN",
            Self::Japanese => "ja",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::TraditionalChinese => "繁體中文",
            Self::SimplifiedChinese => "简体中文",
            Self::Japanese => "日本語",
        }
    }

    pub fn from_tag(raw: &str) -> Self {
        let tag = raw
            .trim()
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .replace('_', "-");
        let tag = tag.to_ascii_lowercase();
        let mut subtags = tag.split('-');
        match subtags.next().unwrap_or_default() {
            "zh" => {
                // Same script-first and region-second policy as Classic.
                // Only inspect the language/script/region, not extensions.
                let first = subtags.next().unwrap_or_default();
                match first {
                    "hans" => Self::SimplifiedChinese,
                    "hant" => Self::TraditionalChinese,
                    "cn" | "sg" | "my" => Self::SimplifiedChinese,
                    _ => Self::TraditionalChinese,
                }
            }
            "ja" => Self::Japanese,
            _ => Self::English,
        }
    }
}

/// Resolve the same OS language as Classic for the persisted 'system' mode.
fn system_locale_name() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultLocaleName(name: *mut u16, count: i32) -> i32;
        }
        let mut buffer = [0u16; 85];
        let count = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
        if count > 1 {
            return String::from_utf16_lossy(&buffer[..count as usize - 1]);
        }
    }
    std::env::var("LC_ALL")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_else(|| "en".into())
}

/// Translation of a Classic source string, with English as final fallback.
/// Callers should pass locale from the view state, not mutate global locale.
pub fn tr(locale: UiLocale, source: &str) -> String {
    rust_i18n::t!(source, locale = locale.tag()).into_owned()
}

/// One file for each topic. A test fails when the folder has another one.
const MANAGEMENT_CATALOGS: &[&str] = &[
    include_str!("../../packages/alera_management_ui/l10n/management_strings/bots.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/chat.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/computers.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/fresh_chat.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/general.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/rooms.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/terminals.json"),
    include_str!("../../packages/alera_management_ui/l10n/management_strings/work.json"),
];

fn management_catalog() -> std::collections::HashMap<String, [String; 3]> {
    let mut all = std::collections::HashMap::new();
    for file in MANAGEMENT_CATALOGS {
        let entries: std::collections::HashMap<String, [String; 3]> =
            serde_json::from_str(file).expect("valid shared management translations");
        all.extend(entries);
    }
    all
}

/// Management Agent has a shared catalog with the Classic/mobile package.
/// Keep the established window locale as the source of truth.
pub fn management_tr(locale: UiLocale, source: &str) -> String {
    static CATALOG: std::sync::OnceLock<std::collections::HashMap<String, [String; 3]>> =
        std::sync::OnceLock::new();
    let index = match locale {
        UiLocale::English => return source.to_owned(),
        UiLocale::TraditionalChinese => 0,
        UiLocale::SimplifiedChinese => 1,
        UiLocale::Japanese => 2,
    };
    CATALOG
        .get_or_init(management_catalog)
        .get(source)
        .map(|row| row[index].clone())
        .unwrap_or_else(|| source.to_owned())
}

/// Substitute named placeholders exactly once; never re-interpret user data.
pub fn management_template(locale: UiLocale, source: &str, values: &[(&str, &str)]) -> String {
    let translated = management_tr(locale, source);
    let mut remaining = translated.as_str();
    let mut out = String::with_capacity(translated.len());
    while let Some(start) = remaining.find('{') {
        out.push_str(&remaining[..start]);
        remaining = &remaining[start..];
        let Some(end) = remaining.find('}') else {
            break;
        };
        let key = &remaining[1..end];
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            out.push_str(value);
        } else {
            out.push_str(&remaining[..=end]);
        }
        remaining = &remaining[end + 1..];
    }
    out.push_str(remaining);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_catalog_all_locales_and_exact_templates() {
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../packages/alera_management_ui/l10n/management_strings"
        );
        let files = std::fs::read_dir(folder).unwrap().count();
        assert_eq!(files, MANAGEMENT_CATALOGS.len());
        let catalog = management_catalog();
        let rows: usize = MANAGEMENT_CATALOGS
            .iter()
            .map(|file| {
                serde_json::from_str::<std::collections::HashMap<String, [String; 3]>>(file)
                    .unwrap()
                    .len()
            })
            .sum();
        assert_eq!(rows, catalog.len(), "a sentence is in two files");
        for (key, row) in catalog {
            assert_eq!(management_tr(UiLocale::English, &key), key);
            for (index, locale) in UiLocale::ALL[1..].iter().enumerate() {
                assert!(!row[index].trim().is_empty(), "{key}");
                assert_eq!(management_tr(*locale, &key), row[index]);
            }
        }
        assert_eq!(
            management_template(
                UiLocale::TraditionalChinese,
                "Tool type: {kind}",
                &[("kind", "{count}")]
            ),
            "工具類型：{count}"
        );
        assert_eq!(
            management_template(
                UiLocale::Japanese,
                "{count} of {total} sessions",
                &[("count", "3"), ("total", "8")]
            ),
            "8 件中 3 件"
        );
        assert_eq!(
            management_tr(UiLocale::Japanese, "user-defined title"),
            "user-defined title"
        );
    }

    #[test]
    fn scratch_tab_titles_and_refresh_errors_are_translated() {
        for source in [
            "Scratch Title",
            "Change Scratch Title",
            "Tab title changed; reopen the dialog",
            "Scratch tab title changed",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }

        let reason = "permission denied";
        let source = format!("Scratch tab refresh failed; local text is preserved: {reason}");
        assert_eq!(tr_message(UiLocale::English, &source), source);
        for locale in [
            UiLocale::TraditionalChinese,
            UiLocale::SimplifiedChinese,
            UiLocale::Japanese,
        ] {
            let translated = tr_message(locale, &source);
            assert_ne!(translated, source, "{}", locale.tag());
            assert!(translated.ends_with(reason), "{translated}");
        }
    }

    #[test]
    fn mobile_driver_banner_translates_and_keeps_its_placeholder() {
        for source in [
            "{device} is driving this terminal",
            "A Phone",
            "Desktop keyboard is paused",
            "Take Back This Terminal",
            "Take Back All Terminals",
            "Take Back",
            "Phone driving",
            "Could not take back the terminal. Try again.",
            "Collapse",
            "Expand",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let translated = tr(locale, source);
                assert_ne!(translated, source, "{source} {}", locale.tag());
                assert_eq!(translated.contains("{device}"), source.contains("{device}"));
            }
        }
    }

    #[test]
    fn mobile_relay_presence_controls_translate() {
        for source in [
            "Connected Remote Devices",
            "Refresh to check current relay connections. Remote access is managed separately.",
            "Remote device status unavailable.",
            "No connected remote devices.",
            "Connected at",
            "Last seen",
            "Unknown",
            "Added",
            "Last connected",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
        assert_eq!(tr(UiLocale::English, "IP"), "IP");
        assert_eq!(tr(UiLocale::TraditionalChinese, "IP"), "IP");
        assert_eq!(tr(UiLocale::SimplifiedChinese, "IP"), "IP");
        assert_eq!(tr(UiLocale::Japanese, "IP"), "IP");
    }

    #[test]
    fn agent_type_filter_controls_translate() {
        for source in [
            "Clear Filter",
            "No matching items",
            "No Agents match the selected types",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
    }

    #[test]
    fn workspace_replace_controls_translate() {
        for source in [
            "Replace with (empty deletes)", "Preview Replace", "Replace All", "Replace in file",
            "Replace match", "Apply workspace replacements?", "Apply replacements",
            "Save affected unsaved files first", "Preview is incomplete. Replace All is disabled.",
            "Replacement preview changed; preview again", "Stop replacements",
            "Replacement finished", "Replacement stopped", "Files changed", "Matches replaced",
            "Finish or stop replacements before switching workspaces",
            "Only previewed matches will be replaced. Changed or dirty files are refused. Writes are atomic per file, not across the workspace.",
        ] {
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
    }

    #[test]
    fn terminal_search_and_composer_controls_translate() {
        for source in [
            "Search Terminal",
            "Clear Search",
            "Searching...",
            "Search query is too long",
            "Terminal Composer",
            "Type a prompt",
            "Refresh Search",
            "Previous Match",
            "Next Match",
            "Rows searched",
            "Matches shown",
            "Sending prompt to Host",
            "Prompt delivered to terminal",
            "Prompt delivery unconfirmed; check terminal before retrying",
            "I checked the terminal; allow another send",
            "Clear Draft",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
    }

    #[test]
    fn command_palette_uses_localized_descriptions_and_controls() {
        let controls = [
            "Command Palette",
            "Search commands",
            "No shortcut",
            "No commands match",
            "Unavailable in current context",
            "Command context changed; open the palette again",
            "Find whole identifiers in saved files (text search)",
            "Close the active tab.",
            "Use Up and Down to navigate, Enter to run, or Escape to close.",
        ];
        for source in controls.into_iter().chain(
            crate::shared_keyboard::CLASSIC_SHORTCUTS
                .iter()
                .filter(|def| def.connected)
                .map(|def| def.description),
        ) {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
    }

    #[test]
    fn shared_keyboard_controls_and_classic_actions_translate() {
        let sources = [
            "When a Terminal Is Focused",
            "App First",
            "Terminal First",
            "Change Shortcut",
            "Disable Shortcut",
            "Reset to Default",
            "Press keys (Esc to cancel)",
            "Shortcut conflicts with",
            "Keyboard settings require a compatible Rust Host",
            "Classic only",
            "Native-only fixed shortcuts",
        ];
        for source in sources.into_iter().chain(
            crate::shared_keyboard::CLASSIC_SHORTCUTS
                .iter()
                .map(|def| def.label),
        ) {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
    }

    #[test]
    fn classic_theme_search_controls_translate_in_all_supported_locales() {
        for source in [
            "Search syntax themes",
            "Search terminal themes",
            "No themes found.",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(
                    tr(locale, source),
                    source,
                    "Missing theme search translation for {source} in {}",
                    locale.tag()
                );
            }
        }
    }

    #[test]
    fn classic_font_editor_controls_translate_in_all_supported_locales() {
        for source in [
            "Save",
            "Reset",
            "Enter a font family name or choose a suggestion.",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(
                    tr(locale, source),
                    source,
                    "Missing GPUI font editor translation for {source} in {}",
                    locale.tag()
                );
            }
        }
    }

    #[test]
    fn classic_external_editor_settings_translate_in_all_supported_locales() {
        for source in [
            "External Editor",
            "Default Code Open Target",
            "Custom Executable",
            "Open Workspaces in New Window",
            "Auto-open New Workspaces Externally",
            "Check External Editor",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(
                    tr(locale, source),
                    source,
                    "Missing external-editor Settings translation for {source} in {}",
                    locale.tag(),
                );
            }
        }
    }

    #[test]
    fn classic_settings_terms_translate_across_all_supported_locales() {
        assert_eq!(tr(UiLocale::English, "Settings"), "Settings");
        assert_eq!(tr(UiLocale::TraditionalChinese, "Settings"), "設定");
        assert_eq!(tr(UiLocale::SimplifiedChinese, "Settings"), "设置");
        assert_eq!(tr(UiLocale::Japanese, "Settings"), "設定");
        assert_eq!(tr(UiLocale::TraditionalChinese, "Application"), "應用程式");
        assert_eq!(tr(UiLocale::Japanese, "Terminal"), "ターミナル");
        assert_eq!(
            tr(UiLocale::TraditionalChinese, "No matching settings."),
            "沒有符合的設定。"
        );
        assert_eq!(
            tr(
                UiLocale::Japanese,
                "UI preview only · controls are not connected to settings"
            ),
            "UI プレビューのみ · 設定への連携は未実装です"
        );
        assert_eq!(
            tr(UiLocale::TraditionalChinese, "Connected Native Controls"),
            "已連接的 Native 設定"
        );
    }

    #[test]
    fn sidebar_long_press_reorder_hint_is_localized_in_all_four_languages() {
        let source = "Hold the handle for 0.5s to reorder";
        assert_eq!(tr(UiLocale::English, source), source);
        assert_eq!(
            tr(UiLocale::TraditionalChinese, source),
            "長按把手 0.5 秒，再拖曳排序"
        );
        assert_eq!(
            tr(UiLocale::SimplifiedChinese, source),
            "长按把手 0.5 秒，再拖动排序"
        );
        assert_eq!(
            tr(UiLocale::Japanese, source),
            "ハンドルを0.5秒長押しして並べ替え"
        );
    }

    #[test]
    fn s04_shared_settings_operational_labels_have_real_translations() {
        let examples = [
            ("Not available in GPUI yet", "GPUI 尚未提供"),
            ("Loading Rust Host settings", "正在讀取 Rust Host 設定"),
            ("Rust Host settings unavailable", "無法取得 Rust Host 設定"),
            ("Editable", "可編輯設定"),
            ("Read-only", "唯讀"),
            ("Not available", "尚未提供"),
            ("Enabled", "已啟用"),
            ("Disabled", "已停用"),
        ];
        for (source, zh) in examples {
            assert_eq!(tr(UiLocale::TraditionalChinese, source), zh, "{source}");
            assert_eq!(tr(UiLocale::English, source), source, "{source}");
        }
    }
    #[test]
    fn three_way_git_conflict_labels_are_localized_in_every_ui_language() {
        for locale in UiLocale::ALL {
            for source in [
                "Merge conflict",
                "Close Preview",
                "Base (stage 1)",
                "Current · Ours (stage 2)",
                "Incoming · Theirs (stage 3)",
                "changed line(s)",
                "Git index stages 1/2/3 · read-only snapshot · no resolving or staging",
                "Simulated merge index · read-only snapshot · no file or index changes",
                "Click a conflict file to open full three-way Base / Ours / Theirs read-only preview.",
                "Conflict differences",
                "Previous difference",
                "Next difference",
                "Base version",
                "Ours version",
                "Theirs version",
                "Pin conflict comparison to workspace tab",
                "Show all lines",
                "Collapse unchanged lines",
                "unchanged lines hidden",
                "unchanged lines shown",
                "Expand this section",
                "Collapse this section",
                "Long unchanged sections are folded",
                "F7 next · Shift+F7 previous · Alt+U expand/collapse",
            ] {
                let value = tr(locale, source);
                assert!(!value.is_empty(), "Missing {}: {}", locale.tag(), source);
                if locale != UiLocale::English {
                    assert_ne!(value, source, "Missing {}: {}", locale.tag(), source);
                }
            }
        }
    }

    #[test]
    fn inner_split_terminal_header_is_localized_in_every_ui_language() {
        let source = include_str!("native_workbench_terminal_render.rs");
        let focus = source
            .split_once(r#".id("terminal-secondary-focus")"#)
            .unwrap()
            .1
            .split_once(".on_click(")
            .unwrap()
            .0;
        for phrase in ["Second pane", "Click to focus"] {
            assert!(
                focus.contains(&format!(r#"tr(self.settings_menu_locale, "{phrase}")"#)),
                "{phrase} must use the active workbench language"
            );
            assert_eq!(tr(UiLocale::English, phrase), phrase);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let translated = tr(locale, phrase);
                assert_ne!(translated, phrase, "{phrase} missing for {}", locale.tag());
                assert!(!translated.is_empty());
            }
        }
    }

    #[test]
    fn native_editor_toolbar_has_real_localized_labels_and_tooltips() {
        // Classic localizes the Editor shell. GPUI's toolbar must use the
        // same active language for every button and its status caption.
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let editor_toolbar = source
            .split_once(".h(px(EDITOR_TOOLBAR_HEIGHT))")
            .unwrap()
            .1
            .split_once(r#".id("mixed-pane-layout")"#)
            .unwrap()
            .0;
        assert!(editor_toolbar.contains(r#"tr(self.settings_menu_locale, "read-only preview")"#));
        for label in ["Create new untitled editor", "Edit currently selected file"] {
            assert!(
                editor_toolbar.contains(&format!(r#"tr(self.settings_menu_locale, "{label}")"#)),
                "Native Editor tooltip must use current UI language: {label}"
            );
        }
        // An open editor draws its own bar in both panes.
        let file_bar = include_str!("editor_file_bar_ui.rs");
        let file_bar_labels = [
            "File Encoding",
            "Find in File",
            "Text Actions",
            "Show Outline",
            "Hide Outline",
            "View Diff",
            "Save File",
            "Discard Changes",
            "Open Preview",
        ];
        for label in file_bar_labels {
            assert!(
                file_bar.contains(&format!(r#""{label}""#)),
                "missing file bar action: {label}"
            );
        }
        for label in file_bar_labels.into_iter().chain([
            "read-only preview",
            "Create new untitled editor",
            "Edit currently selected file",
            "Close Unsaved Editor?",
            "Close Unsaved Editors?",
            "{title} has unsaved changes.",
            "{count} editor tabs have unsaved changes.",
            "Reopen File With Encoding?",
        ]) {
            assert_eq!(tr(UiLocale::English, label), label);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let translated = tr(locale, label);
                assert_ne!(translated, label, "{label}: missing {}", locale.tag());
                assert!(!translated.trim().is_empty());
            }
        }
    }

    #[test]
    fn tab_context_and_pane_actions_have_real_translations_in_all_locales() {
        // The mixed Editor/Terminal/Agent Tab context menu and the adjacent
        // pane actions must never silently revert to English in zh-TW,
        // zh-CN or Japanese. Keep these labels in the Native locale catalog.
        let labels = [
            "Focus",
            "Pin Tab",
            "Unpin Tab",
            "Keep Open",
            "Preview kept open",
            "Open with Default Application",
            "Show in file manager",
            "Opened file with system default application",
            "File action refused: {error}",
            "Close",
            "Close others",
            "Close to right",
            "Split Right",
            "Split Down",
            "Split Left",
            "Split Up",
            "Split placement canceled; any created terminal remains available",
            "Close Others",
            "Close Tabs to the Right",
            "Reload Document",
            "Reload Document?",
            "Unsaved changes will be discarded before reloading from disk.",
            "Document reloaded from disk",
            "Two-pane split unavailable",
            "Close Split",
            "Change Title",
            "Open in External Terminal",
            "Move to New Window",
            "Detached Editor",
            "Return Editor",
            "Editor moved to a new window",
            "Editor returned to main window",
            "Return the detached editor before closing the main window",
            "Return the detached editor before switching workspaces",
            "Editor cannot move while composing or choosing a save path",
            "Detached editor retained; return it to the main window",
            "Focused existing detached editor",
            "Close a main editor tab before returning this window",
            "Move to Main Window",
            "Detached Terminal",
            "Terminal moved to a new window",
            "Terminal returned to main window",
            "Return the detached terminal before closing the main window",
            "Return the detached terminal before switching workspaces",
            "Return the detached terminal before closing its tab",
            "Detached terminal unavailable; return existing window or finish input first",
            "Could not open detached window; original tab kept",
            "Detached terminal input not sent; wait for Host connection",
            "Waiting for original Host terminal stream",
            "Original Terminal is no longer available",
            "Copy terminal screen",
            "Confirming detached terminal viewport",
            "Detached terminal resize not confirmed; change window size to retry",
            "Mobile client controls terminal viewport",
            "Finish composing before returning the detached terminal",
            "Return the detached terminal before using the legacy Terminal split",
            "External terminal target unavailable",
            "Opening external terminal...",
            "External terminal launch requested",
            "Could not open external terminal; check Host session and installed emulator",
            "Generate Title",
            "Regenerate Title",
            "Use Automatic Title",
            "Generating title...",
            "Title generation failed",
            "Title generation queued",
            "Could not queue title; check AI Assist settings and refresh",
            "Change Terminal Title",
            "Terminal Title",
            "Terminal title changed",
            "Host title unavailable; refresh and retry",
            "Move left",
            "Move right",
            "Move to first pane",
            "Move to second pane",
            "Tab changed; action cancelled",
            "New File in this pane",
            "Refresh output",
            "Copy visible terminal",
            "Copy selected rows",
            "Toggle VT screen / text log",
            "Resize: 80 × 24",
            "Resize: 120 × 36",
            "Toggle Terminal split",
            "Switch Terminal split direction",
            "Move tab to first pane",
            "Move tab to second pane",
            "Switch split direction",
            "Close split pane",
            "Open a tab to split",
        ];
        for source in labels {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let translated = tr(locale, source);
                assert_ne!(translated, source, "{source} missing in {}", locale.tag());
                assert!(
                    !translated.trim().is_empty(),
                    "{source}: empty {}",
                    locale.tag()
                );
            }
        }
    }

    #[test]
    fn explorer_context_actions_have_real_translations_in_all_locales() {
        // ExplorerMenuAction::label() is the source of context menu labels.
        let labels = [
            "Duplicate",
            "Copy",
            "Cut",
            "Paste",
            "Open in Alera",
            "Open in Other Pane",
            "Show in file manager",
            "View current Git changes",
            "Copy path",
            "Copy relative path",
            "Collapse folder",
            "Refresh",
            "Explorer item changed; refresh the folder",
        ];
        for source in labels {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} / {}", locale.tag());
            }
        }
    }

    #[test]
    fn open_in_other_pane_labels_match_classic_in_all_locales() {
        assert_eq!(
            tr(UiLocale::English, "Open in Other Pane"),
            "Open in Other Pane"
        );
        assert_eq!(
            tr(UiLocale::TraditionalChinese, "Open in Other Pane"),
            "在另一個窗格開啟"
        );
        assert_eq!(
            tr(UiLocale::SimplifiedChinese, "Open in Other Pane"),
            "在另一个窗格打开"
        );
        assert_eq!(
            tr(UiLocale::Japanese, "Open in Other Pane"),
            "別のペインで開く"
        );
        assert_eq!(tr(UiLocale::English, "Open File"), "Open File");
        assert_eq!(tr(UiLocale::TraditionalChinese, "Open File"), "開啟檔案");
        assert_eq!(tr(UiLocale::SimplifiedChinese, "Open File"), "打开文件");
        assert_eq!(tr(UiLocale::Japanese, "Open File"), "ファイルを開く");
        for source in [
            "Open committed source-side original as a read-only tab",
            "Open Pull Requests in browser",
            "Closed",
            "Loading pull requests...",
            "No pull requests found.",
            "Open in browser",
            "Ready",
            "Running",
            "Failed",
            "Merged",
            "Checks",
            "No checks reported",
            "Open In Browser",
            "Open Check",
            "Back",
            "Approved",
            "Changes requested",
            "Review required",
            "Failing",
            "In Progress",
            "Successful",
            "Failure",
            "Error",
            "Timed Out",
            "Cancelled",
            "Action Required",
            "Pending",
            "Queued",
            "Success",
            "Neutral",
            "Skipped",
            "Description",
            "Loading pull request details...",
            "Select a pull request to view details",
            "Fork PRs cannot be compared with local branches yet.",
            "Fetch origin to compare these branches locally.",
            "Comments",
            "No comments yet",
            "Loading comments...",
            "Resolved",
            "Open Comment",
            "Open Comment Location",
            "Commented",
            "Filter pull requests...",
            "No matching pull requests.",
            "Current",
            "Copy Link",
            "Copied",
            "Showing first {shown} of {total} changed files.",
            "Add Comment",
            "Start Conversation",
            "Post Comment",
            "Add a comment",
            "Mark Ready For Review",
            "Convert To Draft",
            "Comment posted.",
            "Draft status updated.",
            "This will convert the pull request to draft on GitHub.",
            "This will mark the pull request as ready for review on GitHub.",
            "Create Merge Commit",
            "Squash and Merge",
            "Rebase and Merge",
            "Close Pull Request",
            "Conflicting",
            "This will close the pull request without merging it.",
            "This will merge the pull request on GitHub.",
            "Pull request merged.",
            "Pull request closed.",
            "Resolve merge conflicts before merging.",
            "Edit Pull Request",
            "Title",
            "Base Branch",
            "Head Branch",
            "Create Pull Request",
            "Pull request updated.",
            "Pull request created.",
            "No changes to save.",
            "Switch to a branch before creating a pull request.",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let value = tr(locale, source);
                assert!(!value.trim().is_empty(), "{source} / {}", locale.tag());
                assert_ne!(value, source, "{source} / {}", locale.tag());
            }
        }
        for source in [
            "Open another tab before moving this file to a second pane",
            "Keep at least one tab in the first pane",
            "Cannot open another pane while restoring layout",
            "Finish active input before opening in another pane",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let value = tr(locale, source);
                assert!(!value.trim().is_empty(), "{source} / {}", locale.tag());
                assert_ne!(value, source, "{source} / {}", locale.tag());
            }
        }
    }

    #[test]
    fn explorer_action_dialog_and_feedback_translate_in_all_locales() {
        // Context menu localization includes dialogs, destructive confirmation,
        // completion/errors and the Explorer overflow menu, not menu items alone.
        let labels = [
            "New file",
            "New folder",
            "Rename",
            "Cancel",
            "Select a file or folder in Explorer first",
            "Select a file or folder to Copy or Cut",
            "Explorer Copy/Cut refused: {error}",
            "Explorer clipboard is empty; Copy or Cut a file first",
            "Explorer Paste refused or stopped: {error}",
            "Opened system file manager",
            "Cannot reveal selected item: {error}",
            "Choose an existing Explorer item first",
            "Copied path relative to the project root",
            "Copied full file/folder path",
            "Collapse folder refused: {error}",
            "Explorer refresh failed: {error}",
            "Tree refresh failed: {error}",
            "Show ignored files",
            "Hide ignored files",
            "Show hidden items",
            "Hide hidden items",
            "Collapse All failed: {error}",
            "Change one Explorer visibility option at a time",
            "Show/hide Explorer items",
            "Select a file or folder first",
        ];
        for source in labels {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(
                    tr(locale, source),
                    source,
                    "Missing {source} / {}",
                    locale.tag()
                );
            }
        }
        let menu = include_str!("native_right_sidebar/explorer.rs")
            .split_whitespace()
            .collect::<String>();
        assert!(menu.contains("PopupMenuItem::new(tr(locale,ifignored"));
        assert!(menu.contains("PopupMenuItem::new(tr(locale,ifhidden"));
        // The file module localizes every error and dialog it shows.
        let files = include_str!("native_explorer_files_ui.rs");
        let shown = files
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|text| text.contains("{error}") && text.len() > "{error}".len());
        for source in shown.chain([
            "Delete {name}",
            "Delete {count} items",
            "Move this item to the trash?",
            "Create",
            "Delete",
        ]) {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let text = tr(locale, source);
                assert_ne!(text, source, "Missing {source} / {}", locale.tag());
                for placeholder in ["{count}", "{name}", "{error}"] {
                    assert_eq!(
                        text.contains(placeholder),
                        source.contains(placeholder),
                        "{source}"
                    );
                }
            }
        }
    }

    #[test]
    fn status_bar_panels_are_translated() {
        for source in [
            "Host Version",
            "Bundled Version",
            "Host Build",
            "Bundled Build",
            "Start",
            "Stopped",
            "Checking",
            "Update Runtime",
            "Force Stop Runtime",
            "Force stop terminates them.",
            "Pull Branch",
            "Push Branch",
            "Copy Branch Name",
            "Keep this computer and display awake",
            "Keeping this computer and display awake",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            assert_ne!(tr(UiLocale::TraditionalChinese, source), source, "{source}");
        }
    }

    #[test]
    fn workbench_tooltips_and_explorer_empty_states_are_translated() {
        // Every visible Tab action and Explorer empty state must match the
        // saved language, not only right-click menu entries.
        let labels = [
            "New Tab",
            "New Tab in second pane",
            "Pane actions",
            "Second pane actions",
            "Close tab",
            "Close preview",
            "Close immutable Git original",
            "Scroll terminal history up one page (Shift+PageUp)",
            "Scroll terminal history down one page (Shift+PageDown)",
            "Scroll second-pane terminal history up (Shift+PageUp)",
            "Scroll second-pane terminal history down (Shift+PageDown)",
            "Indexing workspace files…",
            "No matching files or folders",
            "Tree limited to 4,000 visible items",
            "Move {count} Explorer items",
            "No tab selected",
            "Outside the project",
            "Drop to open the files",
            "Folders cannot be opened as tabs. Drop them on the Explorer to copy them into the project.",
            "{name} was not found.",
            "{name} could not be opened.",
            "At most {count} files open at once. The rest were not opened.",
            "Currently open",
            "There are more files with this name.",
            "Several files have this name. Click to choose one.",
        ];
        for source in labels {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source, "{source} / {}", locale.tag());
                if source.contains("{count}") {
                    assert!(tr(locale, source).contains("{count}"));
                }
            }
        }
        let main = crate::workbench_sources::WORKBENCH_SOURCE;
        assert!(main.contains("tab_close_button((close_id, index), tr(locale, \"Close tab\"))"));
        let explorer = include_str!("native_right_sidebar/explorer.rs")
            .split_whitespace()
            .collect::<String>();
        assert!(explorer.contains(".child(tr(self.settings_menu_locale,ifindex_loading"));
        assert!(explorer.contains("\"Nomatchingfilesorfolders\""));
        assert!(main.contains(".child(tr(self.settings_menu_locale, \"No tab selected\"))"));
        assert!(!main.contains("No Host terminal selected."));
        assert!(!main.contains(".child(terminal_status)"));
    }

    #[test]
    fn new_tab_menu_actions_have_translations_in_every_supported_language() {
        let sources = [
            "Pane no longer available; reopen New Tab",
            "New File",
            "Pane changed; reopen New Tab",
            "New Terminal",
            "Restore saved Agent / Terminal tabs",
            "Installed Agent CLIs",
            "Detecting installed Agent CLIs…",
            "No installed Agent CLIs detected",
            "Rescan installed agents",
            "Host Agent Profiles",
            "New Agent",
            "Pending Host requests",
            "Recheck pending Host session (no new PTY)",
            "Host create result unknown · inspect running sessions before dismissing",
            "Cancel pending request (keep Host PTY)",
            "Attach running Host session",
            "No running Host sessions",
        ];
        for source in sources {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let label = tr(locale, source);
                assert_ne!(label, source, "untranslated: {source} in {}", locale.tag());
                assert!(
                    !label.trim().is_empty(),
                    "empty: {source} in {}",
                    locale.tag()
                );
            }
        }
    }

    #[test]
    fn agent_state_chips_have_real_translations_in_all_four_locales() {
        for source in [
            "Agents",
            "Working",
            "Waiting for input",
            "Blocked",
            "Interrupted",
            "Done",
            "State Unknown",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let label = tr(locale, source);
                // Product terms that Traditional Chinese keeps in English.
                if locale == UiLocale::TraditionalChinese && source == "Agents" {
                    assert_eq!(label, source);
                    continue;
                }
                assert_ne!(label, source, "{source} missing in {}", locale.tag());
                assert!(!label.trim().is_empty());
            }
        }
    }

    #[test]
    fn locale_variants_and_unknown_sources_fall_back_safely() {
        assert_eq!(
            UiLocale::from_preference("traditionalChinese"),
            UiLocale::TraditionalChinese
        );
        assert_eq!(UiLocale::from_preference("japanese"), UiLocale::Japanese);
        assert_eq!(UiLocale::from_preference("unknown"), UiLocale::English);
        assert_eq!(
            UiLocale::from_tag("zh_Hant_TW"),
            UiLocale::TraditionalChinese
        );
        assert_eq!(
            UiLocale::from_tag("zh_CN.UTF-8"),
            UiLocale::SimplifiedChinese
        );
        assert_eq!(UiLocale::from_tag("ja_JP"), UiLocale::Japanese);
        assert_eq!(UiLocale::from_tag("zh"), UiLocale::TraditionalChinese);
        assert_eq!(
            UiLocale::from_tag("zh-Hant-CN"),
            UiLocale::TraditionalChinese
        );
        assert_eq!(
            UiLocale::from_tag("zh-Hans-TW"),
            UiLocale::SimplifiedChinese
        );
        assert_eq!(
            UiLocale::from_tag("zh-Hant-HK"),
            UiLocale::TraditionalChinese
        );
        assert_eq!(UiLocale::from_tag("zh-MY"), UiLocale::SimplifiedChinese);
        assert_eq!(
            UiLocale::from_tag("zh-TW-u-ca-chinese"),
            UiLocale::TraditionalChinese
        );
        assert_eq!(
            UiLocale::from_tag("ja-JP-u-ca-japanese"),
            UiLocale::Japanese
        );
        assert_eq!(UiLocale::from_tag("de-DE"), UiLocale::English);
        assert_eq!(
            tr(UiLocale::TraditionalChinese, "Alera-unknown-key-927"),
            "Alera-unknown-key-927"
        );
    }

    #[test]
    fn classic_right_sidebar_primary_controls_translate_in_every_locale() {
        for source in [
            "Source Control",
            "Commit",
            "Git History",
            "Commits",
            "Refresh commits",
            "Open Git Graph",
            "All Changes",
            "Stage All",
            "Fetch",
            "Pull (fast-forward)",
            "Confirm Pull",
            "Push",
            "Confirm Push",
            "Publish Branch",
            "Confirm Publish Branch",
            "Confirm Publish Branch: create current branch on origin (or the only remote), set upstream, never force-update an existing remote branch",
            "Review diverged branches",
            "Git status loading",
            "More commit options",
            "Draft message from staged files (offline)",
            "Discard pending draft",
            "Prepare amend (review and confirm)",
            "Confirm amend of last commit",
            "Checking amend preview…",
            "View merge conflicts (read-only)",
            "Advanced Git actions",
            "Git Diff Preview",
            "Display options",
            "Show flat file list",
            "Show folder tree",
            "Show changes without grouping",
            "Group changes by status",
            "Expand all change groups",
            "Collapse all change groups",
            "Refresh Git status",
            "Branch & remote actions",
            "No changes",
            "No matching files",
            "Git diff preview · read-only",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let localized = tr(locale, source);
                if locale == UiLocale::TraditionalChinese && matches!(source, "Commit" | "Push") {
                    assert_eq!(localized, source);
                    continue;
                }
                assert_ne!(localized, source, "Missing {source} in {}", locale.tag());
                assert!(!localized.trim().is_empty());
            }
        }
    }
    #[test]
    fn file_clipboard_actions_have_short_labels_in_all_locales() {
        for (locale, copy, cut) in [
            (UiLocale::English, "Copy", "Cut"),
            (UiLocale::TraditionalChinese, "複製", "剪下"),
            (UiLocale::SimplifiedChinese, "复制", "剪切"),
            (UiLocale::Japanese, "コピー", "切り取り"),
        ] {
            assert_eq!(tr(locale, "Copy"), copy);
            assert_eq!(tr(locale, "Cut"), cut);
        }
    }
    #[test]
    fn right_git_file_folder_context_actions_have_four_locales() {
        for label in [
            "Open with Default Application",
            "Preview changes",
            "Open worktree file in Alera",
            "Open worktree file externally",
            "Copy",
            "Cut",
            "Paste into containing folder",
            "Reveal in Explorer",
            "Reveal worktree file in file manager",
            "Open Git original in read-only tab (HEAD / Index)",
            "View File History",
            "Add to .gitignore",
            "Stage selected",
            "Unstage selected",
            "Move untracked file(s) to Recycle Bin (confirm)",
            "Confirm Discard unstaged changes",
            "Discard unstaged changes (confirm)",
            "Paste into this folder",
            "Reveal folder in file manager",
            "Copy relative folder path",
        ] {
            assert_eq!(tr(UiLocale::English, label), label);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                let localized = tr(locale, label);
                assert_ne!(localized, label, "{label} missing in {}", locale.tag());
                assert!(!localized.trim().is_empty());
            }
        }
    }
    #[test]
    fn git_file_revision_compare_actions_have_four_locales() {
        for label in [
            "Compare With Latest Git Revision",
            "Compare With Branch...",
            "Compare With Branch",
        ] {
            assert_eq!(tr(UiLocale::English, label), label);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(
                    tr(locale, label),
                    label,
                    "{label} missing in {}",
                    locale.tag()
                );
            }
        }
    }
    #[test]
    fn git_file_compare_layout_and_content_controls_have_four_locales() {
        for label in [
            "Full file",
            "Loading full file...",
            "Page",
            "Aligned rows",
            "First page",
            "Previous page",
            "Next page",
            "Last page",
            "First change page",
            "Previous change page",
            "Next change page",
            "Changed files",
            "Search changed files",
            "Comparison changed",
            "Search entire file",
            "Searching full file...",
            "Full-file search failed",
            "Differences only",
            "Side-by-side view",
            "Unified view",
            "Git file comparison",
            "Pin comparison in workbench",
            "Difference",
            "Previous difference",
            "Next difference",
            "Show unchanged lines",
            "Hide unchanged lines",
            "Expand all unchanged",
            "Collapse all unchanged",
            "Find in comparison",
            "Previous match",
            "Next match",
            "Match case on",
            "Match case off",
            "Close find",
            "AI Reading Diff",
            "AI Code Review",
            "Send diff",
            "Run review",
            "Original diff",
            "Reading diff",
            "Code review",
            "Clear",
            "Loading...",
            "Selected file diff",
            "All changes",
            "All",
            "Findings",
            "Critical",
            "High",
            "Medium",
            "Low",
            "before",
            "after",
            "Show in diff",
            "Back to review",
            "The previous review is no longer available.",
            "The exact review line is not available in this preview.",
            "Suggested fix",
            "Review summaries",
            "Skipped chunks without textual changes",
            "Review uses the original committed diff. Binary and metadata-only changes are not reviewed, and findings require human verification.",
            "No actionable findings were returned for the reviewed textual diff.",
            "No findings match the selected severity.",
            "Compare Branches",
            "Compare",
            "Base branch",
            "Compare branch",
            "Select base branch",
            "Select compare branch",
            "Search local or remote branches...",
            "Swap base and compare branches",
            "Compare changes on the target branch since its merge base with the base branch (A...B).",
            "Choose different branches.",
            "No matching branches",
            "Git Graph context changed. Reopen Compare Branches.",
            "At least two existing branches are required",
            "Close comparison",
            "Comparison closed",
            "Loading immutable comparison...",
            "Loading file differences...",
            "No changed files",
            "No textual differences",
            "No comparison selected",
            "Full file unavailable",
            "Committed differences - read-only",
            "Hunk",
            "Previous hunk",
            "Next hunk",
            "files",
            "ahead",
            "behind",
            "Filter changed files",
            "Filter changed files by Git status",
            "All statuses",
            "Added (A)",
            "Modified (M)",
            "Deleted (D)",
            "Renamed (R)",
            "Copied (C)",
            "Type changed (T)",
            "Select a changed file to inspect its committed patch",
        ] {
            assert_eq!(tr(UiLocale::English, label), label);
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(
                    tr(locale, label),
                    label,
                    "{label} missing in {}",
                    locale.tag()
                );
            }
        }
    }
}
