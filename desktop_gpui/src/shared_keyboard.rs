//! Portable Classic keyboard preferences. No GPUI/OS dependency here.
//! The registry follows keyboard_action.dart order; unknown overrides remain
//! inert JSON, so an older Native frontend never erases future Classic actions.
use serde_json::{Map, Value};
use std::collections::HashSet;

pub const OVERRIDES: &str = "keyboard.overrides";
pub const TERMINAL_POLICY: &str = "keyboard.terminalPolicy";
/// Windows itself reports this one, in whichever program the keyboard is.
pub const TOGGLE_ANYWHERE: &str = "toggleManagementAgentAnywhere";
const TOGGLE_HERE: &str = "toggleManagementAgent";

/// One key in Alera and in other programs, where only one of the two answers.
fn works_together(one: &str, other: &str) -> bool {
    [(one, other), (other, one)].contains(&(TOGGLE_HERE, TOGGLE_ANYWHERE))
}

#[derive(Debug, Clone, Copy)]
pub struct ClassicShortcut {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub other: &'static [&'static str],
    pub mac: &'static [&'static str],
    pub allow_in_terminal: bool,
    pub connected: bool,
}

impl ClassicShortcut {
    /// Other systems have no shortcut of all programs.
    pub fn available(&self) -> bool {
        self.id != TOGGLE_ANYWHERE || cfg!(windows)
    }
}

