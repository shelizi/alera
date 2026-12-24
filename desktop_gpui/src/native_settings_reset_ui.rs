//! "Reset <Section>" in the Settings header. Like Classic it restores the
//! defaults immediately. Shared values go through the same reviewed
//! compare-and-set requests as a normal edit, one after another.
use super::*;
use alera_core::{
    desktop_settings_contract::{
        quick_open_default_excluded_directories_json, DEFAULT_HOST_DETACHED_SHUTDOWN_SECONDS,
        DEFAULT_HOST_EMPTY_SHUTDOWN_SECONDS, DEFAULT_HOST_SCROLLBACK_BYTES,
        DEFAULT_OUTPUT_REFRESH_FPS, DEFAULT_TERMINAL_MEMORY_BUDGET_MB,
    },
    native_ai_assist_contract::{NativeAiAssistEdit, NativeAiAssistOperation},
};
use serde_json::{json, Value};

#[derive(Default)]
pub(super) struct SettingsResetUi {
    busy: bool,
}

pub(super) fn can_reset(section: &str) -> bool {
    matches!(section, "aiAssist" | "aiDictation" | "editor" | "terminal" | "keyboard")
}

/// Classic's default for every shared value on one Settings page.
fn shared_defaults(section: &str) -> Vec<(&'static str, Value)> {
    match section {
        "editor" => vec![
            ("editor.tabSize", json!(4)),
            ("editor.themeName", json!("Alera")),
            ("editor.autosaveEnabled", json!(false)),
            ("editor.autosaveDelaySeconds", json!(1)),
            ("editor.twoRowTabs", json!(false)),
            ("editor.externalEditor", json!("zed")),
            (
                "editor.quickOpenExcludedDirectories",
                quick_open_default_excluded_directories_json(),
            ),
        ],
        "aiDictation" => vec![
            ("aiDictation.enabled", json!(false)),
            ("aiDictation.transcriptionEngine", json!("localWhisper")),
            ("aiDictation.language", Value::Null),
            ("aiDictation.rewriteMode", json!("off")),
            ("aiDictation.timeoutSeconds", json!(60)),
            (alera_core::whisper_models::LOCAL_MODEL_PATH, json!(alera_core::whisper_models::DEFAULT_MODEL)),
        ],
        "terminal" => vec![
            ("terminal.fontFamily", json!("JetBrains Mono")),
            ("terminal.fontSize", json!(13)),
            ("terminal.fontWeight", json!(400)),
            ("terminal.lineHeight", json!(1.3)),
            ("terminal.paddingX", json!(12)),
            ("terminal.paddingY", json!(12)),
            ("terminal.cursorShape", json!("block")),
            ("terminal.cursorBlink", json!(false)),
            ("terminal.cursorOpacity", json!(1)),
            ("terminal.themeName", json!("Alera Dark")),
            ("terminal.backgroundOpacity", json!(1)),
            (
                "terminal.colorOverrides",
                json!({"foreground": null, "background": null, "cursor": null, "selection": null}),
            ),
            ("terminal.wordSeparators", Value::Null),
            ("terminal.loginShell", Value::Null),
            ("terminal.outputRefreshFps", json!(DEFAULT_OUTPUT_REFRESH_FPS)),
            ("terminal.tuiScrollSensitivity", json!(1)),
            ("terminal.clipboardOnSelect", json!(false)),
            ("terminal.showComposerByDefault", json!(false)),
            ("terminal.toolbarCorner", json!("topRight")),
            (
                "terminal.hostEmptyShutdownDelaySeconds",
                json!(DEFAULT_HOST_EMPTY_SHUTDOWN_SECONDS),
            ),
            (
                "terminal.hostDetachedSessionShutdownDelaySeconds",
                json!(DEFAULT_HOST_DETACHED_SHUTDOWN_SECONDS),
            ),
            ("terminal.hostScrollbackBytes", json!(DEFAULT_HOST_SCROLLBACK_BYTES)),
            ("terminal.bufferBudgetMegabytes", json!(DEFAULT_TERMINAL_MEMORY_BUDGET_MB)),
        ],
        _ => Vec::new(),
    }
}

