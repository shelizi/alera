//! Classic Settings catalog presentation on the GPUI Kit workbench.
//! Only reviewed, Host-backed rows are interactive. Agent Hook toggles use
//! the versioned Native CLI bridge, never direct RuntimeStore access or
//! speculative local writes.
use super::*;
use crate::native_settings_row::*;
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use alera_gpui_desktop::settings_menu_catalog::{
    agent_hook_row_id, matching_font_suggestions, settings_operational_action,
    shared_setting_row_path, PreviewRow, SettingsOperationalAction, SettingsSection,
    APP_LANGUAGE_CHOICES, EDITOR_SYNTAX_THEME_CHOICES, TERMINAL_THEME_CHOICES,
};

#[path = "native_settings_catalog_select_widget.rs"]
mod native_settings_catalog_select_widget;
use native_settings_catalog_select_widget::NativeSettingsSelect;
#[path = "native_settings_catalog_project_preview.rs"]
mod native_settings_catalog_project_preview;
#[path = "native_settings_color_field.rs"]
mod native_settings_color_field;
use native_settings_color_field::SettingColorField;

/// Fail-closed Host state for catalog rows backed by the shared Rust
/// snapshot. Until the first snapshot installs, a row may only report that
/// the Host is still loading or unreachable; never imply a saved value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CatalogHostState {
    /// First snapshot fetch is in flight or has not reported yet.
    Loading,
    /// The last Host contact failed; controls stay disabled until retry.
    Unavailable,
    /// Snapshot installed; real controls may render.
    Ready,
}

/// The preview must use the same Classic colors and weight/italic flags as
/// the actual NativeEditor styled-text renderer.
fn editor_preview_highlight(
    palette: &alera_gpui_desktop::editor_syntax_theme::EditorSyntaxPalette,
    categories: &[&str],
) -> gpui::HighlightStyle {
    let color = palette
        .first_color(categories)
        .unwrap_or(palette.foreground);
    let modifier = palette.first_modifier(categories).unwrap_or_default();
    gpui::HighlightStyle {
        color: Some(rgb(color).into()),
        font_weight: (modifier & 1 != 0).then_some(gpui::FontWeight::BOLD),
        font_style: (modifier & 2 != 0).then_some(gpui::FontStyle::Italic),
        ..Default::default()
    }
}

fn catalog_host_state(migrated: bool, has_error: bool, refreshing: bool) -> CatalogHostState {
    if refreshing {
        CatalogHostState::Loading
    } else if has_error {
        CatalogHostState::Unavailable
    } else if migrated {
        CatalogHostState::Ready
    } else {
        CatalogHostState::Loading
    }
}

/// An unsupported preview must never impersonate an interactive setting.
fn render_unavailable_row(row: &PreviewRow, locale: UiLocale) -> gpui::AnyElement {
    setting_row(
        tr(locale, row.title),
        tr(locale, row.detail),
        CONTROL_WIDTH,
        setting_note(tr(locale, "Not available in GPUI yet")),
    )
    .into_any_element()
}

/// Dictation engines this platform can use, in Classic's order.
fn dictation_engine_choices() -> Vec<(&'static str, &'static str)> {
    let mut choices = vec![
        ("localWhisper", "Local Whisper"),
        ("codexSubscription", "Codex Subscription (Experimental)"),
        ("openAiCompatible", "OpenAI-Compatible API"),
    ];
    if cfg!(target_os = "macos") {
        choices.push(("systemOnDevice", "System On-Device"));
    } else if cfg!(windows) {
        choices.push(("systemRecognition", "System Recognition"));
    }
    choices
}

fn dictation_engine_description(engine: &str) -> &'static str {
    match engine {
        "codexSubscription" => {
            "Use the experimental Codex app-server realtime API with your Codex subscription."
        }
        "openAiCompatible" => {
            "Send recordings to an OpenAI-compatible audio transcription endpoint."
        }
        "systemOnDevice" => {
            "Use the platform recognizer only when it guarantees offline processing."
        }
        "systemRecognition" => "Use the platform speech service, which may process audio online.",
        _ => "Record locally and transcribe with the selected Whisper model.",
    }
}

impl Workbench {
    fn shared_catalog_state(&self) -> CatalogHostState {
        catalog_host_state(
            self.settings_native_profile_migrated,
            self.settings_shared_error.is_some(),
            self.settings_shared_busy,
        )
    }

    /// Saved values are installed and the Host answers. A refresh or save in
    /// progress keeps the rows visible and only disables their controls.
    fn shared_rows_loaded(&self) -> bool {
        self.settings_native_profile_migrated && self.settings_shared_error.is_none()
    }

    fn shared_rows_editable(&self) -> bool {
        self.shared_catalog_state() == CatalogHostState::Ready
    }

