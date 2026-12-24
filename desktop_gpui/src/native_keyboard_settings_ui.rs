//! Live Classic keyboard bindings installed in GPUI's actual keymap.
//! Only managed action types are replaced. Native-only editor, Explorer,
//! conflict, menu and toolkit bindings retain their original relative order.
use super::*;
use alera_gpui_desktop::shared_keyboard::{
    definition, Chord, ClassicShortcut, SharedKeyboardSettings, CLASSIC_SHORTCUTS, OVERRIDES,
    TERMINAL_POLICY,
};
use gpui::{Action, AsKeystroke, KeyBindingContextPredicate};
use std::{any::TypeId, collections::HashSet, rc::Rc};

pub(super) struct ShortcutRecording {
    id: &'static str,
    base: SharedKeyboardSettings,
}

fn managed_action(id: &str) -> Option<Box<dyn Action>> {
    Some(match id {
        "openSettings" => Box::new(OpenWorkbenchSettings),
        "openCommandPalette" => Box::new(OpenCommandPalette),
        "addProject" => Box::new(AddWorkbenchProject),
        "createWorkspace" => Box::new(CreateWorkbenchWorkspace),
        "openWorkspaceInZed" => Box::new(OpenWorkspaceExternalEditor),
        "findInTerminal" => Box::new(FindInTerminal),
        "toggleTerminalComposer" => Box::new(ToggleTerminalComposer),
        "openQuickOpen" => Box::new(ToggleFileSearch),
        "toggleSidebar" => Box::new(ToggleProjectsSidebar),
        "navigateBack" => Box::new(NavigateWorkspaceBack),
        "navigateForward" => Box::new(NavigateWorkspaceForward),
        "findInFiles" => Box::new(ToggleContentSearch),
        "replaceInFiles" => Box::new(ReplaceInFiles),
        "saveFile" => Box::new(editor_ui::SaveFile),
        "goToDefinition" => Box::new(GoToDefinition),
        "goToImplementation" => Box::new(GoToImplementation),
        "findReferences" => Box::new(FindTextReferences),
        "reloadDocument" => Box::new(ReloadWorkbenchDocument),
        "newTerminalTab" => Box::new(NewWorkbenchTerminal),
        "closeTab" => Box::new(CloseMixedTab),
        "nextTab" => Box::new(NextMixedTab),
        "previousTab" => Box::new(PreviousMixedTab),
        "goToTab1" => Box::new(SelectMixedTab1),
        "goToTab2" => Box::new(SelectMixedTab2),
        "goToTab3" => Box::new(SelectMixedTab3),
        "goToTab4" => Box::new(SelectMixedTab4),
        "goToTab5" => Box::new(SelectMixedTab5),
        "goToTab6" => Box::new(SelectMixedTab6),
        "goToTab7" => Box::new(SelectMixedTab7),
        "goToTab8" => Box::new(SelectMixedTab8),
        "goToTab9" => Box::new(SelectMixedTab9),
        "splitRight" => Box::new(SplitWorkbenchRight),
        "splitDown" => Box::new(SplitWorkbenchDown),
        "closeSplit" => Box::new(CloseWorkbenchSplit),
        _ => return None,
    })
}

fn managed_types() -> HashSet<TypeId> {
    CLASSIC_SHORTCUTS
        .iter()
        .filter_map(|def| managed_action(def.id))
        .map(|action| action.as_any().type_id())
        .collect()
}

/// GPUI's Not predicate evaluates against the whole context stack, not just
/// the selected leaf. Double negation makes Workbench presence a predicate
/// at the focused depth, matching old global shortcut precedence while
/// excluding detached/other windows. Save File also works in detached Editor.
fn workspace_folder_key(keys: &str) -> bool {
    matches!(keys, "ctrl-shift-n" | "shift-cmd-n" | "cmd-shift-n")
}