/// 13 and 13.0 are the same setting.
fn same_value(left: &Value, right: &Value) -> bool {
    left == right
        || left
            .as_f64()
            .zip(right.as_f64())
            .is_some_and(|(left, right)| left == right)
}

/// Global options first: an operation may only inherit a supported agent.
pub(super) fn ai_assist_default_edits() -> Vec<NativeAiAssistEdit> {
    let mut edits = vec![
        NativeAiAssistEdit::SetEnabled { enabled: true },
        NativeAiAssistEdit::SetAutoTitles { enabled: true },
        NativeAiAssistEdit::SetAutoReports { enabled: false },
        NativeAiAssistEdit::Generation {
            agent: "codex".into(),
            model: String::new(),
            thinking: String::new(),
            timeout_seconds: 120,
        },
        NativeAiAssistEdit::Commit {
            agent: None,
            model: String::new(),
            thinking: String::new(),
            instructions: String::new(),
        },
    ];
    edits.extend(NativeAiAssistOperation::ALL.into_iter().map(|target| {
        NativeAiAssistEdit::Operation {
            target,
            agent: None,
            model: String::new(),
            thinking: String::new(),
            instructions: String::new(),
        }
    }));
    edits
}

impl Workbench {
    pub(super) fn settings_section_reset_ready(&self, section: &str) -> bool {
        if self.settings_reset.busy || self.settings_section.as_deref() != Some(section) {
            return false;
        }
        match section {
            "aiAssist" => self.ai_assist_settings_idle(),
            "keyboard" => self.keyboard_reset_ready(),
            _ => {
                can_reset(section)
                    && self.settings_native_profile_migrated
                    && self.settings_shared_error.is_none()
                    && !self.settings_shared_busy
                    && self.runtime_bridge.is_some()
            }
        }
    }

    pub(super) fn reset_settings_section(&mut self, section: &str, cx: &mut Context<Self>) {
        if !self.settings_section_reset_ready(section) {
            return;
        }
        match section {
            "aiAssist" => return self.apply_ai_assist_edits(ai_assist_default_edits(), cx),
            "keyboard" => return self.reset_keyboard_overrides(cx),
            "terminal" => self.reset_local_terminal_settings(cx),
            "editor" => self.reset_external_editor_settings(cx),
            "aiDictation" => self.reset_remote_dictation_settings(cx),
            _ => {}
        }
        self.reset_shared_settings(shared_defaults(section), cx);
        cx.notify();
    }