pub const CLASSIC_SHORTCUTS: &[ClassicShortcut] = &[
    ClassicShortcut {
        id: "openSettings",
        label: "Open Settings",
        group: "Global",
        description: "Open the settings dialog.",
        keywords: &["preferences", "config"],
        other: &["Mod+Comma"],
        mac: &["Mod+Comma"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "openAutomations",
        label: "Open Automations",
        group: "Global",
        description: "Open the runtime-local automation manager.",
        keywords: &["schedule", "runs", "workflow", "jobs"],
        other: &["Mod+Shift+A"],
        mac: &["Mod+Shift+A"],
        allow_in_terminal: true,
        connected: false,
    },
    ClassicShortcut {
        id: "openQuickOpen",
        label: "Quick Open",
        group: "Global",
        description: "Search and open a file in the active workspace.",
        keywords: &["file", "path", "search", "go to"],
        other: &["Mod+P"],
        mac: &["Mod+P"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "openCommandPalette",
        label: "Command Palette",
        group: "Global",
        description: "Search and run an Alera command.",
        keywords: &["commands", "actions", "search", "run"],
        other: &["Mod+Shift+P"],
        mac: &["Mod+Shift+P"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "addProject",
        label: "Add Project",
        group: "Global",
        description: "Open the add-project dialog.",
        keywords: &["open", "repository", "folder", "clone"],
        other: &["Mod+Shift+O"],
        mac: &["Mod+Shift+O"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "toggleSidebar",
        label: "Toggle Sidebar",
        group: "Global",
        description: "Collapse or expand the project sidebar.",
        keywords: &["hide", "show", "panel"],
        other: &["Mod+B"],
        mac: &["Mod+B"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "toggleManagementAgent",
        label: "Toggle Management Agent",
        group: "Global",
        description: "Open or close the management agent.",
        keywords: &["bot", "chat", "lead", "group chat"],
        // Cmd+Option+M minimizes all windows on a Mac.
        other: &["Mod+Alt+M"],
        mac: &["Ctrl+Alt+M"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: TOGGLE_ANYWHERE,
        label: "Toggle Floating Management Agent",
        group: "Global",
        description: "Open or close the management agent in its own window from any program.",
        keywords: &["bot", "chat", "window", "on top"],
        other: if cfg!(windows) { &["Mod+Alt+M"] } else { &[] },
        mac: &[],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "createWorkspace",
        label: "New Workspace",
        group: "Workspace",
        description: "Create a linked workspace for the active Git project.",
        keywords: &["worktree", "branch"],
        other: &["Mod+Shift+N"],
        mac: &["Mod+Shift+N"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "openWorkspaceInZed",
        label: "Open Workspace in External Editor",
        group: "Workspace",
        description: "Open the active workspace in the configured external editor.",
        keywords: &["external editor", "zed", "vs code", "worktree"],
        other: &[],
        mac: &[],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "navigateBack",
        label: "Go Back",
        group: "Workspace",
        description: "Go to the previously selected workspace.",
        keywords: &["history", "previous", "worktree"],
        other: &["Alt+ArrowLeft"],
        mac: &["Mod+BracketLeft"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "navigateForward",
        label: "Go Forward",
        group: "Workspace",
        description: "Go to the next workspace in navigation history.",
        keywords: &["history", "next", "worktree"],
        other: &["Alt+ArrowRight"],
        mac: &["Mod+BracketRight"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "findInFiles",
        label: "Find in Files",
        group: "Workspace",
        description: "Open workspace search.",
        keywords: &["search", "grep"],
        other: &["Mod+Shift+F"],
        mac: &["Mod+Shift+F"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "findInRoom",
        label: "Find in Group Chat",
        group: "Global",
        description: "Open the group chat message search.",
        keywords: &["search", "messages", "room"],
        other: &["Mod+F"],
        mac: &["Mod+F"],
        allow_in_terminal: true,
        connected: false,
    },
    ClassicShortcut {
        id: "findInTerminal",
        label: "Find in Terminal",
        group: "Global",
        description: "Search the active terminal scrollback.",
        keywords: &["search", "terminal", "scrollback"],
        other: &["Mod+F"],
        mac: &["Mod+F"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "toggleTerminalComposer",
        label: "Toggle Terminal Composer",
        group: "Tabs",
        description: "Show or hide the prompt composer for the active terminal.",
        keywords: &["prompt", "compose", "agent", "terminal"],
        other: &["Mod+Shift+Enter"],
        mac: &["Mod+Shift+Enter"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "replaceInFiles",
        label: "Replace in Files",
        group: "Workspace",
        description: "Open workspace search and replace.",
        keywords: &["search", "replace"],
        other: &["Mod+Shift+H"],
        mac: &["Mod+Shift+H"],
        allow_in_terminal: true,
        connected: true,
    },
    ClassicShortcut {
        id: "saveFile",
        label: "Save File",
        group: "Editor",
        description: "Save the active editor file.",
        keywords: &["editor", "write"],
        other: &["Mod+S"],
        mac: &["Mod+S"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "editorAssist",
        label: "Ask AI",
        group: "Editor",
        description: "Ask about the file or describe a change next to the cursor.",
        keywords: &["editor", "ai", "assist"],
        other: &["Mod+I"],
        mac: &["Mod+I"],
        allow_in_terminal: false,
        connected: false,
    },
    ClassicShortcut {
        id: "goToDefinition",
        label: "Go to Definition",
        group: "Editor",
        description: "Open the definition for the symbol at the editor cursor.",
        keywords: &["editor", "symbol", "definition", "navigation"],
        other: &["F12"],
        mac: &["F12"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToImplementation",
        label: "Go to Implementation",
        group: "Editor",
        description: "Open the implementations for the symbol at the editor cursor.",
        keywords: &["editor", "symbol", "implementation", "navigation"],
        other: &["Mod+F12"],
        mac: &["Mod+F12"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "findReferences",
        label: "Find References",
        group: "Editor",
        description: "Find references for the symbol at the editor cursor.",
        keywords: &["editor", "symbol", "references", "navigation"],
        other: &["Shift+F12"],
        mac: &["Shift+F12"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "reloadDocument",
        label: "Reload Document",
        group: "Editor",
        description: "Reload the active editor file from disk.",
        keywords: &["reload", "refresh", "editor", "file"],
        other: &["F5"],
        mac: &["F5"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "newTerminalTab",
        label: "New Terminal Tab",
        group: "Tabs",
        description: "Open a terminal tab in the active workspace.",
        keywords: &["terminal", "shell"],
        other: &["Mod+T"],
        mac: &["Mod+T"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "closeTab",
        label: "Close Tab",
        group: "Tabs",
        description: "Close the active terminal tab.",
        keywords: &[],
        other: &["Mod+W"],
        mac: &["Mod+W"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "nextTab",
        label: "Next Tab",
        group: "Tabs",
        description: "Select the next tab in the active pane.",
        keywords: &[],
        other: &["Ctrl+Tab"],
        mac: &["Mod+Shift+BracketRight", "Ctrl+Tab"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "previousTab",
        label: "Previous Tab",
        group: "Tabs",
        description: "Select the previous tab in the active pane.",
        keywords: &[],
        other: &["Ctrl+Shift+Tab"],
        mac: &["Mod+Shift+BracketLeft", "Ctrl+Shift+Tab"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab1",
        label: "Go to Tab 1",
        group: "Tabs",
        description: "Select the first tab in the active pane.",
        keywords: &[],
        other: &["Mod+1"],
        mac: &["Mod+1"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab2",
        label: "Go to Tab 2",
        group: "Tabs",
        description: "Select the second tab in the active pane.",
        keywords: &[],
        other: &["Mod+2"],
        mac: &["Mod+2"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab3",
        label: "Go to Tab 3",
        group: "Tabs",
        description: "Select the third tab in the active pane.",
        keywords: &[],
        other: &["Mod+3"],
        mac: &["Mod+3"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab4",
        label: "Go to Tab 4",
        group: "Tabs",
        description: "Select the fourth tab in the active pane.",
        keywords: &[],
        other: &["Mod+4"],
        mac: &["Mod+4"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab5",
        label: "Go to Tab 5",
        group: "Tabs",
        description: "Select the fifth tab in the active pane.",
        keywords: &[],
        other: &["Mod+5"],
        mac: &["Mod+5"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab6",
        label: "Go to Tab 6",
        group: "Tabs",
        description: "Select the sixth tab in the active pane.",
        keywords: &[],
        other: &["Mod+6"],
        mac: &["Mod+6"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab7",
        label: "Go to Tab 7",
        group: "Tabs",
        description: "Select the seventh tab in the active pane.",
        keywords: &[],
        other: &["Mod+7"],
        mac: &["Mod+7"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab8",
        label: "Go to Tab 8",
        group: "Tabs",
        description: "Select the eighth tab in the active pane.",
        keywords: &[],
        other: &["Mod+8"],
        mac: &["Mod+8"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "goToTab9",
        label: "Go to Last Tab",
        group: "Tabs",
        description: "Select the last tab in the active pane.",
        keywords: &[],
        other: &["Mod+9"],
        mac: &["Mod+9"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "splitRight",
        label: "Split Right",
        group: "Panes",
        description: "Split the active pane to the right with a new terminal.",
        keywords: &["pane", "vertical"],
        other: &["Mod+Shift+D"],
        mac: &["Mod+D"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "splitDown",
        label: "Split Down",
        group: "Panes",
        description: "Split the active pane downward with a new terminal.",
        keywords: &["pane", "horizontal"],
        other: &["Mod+Alt+D"],
        mac: &["Mod+Shift+D"],
        allow_in_terminal: false,
        connected: true,
    },
    ClassicShortcut {
        id: "closeSplit",
        label: "Close Split",
        group: "Panes",
        description: "Merge the active pane back into its sibling.",
        keywords: &["merge", "pane"],
        other: &["Mod+Shift+W"],
        mac: &["Mod+Shift+W"],
        allow_in_terminal: false,
        connected: true,
    },
];

pub fn definition(id: &str) -> Option<&'static ClassicShortcut> {
    CLASSIC_SHORTCUTS.iter().find(|def| def.id == id)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SharedKeyboardSettings {
    overrides: Map<String, Value>,
    pub terminal_first: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    key: String,
    mod_key: bool,
    cmd: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

fn trigger(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "," | "comma" => ("Comma", ","),
        "." | "period" => ("Period", "."),
        "/" | "slash" => ("Slash", "/"),
        "\\" | "backslash" => ("Backslash", "\\"),
        "[" | "bracketleft" => ("BracketLeft", "["),
        "]" | "bracketright" => ("BracketRight", "]"),
        "-" | "minus" => ("Minus", "-"),
        "=" | "equal" => ("Equal", "="),
        ";" | "semicolon" => ("Semicolon", ";"),
        "'" | "quote" => ("Quote", "'"),
        "\u{60}" | "backquote" => ("Backquote", "\u{60}"),
        "tab" => ("Tab", "tab"),
        "enter" => ("Enter", "enter"),
        "escape" => ("Escape", "escape"),
        "space" => ("Space", "space"),
        "backspace" => ("Backspace", "backspace"),
        "delete" => ("Delete", "delete"),
        "insert" => ("Insert", "insert"),
        "home" => ("Home", "home"),
        "end" => ("End", "end"),
        "pageup" => ("PageUp", "pageup"),
        "pagedown" => ("PageDown", "pagedown"),
        "arrowup" | "up" => ("ArrowUp", "up"),
        "arrowdown" | "down" => ("ArrowDown", "down"),
        "arrowleft" | "left" => ("ArrowLeft", "left"),
        "arrowright" | "right" => ("ArrowRight", "right"),
        "f1" => ("F1", "f1"),
        "f2" => ("F2", "f2"),
        "f3" => ("F3", "f3"),
        "f4" => ("F4", "f4"),
        "f5" => ("F5", "f5"),
        "f6" => ("F6", "f6"),
        "f7" => ("F7", "f7"),
        "f8" => ("F8", "f8"),
        "f9" => ("F9", "f9"),
        "f10" => ("F10", "f10"),
        "f11" => ("F11", "f11"),
        "f12" => ("F12", "f12"),
        _ => return None,
    })
}

fn normalized_trigger(key: &str) -> Option<String> {
    let key = key.to_ascii_lowercase();
    if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(key);
    }
    trigger(&key).map(|(_, native)| native.to_owned())
}

impl Chord {
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 128 || raw.chars().any(char::is_control) {
            return None;
        }
        let mut chord = Self {
            key: String::new(),
            mod_key: false,
            cmd: false,
            ctrl: false,
            alt: false,
            shift: false,
        };
        for part in raw
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "cmdorctrl" => chord.mod_key = true,
                "cmd" | "command" | "meta" | "super" | "win" => chord.cmd = true,
                "ctrl" | "control" => chord.ctrl = true,
                "alt" | "option" | "opt" => chord.alt = true,
                "shift" => chord.shift = true,
                _ if chord.key.is_empty() => chord.key = normalized_trigger(part)?,
                _ => return None,
            }
        }
        if chord.key.is_empty() || (chord.mod_key && (chord.cmd || chord.ctrl)) {
            return None;
        }
        let safe_function = matches!(
            chord.key.as_str(),
            "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11" | "f12"
        );
        if !safe_function && !(chord.mod_key || chord.cmd || chord.ctrl || chord.alt) {
            return None;
        }
        Some(chord)
    }

    /// Record a platform-independent Mod unless both Ctrl and Meta are held.
    pub fn record(
        key: &str,
        control: bool,
        platform: bool,
        alt: bool,
        shift: bool,
        mac: bool,
    ) -> Option<Self> {
        let key = normalized_trigger(key)?;
        let mut parts = Vec::new();
        if control && platform {
            parts.extend(["Ctrl", "Cmd"]);
        } else {
            if control {
                parts.push(if mac { "Ctrl" } else { "Mod" });
            }
            if platform {
                parts.push(if mac { "Mod" } else { "Cmd" });
            }
        }
        if alt {
            parts.push("Alt");
        }
        if shift {
            parts.push("Shift");
        }
        parts.push(&key);
        Self::parse(&parts.join("+"))
    }

    pub fn canonical(&self) -> String {
        let mut parts = Vec::new();
        if self.mod_key {
            parts.push("Mod".to_owned());
        }
        if self.cmd {
            parts.push("Cmd".to_owned());
        }
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        parts.push(
            trigger(&self.key)
                .map(|(canonical, _)| canonical.to_owned())
                .unwrap_or_else(|| self.key.to_ascii_uppercase()),
        );
        parts.join("+")
    }

    pub fn native(&self, mac: bool) -> String {
        let mut parts = Vec::new();
        if self.ctrl || (self.mod_key && !mac) {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        if self.cmd || (self.mod_key && mac) {
            parts.push("cmd");
        }
        parts.push(&self.key);
        parts.join("-")
    }

    pub fn display(&self, mac: bool) -> String {
        let mut parts = Vec::new();
        if self.ctrl || (self.mod_key && !mac) {
            parts.push("Ctrl".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        if self.cmd || (self.mod_key && mac) {
            parts.push(if mac { "Cmd" } else { "Meta" }.into());
        }
        parts.push(
            trigger(&self.key)
                .map(|(name, native)| if native.len() == 1 { native } else { name })
                .map(str::to_owned)
                .unwrap_or_else(|| self.key.to_ascii_uppercase()),
        );
        parts.join("+")
    }
}

impl SharedKeyboardSettings {
    pub fn from_values(values: &Map<String, Value>) -> Option<Self> {
        let raw = values.get(OVERRIDES)?;
        if !alera_core::desktop_settings_contract::valid_keyboard_overrides(raw) {
            return None;
        }
        let policy = values.get(TERMINAL_POLICY)?.as_str()?;
        let terminal_first = match policy {
            "appFirst" => false,
            "terminalFirst" => true,
            _ => return None,
        };
        Some(Self {
            overrides: raw.as_object()?.clone(),
            terminal_first,
        })
    }

    pub fn overrides_value(&self) -> Value {
        Value::Object(self.overrides.clone())
    }

    pub fn modified(&self, id: &str) -> bool {
        self.overrides.contains_key(id)
    }

    pub fn disabled(&self, id: &str) -> bool {
        self.overrides
            .get(id)
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
    }

    pub fn effective(&self, def: &ClassicShortcut, mac: bool) -> Vec<Chord> {
        let raw = if let Some(override_value) = self.overrides.get(def.id) {
            override_value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
        } else {
            (if mac { def.mac } else { def.other }).to_vec()
        };
        raw.into_iter().filter_map(Chord::parse).collect()
    }

    /// First matching supported action wins, in Classic registry order.
    /// An unsupported action is never installed or captures a Native key.
    pub fn compiled(&self, mac: bool) -> Vec<(&'static ClassicShortcut, String)> {
        let mut seen = HashSet::new();
        CLASSIC_SHORTCUTS
            .iter()
            // When Windows does not report it, another program has it.
            .filter(|def| def.connected && def.id != TOGGLE_ANYWHERE)
            .flat_map(|def| {
                self.effective(def, mac)
                    .into_iter()
                    .map(move |chord| (def, chord.native(mac)))
            })
            .filter(|(_, binding)| seen.insert(binding.clone()))
            .collect()
    }

    pub fn conflict(&self, id: &str, chord: &Chord) -> Option<&'static ClassicShortcut> {
        CLASSIC_SHORTCUTS
            .iter()
            .filter(|def| def.id != id && !works_together(def.id, id))
            .find(|def| {
                [false, true].into_iter().any(|mac| {
                    self.effective(def, mac)
                        .iter()
                        .any(|existing| existing.native(mac) == chord.native(mac))
                })
            })
    }

    pub fn with_binding(&self, id: &str, chords: Option<Vec<String>>) -> Option<Value> {
        if !definition(id).is_some_and(|def| def.connected) {
            return None;
        }
        let mut next = self.overrides.clone();
        match chords {
            Some(chords) => {
                if chords.iter().any(|raw| Chord::parse(raw).is_none()) {
                    return None;
                }
                next.insert(id.to_owned(), serde_json::json!(chords));
            }
            None => {
                next.remove(id);
            }
        }
        Some(Value::Object(next))
    }

    /// Only reset actions that GPUI actually implements; preserve future and
    /// Classic-only overrides, as well as the separate terminal policy.
    pub fn reset_supported(&self) -> Value {
        let mut next = self.overrides.clone();
        next.retain(|id, _| !definition(id).is_some_and(|def| def.connected));
        Value::Object(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(overrides: Value, terminal_first: bool) -> SharedKeyboardSettings {
        SharedKeyboardSettings::from_values(json!({
            (OVERRIDES): overrides, (TERMINAL_POLICY): if terminal_first { "terminalFirst" } else { "appFirst" }
        }).as_object().unwrap()).unwrap()
    }

    #[test]
    fn registry_ids_and_defaults_follow_classic_source() {
        let classic = include_str!("../../lib/src/features/keyboard/domain/keyboard_action.dart");
        let registry = classic
            .split_once("const List<KeybindingDefinition> keybindingDefinitions")
            .unwrap()
            .1;
        let ids: Vec<_> = registry
            .lines()
            .filter_map(|line| {
                line.trim()
                    .strip_prefix("id: .")
                    .and_then(|id| id.strip_suffix(','))
            })
            .collect();
        assert_eq!(
            ids,
            CLASSIC_SHORTCUTS
                .iter()
                .map(|def| def.id)
                .collect::<Vec<_>>()
        );
        for def in CLASSIC_SHORTCUTS {
            let body = registry
                .split_once(&format!("id: .{},", def.id))
                .unwrap()
                .1
                .split("KeybindingDefinition(")
                .next()
                .unwrap();
            for chord in def.other.iter().chain(def.mac.iter()) {
                assert!(body.contains(&format!("'{chord}'")), "{} {chord}", def.id);
                assert!(Chord::parse(chord).is_some());
            }
            assert_eq!(
                body.contains("allowInTerminal: true"),
                def.allow_in_terminal,
                "{}",
                def.id
            );
        }
    }

    #[test]
    fn chord_aliases_match_classic_and_resolve_platform_modifiers() {
        let chord = Chord::parse(" CmdOrCtrl + Shift + ] ").unwrap();
        assert_eq!(chord.canonical(), "Mod+Shift+BracketRight");
        assert_eq!(chord.native(false), "ctrl-shift-]");
        assert_eq!(chord.native(true), "shift-cmd-]");
        assert_eq!(
            Chord::parse("Alt+ArrowLeft").unwrap().native(false),
            "alt-left"
        );
        assert_eq!(Chord::parse("Mod+Minus").unwrap().native(false), "ctrl--");
        assert_eq!(
            Chord::parse("Shift+F12").unwrap().native(false),
            "shift-f12"
        );
        for bad in [
            "",
            "A",
            "Shift+A",
            "Mod",
            "Mod+Ctrl+A",
            "Ctrl+A+B",
            "Ctrl+Fake",
            "Ctrl+\nA",
        ] {
            assert!(Chord::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(
            Chord::record("k", true, false, true, false, false)
                .unwrap()
                .canonical(),
            "Mod+Alt+K"
        );
        assert_eq!(
            Chord::record("left", false, true, false, true, true)
                .unwrap()
                .canonical(),
            "Mod+Shift+ArrowLeft"
        );
        assert!(Chord::record("a", false, false, false, false, false).is_none());
    }

    #[test]
    fn defaults_overrides_disable_and_reset_preserve_other_actions() {
        let settings = state(
            json!({"newTerminalTab": ["Mod+F8"], "closeTab": [], "openCommandPalette":["Mod+F9"], "openAutomations":["Mod+F10"], "futureAction": ["bad"]}),
            true,
        );
        let keys = settings.compiled(false);
        assert!(keys
            .iter()
            .any(|(def, key)| def.id == "newTerminalTab" && key == "ctrl-f8"));
        assert!(!keys
            .iter()
            .any(|(def, _)| def.id == "closeTab" || def.id == "openAutomations"));
        assert!(keys
            .iter()
            .any(|(def, key)| def.id == "openCommandPalette" && key == "ctrl-f9"));
        assert!(!keys
            .iter()
            .any(|(def, key)| def.id == "openCommandPalette" && key == "ctrl-shift-p"));
        assert!(!keys
            .iter()
            .any(|(def, key)| def.id == "newTerminalTab" && key == "ctrl-t"));
        assert!(settings.terminal_first);
        assert_eq!(
            settings.reset_supported(),
            json!({"openAutomations":["Mod+F10"], "futureAction":["bad"]})
        );
        let restored = settings.with_binding("closeTab", None).unwrap();
        assert!(restored.get("closeTab").is_none());
        assert_eq!(restored["futureAction"], json!(["bad"]));
        assert!(settings
            .with_binding("openAutomations", Some(vec![]))
            .is_none());
        assert_eq!(
            settings
                .with_binding("openCommandPalette", Some(vec![]))
                .unwrap()["openCommandPalette"],
            json!([])
        );
    }

    #[test]
    fn conflict_detection_resolves_explicit_and_mod_keys_on_both_platforms() {
        let settings = state(json!({}), false);
        assert_eq!(
            settings
                .conflict("closeTab", &Chord::parse("Ctrl+T").unwrap())
                .unwrap()
                .id,
            "newTerminalTab"
        );
        assert_eq!(
            settings
                .conflict("closeTab", &Chord::parse("Cmd+T").unwrap())
                .unwrap()
                .id,
            "newTerminalTab"
        );
        assert_eq!(
            settings
                .conflict("closeTab", &Chord::parse("Mod+Shift+P").unwrap())
                .unwrap()
                .id,
            "openCommandPalette"
        );
        // The same key in Alera and in any other program.
        let shared = Chord::parse("Mod+Alt+M").unwrap();
        assert!(settings.conflict(TOGGLE_HERE, &shared).is_none());
        assert!(settings.conflict(TOGGLE_ANYWHERE, &shared).is_none());
        assert!(settings.conflict("closeTab", &shared).is_some());
        let imported = state(
            json!({"openSettings":["Mod+F4"], "newTerminalTab":["Ctrl+F4"],"closeTab":["garbage"]}),
            false,
        );
        assert_eq!(
            imported
                .compiled(false)
                .iter()
                .filter(|(_, key)| key == "ctrl-f4")
                .count(),
            1
        );
        assert!(!imported
            .compiled(false)
            .iter()
            .any(|(def, _)| def.id == "closeTab"));
    }
}