fn binding_context(def: &ClassicShortcut, terminal_first: bool, keys: &str) -> String {
    let mut context = match def.id {
        "saveFile" => "(AleraGpuiEditor || AleraKitEditor)".to_owned(),
        "reloadDocument" | "goToDefinition" | "goToImplementation" | "findReferences" => "(AleraGpuiEditor || AleraKitEditor) && !!AleraGpuiWorkbench".to_owned(),
        "findInTerminal" | "toggleTerminalComposer" => "!!AleraGpuiWorkbench && (!!AleraGpuiTerminalRaw || !!AleraGpuiTerminalInput || !!AleraGpuiTerminalTool)".to_owned(),
        _ => "!!AleraGpuiWorkbench".to_owned(),
    };
    context.push_str(" && !AleraGpuiCommandPalette");
    if !matches!(def.id, "findInTerminal" | "toggleTerminalComposer") {
        context.push_str(" && !AleraGpuiTerminalTool");
    }
    // Preserve the scoped Explorer New Folder action on its existing chord.
    // An unrelated custom New Workspace chord remains usable in Explorer.
    if def.id == "createWorkspace" && workspace_folder_key(keys) {
        context.push_str(" && !AleraGpuiExplorer");
    }
    if terminal_first && !def.allow_in_terminal {
        context.push_str(" && !AleraGpuiTerminalRaw && !AleraGpuiTerminalInput");
    }
    context
}

pub(super) fn install_shared_keymap(
    settings: &SharedKeyboardSettings,
    cx: &mut App,
) -> std::io::Result<()> {
    let mac = cfg!(target_os = "macos");
    // Compile and validate the entire new set before mutating the real map.
    let mut replacement = Vec::new();
    for (def, keys) in settings.compiled(mac) {
        let action = managed_action(def.id)
            .ok_or_else(|| std::io::Error::other("Missing Native keyboard action"))?;
        let context = KeyBindingContextPredicate::parse(&binding_context(
            def,
            settings.terminal_first,
            &keys,
        ))
        .map_err(|_| std::io::Error::other("Invalid Native keyboard context"))?;
        let binding = KeyBinding::load(&keys, action, Some(Rc::new(context)), false, None, cx)
            .map_err(|_| std::io::Error::other("Invalid Native keyboard binding"))?;
        replacement.push(binding);
    }
    let managed = managed_types();
    let preserved = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|binding| !managed.contains(&binding.action().as_any().type_id()))
        .cloned()
        .collect::<Vec<_>>();
    // No event loop or await between these calls. The actual Keymap version
    // changes so every rendered dispatch tree refreshes its binding cache.
    cx.clear_key_bindings();
    cx.bind_keys(preserved.into_iter().chain(replacement));
    Ok(())
}

/// Refuse recording a chord that would shadow a Native-only scoped editing
/// or toolkit binding. Classic conflicts are checked separately on both OSes.
fn native_only_conflict(id: &str, chord: &Chord, cx: &App) -> bool {
    let managed = managed_types();
    let mac = cfg!(target_os = "macos");
    let wanted = chord.native(mac);
    cx.key_bindings().borrow().bindings().any(|binding| {
        if managed.contains(&binding.action().as_any().type_id()) {
            return false;
        }
        if id == "createWorkspace"
            && workspace_folder_key(&wanted)
            && binding.action().as_any().is::<ExplorerNewFolder>()
        {
            return false;
        }
        if id == "findInTerminal"
            && matches!(wanted.as_str(), "ctrl-f" | "cmd-f")
            && (binding.action().as_any().is::<editor_ui::ShowFind>()
                || binding.action().as_any().is::<crate::native_management_agent_ui::ShowChatFind>()
                || binding.action().as_any().is::<crate::native_git_compare_viewport::CompareShowFind>())
        {
            return false;
        }
        binding.keystrokes().first().is_some_and(|key| {
            let key = key.as_keystroke();
            !key.modifiers.function
                && Chord::record(
                    &key.key,
                    key.modifiers.control,
                    key.modifiers.platform,
                    key.modifiers.alt,
                    key.modifiers.shift,
                    mac,
                )
                .is_some_and(|existing| existing.native(mac) == wanted)
        })
    })
}

impl Workbench {
    pub(super) fn install_shared_keyboard_snapshot(
        &mut self,
        values: &serde_json::Map<String, serde_json::Value>,
        cx: &mut Context<Self>,
    ) -> std::io::Result<()> {
        let Some(next) = SharedKeyboardSettings::from_values(values) else {
            // Old Host binaries do not expose the two optional fields. Keep
            // the last verified keymap; do not silently reset it on refresh.
            return Ok(());
        };
        if next != self.keyboard_settings {
            install_shared_keymap(&next, cx)?;
            self.keyboard_settings = next;
        }
        Ok(())
    }

