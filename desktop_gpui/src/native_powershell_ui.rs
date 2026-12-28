//! Device-local PowerShell preference. Only future Windows desktop terminal
//! creation uses it; the running PTY and Agent launch path are untouched.
use super::*;

pub(super) struct PowerShellUi {
    input: Entity<QuickOpenInput>,
    draft: Option<Option<String>>,
    busy: bool,
    status: String,
}

impl PowerShellUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            input: cx.new(|cx| QuickOpenInput::with_placeholder("Absolute path to pwsh.exe", cx)),
            draft: None,
            busy: false,
            status: String::new(),
        }
    }
}

impl Workbench {
    fn begin_powershell_setting(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.powershell_ui;
        if state.busy || !cfg!(windows) || self.native_settings_store.is_none() {
            return;
        }
        let expected = self.native_settings.powershell7_executable_path.clone();
        if state.input.update(cx, |input, cx| {
            input.set_query(expected.as_deref().unwrap_or(""), cx)
        }) {
            state.draft = Some(expected);
            state.status =
                "Choose an installed pwsh.exe. Saving changes future desktop terminals only."
                    .into();
            cx.notify();
        }
    }

    fn save_powershell_setting(
        &mut self,
        automatic: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.powershell_ui;
        if state.busy || !cfg!(windows) {
            return;
        }
        let Some(expected) = state.draft.clone() else {
            return;
        };
        let Some(store) = self.native_settings_store.clone() else {
            return;
        };
        if !state
            .input
            .update(cx, |input, cx| input.form_action_ready(window, cx))
        {
            return;
        }
        let raw = state.input.read(cx).query().trim().to_owned();
        let root = self.model.root().to_path_buf();
        state.busy = true;
        state.status = "Validating and saving local shell preference…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let next = if automatic {
                        None
                    } else {
                        let path = alera_core::windows_terminal_shell::checked_pwsh(&raw, &root)?;
                        Some(
                            path.to_str()
                                .ok_or_else(|| {
                                    std::io::Error::other("PowerShell path is not UTF-8")
                                })?
                                .to_owned(),
                        )
                    };
                    store
                        .compare_and_set_powershell7(expected.as_deref(), next.as_deref(), &root)
                        .map(|saved| saved.powershell7_executable_path)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.powershell_ui;
                state.busy = false;
                match result {
                    Ok(saved) => {
                        view.native_settings.powershell7_executable_path = saved;
                        state.draft = None;
                        state.status = "Saved. Applies to new Windows desktop terminals.".into();
                    }
                    Err(error) => state.status = format!("PowerShell setting not saved: {error}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn detect_powershell_setting(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.powershell_ui;
        if state.busy || state.draft.is_none() || !cfg!(windows) {
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        state.busy = true;
        state.status = "Detecting installed PowerShell…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_core::windows_terminal_shell::resolve_windows_terminal_shell(None, &root)
                })
                .await;
            let _ =
                owner.update(cx, |view, cx| {
                    let state = &mut view.powershell_ui;
                    state.busy = false;
                    if view.workspace_generation != generation || state.draft.is_none() {
                        state.status = "Workspace changed; detect again.".into();
                    } else {
                        match result {
                            Ok(launch)
                                if launch
                                    .executable
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .is_some_and(|name| name.eq_ignore_ascii_case("pwsh.exe")) =>
                            {
                                let path = launch.executable.to_string_lossy().into_owned();
                                if state
                                    .input
                                    .update(cx, |input, cx| input.set_query(&path, cx))
                                {
                                    state.status =
                                        "Detected. Review the path and save, or leave automatic."
                                            .into();
                                } else {
                                    state.status =
                                        "Finish input composition, then detect again.".into();
                                }
                            }
                            Ok(_) => state.status =
                                "PowerShell 7 not found; automatic uses Windows PowerShell or cmd."
                                    .into(),
                            Err(error) => state.status = format!("Detection failed: {error}"),
                        }
                    }
                    cx.notify();
                });
        })
        .detach();
    }

    pub(super) fn render_powershell_setting(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = &self.powershell_ui;
        let ready = cfg!(windows) && self.native_settings_store.is_some() && !state.busy;
        let path = self
            .native_settings
            .powershell7_executable_path
            .as_deref()
            .unwrap_or("Automatic detection");
        let locale = self.settings_menu_locale;
        let path = if self.native_settings.powershell7_executable_path.is_some() {
            path.to_owned()
        } else {
            tr(locale, "Automatic detection").to_string()
        };
        let mut panel = native_settings_row::setting_row(
            tr(locale, "PowerShell 7 Executable"),
            tr(locale, "Optional full path to pwsh.exe on Windows. Leave blank to auto-detect standard, Scoop, LocalAppData, and PATH locations."),
            native_settings_row::CONTROL_WIDTH,
            div().min_w_0().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().truncate().text_xs().child(path))
                .child(native_components::graph_review_action("native-pwsh-configure",ready,
                    native_components::compact_action("native-pwsh-configure",tr(locale,"Edit"),ready)
                    .on_click(cx.listener(|view,_,_,cx|view.begin_powershell_setting(cx))))),
        );
        if state.draft.is_some() {
            panel = panel.child(state.input.clone()).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(native_components::graph_review_action(
                        "native-pwsh-detect",
                        ready,
                        native_components::compact_action(
                            "native-pwsh-detect",
                            tr(locale, "Detect"),
                            ready,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            if view
                                .powershell_ui
                                .input
                                .update(cx, |input, cx| input.form_action_ready(window, cx))
                            {
                                view.detect_powershell_setting(cx);
                            }
                        })),
                    ))
                    .child(native_components::graph_review_action(
                        "native-pwsh-save",
                        ready,
                        native_components::compact_action("native-pwsh-save", tr(locale, "Save"), ready)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.save_powershell_setting(false, window, cx)
                            })),
                    ))
                    .child(native_components::graph_review_action(
                        "native-pwsh-auto",
                        ready,
                        native_components::compact_action(
                            "native-pwsh-auto",
                            tr(locale, "Use Automatic"),
                            ready,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.save_powershell_setting(true, window, cx)
                        })),
                    ))
                    .child(native_components::graph_review_action(
                        "native-pwsh-cancel",
                        ready,
                        native_components::compact_action("native-pwsh-cancel", tr(locale, "Cancel"), ready)
                            .on_click(cx.listener(|view, _, _, cx| {
                                if !view.powershell_ui.busy {
                                    view.powershell_ui.draft = None;
                                    cx.notify();
                                }
                            })),
                    )),
            );
        }
        panel
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &state.status)),
            )
            .into_any_element()
    }
}

#[cfg(all(debug_assertions, feature = "workbench-graph-smoke"))]
#[path = "native_powershell_smoke.rs"]
pub(crate) mod smoke;
