//! The independent Native settings view uses the same on-disk owner as
//! Host-authorized MCP commands. A visible screen must precede open_settings
//! success, and every local change is a durable compare-and-set.
use super::*;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::settings_menu_catalog::{
    first_matching_group_index_localized, has_connected_native_controls,
    matching_row_count_localized, matching_sections_localized, section as catalog_section,
    SettingsNavGroup, SettingsSection,
};
use alera_gpui_desktop::visual_tokens::ACCENT;
use alera_gpui_desktop::workbench_toast::ToastTone;
use gpui_kit::component::input::{InputEvent, InputState};

#[path = "native_settings_modal_shell.rs"]
mod native_settings_modal_shell;
use native_settings_modal_shell::NativeSettingsShellSelection;
#[path = "native_settings_scrolling.rs"]
pub(crate) mod native_settings_scrolling;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_settings_scroll_smoke.rs"]
pub(crate) mod scroll_smoke;

#[path = "native_settings_numeric_widget.rs"]
mod native_settings_numeric_widget;

impl Workbench {
    /// Native's Alacritty history ring is separate from the Host's byte
    /// retention. Save the actual local cap under CAS, then apply it live to
    /// existing primary/secondary terminal buffers. No Host MCP permission is
    /// widened and no session or PTY is restarted.
    pub(super) fn change_native_scrollback_lines(&mut self, next: u64, cx: &mut Context<Self>) {
        if self.native_scrollback_busy {
            return;
        }
        if !alera_gpui_desktop::native_settings::valid_terminal_scrollback_lines(next) {
            self.native_scrollback_status = "Choose between 100 and 200,000 lines.".into();
            cx.notify();
            return;
        }
        let expected = self.native_settings.terminal_scrollback_lines;
        if next == expected {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            self.native_scrollback_status = "Settings are unavailable.".into();
            cx.notify();
            return;
        };
        self.native_scrollback_busy = true;
        self.native_scrollback_status = String::new();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    store.compare_and_set_terminal_scrollback_lines(expected, next)
                })
                .await;
            view.update(cx, |view, cx| {
                view.native_scrollback_busy = false;
                match result {
                    Ok(settings) => {
                        view.install_native_settings(settings, cx);
                        view.native_scrollback_status = String::new();
                    }
                    Err(error) => {
                        view.native_scrollback_status =
                            format!("Scrollback save refused: {error}; reopen Settings to retry");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn reload_host_shell_environment(&mut self, cx: &mut Context<Self>) {
        if self.settings_section.as_deref() != Some("terminal")
            || self.shell_environment_reload_busy
            || cfg!(windows)
        {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.shell_environment_reload_status = "Runtime Host unavailable".into();
            cx.notify();
            return;
        };
        self.shell_environment_reload_busy = true;
        self.shell_environment_reload_status = "Reloading Host login shell environment…".into();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.reload_shell_environment()}).await;
            let _=owner.update(cx,|view,cx|{
                view.shell_environment_reload_busy=false;
                view.shell_environment_reload_status=match result{
                    Ok(value) if value["supported"]==true=>format!("Host reload finished: {} PATH entries, {} variables. Failed probes retain previous values.",value["pathEntryCount"],value["variableCount"]),
                    Ok(_)=>"Login shell reload is not supported on this platform".into(),
                    Err(_)=>"Host reload not confirmed; retry from Settings".into(),
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn change_native_terminal_close_confirmation(
        &mut self,
        next: bool,
        cx: &mut Context<Self>,
    ) {
        if self.native_close_confirmation_busy {
            return;
        }
        let expected = self
            .native_settings
            .terminal_confirm_close_running_processes;
        if next == expected {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            self.native_close_confirmation_status = "Settings are unavailable.".into();
            cx.notify();
            return;
        };
        self.native_close_confirmation_busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    store.compare_and_set_terminal_close_confirmation(expected, next)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.native_close_confirmation_busy = false;
                match result {
                    Ok(()) => {
                        view.native_settings
                            .terminal_confirm_close_running_processes = next;
                        view.native_close_confirmation_status.clear();
                    }
                    Err(error) => {
                        view.native_close_confirmation_status =
                            format!("Save refused: {error}; reopen Settings to retry")
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn change_native_osc52(&mut self, next: bool, cx: &mut Context<Self>) {
        if self.settings_section.as_deref() != Some("terminal") || self.native_osc52_busy {
            return;
        }
        let expected = self.native_settings.terminal_allow_osc52_clipboard;
        if next == expected {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            return;
        };
        self.native_osc52_busy = true;
        // Do not allow a partial sequence to survive either consent change.
        self.terminals.invalidate_osc52_except(None);
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(
                    async move { store.compare_and_set_terminal_osc52(expected, next) },
                )
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.native_osc52_busy = false;
                match result {
                    Ok(()) => {
                        view.native_settings.terminal_allow_osc52_clipboard = next;
                        view.native_osc52_status.clear();
                    }
                    Err(error) => {
                        // Fail closed even if a conflicting window enabled it.
                        view.native_settings.terminal_allow_osc52_clipboard = false;
                        view.native_osc52_status = format!(
                            "Disabled for this window: {error}. Reopen Settings to review."
                        );
                    }
                }
                view.terminals.invalidate_osc52_except(None);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn change_native_code_copy(&mut self, next: bool, cx: &mut Context<Self>) {
        if self.native_code_copy_busy {
            return;
        }
        let expected = self.native_settings.terminal_show_code_block_copy_button;
        if next == expected {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            self.native_code_copy_status = "Settings are unavailable.".into();
            cx.notify();
            return;
        };
        self.native_code_copy_busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    store.compare_and_set_terminal_code_copy(expected, next)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.native_code_copy_busy = false;
                match result {
                    Ok(()) => {
                        view.native_settings.terminal_show_code_block_copy_button = next;
                        view.native_code_copy_status.clear();
                    }
                    Err(error) => {
                        view.native_code_copy_status =
                            format!("Save refused: {error}; reopen Settings to retry")
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_kit_native_settings_dialog(
        owner: gpui::WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                if let Some(entity) = owner.upgrade() {
                    let focus = entity.read(cx).settings_modal_focus.clone();
                    window.focus(&focus, cx);
                }
            }
            let viewport = window.viewport_size();
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_default();
            let metrics = NativeModalSize::Settings
                .resolve(f32::from(viewport.width), f32::from(viewport.height));
            // Dialog.child() wraps all children in a Kit-owned scrollbar.
            // Use Dialog.content() instead: Settings owns two independently
            // scrolling regions, so the shell must not intercept wheel input.
            let for_content = owner.clone();
            let for_cancel = owner.clone();
            dialog
                .title(tr(locale, "Settings"))
                .w(px(metrics.width))
                .centered()
                .close_button(false)
                .overlay_closable(true)
                .on_cancel(move |_, _, cx| {
                    let _ = for_cancel.update(cx, |view, cx| {
                        view.cancel_keyboard_recording();
                        view.leave_dictation_settings(cx);
                        view.leave_mobile_pairing_settings();
                        view.stop_mobile_devices_watch();
                        view.leave_configuration_review();
                        view.settings_section = None;
                        view.settings_kit_dialog_open = false;
                        cx.notify();
                    });
                    true
                })
                .on_ok(|_, _, _| false)
                .content(move |container, window, cx| {
                    let viewport = window.viewport_size();
                    let body = for_content
                        .upgrade()
                        .and_then(|entity| {
                            entity.update(cx, |view, cx| {
                                view.render_native_settings_panel(
                                    f32::from(viewport.width),
                                    f32::from(viewport.height),
                                    cx,
                                )
                            })
                        })
                        .unwrap_or_else(|| div().into_any_element());
                    container.child(body)
                })
        });
    }

    /// Whether the open project editor differs from the loaded settings.
    /// Values that cannot be saved yet count as changes.
    pub(super) fn project_settings_changed(&self, cx: &App) -> bool {
        self.project_settings_editing
            && self.project_settings_config.as_ref().is_some_and(|saved| {
                self.project_settings_draft(saved, cx)
                    .map_or(true, |draft| {
                        !alera_gpui_desktop::project_settings_preview::host_config_matches(
                            saved, &draft,
                        )
                    })
            })
    }

    fn project_settings_draft(
        &self,
        saved: &serde_json::Value,
        cx: &App,
    ) -> Result<serde_json::Value, &'static str> {
        let copy = self
            .project_settings_copy_inputs
            .iter()
            .map(
                |row| alera_gpui_desktop::project_settings_preview::ProjectCopyRuleDraft {
                    from: row.from.read(cx).query().to_owned(),
                    to: row.to.read(cx).query().to_owned(),
                    overwrite: row.overwrite,
                },
            )
            .collect::<Vec<_>>();
        let setup = self
            .project_settings_setup_inputs
            .iter()
            .map(|input| input.read(cx).query().to_owned())
            .collect::<Vec<_>>();
        alera_gpui_desktop::project_settings_preview::updated_project_config_with_dispatch(
            saved,
            self.project_settings_draft_provider.as_deref(),
            self.project_settings_prompt_input.read(cx).query(),
            self.project_settings_dispatch_input.read(cx).query(),
            &copy,
            &setup,
        )
    }

    pub(super) fn discard_project_settings_draft(&mut self, cx: &mut Context<Self>) {
        self.project_settings_editing = false;
        self.project_settings_draft_provider = None;
        self.project_settings_prompt_input
            .update(cx, |input, cx| input.clear(cx));
        self.project_settings_dispatch_input
            .update(cx, |input, cx| input.clear(cx));
        self.project_settings_copy_inputs.clear();
        self.project_settings_setup_inputs.clear();
        self.project_settings_save_status.clear();
    }

    /// S10 changes the Project Settings target, not the active Workspace.
    /// A changed draft must be saved or discarded before switching.
    /// Incrementing the load request rejects late responses for the old target.
    pub(super) fn select_host_project_settings_project(
        &mut self,
        project_id: &str,
        cx: &mut Context<Self>,
    ) {
        if self.project_settings_save_busy || self.project_settings_changed(cx) {
            return;
        }
        let registered = self.runtime_catalog.as_ref().is_some_and(|catalog| {
            catalog
                .projects
                .iter()
                .any(|project| project.id == project_id)
        });
        if !registered {
            self.project_settings_error =
                Some("This project is no longer registered. Refresh the projects.".into());
            cx.notify();
            return;
        }
        if self.project_settings_selected_project_id.as_deref() == Some(project_id)
            && (self.project_settings_loading
                || self.project_settings_project_id.as_deref() == Some(project_id))
        {
            return;
        }
        self.project_settings_selected_project_id = Some(project_id.to_owned());
        self.project_settings_request = self.project_settings_request.wrapping_add(1);
        self.project_settings_mutation_request =
            self.project_settings_mutation_request.wrapping_add(1);
        self.project_settings_loading = false;
        self.project_settings_project_id = None;
        self.project_settings_config = None;
        self.project_settings_source = None;
        self.project_settings_repo_error = false;
        self.project_settings_error = None;
        self.project_settings_save_status.clear();
        self.project_settings_draft_provider = None;
        self.project_settings_copy_inputs.clear();
        self.project_settings_setup_inputs.clear();
        self.project_settings_prompt_input
            .update(cx, |input, cx| input.clear(cx));
        self.project_settings_dispatch_input
            .update(cx, |input, cx| input.clear(cx));
        self.refresh_host_project_settings(cx);
    }

    /// Read the selected project's actual Classic Runtime Host config.
    /// Never open a shadow JSON editor or expose setup shell commands in a
    /// generic Settings search preview.
    pub(super) fn refresh_host_project_settings(&mut self, cx: &mut Context<Self>) {
        if self.project_settings_loading
            || self.project_settings_save_busy
            || self.project_settings_changed(cx)
        {
            return;
        }
        self.discard_project_settings_draft(cx);
        let Some(project_id) = self.runtime_catalog.as_ref().and_then(|catalog| {
            alera_gpui_desktop::project_settings_preview::selected_project_for_settings(
                catalog,
                self.model.root(),
                self.project_settings_selected_project_id.as_deref(),
            )
            .map(str::to_owned)
        }) else {
            self.project_settings_project_id = None;
            self.project_settings_config = None;
            self.project_settings_error =
                Some("Could not load the project settings. Refresh and try again.".to_owned());
            cx.notify();
            return;
        };
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.project_settings_error = Some("The Runtime Host is unavailable.".to_owned());
            cx.notify();
            return;
        };
        self.project_settings_loading = true;
        self.project_settings_error = None;
        self.project_settings_config = None;
        self.project_settings_save_status.clear();
        self.project_settings_source = None;
        self.project_settings_repo_error = false;

        self.project_settings_request = self.project_settings_request.wrapping_add(1);
        let request = self.project_settings_request;
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let project = project_id.clone();
            let result = cx
                .background_spawn(async move { bridge.read_project_settings_document(&project) })
                .await;
            view.update(cx, |view, cx| {
                if view.project_settings_request != request {
                    return;
                }
                if view.workspace_generation != generation {
                    view.project_settings_loading = false;
                    view.project_settings_project_id = None;
                    view.project_settings_source = None;
                    view.project_settings_repo_error = false;
                    view.project_settings_error = Some(
                        "Could not load the project settings. Refresh and try again.".to_owned(),
                    );
                    cx.notify();
                    return;
                }
                view.project_settings_loading = false;
                match result {
                    Ok(document) => {
                        let value = document.config;
                        match alera_gpui_desktop::project_settings_preview::project_settings_summary(&value) {
                            Ok(_) => {
                                view.project_settings_config = Some(value);
                                view.project_settings_project_id = Some(project_id);
                                view.project_settings_source = Some(document.origin);
                                view.project_settings_repo_error = document.repo_config_error;
                                view.project_settings_error = None;
                                view.begin_host_project_settings_edit(cx);
                            }
                            Err(error) => {
                                view.project_settings_config = None;
                                view.project_settings_project_id = None;
                                view.project_settings_source = None;
                                view.project_settings_repo_error = false;
                                view.project_settings_error = Some(error.to_owned());
                            }
                        }
                    }
                    Err(error) => {
                        view.project_settings_config = None;
                        view.project_settings_project_id = None;
                        view.project_settings_source = None;
                        view.project_settings_repo_error = false;
                        view.project_settings_error = Some(format!(
                            "{} {error}",
                            tr(view.settings_menu_locale, "Could not load the project settings.")
                        ));
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn new_host_project_copy_rule_input(
        rule: &alera_gpui_desktop::project_settings_preview::ProjectCopyRuleDraft,
        locale: UiLocale,
        cx: &mut Context<Self>,
    ) -> Result<ProjectCopyRowInputs, &'static str> {
        let to_hint = tr(locale, "Defaults to from");
        let from = cx.new(|cx| QuickOpenInput::with_placeholder(".env", cx));
        let to = cx.new(|cx| QuickOpenInput::with_placeholder(&to_hint, cx));
        if !from.update(cx, |input, cx| input.set_query(&rule.from, cx))
            || !to.update(cx, |input, cx| input.set_query(&rule.to, cx))
        {
            return Err("A copy rule is too long for this editor. Edit it in Alera Classic.");
        }
        Ok(ProjectCopyRowInputs {
            from,
            to,
            overwrite: rule.overwrite,
        })
    }

    fn new_host_project_setup_input(
        command: &str,
        cx: &mut Context<Self>,
    ) -> Result<Entity<QuickOpenInput>, &'static str> {
        let input = cx.new(|cx| QuickOpenInput::profile_multiline(cx));
        input.update(cx, |editor, cx| {
            editor.set_placeholder("make bootstrap", cx);
        });
        if !input.update(cx, |editor, cx| editor.set_query(command, cx)) {
            return Err("A setup command is too long for this editor. Edit it in Alera Classic.");
        }
        Ok(input)
    }

    pub(super) fn add_host_project_copy_rule(&mut self, cx: &mut Context<Self>) {
        if !self.project_settings_editing || self.project_settings_save_busy {
            return;
        }
        if self.project_settings_copy_inputs.len()
            >= alera_gpui_desktop::project_settings_preview::MAX_PROJECT_RULES
        {
            self.project_settings_save_status = "A project can have at most 64 copy rules.".into();
            cx.notify();
            return;
        }
        let draft = alera_gpui_desktop::project_settings_preview::ProjectCopyRuleDraft {
            from: String::new(),
            to: String::new(),
            overwrite: false,
        };
        if let Ok(row) =
            Self::new_host_project_copy_rule_input(&draft, self.settings_menu_locale, cx)
        {
            self.project_settings_copy_inputs.push(row);
            self.project_settings_save_status.clear();
            cx.notify();
        }
    }

    pub(super) fn remove_host_project_copy_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.project_settings_editing
            && !self.project_settings_save_busy
            && index < self.project_settings_copy_inputs.len()
        {
            self.project_settings_copy_inputs.remove(index);
            self.project_settings_save_status.clear();
            cx.notify();
        }
    }

    pub(super) fn toggle_host_project_copy_overwrite(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.project_settings_editing && !self.project_settings_save_busy {
            if let Some(row) = self.project_settings_copy_inputs.get_mut(index) {
                row.overwrite = !row.overwrite;
                self.project_settings_save_status.clear();
                cx.notify();
            }
        }
    }

    pub(super) fn add_host_project_setup_command(&mut self, cx: &mut Context<Self>) {
        if !self.project_settings_editing || self.project_settings_save_busy {
            return;
        }
        if self.project_settings_setup_inputs.len()
            >= alera_gpui_desktop::project_settings_preview::MAX_PROJECT_RULES
        {
            self.project_settings_save_status =
                "A project can have at most 64 setup commands.".into();
            cx.notify();
            return;
        }
        if let Ok(input) = Self::new_host_project_setup_input("", cx) {
            self.project_settings_setup_inputs.push(input);
            self.project_settings_save_status.clear();
            cx.notify();
        }
    }

    pub(super) fn remove_host_project_setup_command(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.project_settings_editing
            && !self.project_settings_save_busy
            && index < self.project_settings_setup_inputs.len()
        {
            self.project_settings_setup_inputs.remove(index);
            self.project_settings_save_status.clear();
            cx.notify();
        }
    }

    /// Fill the page's editor from the loaded settings. Unknown Host schema
    /// fields keep it closed, because saving would drop them.
    fn begin_host_project_settings_edit(&mut self, cx: &mut Context<Self>) {
        if self.project_settings_loading
            || self.project_settings_save_busy
            || self.project_settings_editing
        {
            return;
        }
        let Some(config) = self.project_settings_config.as_ref() else {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        };
        if self.project_settings_project_id.is_none() {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        }
        let provider = config
            .get("gitHostingProvider")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let prompt = config
            .pointer("/newWorkspace/promptAppend")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let dispatch = config
            .get("dispatchInstructions")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if let Err(error) = alera_gpui_desktop::project_settings_preview::updated_project_config(
            config,
            provider.as_deref(),
            &prompt,
        ) {
            self.project_settings_save_status = error.to_owned();
            cx.notify();
            return;
        }
        let (copy_seed, setup_seed) =
            match alera_gpui_desktop::project_settings_preview::project_worktree_editor_seed(config)
            {
                Ok(seed) => seed,
                Err(error) => {
                    self.project_settings_save_status = error.to_owned();
                    cx.notify();
                    return;
                }
            };
        let mut copy_inputs = Vec::with_capacity(copy_seed.len());
        for rule in &copy_seed {
            match Self::new_host_project_copy_rule_input(rule, self.settings_menu_locale, cx) {
                Ok(row) => copy_inputs.push(row),
                Err(error) => {
                    self.project_settings_save_status = error.to_owned();
                    cx.notify();
                    return;
                }
            }
        }
        let mut setup_inputs = Vec::with_capacity(setup_seed.len());
        for command in &setup_seed {
            match Self::new_host_project_setup_input(command, cx) {
                Ok(input) => setup_inputs.push(input),
                Err(error) => {
                    self.project_settings_save_status = error.to_owned();
                    cx.notify();
                    return;
                }
            }
        }
        if !self
            .project_settings_prompt_input
            .update(cx, |input, cx| input.set_query(&prompt, cx))
        {
            self.project_settings_save_status =
                "The prompt is too long for this editor. Edit it in Alera Classic.".into();
            cx.notify();
            return;
        }
        let hint = tr(
            self.settings_menu_locale,
            "Add project-specific agent instructions",
        );
        self.project_settings_prompt_input
            .update(cx, |input, cx| input.set_placeholder(hint, cx));
        if !self
            .project_settings_dispatch_input
            .update(cx, |input, cx| input.set_query(&dispatch, cx))
        {
            self.project_settings_save_status =
                "The prompt is too long for this editor. Edit it in Alera Classic.".into();
            cx.notify();
            return;
        }
        let dispatch_hint = tr(
            self.settings_menu_locale,
            "Add instructions attached to every dispatched worker task",
        );
        self.project_settings_dispatch_input
            .update(cx, |input, cx| input.set_placeholder(dispatch_hint, cx));
        self.project_settings_copy_inputs = copy_inputs;
        self.project_settings_setup_inputs = setup_inputs;
        self.project_settings_draft_provider = provider;
        self.project_settings_editing = true;
        self.project_settings_save_status.clear();
        cx.notify();
    }

    /// Replace the complete Classic Host ProjectConfig only after comparing
    /// with the snapshot this form displayed. The CLI supports no atomic CAS,
    /// so a preflight comparison reduces conflicts but does not guarantee
    /// atomicity across concurrent Classic writers.
    pub(super) fn save_host_project_settings_edit(&mut self, cx: &mut Context<Self>) {
        if !self.project_settings_editing
            || self.project_settings_save_busy
            || self.project_settings_loading
        {
            return;
        }
        if self.project_settings_prompt_input.read(cx).composing()
            || self.project_settings_dispatch_input.read(cx).composing()
            || self
                .project_settings_copy_inputs
                .iter()
                .any(|row| row.from.read(cx).composing() || row.to.read(cx).composing())
            || self
                .project_settings_setup_inputs
                .iter()
                .any(|input| input.read(cx).composing())
        {
            self.project_settings_save_status = "Finish typing before saving.".into();
            cx.notify();
            return;
        }
        let Some(project_id) = self.project_settings_project_id.clone() else {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        };
        if self.runtime_catalog.as_ref().and_then(|catalog| {
            alera_gpui_desktop::project_settings_preview::selected_project_for_settings(
                catalog,
                self.model.root(),
                self.project_settings_selected_project_id.as_deref(),
            )
        }) != Some(project_id.as_str())
        {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        }
        let Some(original) = self.project_settings_config.as_ref() else {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        };
        let revised = match self.project_settings_draft(original, cx) {
            Ok(config) => config,
            Err(error) => {
                self.project_settings_save_status = error.into();
                cx.notify();
                return;
            }
        };
        if alera_gpui_desktop::project_settings_preview::host_config_matches(original, &revised) {
            self.project_settings_save_status = "There are no changes to save.".into();
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.project_settings_save_status = "The Runtime Host is unavailable.".into();
            cx.notify();
            return;
        };
        let encoded = match serde_json::to_string(&revised) {
            Ok(encoded) => encoded,
            Err(_) => {
                self.project_settings_save_status =
                    "Could not load the project settings. Refresh and try again.".into();
                cx.notify();
                return;
            }
        };
        let Some(original_source) = self.project_settings_source else {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        };
        let original = original.clone();
        let generation = self.workspace_generation;
        self.project_settings_mutation_request =
            self.project_settings_mutation_request.wrapping_add(1);
        let request = self.project_settings_mutation_request;
        self.project_settings_save_busy = true;
        self.project_settings_save_status = "Saving".into();
        cx.spawn(async move |view, cx| {
            let project_for_host = project_id.clone();
            let result = cx.background_spawn(async move {
                let latest = bridge.read_project_settings_document(&project_for_host)
                    .map_err(|error| (error, false))?;
                if latest.config != original || latest.origin != original_source {
                    return Err((
                        std::io::Error::new(
                            std::io::ErrorKind::AlreadyExists,
                            "Host ProjectConfig changed since opening this editor",
                        ),
                        false,
                    ));
                }
                bridge.write_project_settings(&project_for_host, &encoded)
                    .map_err(|error| (error, true))?;
                let readback = bridge.read_project_settings_document(&project_for_host)
                    .map_err(|error| (error, true))?;
                if readback.origin != HostProjectConfigOrigin::UiOverride
                    || !alera_gpui_desktop::project_settings_preview::host_config_matches(
                        &revised, &readback.config,
                    ) {
                    return Err((
                        std::io::Error::other("Host project settings readback differs from saved values"),
                        true,
                    ));
                }
                Ok(readback)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.project_settings_mutation_request != request
                {
                    return;
                }
                view.project_settings_save_busy = false;
                match result {
                    Ok(readback) => {
                        match alera_gpui_desktop::project_settings_preview::project_settings_summary(&readback.config) {
                            Ok(_) => {
                                view.project_settings_source = Some(readback.origin);
                                view.project_settings_repo_error = readback.repo_config_error;
                                view.project_settings_config = Some(readback.config);
                                view.project_settings_project_id = Some(project_id);
                                view.project_settings_error = None;
                                view.discard_project_settings_draft(cx);
                                view.begin_host_project_settings_edit(cx);
                                let message = tr(view.settings_menu_locale, "Project settings saved.");
                                view.show_toast(ToastTone::Success, message, cx);
                            }
                            Err(error) => {
                                view.project_settings_error = Some(format!(
                                    "{} {error}",
                                    tr(view.settings_menu_locale, "Could not load the project settings.")
                                ));
                                view.project_settings_editing = false;
                                view.project_settings_copy_inputs.clear();
                                view.project_settings_setup_inputs.clear();
                                view.project_settings_config = None;
                            }
                        }
                    }
                    Err((error, outcome_unknown)) => {
                        if outcome_unknown {
                            // A CLI timeout can occur after the Host committed.
                            // Never issue a second overwrite without a fresh read.
                            view.project_settings_editing = false;
                            view.project_settings_config = None;
                            view.project_settings_project_id = None;
                            view.project_settings_copy_inputs.clear();
                            view.project_settings_setup_inputs.clear();
                            view.project_settings_source = None;
                            view.project_settings_repo_error = false;
                            view.project_settings_error = Some(
                                "The change was not confirmed. Refresh before trying again.".into()
                            );
                        }
                        view.project_settings_save_status = format!(
                            "{} {error}",
                            tr(view.settings_menu_locale, "The project settings were not saved.")
                        );
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    /// "Use Repo File" is Classic's explicit action to remove the Host UI
    /// override. Never delete or modify the repository's alera.toml. Without
    /// a valid repo file the effective source becomes defaults instead.
    pub(super) fn use_repo_file_for_project_settings(&mut self, cx: &mut Context<Self>) {
        if self.project_settings_loading
            || self.project_settings_save_busy
            || self.project_settings_source != Some(HostProjectConfigOrigin::UiOverride)
        {
            return;
        }
        let Some(project_id) = self.project_settings_project_id.clone() else {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        };
        if self.runtime_catalog.as_ref().and_then(|catalog| {
            alera_gpui_desktop::project_settings_preview::selected_project_for_settings(
                catalog,
                self.model.root(),
                self.project_settings_selected_project_id.as_deref(),
            )
        }) != Some(project_id.as_str())
        {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        }
        let Some(original) = self.project_settings_config.clone() else {
            self.project_settings_save_status =
                "Could not load the project settings. Refresh and try again.".into();
            cx.notify();
            return;
        };
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.project_settings_save_status = "The Runtime Host is unavailable.".into();
            cx.notify();
            return;
        };
        let generation = self.workspace_generation;
        self.project_settings_mutation_request =
            self.project_settings_mutation_request.wrapping_add(1);
        let request = self.project_settings_mutation_request;
        self.project_settings_save_busy = true;
        self.project_settings_save_status = "Saving".into();
        cx.spawn(async move |view, cx| {
            let selected_project_id = project_id.clone();
            let result = cx.background_spawn(async move {
                let latest = bridge.read_project_settings_document(&selected_project_id)
                    .map_err(|error| (error, false))?;
                if latest.origin != HostProjectConfigOrigin::UiOverride || latest.config != original {
                    return Err((
                        std::io::Error::new(
                            std::io::ErrorKind::AlreadyExists,
                            "Host ProjectConfig changed; refresh before removing the override",
                        ),
                        false,
                    ));
                }
                bridge.clear_project_settings_override(&selected_project_id)
                    .map_err(|error| (error, true))?;
                let readback = bridge.read_project_settings_document(&selected_project_id)
                    .map_err(|error| (error, true))?;
                if readback.origin == HostProjectConfigOrigin::UiOverride {
                    return Err((
                        std::io::Error::other("Host still reports an active UI override"),
                        true,
                    ));
                }
                Ok(readback)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.project_settings_mutation_request != request
                {
                    return;
                }
                view.project_settings_save_busy = false;
                match result {
                    Ok(readback) => {
                        match alera_gpui_desktop::project_settings_preview::project_settings_summary(
                            &readback.config,
                        ) {
                            Ok(_) => {
                                let source = readback.origin;
                                let repo_error = readback.repo_config_error;
                                view.project_settings_source = Some(source);
                                view.project_settings_repo_error = repo_error;
                                view.project_settings_config = Some(readback.config);
                                view.project_settings_project_id = Some(project_id);
                                view.project_settings_error = None;
                                view.discard_project_settings_draft(cx);
                                view.begin_host_project_settings_edit(cx);
                                let message = tr(view.settings_menu_locale, "The UI override was removed.");
                                view.show_toast(ToastTone::Success, message, cx);
                            }
                            Err(error) => {
                                view.project_settings_config = None;
                                view.project_settings_source = None;
                                view.project_settings_error = Some(format!(
                                    "{} {error}",
                                    tr(view.settings_menu_locale, "Could not load the project settings.")
                                ));
                            }
                        }
                    }
                    Err((error, outcome_unknown)) => {
                        if outcome_unknown {
                            view.project_settings_config = None;
                            view.project_settings_source = None;
                            view.project_settings_repo_error = false;
                            view.project_settings_project_id = None;
                            view.project_settings_error = Some(
                                "The change was not confirmed. Refresh before trying again.".into()
                            );
                        }
                        view.project_settings_save_status =
                            format!(
                            "{} {error}",
                            tr(view.settings_menu_locale, "The project settings were not saved.")
                        );
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    pub(super) fn show_native_settings_section(
        &mut self,
        section: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        // Older callers still name History Sync, which is now part of Quotas.
        let section = catalog_section(section).ok_or("ui_not_ready")?.id;
        if section == "terminal" && self.settings_terminal_fonts.is_none() {
            // GPUI's platform text system is the same source used by the
            // actual terminal renderer, so suggestions reflect installed
            // fonts on Windows, macOS and Linux without a fixed allowlist.
            let mut names = cx.text_system().all_font_names();
            names.retain(|name| {
                !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
            });
            names.sort_by_key(|name| name.to_lowercase());
            names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            self.settings_terminal_fonts = Some(names);
        }
        // Existing connected Native controls now read the same Rust Runtime
        // Store as Classic. Never overlay them with stale native-settings.json.
        if has_connected_native_controls(section) {
            self.refresh_shared_desktop_settings(cx);
        }
        if self.settings_section.is_none() {
            let locale = self.settings_menu_locale;
            self.settings_menu_search.update(cx, |input, cx| {
                input.clear(cx);
                input.set_placeholder(tr(locale, "Search settings"), cx);
            });
        }
        self.explorer_context_menu = None;
        self.mixed_tab_context = None;
        self.quick_open = None;
        if self.explorer_action.is_some() {
            self.cancel_explorer_action(cx);
        }
        if self.settings_section.as_deref() != Some(section) {
            if self.settings_section.as_deref() == Some("mobileDevices") {
                self.stop_mobile_devices_watch();
            }
            self.cancel_keyboard_recording();
            if self.settings_section.is_none() {
                self.cancel_local_dictation(cx);
            }
            self.leave_dictation_settings(cx);
            self.leave_mobile_pairing_settings();
            self.leave_configuration_review();
        }
        self.settings_section = Some(section.to_owned());
        let query = self.settings_menu_search.read(cx).query().to_owned();
        let scroll_target = catalog_section(section)
            .and_then(|entry| {
                first_matching_group_index_localized(entry, &query, self.settings_menu_locale)
            })
            .unwrap_or(0);
        let scroll_target = self.catalog_group_position(section, scroll_target);
        self.settings_catalog_scroll.scroll_to_item(scroll_target);
        self.reveal_settings_page(section, cx);
        match section {
            "application" => {
                self.refresh_workspace_directory(cx);
                self.refresh_privacy_policy(cx);
            }
            "account" => {
                self.refresh_account_mobile(true, cx);
                self.refresh_private_cloud(cx);
                self.watch_private_cloud_relay(cx);
                self.refresh_account_devices(cx);
                self.refresh_account_admin(cx);
            }
            "mobileDevices" => {
                self.refresh_account_mobile(false, cx);
                self.start_mobile_devices_watch(cx);
            }
            "peerAccess" => self.open_peer_access(cx),
            "externalAgents" => self.open_external_agents(cx),
            "remoteHosts" => self.refresh_remote_hosts(cx),
            "configurationSync" => self.refresh_private_cloud(cx),
            "quotas" => {
                self.refresh_quota_settings(cx);
                self.refresh_shared_history_sync(cx);
                if self.status_bar.read(cx).quota_enabled_order.is_none() {
                    self.refresh_agent_quotas(cx);
                }
            }
            "agents" => self.refresh_cli_registration(false, cx),
            "agentProfiles" => {
                self.refresh_agent_profiles(cx);
                self.refresh_installed_agent_clis(cx);
            }
            "textActions" => self.refresh_text_action_settings(cx),
            "aiAssist" => self.refresh_ai_assist_settings(cx),
            "aiDictation" => {
                self.refresh_whisper_models(cx);
                self.refresh_remote_dictation(cx);
            }
            "projects" => self.refresh_host_project_settings(cx),
            _ => {}
        }
        cx.notify();
        Ok(())
    }

    pub(super) fn dismiss_native_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_keyboard_recording();
        self.leave_dictation_settings(cx);
        self.leave_mobile_pairing_settings();
        self.stop_mobile_devices_watch();
        self.leave_configuration_review();
        self.settings_section = None;
        self.settings_kit_dialog_open = false;
        window.close_dialog(cx);
        if self.center_view == CenterView::Editor {
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            } else {
                window.focus(&self.explorer_keyboard_focus, cx);
            }
        } else {
            window.focus(&self.terminal_input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Render the requested section above the workbench, not merely set a
    /// model flag. Returns None while settings are closed.
    pub(super) fn render_native_settings_panel(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let requested = self.settings_section.as_deref()?;
        let locale = self.settings_menu_locale;
        let query = self.settings_menu_search.read(cx).query().to_owned();
        let visible = matching_sections_localized(&query, locale);
        let selected: Option<&'static SettingsSection> = catalog_section(requested)
            .filter(|selected| visible.iter().any(|entry| entry.id == selected.id))
            .or_else(|| visible.first().copied());
        Some(self.render_native_settings_shell(
            (viewport_width, viewport_height),
            NativeSettingsShellSelection {
                locale,
                query,
                visible,
                selected,
            },
            cx,
        ))
    }
}