    fn keyboard_settings_ready(&self) -> bool {
        self.settings_native_profile_migrated
            && self.settings_shared_error.is_none()
            && !self.settings_shared_busy
            && SharedKeyboardSettings::from_values(&self.settings_extra_values).is_some()
    }

    fn keyboard_overrides_writable(&self) -> bool {
        self.keyboard_settings_ready()
            && alera_core::desktop_settings_contract::cli_set_value_allowed(
                OVERRIDES,
                &self.keyboard_settings.overrides_value(),
            )
    }

    fn change_keyboard_overrides(&mut self, next: serde_json::Value, cx: &mut Context<Self>) {
        if !self.keyboard_overrides_writable()
            || !alera_core::desktop_settings_contract::cli_set_value_allowed(OVERRIDES, &next)
        {
            self.keyboard_recording_error = Some(
                tr(
                    self.settings_menu_locale,
                    "Keyboard settings unavailable or too large to edit",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        self.keyboard_recording = None;
        self.keyboard_recording_error = None;
        self.change_shared_desktop_setting(OVERRIDES, next, cx);
    }

    fn begin_keyboard_recording(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if !self.keyboard_overrides_writable() || !definition(id).is_some_and(|def| def.connected) {
            return;
        }
        self.keyboard_recording_error = None;
        self.keyboard_recording = Some(ShortcutRecording {
            id,
            base: self.keyboard_settings.clone(),
        });
        cx.notify();
    }

    pub(super) fn cancel_keyboard_recording(&mut self) {
        self.keyboard_recording = None;
        self.keyboard_recording_error = None;
    }

    /// Only the opt-in settings recorder intercepts raw keystrokes. Normal
    /// input still goes through GPUI keymap dispatch and native text/PTY paths.
    pub(super) fn capture_keyboard_recording(
        &mut self,
        event: &gpui::KeystrokeEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(recording) = self.keyboard_recording.as_ref() else {
            return false;
        };
        if self.settings_section.as_deref() != Some("keyboard") {
            self.cancel_keyboard_recording();
            cx.notify();
            return false;
        }
        let key = &event.keystroke;
        if key.key == "escape" && key.modifiers == gpui::Modifiers::none() {
            self.cancel_keyboard_recording();
            cx.notify();
            return true;
        }
        if key.is_modifier_key() {
            return true;
        }
        if !self.keyboard_overrides_writable() || recording.base != self.keyboard_settings {
            self.keyboard_recording = None;
            self.keyboard_recording_error = Some(
                tr(
                    self.settings_menu_locale,
                    "Keyboard settings changed; record again",
                )
                .into(),
            );
            cx.notify();
            return true;
        }
        let id = recording.id;
        let locale = self.settings_menu_locale;
        let chord = (!key.modifiers.function
            && event.input_preference != gpui::InputPreference::CharacterInput)
            .then(|| {
                Chord::record(
                    &key.key,
                    key.modifiers.control,
                    key.modifiers.platform,
                    key.modifiers.alt,
                    key.modifiers.shift,
                    cfg!(target_os = "macos"),
                )
            })
            .flatten();
        let Some(chord) = chord else {
            self.keyboard_recording_error =
                Some(tr(locale, "Use a modifier and a supported key, or F1–F12").into());
            cx.notify();
            return true;
        };
        if let Some(conflict) = self.keyboard_settings.conflict(id, &chord) {
            self.keyboard_recording_error = Some(format!(
                "{}: {}",
                tr(locale, "Shortcut conflicts with"),
                tr(locale, conflict.label)
            ));
            cx.notify();
            return true;
        }
        if native_only_conflict(id, &chord, cx) {
            self.keyboard_recording_error = Some(
                tr(
                    locale,
                    "Shortcut is used by a native editing or navigation action",
                )
                .into(),
            );
            cx.notify();
            return true;
        }
        if let Some(next) = self
            .keyboard_settings
            .with_binding(id, Some(vec![chord.canonical()]))
        {
            self.change_keyboard_overrides(next, cx);
        }
        true
    }

    pub(super) fn render_shared_keyboard_reset(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        div()
            .p_3()
            .bg(rgb(PANEL))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .child(tr(locale, "Reset Keyboard Shortcuts")),
            )
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                locale,
                "Reset GPUI-supported actions; keep Classic-only overrides and terminal policy",
            )))
            .child(
                native_components::action_button(
                    "reset-shared-keyboard",
                    tr(locale, "Reset to Default"),
                    false,
                    false,
                )
                .disabled(
                    !self.keyboard_overrides_writable()
                        || self.keyboard_settings.reset_supported()
                            == self.keyboard_settings.overrides_value(),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let next = view.keyboard_settings.reset_supported();
                    view.change_keyboard_overrides(next, cx);
                })),
            )
            .into_any_element()
    }

    pub(super) fn render_shared_keyboard_search(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let query = self
            .settings_shortcut_search
            .read(cx)
            .query()
            .to_lowercase();
        let mac = cfg!(target_os = "macos");
        let ready = self.keyboard_settings_ready();
        let writable = self.keyboard_overrides_writable();
        let rows = CLASSIC_SHORTCUTS
            .iter()
            .filter_map(|def| {
                let effective = self.keyboard_settings.effective(def, mac);
                let binding = effective
                    .iter()
                    .map(|chord| chord.display(mac))
                    .collect::<Vec<_>>()
                    .join(" / ");
                let label = tr(locale, def.label);
                let haystack = format!(
                    "{} {} {} {} {}",
                    def.id, def.group, def.label, label, binding
                )
                .to_lowercase();
                query
                    .split_whitespace()
                    .all(|word| haystack.contains(word))
                    .then_some((def, label, binding))
            })
            .collect::<Vec<_>>();
        // Keep discoverability of GPUI-only fixed bindings, without displaying
        // obsolete default chords for shared actions a second time.
        let native = alera_gpui_desktop::native_shortcut_catalog::search_native_shortcuts(&query)
            .into_iter()
            .filter(|row| {
                !matches!(row.action, "Quick Open files" | "Search contents" | "Save")
                    && !CLASSIC_SHORTCUTS
                        .iter()
                        .any(|def| def.connected && def.label == row.action)
            })
            .collect::<Vec<_>>();
        let mut panel = div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale, "When a Terminal Is Focused")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "App first handles Alera shortcuts; terminal first passes non-global shortcuts to the shell")))
            .child(div().flex().gap_2()
                .children([("appFirst", "App First"), ("terminalFirst", "Terminal First")].into_iter().map(|(value, label)| {
                    native_components::action_button(value, tr(locale, label),
                        self.keyboard_settings.terminal_first == (value == "terminalFirst"), false)
                        .disabled(!ready)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.cancel_keyboard_recording();
                            view.change_shared_desktop_setting(TERMINAL_POLICY, serde_json::json!(value), cx);
                        }))
                })))
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale, "Keyboard Shortcuts")))
            .child(div().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(TOOLBAR)).p_2().child(self.settings_shortcut_search.clone()))
            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} / {} · {}", CLASSIC_SHORTCUTS.iter().filter(|def| def.connected).count(), CLASSIC_SHORTCUTS.len(), tr(locale, "Classic actions supported"))));
        if !ready {
            panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                locale,
                "Keyboard settings require a compatible Rust Host",
            )));
        } else if !writable {
            panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                locale,
                "Keyboard settings unavailable or too large to edit",
            )));
        }
        if let Some(recording) = self.keyboard_recording.as_ref() {
            let label = definition(recording.id).map_or(recording.id, |def| def.label);
            panel = panel.child(
                div()
                    .p_2()
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().child(format!(
                        "{}: {}",
                        tr(locale, "Press keys (Esc to cancel)"),
                        tr(locale, label)
                    )))
                    .child(
                        native_components::action_button(
                            "cancel-shortcut-recording",
                            tr(locale, "Cancel"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.cancel_keyboard_recording();
                            cx.notify();
                        })),
                    ),
            );
        }
        if let Some(error) = self.keyboard_recording_error.as_ref() {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(error.clone()),
            );
        }
        if rows.is_empty() && native.is_empty() {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "No shortcuts match")),
            );
        }
        for (index, (def, label, binding)) in rows.into_iter().enumerate() {
            let id = def.id;
            let modified = self.keyboard_settings.modified(id);
            let disabled = self.keyboard_settings.disabled(id);
            let recording = self
                .keyboard_recording
                .as_ref()
                .is_some_and(|recording| recording.id == id);
            let binding = if disabled {
                tr(locale, "Disabled").to_string()
            } else if binding.is_empty() {
                tr(locale, "No valid binding").to_string()
            } else {
                binding
            };
            let mut row =
                div()
                    .id(("shared-keyboard-row", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().child(label))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(
                                if def.connected {
                                    tr(locale, def.group)
                                } else {
                                    tr(locale, "Classic only")
                                },
                            )),
                    )
                    .child(div().text_xs().max_w(px(180.0)).child(binding));
            if def.connected {
                row = row
                    .child(
                        native_components::action_button(
                            ("record-shortcut", index),
                            tr(
                                locale,
                                if recording {
                                    "Cancel"
                                } else {
                                    "Change Shortcut"
                                },
                            ),
                            false,
                            false,
                        )
                        .disabled(!writable)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if view
                                .keyboard_recording
                                .as_ref()
                                .is_some_and(|recording| recording.id == id)
                            {
                                view.cancel_keyboard_recording();
                                cx.notify();
                            } else {
                                view.begin_keyboard_recording(id, cx);
                            }
                        })),
                    )
                    .child(
                        native_components::action_button(
                            ("default-shortcut", index),
                            tr(locale, "Reset to Default"),
                            false,
                            false,
                        )
                        .disabled(!writable || !modified)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(next) = view.keyboard_settings.with_binding(id, None) {
                                view.change_keyboard_overrides(next, cx);
                            }
                        })),
                    )
                    .child(
                        native_components::action_button(
                            ("disable-shortcut", index),
                            tr(locale, "Disable Shortcut"),
                            false,
                            false,
                        )
                        .disabled(!writable || disabled)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(next) =
                                view.keyboard_settings.with_binding(id, Some(vec![]))
                            {
                                view.change_keyboard_overrides(next, cx);
                            }
                        })),
                    );
            }
            panel = panel.child(row);
        }
        if !native.is_empty() {
            panel = panel
                .child(
                    div()
                        .pt_2()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(tr(locale, "Native-only fixed shortcuts")),
                )
                .children(native.into_iter().map(|row| {
                    div()
                        .flex()
                        .justify_between()
                        .gap_2()
                        .p_2()
                        .border_b_1()
                        .border_color(rgb(BORDER))
                        .child(div().text_sm().child(tr(locale, row.action)))
                        .child(
                            div()
                                .text_xs()
                                .child(if mac { row.mac } else { row.windows }),
                        )
                }));
        }
        panel.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_supported_classic_action_has_exactly_one_native_action_type() {
        for def in CLASSIC_SHORTCUTS {
            assert_eq!(
                managed_action(def.id).is_some(),
                def.connected,
                "{}",
                def.id
            );
        }
        assert_eq!(
            managed_types().len(),
            CLASSIC_SHORTCUTS.iter().filter(|def| def.connected).count()
        );
    }

    #[test]
    fn terminal_first_keymap_predicate_matches_real_context_stack() {
        let workbench = gpui::KeyContext::parse("AleraGpuiWorkbench").unwrap();
        let raw = gpui::KeyContext::parse("AleraGpuiTerminalRaw").unwrap();
        let input = gpui::KeyContext::parse("AleraGpuiTerminalInput").unwrap();
        let editor = gpui::KeyContext::parse("AleraGpuiEditor").unwrap();
        let child = gpui::KeyContext::parse("AleraGpuiDetachedEditor").unwrap();
        let stacks = [
            vec![workbench.clone()],
            vec![workbench.clone(), raw.clone()],
            vec![workbench.clone(), raw, input],
            vec![workbench.clone(), editor.clone()],
            vec![child, editor],
        ];
        for (id, terminal_first, expected) in [
            ("newTerminalTab", false, [true, true, true, true, false]),
            ("newTerminalTab", true, [true, false, false, true, false]),
            ("openSettings", true, [true, true, true, true, false]),
            ("saveFile", true, [false, false, false, true, true]),
            ("reloadDocument", false, [false, false, false, true, false]),
        ] {
            let predicate = KeyBindingContextPredicate::parse(&binding_context(
                definition(id).unwrap(),
                terminal_first,
                "ctrl-t",
            ))
            .unwrap();
            for (stack, expected) in stacks.iter().zip(expected) {
                assert_eq!(
                    predicate.depth_of(stack).is_some(),
                    expected,
                    "{id} {terminal_first}"
                );
            }
        }
    }

    #[test]
    fn new_workspace_chord_preserves_explorer_new_folder_but_custom_binding_remains_global() {
        let workspace = gpui::KeyContext::parse("AleraGpuiWorkbench").unwrap();
        let explorer = gpui::KeyContext::parse("AleraGpuiExplorer").unwrap();
        let editor = gpui::KeyContext::parse("AleraGpuiEditor").unwrap();
        let raw = gpui::KeyContext::parse("AleraGpuiTerminalRaw").unwrap();
        let def = definition("createWorkspace").unwrap();
        for keys in ["ctrl-shift-n", "shift-cmd-n", "cmd-shift-n"] {
            let predicate =
                KeyBindingContextPredicate::parse(&binding_context(def, true, keys)).unwrap();
            assert!(predicate
                .depth_of(&[workspace.clone(), editor.clone()])
                .is_some());
            assert!(predicate
                .depth_of(&[workspace.clone(), raw.clone()])
                .is_some());
            assert!(predicate
                .depth_of(&[workspace.clone(), explorer.clone()])
                .is_none());
        }
        let custom =
            KeyBindingContextPredicate::parse(&binding_context(def, true, "ctrl-f8")).unwrap();
        assert!(custom.depth_of(&[workspace, explorer]).is_some());
    }

    #[test]
    fn terminal_tools_do_not_shadow_editor_find_or_send_workbench_shortcuts_from_drafts() {
        let root = gpui::KeyContext::parse("AleraGpuiWorkbench").unwrap();
        let raw = gpui::KeyContext::parse("AleraGpuiTerminalRaw").unwrap();
        let ime = gpui::KeyContext::parse("AleraGpuiTerminalInput").unwrap();
        let editor = gpui::KeyContext::parse("AleraGpuiEditorSurface").unwrap();
        let tool = gpui::KeyContext::parse("AleraGpuiTerminalTool").unwrap();
        for id in ["findInTerminal", "toggleTerminalComposer"] {
            let predicate = KeyBindingContextPredicate::parse(&binding_context(
                definition(id).unwrap(),
                true,
                "ctrl-f",
            ))
            .unwrap();
            assert!(predicate
                .depth_of(&[root.clone(), raw.clone(), ime.clone()])
                .is_some());
            assert!(predicate.depth_of(&[root.clone(), tool.clone()]).is_some());
            assert!(predicate
                .depth_of(&[root.clone(), editor.clone()])
                .is_none());
            assert!(predicate.depth_of(&[root.clone()]).is_none());
        }
        let close = KeyBindingContextPredicate::parse(&binding_context(
            definition("closeTab").unwrap(),
            false,
            "ctrl-w",
        ))
        .unwrap();
        assert!(close.depth_of(&[root, tool]).is_none());
    }

    #[test]
    fn shared_file_shortcuts_accept_kit_editor_but_not_other_inputs() {
        let root = gpui::KeyContext::parse("AleraGpuiWorkbench").unwrap();
        let detached = gpui::KeyContext::parse("AleraGpuiDetachedEditor").unwrap();
        let surface = gpui::KeyContext::parse("AleraGpuiEditorSurface").unwrap();
        let kit = gpui::KeyContext::parse("AleraKitEditor").unwrap();
        let input = gpui::KeyContext::parse("Input").unwrap();
        let search = gpui::KeyContext::parse("AleraGpuiSearch").unwrap();
        for id in ["saveFile", "reloadDocument", "findReferences"] {
            let predicate = KeyBindingContextPredicate::parse(&binding_context(
                definition(id).unwrap(), true, "ctrl-s",
            )).unwrap();
            assert!(predicate.depth_of(&[root.clone(), surface.clone(), kit.clone(), input.clone()]).is_some(), "{id}");
            assert_eq!(predicate.depth_of(&[detached.clone(), surface.clone(), kit.clone(), input.clone()]).is_some(), id == "saveFile", "{id}");
            assert!(predicate.depth_of(&[root.clone(), search.clone(), input.clone()]).is_none(), "{id}");
        }
    }

    #[test]
    fn compiled_bindings_are_valid_gpui_keystrokes_and_contexts() {
        for mac in [false, true] {
            for (def, keys) in SharedKeyboardSettings::default().compiled(mac) {
                let os = if mac {
                    gpui::OperatingSystem::Mac
                } else {
                    gpui::OperatingSystem::Windows
                };
                assert!(gpui::Keystroke::parse_with_os(&keys, os).is_ok(), "{keys}");
                assert!(
                    KeyBindingContextPredicate::parse(&binding_context(def, true, &keys)).is_ok()
                );
            }
        }
    }
}
