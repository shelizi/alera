//! Searchable read-only inventory of common GPUI keyboard shortcuts.
//! Entries describe bindings registered in main.rs, editor_ui.rs, and
//! editor_find_ui.rs. This is NOT Classic's editable keyboard binding store.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeShortcut {
    pub scope: &'static str,
    pub action: &'static str,
    pub windows: &'static str,
    pub mac: &'static str,
}

// Keep key names identical to the actual GPUI KeyBinding::new registrations.
pub const COMMON_NATIVE_SHORTCUTS: &[NativeShortcut] = &[
    NativeShortcut {
        scope: "Editor",
        action: "Reload Document",
        windows: "F5",
        mac: "F5",
    },
    NativeShortcut {
        scope: "Panes",
        action: "Split Right",
        windows: "Ctrl+Shift+D",
        mac: "Cmd+D",
    },
    NativeShortcut {
        scope: "Panes",
        action: "Split Down",
        windows: "Ctrl+Alt+D",
        mac: "Cmd+Shift+D",
    },
    NativeShortcut {
        scope: "Panes",
        action: "Close Split",
        windows: "Ctrl+Shift+W",
        mac: "Cmd+Shift+W",
    },
    NativeShortcut {
        scope: "Global",
        action: "Open Settings",
        windows: "Ctrl+,",
        mac: "Cmd+,",
    },
    NativeShortcut {
        scope: "Global",
        action: "Toggle Sidebar",
        windows: "Ctrl+B",
        mac: "Cmd+B",
    },
    NativeShortcut {
        scope: "Global",
        action: "Toggle Management Agent",
        windows: "Ctrl+Alt+M",
        mac: "Ctrl+Alt+M",
    },
    NativeShortcut {
        scope: "Global",
        action: "Toggle Agent Dashboard",
        windows: "Ctrl+Alt+B",
        mac: "Cmd+Alt+B",
    },
    NativeShortcut {
        scope: "Workspace",
        action: "Go Back",
        windows: "Alt+Left",
        mac: "Cmd+[",
    },
    NativeShortcut {
        scope: "Workspace",
        action: "Go Forward",
        windows: "Alt+Right",
        mac: "Cmd+]",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "New Terminal Tab",
        windows: "Ctrl+T",
        mac: "Cmd+T",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Close Tab",
        windows: "Ctrl+W",
        mac: "Cmd+W",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Next Tab",
        windows: "Ctrl+Tab",
        mac: "Cmd+Shift+]",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Previous Tab",
        windows: "Ctrl+Shift+Tab",
        mac: "Cmd+Shift+[",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 1",
        windows: "Ctrl+1",
        mac: "Cmd+1",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 2",
        windows: "Ctrl+2",
        mac: "Cmd+2",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 3",
        windows: "Ctrl+3",
        mac: "Cmd+3",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 4",
        windows: "Ctrl+4",
        mac: "Cmd+4",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 5",
        windows: "Ctrl+5",
        mac: "Cmd+5",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 6",
        windows: "Ctrl+6",
        mac: "Cmd+6",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 7",
        windows: "Ctrl+7",
        mac: "Cmd+7",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Tab 8",
        windows: "Ctrl+8",
        mac: "Cmd+8",
    },
    NativeShortcut {
        scope: "Tabs",
        action: "Go to Last Tab",
        windows: "Ctrl+9",
        mac: "Cmd+9",
    },
    NativeShortcut {
        scope: "Global",
        action: "Quick Open files",
        windows: "Ctrl+P",
        mac: "Cmd+P",
    },
    NativeShortcut {
        scope: "Global",
        action: "Search contents",
        windows: "Ctrl+Shift+F",
        mac: "Cmd+Shift+F",
    },
    NativeShortcut {
        scope: "Global",
        action: "Search Agent history",
        windows: "Ctrl+Alt+G",
        mac: "Cmd+Alt+G",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "New file",
        windows: "Ctrl+N",
        mac: "Cmd+N",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "New folder",
        windows: "Ctrl+Shift+N",
        mac: "Cmd+Shift+N",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Rename",
        windows: "F2",
        mac: "F2",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Refresh files",
        windows: "F5",
        mac: "F5",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Delete",
        windows: "Delete",
        mac: "Delete",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Preview file",
        windows: "Space",
        mac: "Space",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Open selected",
        windows: "Enter",
        mac: "Enter",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Copy",
        windows: "Ctrl+C",
        mac: "Cmd+C",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Cut",
        windows: "Ctrl+X",
        mac: "Cmd+X",
    },
    NativeShortcut {
        scope: "Explorer",
        action: "Paste",
        windows: "Ctrl+V",
        mac: "Cmd+V",
    },
    NativeShortcut {
        scope: "Editor",
        action: "Save",
        windows: "Ctrl+S",
        mac: "Cmd+S",
    },
    NativeShortcut {
        scope: "Editor",
        action: "Save As",
        windows: "Ctrl+Shift+S",
        mac: "Cmd+Shift+S",
    },
    NativeShortcut {
        scope: "Editor",
        action: "Undo",
        windows: "Ctrl+Z",
        mac: "Cmd+Z",
    },
    NativeShortcut {
        scope: "Editor",
        action: "Redo",
        windows: "Ctrl+Y",
        mac: "Cmd+Shift+Z",
    },
    NativeShortcut {
        scope: "Editor",
        action: "Find",
        windows: "Ctrl+F",
        mac: "Cmd+F",
    },
    NativeShortcut {
        scope: "Editor",
        action: "Replace",
        windows: "Ctrl+H",
        mac: "Cmd+Alt+F",
    },
    NativeShortcut {
        scope: "Editor",
        action: "New untitled tab",
        windows: "Ctrl+N",
        mac: "Cmd+N",
    },
];