    /// Row without a value yet: still loading, or the Host is unreachable.
    fn render_host_state_row(&self, row: &PreviewRow) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let status = if self.settings_shared_error.is_some() {
            tr(locale, "Settings unavailable")
        } else {
            tr(locale, "Loading...")
        };
        setting_row(
            tr(locale, row.title),
            tr(locale, row.detail),
            CONTROL_WIDTH,
            setting_note(status),
        )
        .into_any_element()
    }

    fn render_native_scrollback_setting(
        &self,
        row: &PreviewRow,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        setting_row(
            tr(locale, row.title),
            tr(locale, row.detail),
            CONTROL_WIDTH,
            SettingIntegerField::new(
                "terminal-scrollback-lines",
                self.native_settings.terminal_scrollback_lines,
                (100, 200_000, 100),
                "",
                !self.native_scrollback_busy && self.native_settings_store.is_some(),
                owned_listener(cx, |view, next: u64, _, cx| {
                    view.change_native_scrollback_lines(next, cx);
                }),
            ),
        )
        .when(!self.native_scrollback_status.is_empty(), |panel| {
            panel.child(setting_note(tr_message(
                locale,
                &self.native_scrollback_status,
            )))
        })
        .into_any_element()
    }

    fn render_settings_excluded_directories(
        &self,
        row: &PreviewRow,
        items: &[serde_json::Value],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        const PATH: &str = "editor.quickOpenExcludedDirectories";
        let names = items
            .iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        let locale = self.settings_menu_locale;
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(setting_text(tr(locale, row.title), tr(locale, row.detail)))
            .child(
                div().flex().flex_wrap().gap_2()
                    .children(names.iter().cloned().enumerate().map(|(index, name)| {
                        let next = names.iter()
                            .filter(|item| item.as_str() != name)
                            .cloned().collect::<Vec<_>>();
                        native_components::compact_action(
                            ("quick-open-exclusion-remove", index),
                            format!("{name}  ×"),
                            self.shared_catalog_state() == CatalogHostState::Ready,
                        ).tooltip(format!("{} {name}", tr(locale, "Remove")))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.change_shared_desktop_setting(
                                    PATH, serde_json::json!(next), cx,
                                );
                            }))
                    })),
            )
            .child(
                div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().rounded_md().border_1()
                        .border_color(rgb(BORDER)).bg(rgb(TOOLBAR)).p_2()
                        .child(self.settings_exclusion_input.clone()))
                    .child(native_components::action_button(
                        "quick-open-exclusion-add", tr(self.settings_menu_locale, "Add"), false, false
                    ).on_click(cx.listener(|view, _, _, cx| {
                        let name = view.settings_exclusion_input.read(cx).query().trim().to_owned();
                        if !alera_core::desktop_settings_contract::valid_excluded_directory_name(&name) {
                            view.model.set_status("Use one directory name without slashes, spaces at the ends or control characters");
                            cx.notify();
                            return;
                        }
                        let Some(existing) = view.settings_extra_values.get(PATH)
                            .and_then(serde_json::Value::as_array) else {
                            view.model.set_status("Rust Host Quick Open exclusion list unavailable");
                            cx.notify();
                            return;
                        };
                        let mut next = existing.iter()
                            .filter_map(|value| value.as_str().map(str::to_owned))
                            .collect::<Vec<_>>();
                        if next.iter().any(|entry| entry.eq_ignore_ascii_case(&name)) {
                            view.model.set_status("Directory is already excluded");
                            cx.notify();
                            return;
                        }
                        next.push(name);
                        view.change_shared_desktop_setting(PATH, serde_json::json!(next), cx);
                    })))
                    .child(native_components::action_button(
                        "quick-open-exclusion-reset", tr(self.settings_menu_locale, "Restore Defaults"), false, false,
                    ).on_click(cx.listener(|view, _, _, cx| {
                        view.change_shared_desktop_setting(
                            PATH,
                            alera_core::desktop_settings_contract::quick_open_default_excluded_directories_json(),
                            cx,
                        );
                    }))),
            )
            .into_any_element()
    }

    fn render_settings_readonly_row(
        &self,
        section: &'static str,
        row: &PreviewRow,
    ) -> Option<gpui::AnyElement> {
        // Removing a project or worktree here always shows its impact and
        // asks first, so neither switch can be turned off from this app.
        if section != "application"
            || !matches!(
                row.title,
                "Confirm Project Removal" | "Confirm Workspace Removal"
            )
        {
            return None;
        }
        let locale = self.settings_menu_locale;
        let project = row.title == "Confirm Project Removal";
        let checked = !project
            || !self.shared_rows_loaded()
            || self
                .native_settings
                .get("general.confirmProjectRemoval")
                .and_then(|value| value.as_bool())
                .unwrap_or(true);
        Some(
            setting_switch_row(
                format!("setting-{}", row.title),
                tr(locale, row.title),
                tr(locale, row.detail),
                checked,
                false,
                |_, _, _| {},
            )
            .when(project, |panel| {
                panel.child(setting_note(tr(
                    locale,
                    "Alera Native always shows what will be removed and asks first.",
                )))
            })
            .into_any_element(),
        )
    }

    fn render_shared_switch_row(
        &self,
        row: &PreviewRow,
        path: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        setting_switch_row(
            path,
            tr(locale, row.title),
            tr(locale, row.detail),
            checked,
            self.shared_rows_editable() && !self.report_setting_is_off(path),
            cx.listener(move |view, checked: &bool, _, cx| {
                view.change_native_setting(path, serde_json::json!(*checked), cx);
            }),
        )
        .into_any_element()
    }

    /// Dropdown for a shared text setting with a short fixed choice list.
    fn render_shared_dropdown_row(
        &self,
        row: &PreviewRow,
        detail: &str,
        path: &'static str,
        selected: &str,
        choices: &[(&'static str, &'static str)],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        setting_row(
            tr(locale, row.title),
            tr(locale, detail),
            CONTROL_WIDTH,
            setting_dropdown(
                format!("setting-{path}"),
                selected,
                choices.iter().map(|(value, label)| {
                    (
                        (*value).to_owned(),
                        gpui::SharedString::from(tr(locale, label)),
                    )
                }),
                self.shared_rows_editable(),
                cx.listener(move |view, value: &str, _, cx| {
                    if view.shared_rows_editable() {
                        view.change_shared_desktop_setting(path, serde_json::json!(value), cx);
                    }
                }),
            ),
        )
        .into_any_element()
    }

    fn render_shared_selection_row(
        &self,
        row: &PreviewRow,
        path: &'static str,
        selected: &str,
        row_index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        // Both theme pickers now expose the complete Classic catalog, while
        // preserving arbitrary Host values that older versions may have saved.
        let theme_choices = match path {
            "terminal.themeName" => Some(TERMINAL_THEME_CHOICES),
            "editor.themeName" => Some(EDITOR_SYNTAX_THEME_CHOICES),
            _ => None,
        };
        if let Some(choices) = theme_choices {
            let terminal_palette = (path == "terminal.themeName")
                .then(|| alera_gpui_desktop::terminal_theme::theme_for_name(selected));
            let editor_palette = (path == "editor.themeName")
                .then(|| alera_gpui_desktop::editor_syntax_theme::palette_for_name(selected));
            return div()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(setting_text(tr(locale, row.title), tr(locale, row.detail)))
                .child(NativeSettingsSelect::new(
                    cx.entity().downgrade(),
                    path,
                    tr(locale, row.title),
                    if path == "editor.themeName" {
                        tr(locale, "Search syntax themes")
                    } else {
                        tr(locale, "Search terminal themes")
                    },
                    selected,
                    choices
                        .iter()
                        .map(|choice| (choice.to_string(), gpui::SharedString::from(*choice))),
                    true,
                ))
                .children(terminal_palette.map(|palette| {
                    div()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER))
                        .bg(rgb(palette.background))
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(palette.foreground))
                                .child(format!("{} · {}", tr(locale, "Terminal"), palette.name)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(palette.ansi[2]))
                                .child(tr(locale, "✓ Alera")),
                        )
                        .child(
                            div().flex().gap_1().children(
                                palette
                                    .ansi
                                    .iter()
                                    .copied()
                                    .enumerate()
                                    .map(|(index, color)| {
                                        div()
                                            .id(("native-terminal-theme-color", index))
                                            .flex_1()
                                            .h(px(11.0))
                                            .rounded_sm()
                                            .bg(rgb(color))
                                    }),
                            ),
                        )
                }))
                .children(editor_palette.map(|palette| {
                    let keyword = palette
                        .first_color(&["keyword"])
                        .unwrap_or(palette.foreground);
                    let function = palette
                        .first_color(&["title.function_", "function", "title"])
                        .unwrap_or(palette.foreground);
                    let string = palette
                        .first_color(&["string"])
                        .unwrap_or(palette.foreground);
                    let comment = palette
                        .first_color(&["comment"])
                        .unwrap_or(palette.foreground);
                    div()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER))
                        .bg(rgb(palette.background))
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(palette.foreground))
                                .child(format!("{} · {}", tr(locale, "Editor"), palette.name)),
                        )
                        // The same multi-line example as Classic's
                        // Editor theme preview, using identical token names.
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_sm()
                                .text_color(rgb(palette.foreground))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    gpui::StyledText::new("class ThemePreview {").with_highlights(
                                        [
                                            (0..5, editor_preview_highlight(palette, &["keyword"])),
                                            (
                                                6..18,
                                                editor_preview_highlight(
                                                    palette,
                                                    &["title.class_", "class-title"],
                                                ),
                                            ),
                                        ],
                                    ),
                                )
                                .child(
                                    gpui::StyledText::new("  final name = 'Alera';")
                                        .with_highlights([
                                            (2..7, editor_preview_highlight(palette, &["keyword"])),
                                            (
                                                8..12,
                                                editor_preview_highlight(palette, &["variable"]),
                                            ),
                                            (
                                                15..22,
                                                editor_preview_highlight(palette, &["string"]),
                                            ),
                                        ]),
                                )
                                .child(gpui::StyledText::new("  // Syntax colors").with_highlights(
                                    [(2..18, editor_preview_highlight(palette, &["comment"]))],
                                ))
                                .child("}"),
                        )
                        .child(
                            div().flex().gap_1().children(
                                [keyword, function, string, comment]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, color)| {
                                        div()
                                            .id(("native-editor-theme-color", index))
                                            .flex_1()
                                            .h(px(11.0))
                                            .rounded_sm()
                                            .bg(rgb(color))
                                    }),
                            ),
                        )
                }))
                .into_any_element();
        }

        match path {
            "terminal.toolbarCorner" => {
                return self.render_shared_dropdown_row(
                    row,
                    row.detail,
                    path,
                    selected,
                    &[
                        ("topLeft", "Top Left"),
                        ("topRight", "Top Right"),
                        ("bottomLeft", "Bottom Left"),
                        ("bottomRight", "Bottom Right"),
                    ],
                    cx,
                );
            }
            "editor.externalEditor" => {
                return self.render_shared_dropdown_row(
                    row,
                    row.detail,
                    path,
                    selected,
                    &[("zed", "Zed"), ("vscode", "Visual Studio Code")],
                    cx,
                );
            }
            "aiDictation.transcriptionEngine" => {
                return self.render_shared_dropdown_row(
                    row,
                    dictation_engine_description(selected),
                    path,
                    selected,
                    &dictation_engine_choices(),
                    cx,
                );
            }
            "aiDictation.rewriteMode" => {
                return self.render_shared_dropdown_row(
                    row,
                    row.detail,
                    path,
                    selected,
                    &[
                        ("off", "Off"),
                        ("cleanUp", "Clean Up"),
                        ("summarize", "Summarize"),
                    ],
                    cx,
                );
            }
            "terminal.cursorShape" => {
                const SHAPES: [(&str, &str); 3] = [
                    ("block", "Block"),
                    ("bar", "Bar"),
                    ("underline", "Underline"),
                ];
                let enabled = self.shared_rows_editable();
                return setting_row(
                    tr(locale, row.title),
                    tr(locale, row.detail),
                    CONTROL_WIDTH,
                    gpui_kit::component::button::ButtonGroup::new("native-terminal-cursor-shape")
                        .outline()
                        .children(SHAPES.iter().enumerate().map(|(index, (value, caption))| {
                            Button::new(("native-shared-choice", row_index * 32 + index))
                                .label(tr(locale, caption))
                                .selected(selected == *value)
                                .disabled(!enabled)
                        }))
                        .on_click(cx.listener(move |view, selected: &Vec<usize>, _, cx| {
                            let [index] = selected.as_slice() else {
                                return;
                            };
                            let Some((value, _)) = SHAPES.get(*index) else {
                                return;
                            };
                            if view.shared_rows_editable()
                                && view
                                    .settings_extra_values
                                    .get(path)
                                    .and_then(serde_json::Value::as_str)
                                    != Some(*value)
                            {
                                view.change_shared_desktop_setting(
                                    path,
                                    serde_json::json!(value),
                                    cx,
                                );
                            }
                        })),
                )
                .into_any_element();
            }
            _ => {}
        }
        // Common fonts stay one click away without inventing a fixed font
        // catalog for this device.
        let options: &'static [(&'static str, &'static str)] = if path == "terminal.fontFamily" {
            &[
                ("JetBrains Mono", "JetBrains Mono"),
                ("Cascadia Code", "Cascadia Code"),
                ("Consolas", "Consolas"),
                ("Menlo", "Menlo"),
            ]
        } else {
            &[]
        };
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(setting_text(tr(locale, row.title), tr(locale, row.detail)))
            .children((path == "terminal.fontFamily").then(|| {
                let suggestions = self
                    .settings_terminal_fonts
                    .as_ref()
                    .map(|installed| {
                        matching_font_suggestions(
                            installed,
                            self.settings_font_family_input.read(cx).query(),
                            8,
                        )
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, "Enter a font family name or choose a suggestion.")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .bg(rgb(TOOLBAR))
                                    .p_2()
                                    .child(self.settings_font_family_input.clone()),
                            )
                            .child(
                                native_components::action_button(
                                    "native-terminal-font-family-apply",
                                    tr(locale, "Save"),
                                    false,
                                    false,
                                )
                                .on_click(cx.listener(|view, _, _, cx| {
                                    let font = view
                                        .settings_font_family_input
                                        .read(cx)
                                        .query()
                                        .trim()
                                        .to_owned();
                                    let candidate = serde_json::json!(font);
                                    if !alera_core::desktop_settings_contract::valid_extended_portable(
                                        "terminal.fontFamily",
                                        &candidate,
                                    ) {
                                        view.model.set_status(
                                            "Enter a font family name (maximum 128 bytes, no control characters)",
                                        );
                                        cx.notify();
                                        return;
                                    }
                                    if view
                                        .settings_extra_values
                                        .get("terminal.fontFamily")
                                        .and_then(serde_json::Value::as_str)
                                        == Some(font.as_str())
                                    {
                                        return;
                                    }
                                    view.change_shared_desktop_setting(
                                        "terminal.fontFamily",
                                        candidate,
                                        cx,
                                    );
                                })),
                            )
                            .child(
                                native_components::action_button(
                                    "native-terminal-font-family-revert",
                                    tr(locale, "Reset"),
                                    false,
                                    false,
                                )
                                .on_click(cx.listener(|view, _, _, cx| {
                                    if let Some(font) = view
                                        .settings_extra_values
                                        .get("terminal.fontFamily")
                                        .and_then(serde_json::Value::as_str)
                                        .map(str::to_owned)
                                    {
                                        view.settings_font_family_input
                                            .update(cx, |input, cx| input.set_query(&font, cx));
                                    }
                                })),
                            ),
                    )
                    .children((!suggestions.is_empty()).then(|| {
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .children(suggestions.into_iter().enumerate().map(|(index, name)| {
                                let label = name.clone();
                                native_components::choice_button(
                                    ("installed-terminal-font-suggestion", index), label, false, true,
                                )
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.settings_font_family_input.update(cx, |input, cx| {
                                            input.set_query(&name, cx);
                                        });
                                    }))
                            }))
                    }))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(options.iter().copied().enumerate().map(
                        |(index, (value, caption))| {
                            let active = selected == value;
                            native_components::choice_button(
                                ("native-shared-choice", row_index * 32 + index),
                                tr(locale, caption),
                                active,
                                true,
                            )
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if view
                                        .settings_extra_values
                                        .get(path)
                                        .and_then(serde_json::Value::as_str)
                                        != Some(value)
                                    {
                                        view.change_shared_desktop_setting(
                                            path,
                                            serde_json::json!(value),
                                            cx,
                                        );
                                    }
                                }))
                        },
                    )),
            )
            .into_any_element()
    }
    /// Operational Hook toggles are not portable DesktopSettings scalars:
    /// Classic stores them in Host runtimeSettings with a transaction
    /// revision. They stay inert until a versioned Host snapshot is present.
    fn render_agent_hook_toggle(
        &self,
        row: &PreviewRow,
        agent: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(snapshot) = self.agent_hook_switches.as_ref() else {
            return self.render_host_state_row(row);
        };
        let locale = self.settings_menu_locale;
        let enabled = snapshot.switches.get(agent).copied().unwrap_or(false);
        setting_switch_row(
            format!("agent-hook-{agent}"),
            tr(locale, row.title),
            tr(locale, row.detail),
            enabled,
            !self.agent_hook_write_loading,
            cx.listener(move |view, next: &bool, _, cx| {
                view.change_agent_hook_setting(agent, *next, cx);
            }),
        )
        .into_any_element()
    }

    /// Classic's four color rows. Each accepted value is saved on its own;
    /// a blank field follows the selected theme.
    fn render_terminal_color_overrides(
        &self,
        confirmed: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        const ROWS: [(&str, &str, &str); 4] = [
            (
                "foreground",
                "Foreground Color",
                "Override the terminal text color.",
            ),
            (
                "background",
                "Background Color",
                "Override the terminal background color.",
            ),
            (
                "cursor",
                "Cursor Color",
                "Override the terminal cursor color.",
            ),
            (
                "selection",
                "Selection Color",
                "Override the terminal selection color.",
            ),
        ];
        let locale = self.settings_menu_locale;
        let enabled = self.shared_rows_editable();
        // Placeholders and swatches show the plain theme, not the overrides.
        let mut base = self.settings_extra_values.clone();
        base.insert("terminal.colorOverrides".into(), serde_json::json!({}));
        let theme = alera_gpui_desktop::terminal::terminal_theme_from_shared(&base);
        let fallback = [
            theme.foreground,
            theme.background,
            theme.cursor,
            theme.selection,
        ];
        div()
            .flex()
            .flex_col()
            .children(
                ROWS.into_iter()
                    .enumerate()
                    .map(|(index, (field, title, detail))| {
                        setting_row(
                            tr(locale, title),
                            tr(locale, detail),
                            CONTROL_WIDTH,
                            SettingColorField::new(
                                field,
                                tr(locale, title),
                                confirmed[field].as_str().map(str::to_owned),
                                fallback[index],
                                enabled,
                                owned_listener(cx, move |view, next: Option<String>, _, cx| {
                                    view.change_terminal_color(field, next, cx);
                                }),
                            ),
                        )
                        .when(index > 0, |row| row.border_t_1().border_color(rgb(BORDER)))
                    }),
            )
            .into_any_element()
    }

    fn change_terminal_color(
        &mut self,
        field: &'static str,
        next: Option<String>,
        cx: &mut Context<Self>,
    ) {
        const PATH: &str = "terminal.colorOverrides";
        if self.settings_section.as_deref() != Some("terminal") || !self.shared_rows_editable() {
            return;
        }
        let current = self.settings_extra_values.get(PATH).cloned();
        let Some(mut colors) = current
            .as_ref()
            .and_then(alera_core::desktop_settings_contract::normalize_terminal_color_overrides)
        else {
            return;
        };
        colors[field] = serde_json::json!(next);
        if current.as_ref() != Some(&colors) {
            self.change_shared_desktop_setting(PATH, colors, cx);
        }
    }

    fn render_word_separators_row(
        &self,
        row: &PreviewRow,
        confirmed: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        const PATH: &str = "terminal.wordSeparators";
        let locale = self.settings_menu_locale;
        setting_row(
            tr(locale, row.title),
            tr(locale, row.detail),
            CONTROL_WIDTH,
            SettingTextField::new(
                PATH,
                confirmed.as_str().unwrap_or_default(),
                " ()[]{},\"'`",
                self.shared_rows_editable(),
                owned_listener(cx, |view, text: String, _, cx| {
                    let next = if text.is_empty() {
                        serde_json::Value::Null
                    } else {
                        serde_json::json!(text)
                    };
                    if alera_core::desktop_settings_contract::valid_extended_portable(PATH, &next) {
                        view.change_shared_desktop_setting(PATH, next, cx);
                    }
                }),
            )
            .keep_spaces(),
        )
        .into_any_element()
    }

    fn render_dictation_language_row(
        &self,
        row: &PreviewRow,
        confirmed: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        const PATH: &str = "aiDictation.language";
        let text = self
            .settings_dictation_language_input
            .read(cx)
            .query()
            .trim();
        let candidate = if text.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!(text)
        };
        let stale = self.settings_dictation_language_base.as_ref() != Some(confirmed);
        let valid =
            alera_core::desktop_settings_contract::valid_extended_portable(PATH, &candidate);
        let ready = !stale
            && valid
            && &candidate != confirmed
            && self.shared_catalog_state() == CatalogHostState::Ready;
        let locale = self.settings_menu_locale;
        setting_row(
            tr(locale, row.title),
            tr(locale, row.detail),
            CONTROL_WIDTH,
            div()
                .w_full()
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(TOOLBAR))
                .px_2()
                .child(self.settings_dictation_language_input.clone()),
        )
        .when(stale || &candidate != confirmed, |panel| {
            panel.child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(native_components::graph_review_action(
                        "dictation-language-save",
                        ready,
                        native_components::compact_action(
                            "dictation-language-save",
                            tr(locale, "Save"),
                            ready,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            if view.settings_section.as_deref() != Some("aiDictation")
                                || view.shared_catalog_state() != CatalogHostState::Ready
                                || view.settings_dictation_language_base.as_ref()
                                    != view.settings_extra_values.get(PATH)
                            {
                                return;
                            }
                            if !view
                                .settings_dictation_language_input
                                .update(cx, |input, cx| input.form_action_ready(window, cx))
                            {
                                return;
                            }
                            let draft = view
                                .settings_dictation_language_input
                                .read(cx)
                                .query()
                                .trim();
                            let candidate = if draft.is_empty() {
                                serde_json::Value::Null
                            } else {
                                serde_json::json!(draft)
                            };
                            if alera_core::desktop_settings_contract::valid_extended_portable(
                                PATH, &candidate,
                            ) && view.settings_extra_values.get(PATH) != Some(&candidate)
                            {
                                view.change_shared_desktop_setting(PATH, candidate, cx);
                            }
                        })),
                    ))
                    .child(native_components::graph_review_action(
                        "dictation-language-reset",
                        true,
                        native_components::compact_action(
                            "dictation-language-reset",
                            tr(locale, "Undo"),
                            true,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            if !view
                                .settings_dictation_language_input
                                .update(cx, |input, cx| input.form_action_ready(window, cx))
                            {
                                return;
                            }
                            if let Some(current) = view.settings_extra_values.get(PATH).cloned() {
                                let text = current.as_str().unwrap_or("");
                                if view
                                    .settings_dictation_language_input
                                    .update(cx, |input, cx| input.set_query(text, cx))
                                {
                                    view.settings_dictation_language_base = Some(current);
                                }
                            }
                            cx.notify();
                        })),
                    )),
            )
        })
        .when(stale, |panel| {
            panel.child(setting_note(tr(
                locale,
                "This setting changed elsewhere. Undo your edit before saving.",
            )))
        })
        .when(!valid, |panel| {
            panel.child(setting_note(tr(
                locale,
                "Use a language code or locale such as zh-TW, or leave blank.",
            )))
        })
        .into_any_element()
    }

    fn render_connected_settings_row(
        &self,
        section: &'static str,
        row: &PreviewRow,
        row_index: usize,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if section == "configurationSync" {
            return Some(self.render_configuration_policy(row.title, cx));
        }
        if section == "quotas" && row.title == "History Sharing Mode" {
            return Some(
                div()
                    .p_4()
                    .child(self.render_history_sync_settings(cx))
                    .into_any_element(),
            );
        }
        if section == "quotas" && row.title == "Codex Accounts" {
            return Some(self.render_codex_accounts(cx));
        }
        if section == "agents" && row.title == "MCP connection diagnostics" {
            return Some(self.render_mcp_diagnostics_row(row, cx));
        }
        if section == "application" && row.title == "Send Crash Reports" {
            return Some(self.render_crash_report_policy(cx));
        }
        if section == "account" && row.title == "Devices" {
            return Some(self.render_account_devices(cx));
        }
        if matches!(section, "account" | "mobileDevices")
            && settings_operational_action(section, row.title)
                != Some(SettingsOperationalAction::ManagePrivateCloud)
        {
            return Some(self.render_account_mobile_row(row.title, cx));
        }
        if section == "peerAccess" {
            return Some(self.render_peer_access_row(row.title, cx));
        }
        if section == "externalAgents" {
            return Some(self.render_external_agents_page(cx));
        }
        if section == "aiAssist"
            && matches!(
                row.title,
                "Generation"
                    | "Commit Messages"
                    | "Merge Conflicts"
                    | "Pull Request Details"
                    | "Reading Diffs"
                    | "Workspace Identity"
                    | "Agent Titles"
                    | "Agent Work Reports"
                    | "Speech Messages"
                    | "Editor Assistant"
            )
        {
            return Some(self.render_ai_assist_settings_row(row.title, cx));
        }
        if section == "application" && row.title == "App Language" {
            return Some(self.render_settings_language_row(row, cx));
        }
        if section == "application"
            && matches!(
                row.title,
                "Show Pull Request Status" | "Notify When Checks Fail"
            )
        {
            return Some(
                self.render_pull_request_setting(row.title == "Notify When Checks Fail", cx),
            );
        }
        if section == "application" && row.title == "Log Level" {
            return Some(self.render_diagnostics_log_level(cx));
        }
        if section == "application" && row.title == "Keep Runtime Open When App Quits" {
            return Some(self.render_runtime_quit_setting(cx));
        }
        if section == "application" && row.title == "Keep Computer Awake" {
            return Some(self.render_keep_alive_setting(cx));
        }
        if section == "application" && row.title == "Workspace Directory" {
            return Some(self.render_workspace_directory(cx));
        }
        if section == "terminal" && row.title == "Confirm Before Closing Busy Terminals" {
            let locale = self.settings_menu_locale;
            return Some(
                setting_switch_row(
                    "native-terminal-close-confirmation",
                    tr(locale, row.title),
                    tr(locale, row.detail),
                    self.native_settings
                        .terminal_confirm_close_running_processes,
                    !self.native_close_confirmation_busy && self.native_settings_store.is_some(),
                    cx.listener(|view, checked: &bool, _, cx| {
                        view.change_native_terminal_close_confirmation(*checked, cx)
                    }),
                )
                .when(!self.native_close_confirmation_status.is_empty(), |panel| {
                    panel.child(setting_note(tr_message(
                        locale,
                        &self.native_close_confirmation_status,
                    )))
                })
                .into_any_element(),
            );
        }
        if section == "terminal" && row.title == "Allow OSC 52 Clipboard Writes" {
            let locale = self.settings_menu_locale;
            return Some(
                setting_switch_row(
                    "native-terminal-osc52",
                    tr(locale, row.title),
                    tr(locale, row.detail),
                    self.native_settings.terminal_allow_osc52_clipboard,
                    !self.native_osc52_busy && self.native_settings_store.is_some(),
                    cx.listener(|view, checked: &bool, _, cx| {
                        view.change_native_osc52(*checked, cx)
                    }),
                )
                .when(!self.native_osc52_status.is_empty(), |panel| {
                    panel.child(setting_note(tr_message(locale, &self.native_osc52_status)))
                })
                .into_any_element(),
            );
        }
        if section == "terminal" && row.title == "Show Code Block Copy Button" {
            let locale = self.settings_menu_locale;
            return Some(
                setting_switch_row(
                    "native-terminal-code-copy",
                    tr(locale, row.title),
                    tr(locale, row.detail),
                    self.native_settings.terminal_show_code_block_copy_button,
                    !self.native_code_copy_busy && self.native_settings_store.is_some(),
                    cx.listener(|view, checked: &bool, _, cx| {
                        view.change_native_code_copy(*checked, cx)
                    }),
                )
                .when(!self.native_code_copy_status.is_empty(), |panel| {
                    panel.child(setting_note(tr_message(
                        locale,
                        &self.native_code_copy_status,
                    )))
                })
                .into_any_element(),
            );
        }
        if section == "terminal" && row.title == "PowerShell 7 Executable" {
            return Some(self.render_powershell_setting(cx));
        }
        if section == "editor"
            && matches!(
                row.title,
                "Default Code Open Target"
                    | "Custom Executable"
                    | "Open Workspaces in New Window"
                    | "Auto-open New Workspaces Externally"
            )
        {
            return Some(self.render_external_editor_local_row(row.title, cx));
        }
        match settings_operational_action(section, row.title) {
            Some(SettingsOperationalAction::ManagePrivateCloud) => {
                return Some(self.render_private_cloud_settings(cx));
            }
            Some(SettingsOperationalAction::StarAlera) => {
                return Some(self.render_github_star(cx));
            }
            Some(SettingsOperationalAction::InstallAleraSkills) => {
                return Some(self.render_native_skill_install(row.title, cx));
            }
            Some(SettingsOperationalAction::ManageQuotaSettings) => {
                return Some(if row.title == "Credential Environment" {
                    self.render_quota_environment(cx)
                } else {
                    self.render_claude_quotas(cx)
                });
            }
            Some(SettingsOperationalAction::ManageExternalAgents) => {
                return Some(self.render_external_agents_page(cx));
            }
            Some(SettingsOperationalAction::ManageRemoteHosts) => {
                return Some(self.render_remote_hosts(cx));
            }
            Some(
                SettingsOperationalAction::ReadLocalAccount
                | SettingsOperationalAction::ManageLocalMobile,
            ) => {
                return Some(self.render_account_mobile_row(row.title, cx));
            }
            Some(SettingsOperationalAction::ManageAccountDevices) => {
                return Some(self.render_account_devices(cx));
            }
            Some(SettingsOperationalAction::ManagePeerAccess) => {
                return Some(self.render_peer_access_row(row.title, cx));
            }
            Some(SettingsOperationalAction::SweepIdleWorkspaces) => {
                return Some(self.render_archive_sweep_setting(cx));
            }
            Some(SettingsOperationalAction::CheckNativeUpdates) => {
                return Some(self.render_native_updates(cx));
            }
            Some(SettingsOperationalAction::OpenLogsFolder) => {
                return Some(self.render_diagnostics_action(false, cx));
            }
            Some(SettingsOperationalAction::ExportDiagnostics) => {
                return Some(self.render_diagnostics_action(true, cx));
            }
            Some(SettingsOperationalAction::ConfigureAgentRuntime) => {
                let locale = self.settings_menu_locale;
                let (title, detail) = (tr(locale, row.title), tr(locale, row.detail));
                return Some(match row.title {
                    "Alera CLI Command" => self.render_cli_command_setting(&title, &detail, cx),
                    "Git Bash Executable" => self.render_git_bash_setting(&title, &detail, cx),
                    "Agent Executables" => self.render_agent_executables_setting(cx),
                    _ => self.render_agent_keep_awake_setting(&title, &detail, cx),
                });
            }
            Some(SettingsOperationalAction::ViewHostProjectSettings) => {
                return Some(self.render_host_project_settings(cx));
            }
            Some(SettingsOperationalAction::OpenQuotaOverview) => {
                return Some(self.render_quota_providers(cx));
            }
            Some(SettingsOperationalAction::SearchNativeKeyboardShortcuts) => {
                return Some(self.render_shared_keyboard_search(cx));
            }
            Some(SettingsOperationalAction::ResetNativeKeyboardShortcuts) => {
                return Some(self.render_shared_keyboard_reset(cx));
            }
            Some(SettingsOperationalAction::RefreshHostAgentProfiles) => {
                return Some(self.render_agent_profiles_page(cx));
            }
            Some(SettingsOperationalAction::CheckExternalEditor) => {
                return Some(self.render_external_editor_local_row(row.title, cx));
            }
            Some(SettingsOperationalAction::ManageLanguageServers) => {
                return Some(self.render_language_server_settings(cx));
            }
            Some(SettingsOperationalAction::ManageTextActions) => {
                return Some(self.render_text_actions_page(cx));
            }
            Some(SettingsOperationalAction::ManageWhisperModels) => {
                return Some(self.render_whisper_models(cx));
            }
            Some(SettingsOperationalAction::ConfigureRemoteDictation) => {
                return Some(self.render_remote_dictation_settings(cx));
            }
            Some(SettingsOperationalAction::TestAiDictation) => {
                return Some(self.render_dictation_test_settings(cx));
            }
            Some(SettingsOperationalAction::ReloadShellEnvironment) => {
                let locale = self.settings_menu_locale;
                return Some(
                    setting_button_row(
                        "reload-shell-environment",
                        tr(locale, row.title),
                        tr(locale, row.detail),
                        tr(locale, "Reload"),
                        !cfg!(windows)
                            && !self.shell_environment_reload_busy
                            && self.runtime_bridge.is_some(),
                        cx.listener(|view, _, _, cx| view.reload_host_shell_environment(cx)),
                    )
                    .when(cfg!(windows), |panel| {
                        panel.child(setting_note(tr(
                            locale,
                            "Windows terminals already receive the current environment.",
                        )))
                    })
                    .when(!self.shell_environment_reload_status.is_empty(), |panel| {
                        panel.child(setting_note(tr_message(
                            locale,
                            &self.shell_environment_reload_status,
                        )))
                    })
                    .into_any_element(),
                );
            }
            Some(SettingsOperationalAction::ConfigureNativeScrollback) => {
                return Some(self.render_native_scrollback_setting(row, cx));
            }
            Some(SettingsOperationalAction::ConfigureNativeTerminalEngine) => {
                return Some(self.render_terminal_engine_setting(cx));
            }
            None => {}
        }
        if let Some(agent) = agent_hook_row_id(section, row.title) {
            return Some(self.render_agent_hook_toggle(row, agent, cx));
        }
        let path = shared_setting_row_path(section, row.title)?;
        if !self.shared_rows_loaded() {
            return Some(self.render_host_state_row(row));
        }
        let value = self
            .native_settings
            .get(path)
            .or_else(|| self.settings_extra_values.get(path).cloned())?;
        if path == "terminal.loginShell" {
            // An unset preference follows the platform, as in Classic.
            let checked = value.as_bool().unwrap_or(cfg!(target_os = "macos"));
            return Some(self.render_shared_switch_row(row, path, checked, cx));
        }
        if path == "terminal.colorOverrides" {
            return Some(self.render_terminal_color_overrides(&value, cx));
        }
        if path == "terminal.wordSeparators" {
            return Some(self.render_word_separators_row(row, &value, cx));
        }
        if path == "aiDictation.language" {
            return Some(self.render_dictation_language_row(row, &value, cx));
        }
        if path == "editor.quickOpenExcludedDirectories" {
            return value
                .as_array()
                .map(|items| self.render_settings_excluded_directories(row, items, cx));
        }
        if let Some(checked) = value.as_bool() {
            return Some(self.render_shared_switch_row(row, path, checked, cx));
        }
        let numeric = match path {
            "general.autoGitFetchIntervalMinutes" => Some((1.0, 1.0, 60.0)),
            "terminal.fontSize" => Some((1.0, 8.0, 32.0)),
            "terminal.hostScrollbackBytes" => Some((1.0, 1.0, 256.0)),
            "terminal.outputRefreshFps" => Some((5.0, 5.0, 120.0)),
            "terminal.bufferBudgetMegabytes" => Some((64.0, 0.0, 4096.0)),
            "terminal.hostEmptyShutdownDelaySeconds" => Some((5.0, 5.0, 3600.0)),
            "terminal.hostDetachedSessionShutdownDelaySeconds" => Some((60.0, 5.0, 86400.0)),
            "terminal.fontWeight" => Some((100.0, 100.0, 900.0)),
            "terminal.cursorOpacity" => Some((0.05, 0.0, 1.0)),
            "terminal.paddingX" | "terminal.paddingY" => Some((1.0, 0.0, 64.0)),
            "terminal.lineHeight" => Some((0.1, 0.8, 2.4)),
            "terminal.backgroundOpacity" => Some((0.05, 0.0, 1.0)),
            "terminal.tuiScrollSensitivity" => Some((1.0, 1.0, 10.0)),
            "editor.tabSize" => Some((1.0, 1.0, 8.0)),
            "editor.autosaveDelaySeconds" => Some((1.0, 1.0, 60.0)),
            "aiDictation.timeoutSeconds" => Some((5.0, 5.0, 300.0)),
            "agents.leadWakeMergeMinutes" => Some((1.0, 0.0, 60.0)),
            "agents.reportMergeCount" => Some((1.0, 1.0, 20.0)),
            _ => None,
        };
        if let Some((step, min, max)) = numeric {
            return value.as_f64().map(|number| {
                self.native_settings_number_row(
                    row.title, row.detail, path, number, step, min, max, cx,
                )
            });
        }
        value
            .as_str()
            .map(|selected| self.render_shared_selection_row(row, path, selected, row_index, cx))
    }

    /// All Classic Settings categories remain visible. Rows backed by the
    /// reviewed Rust Core contract get real controls; all others are explicit
    /// unavailable labels rather than fake toggles or buttons.
    pub(super) fn render_settings_catalog_preview(
        &self,
        selected: &'static SettingsSection,
        locale: UiLocale,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        // Each group is one direct child of the scrolling list, so a jump chip
        // and the search can address it by its index.
        let mut groups: Vec<gpui::AnyElement> = selected
            .groups
            .iter()
            .enumerate()
            .map(|(group_idx, group)| {
                let rows = group
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(row_idx, row)| {
                        self.render_connected_settings_row(
                            selected.id,
                            row,
                            group_idx * 100 + row_idx,
                            cx,
                        )
                        .or_else(|| self.render_settings_readonly_row(selected.id, row))
                        .unwrap_or_else(|| render_unavailable_row(row, locale))
                    })
                    .collect::<Vec<_>>();
                let content = if matches!(selected.id, "keyboard" | "externalAgents") {
                    // These pages draw their own panels.
                    div().flex().flex_col().gap_4().children(rows)
                } else {
                    let description = if group.description.is_empty() {
                        String::new()
                    } else {
                        tr(locale, group.description).to_string()
                    };
                    let title = if group.title.is_empty() {
                        String::new()
                    } else {
                        tr(locale, group.title).to_string()
                    };
                    setting_group(title, description, rows)
                };
                div()
                    .id(("native-settings-catalog-group", group_idx))
                    .flex_shrink_0()
                    .child(content)
                    .into_any_element()
            })
            .collect();
        // A waiting pairing request expires, so its group comes first.
        let pairing = selected
            .groups
            .iter()
            .position(|group| group.title == "Pairing Requests");
        if let Some(index) = pairing {
            let position = self.catalog_group_position(selected.id, index);
            let group = groups.remove(index);
            groups.insert(position, group);
        }
        groups
    }

    /// Last MCP connection state reported by the Host, with a manual refresh.
    fn render_mcp_diagnostics_row(
        &self,
        row: &PreviewRow,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut panel = setting_button_row(
            "mcp-diagnostics-refresh",
            tr(locale, row.title),
            tr(locale, row.detail),
            tr(locale, "Refresh"),
            !self.settings_shared_busy && self.runtime_bridge.is_some(),
            cx.listener(|view, _, _, cx| view.refresh_shared_desktop_settings(cx)),
        );
        let Some(diagnostics) = self.settings_extra_values.get("builtinMcpDiagnostics") else {
            return panel
                .child(setting_note(tr(locale, "MCP diagnostics unavailable")))
                .into_any_element();
        };
        panel = panel.child(setting_note(format!(
            "{} · {} {}",
            tr(locale, "Last Host snapshot"),
            diagnostics["sessionCount"].as_u64().unwrap_or(0),
            tr(locale, "Agent sessions"),
        )));
        for session in diagnostics["sessions"].as_array().into_iter().flatten() {
            let short: String = session["handle"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(12)
                .collect();
            panel = panel.child(div().text_xs().child(format!(
                "{} · {short} · {}",
                session["provider"].as_str().unwrap_or(&tr(locale, "Agent")),
                session["status"].as_str().unwrap_or("unknown"),
            )));
        }
        if let Some(tools) = diagnostics["tools"].as_array() {
            panel = panel
                .child(setting_note(tr_message(
                    locale,
                    &format!(
                        "alera-workbench · {} {}",
                        tools.len(),
                        tr(locale, "Available MCP tools"),
                    ),
                )))
                .child(
                    div().text_xs().font_family("JetBrains Mono").child(
                        tools
                            .iter()
                            .filter_map(|tool| tool.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                );
        }
        panel.into_any_element()
    }

    /// Classic keeps the App Language control inside Application > Language.
    /// Keep the option labels in their own language and write via Host CAS.
    fn render_settings_language_row(
        &self,
        row: &PreviewRow,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !self.shared_rows_loaded() {
            return self.render_host_state_row(row);
        }
        let locale = self.settings_menu_locale;
        setting_row(
            tr(locale, row.title),
            tr(locale, row.detail),
            CONTROL_WIDTH,
            setting_dropdown(
                "native-settings-locale-select",
                self.settings_menu_language.as_str(),
                APP_LANGUAGE_CHOICES.into_iter().map(|(preference, label)| {
                    let label = if preference == "system" {
                        tr(locale, label)
                    } else {
                        label.into()
                    };
                    (preference.to_owned(), gpui::SharedString::from(label))
                }),
                self.shared_rows_editable(),
                cx.listener(|view, preference: &str, _, cx| {
                    if view.shared_rows_editable() {
                        view.change_shared_desktop_setting(
                            "general.language",
                            serde_json::json!(preference),
                            cx,
                        );
                    }
                }),
            ),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        catalog_host_state, dictation_engine_choices, dictation_engine_description,
        CatalogHostState,
    };

    #[test]
    fn dictation_offers_only_engines_this_platform_supports() {
        let engines = dictation_engine_choices();
        assert_eq!(engines[0].0, "localWhisper");
        assert_eq!(
            engines.iter().any(|(id, _)| *id == "systemOnDevice"),
            cfg!(target_os = "macos")
        );
        assert_eq!(
            engines.iter().any(|(id, _)| *id == "systemRecognition"),
            cfg!(windows)
        );
        assert!(engines.iter().all(|(id, _)| {
            alera_core::desktop_settings_contract::valid_extended_portable(
                "aiDictation.transcriptionEngine",
                &serde_json::json!(id),
            ) && !dictation_engine_description(id).is_empty()
        }));
    }

    #[test]
    fn installed_snapshot_is_not_writable_when_runtime_host_disconnects() {
        assert_eq!(
            catalog_host_state(true, false, false),
            CatalogHostState::Ready
        );
        assert_eq!(
            catalog_host_state(true, true, false),
            CatalogHostState::Unavailable
        );
        assert_eq!(
            catalog_host_state(true, true, true),
            CatalogHostState::Loading
        );
    }

    #[test]
    fn missing_snapshot_reports_loading_until_the_host_reports_failure() {
        assert_eq!(
            catalog_host_state(false, false, false),
            CatalogHostState::Loading
        );
        assert_eq!(
            catalog_host_state(false, true, false),
            CatalogHostState::Unavailable
        );
        assert_eq!(
            catalog_host_state(false, true, true),
            CatalogHostState::Loading
        );
    }
}
