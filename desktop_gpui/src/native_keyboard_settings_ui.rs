//! Live Classic keyboard bindings installed in GPUI's actual keymap.
//! Only managed action types are replaced. Native-only editor, Explorer,
//! conflict, menu and toolkit bindings retain their original relative order.
use super::*;
use alera_gpui_desktop::shared_keyboard::{
    definition, Chord, ClassicShortcut, SharedKeyboardSettings, CLASSIC_SHORTCUTS, OVERRIDES,
    TERMINAL_POLICY, TOGGLE_ANYWHERE,
};
use gpui::{Action, AsKeystroke, KeyBindingContextPredicate};
use std::{any::TypeId, collections::HashSet, rc::Rc};

pub(super) struct ShortcutRecording {
    id: &'static str,
    base: SharedKeyboardSettings,
    /// A chord owned by other actions, waiting for the user's decision.
    reassign: Option<Chord>,
}

fn chords_match(left: &Chord, right: &Chord) -> bool {
    [false, true].into_iter().any(|mac| left.native(mac) == right.native(mac))
}

/// Actions other than `id` that already use `chord` on either platform.
fn chord_owners(
    settings: &SharedKeyboardSettings,
    id: &str,
    chord: &Chord,
) -> Vec<&'static ClassicShortcut> {
    CLASSIC_SHORTCUTS
        .iter()
        .filter(|def| def.id != id)
        .filter(|def| {
            [false, true].into_iter().any(|mac| {
                settings
                    .effective(def, mac)
                    .iter()
                    .any(|existing| existing.native(mac) == chord.native(mac))
            })
        })
        .collect()
}