    /// Terminal options that this app keeps on the device. The settings file
    /// allows one writer at a time, so they are saved one after another.
    fn reset_local_terminal_settings(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.native_settings_store.clone() else {
            return;
        };
        let current = self.native_settings.clone();
        let defaults = alera_gpui_desktop::native_settings::NativeSettings::default();
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let saved = (|| -> std::io::Result<()> {
                        if current.terminal_scrollback_lines != defaults.terminal_scrollback_lines {
                            store.compare_and_set_terminal_scrollback_lines(
                                current.terminal_scrollback_lines,
                                defaults.terminal_scrollback_lines,
                            )?;
                        }
                        if !current.terminal_confirm_close_running_processes {
                            store.compare_and_set_terminal_close_confirmation(false, true)?;
                        }
                        if current.terminal_allow_osc52_clipboard {
                            store.compare_and_set_terminal_osc52(true, false)?;
                        }
                        if !current.terminal_show_code_block_copy_button {
                            store.compare_and_set_terminal_code_copy(false, true)?;
                        }
                        if current.keep_runtime_open_on_quit {
                            store.compare_and_set_keep_runtime_open(true, false)?;
                        }
                        if cfg!(windows) && current.powershell7_executable_path.is_some() {
                            store.compare_and_set_powershell7(
                                current.powershell7_executable_path.as_deref(),
                                None,
                                &root,
                            )?;
                        }
                        Ok(())
                    })();
                    (saved, store.read())
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let (saved, settings) = result;
                if let Ok(settings) = settings {
                    // Copy only the values this action owns.
                    let live = &mut view.native_settings;
                    live.terminal_confirm_close_running_processes =
                        settings.terminal_confirm_close_running_processes;
                    live.terminal_allow_osc52_clipboard = settings.terminal_allow_osc52_clipboard;
                    live.terminal_show_code_block_copy_button =
                        settings.terminal_show_code_block_copy_button;
                    live.keep_runtime_open_on_quit = settings.keep_runtime_open_on_quit;
                    live.powershell7_executable_path =
                        settings.powershell7_executable_path.clone();
                    let mut next = view.native_settings.clone();
                    next.terminal_scrollback_lines = settings.terminal_scrollback_lines;
                    view.terminals.invalidate_osc52_except(None);
                    view.install_native_settings(next, cx);
                }
                if let Err(error) = saved {
                    view.show_reset_failure(&error, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_reset_failure(&mut self, error: &std::io::Error, cx: &mut Context<Self>) {
        self.show_toast(
            alera_gpui_desktop::workbench_toast::ToastTone::Error,
            format!(
                "{} {error}",
                tr(self.settings_menu_locale, "Some settings could not be reset."),
            ),
            cx,
        );
    }

    fn reset_shared_settings(
        &mut self,
        defaults: Vec<(&'static str, Value)>,
        cx: &mut Context<Self>,
    ) {
        let changes = defaults
            .into_iter()
            .filter_map(|(path, next)| {
                // A value the running Host does not report is not editable.
                let current = self
                    .settings_extra_values
                    .get(path)
                    .cloned()
                    .or_else(|| self.native_settings.get(path))?;
                (!same_value(&current, &next)).then_some((path, current, next))
            })
            .collect::<Vec<_>>();
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        self.settings_reset.busy = true;
        self.settings_shared_busy = true;
        self.settings_shared_request = self.settings_shared_request.wrapping_add(1);
        let request = self.settings_shared_request;
        cx.spawn(async move |view, cx| {
            let (snapshot, failure) = cx
                .background_spawn(async move {
                    let mut latest = None;
                    for (path, current, next) in changes {
                        match bridge.desktop_settings_compare_and_set(path, &current, &next) {
                            Ok(snapshot) => latest = Some(snapshot),
                            Err(error) => return (latest, Some(error)),
                        }
                    }
                    (latest, None)
                })
                .await;
            view.update(cx, |view, cx| {
                view.settings_reset.busy = false;
                if view.settings_shared_request != request {
                    return;
                }
                view.settings_shared_busy = false;
                let failure = snapshot
                    .and_then(|snapshot| view.install_shared_desktop_snapshot(&snapshot, cx).err())
                    .or(failure);
                if let Some(error) = failure {
                    view.show_reset_failure(&error, cx);
                    // Show what was saved rather than the values expected here.
                    view.refresh_shared_desktop_settings(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::desktop_settings_contract::{
        cli_set_value_allowed, extended_portable, valid_extended_portable,
    };

    #[test]
    fn every_shared_default_is_a_value_the_host_accepts() {
        for section in ["editor", "terminal", "aiDictation"] {
            assert!(can_reset(section));
            for (path, value) in shared_defaults(section) {
                assert!(
                    cli_set_value_allowed(path, &value)
                        || (extended_portable(path) && valid_extended_portable(path, &value)),
                    "{path}"
                );
            }
        }
    }

    #[test]
    fn ai_assist_defaults_cover_every_operation_once() {
        let edits = ai_assist_default_edits();
        assert_eq!(edits.len(), 5 + NativeAiAssistOperation::ALL.len());
    }

    #[test]
    fn whole_and_decimal_spellings_need_no_reset() {
        assert!(same_value(&json!(13), &json!(13.0)));
        assert!(!same_value(&json!(13), &json!(14)));
        assert!(!same_value(&Value::Null, &json!(false)));
    }
}