pub fn search_native_shortcuts(query: &str) -> Vec<&'static NativeShortcut> {
    let tokens = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    COMMON_NATIVE_SHORTCUTS
        .iter()
        .filter(|shortcut| {
            tokens.iter().all(|token| {
                [
                    &shortcut.action,
                    &shortcut.scope,
                    &shortcut.windows,
                    &shortcut.mac,
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(token))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_shortcut_search_matches_action_scope_platform_and_multiword() {
        assert_eq!(search_native_shortcuts("editor save").len(), 2);
        assert_eq!(search_native_shortcuts("ctrl+h")[0].action, "Replace");
        assert_eq!(
            search_native_shortcuts("cmd+shift+f")[0].action,
            "Search contents"
        );
        assert_eq!(search_native_shortcuts("explorer f2")[0].action, "Rename");
        assert_eq!(
            search_native_shortcuts("global agent history")[0].windows,
            "Ctrl+Alt+G"
        );
        assert_eq!(
            search_native_shortcuts("cmd+alt+g")[0].action,
            "Search Agent history"
        );
        assert!(search_native_shortcuts("never-mapped-shortcut").is_empty());
        assert_eq!(
            search_native_shortcuts(" ").len(),
            COMMON_NATIVE_SHORTCUTS.len()
        );
    }

    #[test]
    fn classic_mixed_workbench_bindings_are_searchable() {
        let cases = [
            ("ctrl+,", "Open Settings"),
            ("cmd+b", "Toggle Sidebar"),
            ("ctrl+alt+m", "Toggle Management Agent"),
            ("alt+left", "Go Back"),
            ("alt+right", "Go Forward"),
            ("ctrl+t", "New Terminal Tab"),
            ("ctrl+w", "Close Tab"),
            ("editor f5", "Reload Document"),
            ("ctrl+shift+w", "Close Split"),
            ("ctrl+shift+d", "Split Right"),
            ("cmd+d", "Split Right"),
            ("ctrl+alt+d", "Split Down"),
            ("cmd+shift+d", "Split Down"),
            ("ctrl+tab", "Next Tab"),
            ("ctrl+shift+tab", "Previous Tab"),
            ("cmd+shift+]", "Next Tab"),
            ("cmd+shift+[", "Previous Tab"),
            ("ctrl+1", "Go to Tab 1"),
            ("cmd+8", "Go to Tab 8"),
            ("ctrl+9", "Go to Last Tab"),
            ("ctrl+alt+b", "Toggle Agent Dashboard"),
        ];
        for (query, action) in cases {
            assert!(
                search_native_shortcuts(query)
                    .iter()
                    .any(|row| row.action == action),
                "{query}: {action}"
            );
        }
        // Do not let a more specific editor-only keybinding shadow the
        // mixed-pane action while an Editor has keyboard focus.
        let editor = include_str!("editor_ui.rs");
        let bindings = include_str!("native_workbench_shortcuts.rs");
        for (key, action) in [
            ("ctrl-shift-d", "SplitWorkbenchRight"),
            ("cmd-d", "SplitWorkbenchRight"),
            ("ctrl-alt-d", "SplitWorkbenchDown"),
            ("cmd-shift-d", "SplitWorkbenchDown"),
            ("ctrl-tab", "NextMixedTab"),
            ("ctrl-shift-tab", "PreviousMixedTab"),
            ("cmd-alt-right", "NextMixedTab"),
            ("cmd-alt-left", "PreviousMixedTab"),
            ("ctrl-w", "CloseMixedTab"),
            ("cmd-w", "CloseMixedTab"),
        ] {
            assert!(bindings.contains(&format!("KeyBinding::new(\"{key}\", {action}, None)")));
            assert!(
                !editor.contains(&format!("KeyBinding::new(\"{key}\",")),
                "{key}"
            );
        }
    }

    #[test]
    fn shortcut_startup_preserves_registration_order_and_smoke_window_defaults() {
        let startup = include_str!("native_workbench_window_setup.rs");
        let entry = crate::workbench_sources::WORKBENCH_SOURCE;
        let init = entry.find("native_workbench_window_setup::initialize_application(cx, startup_started)").unwrap();
        let options = entry.find("native_workbench_window_setup::initial_window_options(").unwrap();
        let open = entry.find("let (_handle, _view) = gpui_kit::open_window(").unwrap();
        assert!(init < options && options < open);
        let ordered = [
            "gpui_kit::init(cx);",
            "native_ui_theme::install_alera_dark_theme(cx);",
            "cx.text_system().add_fonts(",
            "bind_editor_keys(cx);",
            "native_document_preview_ui::bind_document_find_keys(cx);",
            "cx.bind_keys(native_workbench_shortcuts::classic_workbench_key_bindings());",
            r#"KeyBinding::new("ctrl-c", ExplorerCopy, Some("AleraGpuiExplorer"))"#,
            r#"KeyBinding::new("ctrl-c", GitCopyFiles, Some("AleraGpuiGit"))"#,
            "native_git_compare_viewport::install_compare_key_bindings(cx);",
            "native_keyboard_settings_ui::install_shared_keymap(&Default::default(), cx)",
            "Bounds::centered(None, size(px(1200.0), px(800.0)), cx)",
        ];
        let mut remaining = startup;
        for expected in ordered {
            remaining = remaining.split_once(expected).unwrap_or_else(|| panic!("Missing or out of order: {expected}")).1;
        }
        assert!(startup.contains("if graph_smoke && !matches!("));
        assert!(startup.contains(r#"Ok("ghostty-legacy-preview"|"ghostty-ime")"#));
        assert!(startup.contains("options.show = native_preview_smoke"));
        assert!(startup.contains(r#"std::env::var("ALERA_GPUI_NATIVE_NAVIGATION_SMOKE").as_deref() == Ok("1")"#));
        assert!(startup.contains("options.focus = false;"));
    }

    #[test]
    fn advertised_bindings_exist_in_real_registration_sources() {
        let sources = [
            crate::workbench_sources::WORKBENCH_SOURCE,
            include_str!("native_workbench_window_setup.rs"),
            include_str!("native_workbench_shortcuts.rs"),
            include_str!("editor_ui.rs"),
            include_str!("editor_find_ui.rs"),
        ];
        for row in COMMON_NATIVE_SHORTCUTS {
            for binding in [row.windows, row.mac] {
                let registration =
                    format!("\"{}\"", binding.to_ascii_lowercase().replace('+', "-"));
                assert!(
                    sources.iter().any(|source| source.contains(&registration)),
                    "Missing actual GPUI key registration for {}: {}",
                    row.action,
                    binding,
                );
            }
        }
    }
}