/// Give `chord` to `id` and remove it from every other owner in one value.
fn reassigned_overrides(
    settings: &SharedKeyboardSettings,
    id: &str,
    chord: &Chord,
) -> Option<serde_json::Value> {
    let policy = if settings.terminal_first { "terminalFirst" } else { "appFirst" };
    let mut next = settings.clone();
    for owner in chord_owners(settings, id, chord) {
        let rest = next
            .effective(owner, cfg!(target_os = "macos"))
            .iter()
            .filter(|existing| !chords_match(existing, chord))
            .map(Chord::canonical)
            .collect::<Vec<_>>();
        let overrides = next.with_binding(owner.id, Some(rest))?;
        let mut values = serde_json::Map::new();
        values.insert(OVERRIDES.to_owned(), overrides);
        values.insert(TERMINAL_POLICY.to_owned(), serde_json::json!(policy));
        next = SharedKeyboardSettings::from_values(&values)?;
    }
    next.with_binding(id, Some(vec![chord.canonical()]))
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
        "toggleManagementAgent" => Box::new(ToggleManagementAgent),
        TOGGLE_ANYWHERE => Box::new(ToggleManagementAgentAnywhere),
        "navigateBack" => Box::new(NavigateWorkspaceBack),
        "navigateForward" => Box::new(NavigateWorkspaceForward),
        "findInFiles" => Box::new(ToggleContentSearch),
        "replaceInFiles" => Box::new(ReplaceInFiles),
        "saveFile" => Box::new(editor_ui::SaveFile),
        "editorAssist" => Box::new(editor_ui::AskEditorAi),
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
        "editorAssist" | "reloadDocument" | "goToDefinition" | "goToImplementation" | "findReferences" => "(AleraGpuiEditor || AleraKitEditor) && !!AleraGpuiWorkbench".to_owned(),
        "findInTerminal" | "toggleTerminalComposer" => "!!AleraGpuiWorkbench && (!!AleraGpuiTerminalRaw || !!AleraGpuiTerminalInput || !!AleraGpuiTerminalTool)".to_owned(),
        "toggleManagementAgent" => "(!!AleraGpuiWorkbench || !!AleraGpuiManagementWindow)".to_owned(),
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
            self.apply_management_shortcut(cx);
            return Ok(());
        };
        if next != self.keyboard_settings {
            install_shared_keymap(&next, cx)?;
            self.keyboard_settings = next;
        }
        self.apply_management_shortcut(cx);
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
        self.renew_management_shortcut();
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
            reassign: None,
        });
        self.renew_management_shortcut();
        cx.notify();
    }

    pub(super) fn cancel_keyboard_recording(&mut self) {
        self.keyboard_recording = None;
        self.renew_management_shortcut();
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
        if recording.reassign.is_some() {
            // The Reassign and Cancel buttons own the keyboard until answered.
            return false;
        }
        if !self.keyboard_overrides_writable() || recording.base != self.keyboard_settings {
            self.keyboard_recording = None;
            self.renew_management_shortcut();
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
                Some(tr(locale, "Use a modifier and a supported key, or F1-F12").into());
            cx.notify();
            return true;
        };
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
        let owners = chord_owners(&self.keyboard_settings, id, &chord);
        if let Some(owner) = owners.iter().find(|def| !def.connected) {
            self.keyboard_recording_error = Some(format!(
                "{}: {}",
                tr(locale, "Shortcut conflicts with"),
                tr(locale, owner.label)
            ));
            cx.notify();
            return true;
        }
        if !owners.is_empty() {
            self.keyboard_recording_error = None;
            if let Some(recording) = self.keyboard_recording.as_mut() {
                recording.reassign = Some(chord);
            }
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

    fn confirm_keyboard_reassign(&mut self, cx: &mut Context<Self>) {
        let Some(recording) = self.keyboard_recording.as_ref() else {
            return;
        };
        let Some(chord) = recording.reassign.as_ref() else {
            return;
        };
        if recording.base != self.keyboard_settings {
            self.keyboard_recording = None;
            self.renew_management_shortcut();
            self.keyboard_recording_error = Some(tr(
                self.settings_menu_locale,
                "Keyboard settings changed; record again",
            ));
            cx.notify();
            return;
        }
        let next = reassigned_overrides(&self.keyboard_settings, recording.id, chord);
        if let Some(next) = next {
            self.change_keyboard_overrides(next, cx);
        }
    }

    /// Header and row reset share the same readiness rule.
    pub(super) fn keyboard_reset_ready(&self) -> bool {
        self.keyboard_overrides_writable()
            && self.keyboard_settings.reset_supported() != self.keyboard_settings.overrides_value()
    }

    pub(super) fn reset_keyboard_overrides(&mut self, cx: &mut Context<Self>) {
        let next = self.keyboard_settings.reset_supported();
        self.change_keyboard_overrides(next, cx);
    }

    fn render_reassign_question(
        &self,
        id: &'static str,
        chord: &Chord,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let owners = chord_owners(&self.keyboard_settings, id, chord)
            .into_iter()
            .map(|def| tr(locale, def.label))
            .collect::<Vec<_>>()
            .join("\", \"");
        let target = definition(id).map_or_else(String::new, |def| tr(locale, def.label));
        let question = tr(
            locale,
            "{shortcut} is assigned to \"{owner}\". Reassign it to \"{target}\"?",
        )
        .replace("{shortcut}", &chord.display(cfg!(target_os = "macos")))
        .replace("{owner}", &owners)
        .replace("{target}", &target);
        div()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr(locale, "Shortcut already in use")),
            )
            .child(native_settings_row::setting_note(question))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "cancel-shortcut-reassign",
                            tr(locale, "Cancel"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.cancel_keyboard_recording();
                            cx.notify();
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "confirm-shortcut-reassign",
                            tr(locale, "Reassign"),
                            true,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.confirm_keyboard_reassign(cx))),
                    ),
            )
    }

    pub(super) fn render_shared_keyboard_reset(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        native_settings_row::setting_group(
            "",
            "",
            vec![native_settings_row::setting_button_row(
                "reset-shared-keyboard",
                tr(locale, "Reset Keyboard Shortcuts"),
                tr(locale, "Restore default bindings."),
                tr(locale, "Reset to Default"),
                self.keyboard_reset_ready(),
                cx.listener(|view, _, _, cx| view.reset_keyboard_overrides(cx)),
            )
            .into_any_element()],
        )
        .into_any_element()
    }

    pub(super) fn render_shared_keyboard_search(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        use native_settings_row::{setting_group, setting_note, setting_row};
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
            .filter(|def| def.available())
            .filter_map(|def| {
                let effective = self.keyboard_settings.effective(def, mac);
                let chords = effective
                    .iter()
                    .map(|chord| chord.display(mac))
                    .collect::<Vec<_>>();
                let label = tr(locale, def.label);
                let haystack = format!(
                    "{} {} {} {} {}",
                    def.id, def.group, def.label, label, chords.join(" / ")
                )
                .to_lowercase();
                query
                    .split_whitespace()
                    .all(|word| haystack.contains(word))
                    .then_some((def, label, chords))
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
        let policy = div()
            .flex()
            .gap_1()
            .children([("appFirst", "App First"), ("terminalFirst", "Terminal First")].map(
                |(value, label)| {
                    native_components::action_button(
                        value,
                        tr(locale, label),
                        self.keyboard_settings.terminal_first == (value == "terminalFirst"),
                        false,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.cancel_keyboard_recording();
                        view.change_shared_desktop_setting(
                            TERMINAL_POLICY,
                            serde_json::json!(value),
                            cx,
                        );
                    }))
                },
            ));
        let mut page = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(setting_group(
                tr(locale, "Behavior"),
                tr(locale, "How shortcuts behave while a terminal is focused."),
                vec![setting_row(
                    tr(locale, "When a Terminal Is Focused"),
                    tr(locale, "App first lets Alera capture combinations the shell would otherwise receive. Terminal first defers to the shell."),
                    280.0,
                    policy,
                )
                .into_any_element()],
            ))
            .child(
                div()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(TOOLBAR))
                    .p_2()
                    .child(self.settings_shortcut_search.clone()),
            );
        if !ready {
            page = page.child(setting_note(tr(
                locale,
                "Keyboard settings require a compatible Rust Host",
            )));
        } else if !writable {
            page = page.child(setting_note(tr(
                locale,
                "Keyboard settings unavailable or too large to edit",
            )));
        }
        if self.keyboard_recording.is_none() {
            if let Some(error) = self.keyboard_recording_error.as_ref() {
                page = page.child(setting_note(tr_message(locale, &error)).text_color(rgb(AGENT_BLOCKED)));
            }
        }
        if rows.is_empty() && native.is_empty() {
            page = page.child(setting_note(tr(locale, "No shortcuts match")));
        }
        let mut groups: Vec<(&'static str, Vec<gpui::AnyElement>)> =
            ["Global", "Workspace", "Editor", "Tabs", "Panes"]
                .into_iter()
                .map(|group| (group, Vec::new()))
                .collect();
        for (index, (def, label, chords)) in rows.into_iter().enumerate() {
            let row = self.render_shared_shortcut_row(index, def, label, chords, writable, cx);
            if let Some((_, rows)) = groups.iter_mut().find(|(group, _)| *group == def.group) {
                rows.push(row);
            }
        }
        page = page.children(
            groups
                .into_iter()
                .filter(|(_, rows)| !rows.is_empty())
                .map(|(group, rows)| setting_group(tr(locale, group), "", rows)),
        );
        if !native.is_empty() {
            page = page.child(setting_group(
                tr(locale, "Native-only fixed shortcuts"),
                "",
                native
                    .into_iter()
                    .map(|row| {
                        setting_row(
                            tr(locale, row.action),
                            "",
                            280.0,
                            shortcut_chip(if mac { row.mac } else { row.windows }.to_owned()),
                        )
                        .into_any_element()
                    })
                    .collect(),
            ));
        }
        page.into_any_element()
    }

    fn render_shared_shortcut_row(
        &self,
        index: usize,
        def: &'static ClassicShortcut,
        label: String,
        chords: Vec<String>,
        writable: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use native_ui_icons::{icon_button, UiIcon};
        let locale = self.settings_menu_locale;
        let id = def.id;
        let modified = self.keyboard_settings.modified(id);
        let disabled = self.keyboard_settings.disabled(id);
        let recording = self
            .keyboard_recording
            .as_ref()
            .filter(|recording| recording.id == id);
        let is_recording = recording.is_some();
        let binding = div().flex_1().min_w_0().flex().flex_wrap().justify_end().gap_1();
        let binding = if is_recording {
            binding.child(
                native_settings_row::setting_note(tr(locale, "Press keys… (Esc to cancel)"))
                    .text_color(rgb(alera_gpui_desktop::visual_tokens::ACCENT)),
            )
        } else if disabled {
            binding.child(native_settings_row::setting_note(tr(locale, "Disabled")))
        } else if chords.is_empty() {
            binding.child(native_settings_row::setting_note(tr(locale, "Unassigned")))
        } else {
            binding.children(chords.into_iter().map(shortcut_chip))
        };
        let control = div()
            .w_full()
            .flex()
            .items_center()
            .gap_1()
            .child(binding)
            .when(def.connected, |control| {
                control
                    .child(
                        icon_button(
                            ("record-shortcut", index),
                            if is_recording { UiIcon::Close } else { UiIcon::Keyboard },
                            tr(
                                locale,
                                if is_recording { "Stop Recording" } else { "Change Shortcut" },
                            ),
                            is_recording,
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
                    .when(modified, |control| {
                        control.child(
                            icon_button(
                                ("default-shortcut", index),
                                UiIcon::Reset,
                                tr(locale, "Reset to Default"),
                                false,
                            )
                            .disabled(!writable)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(next) = view.keyboard_settings.with_binding(id, None) {
                                    view.change_keyboard_overrides(next, cx);
                                }
                            })),
                        )
                    })
                    .when(!disabled, |control| {
                        control.child(
                            icon_button(
                                ("disable-shortcut", index),
                                UiIcon::Blocked,
                                tr(locale, "Disable Shortcut"),
                                false,
                            )
                            .disabled(!writable)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(next) =
                                    view.keyboard_settings.with_binding(id, Some(vec![]))
                                {
                                    view.change_keyboard_overrides(next, cx);
                                }
                            })),
                        )
                    })
            });
        let mut row =
            native_settings_row::setting_row(label, tr(locale, def.description), 280.0, control);
        if !def.connected {
            row = row.child(native_settings_row::setting_note(tr(locale, "Classic only")));
        }
        let refused = Some(def.id).filter(|id| *id == TOGGLE_ANYWHERE);
        if let Some(reason) = refused.and_then(|_| self.management_shortcut_refused()) {
            row = row.child(
                native_settings_row::setting_note(tr(locale, reason))
                    .text_color(rgb(AGENT_BLOCKED)),
            );
        }
        if let Some(recording) = recording {
            if let Some(chord) = recording.reassign.as_ref() {
                row = row.child(self.render_reassign_question(id, chord, cx));
            } else if let Some(error) = self.keyboard_recording_error.as_ref() {
                row = row.child(
                    native_settings_row::setting_note(error.clone())
                        .text_color(rgb(AGENT_BLOCKED)),
                );
            }
        }
        row.into_any_element()
    }
}

fn shortcut_chip(label: String) -> gpui::Div {
    div()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(TOOLBAR))
        .text_xs()
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reassigning_moves_the_chord_and_keeps_the_previous_owner_without_it() {
        let settings = SharedKeyboardSettings::default();
        let owner = definition("newTerminalTab").unwrap();
        let chord = settings.effective(owner, false).remove(0);
        assert_eq!(chord_owners(&settings, "closeTab", &chord)[0].id, "newTerminalTab");
        let overrides = reassigned_overrides(&settings, "closeTab", &chord).unwrap();
        let next = SharedKeyboardSettings::from_values(
            serde_json::json!({ (OVERRIDES): overrides, (TERMINAL_POLICY): "appFirst" })
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert!(chord_owners(&next, "closeTab", &chord).is_empty());
        assert_eq!(next.effective(definition("closeTab").unwrap(), false), vec![chord]);
    }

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
            ("toggleManagementAgent", true, [true, true, true, true, false]),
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
