//! Agent Profiles settings state: one open editor, loaded from the Host and
//! saved with its revision. Launch text lives here only while it is open.
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, new_field, text_field};
use alera_core::agent_descriptor::{agent_descriptor, AgentDescriptor, AGENT_DESCRIPTORS};
use alera_core::managed_agent_launch::listed_model_id;
use alera_gpui_desktop::agent_profiles::AgentProfileRow;
use alera_gpui_desktop::managed_agent_profile::{
    managed_options, parse_number, risk_markers, risk_warning, set_option, ManagedConfig,
    ManagedControl,
};
use alera_gpui_desktop::workbench_toast::ToastTone;
use alera_gpui_desktop::{AgentProfileDocument, AgentProfileDraft};
use std::collections::BTreeMap;

#[path = "native_settings_agent_profiles_render.rs"]
mod native_settings_agent_profiles_render;

/// Text options that have their own rows above the adapter-specific ones.
const CCS_PROFILE: &str = "ccsProfile";
const MODEL: &str = "model";
const PERSONA: &str = "agent";

#[derive(Default)]
pub(super) struct AgentProfilesUi {
    editor: Option<ProfileEditor>,
    /// Profile being read from the Host; the list already marks it.
    loading: Option<String>,
    busy: bool,
    request: u64,
    error: Option<String>,
}

struct ProfileEditor {
    /// None while creating a profile.
    observed: Option<AgentProfileDocument>,
    agent: &'static AgentDescriptor,
    managed: bool,
    /// Choices and switches. Text and number options live in `text`.
    config: ManagedConfig,
    name: Entity<QuickOpenInput>,
    command: Entity<QuickOpenInput>,
    prompt: Entity<QuickOpenInput>,
    description: Entity<QuickOpenInput>,
    quota_group: Entity<QuickOpenInput>,
    text: BTreeMap<&'static str, Entity<QuickOpenInput>>,
    models: Vec<String>,
    personas: Vec<String>,
    discovering: Option<ManagedChoiceKind>,
    discovery_note: String,
    /// The Host value does not fit an input, so saving would lose it.
    read_only: bool,
}

/// Options typed as text, with whether they are numbers and allow decimals.
fn text_options(agent: &AgentDescriptor) -> Vec<(&'static str, Option<bool>)> {
    let mut keys = vec![(CCS_PROFILE, None), (MODEL, None), (PERSONA, None)];
    for option in managed_options(agent, &ManagedConfig::new()) {
        match option.control {
            ManagedControl::Text if keys.iter().all(|(key, _)| *key != option.key) => {
                keys.push((option.key, None));
            }
            ManagedControl::Number { decimal } => keys.push((option.key, Some(decimal))),
            _ => {}
        }
    }
    keys
}

fn option_as_text(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// Markers this edit adds. Changing the adapter starts from none.
fn new_risks(
    observed: Option<&AgentProfileDraft>,
    draft: &AgentProfileDraft,
    agent: &AgentDescriptor,
) -> bool {
    if !draft.managed {
        return false;
    }
    let before = observed
        .filter(|old| old.managed && old.agent_type == draft.agent_type)
        .map(|old| risk_markers(agent, &old.managed_config))
        .unwrap_or_default();
    risk_markers(agent, &draft.managed_config)
        .iter()
        .any(|marker| !before.contains(marker))
}

impl ProfileEditor {
    fn new(
        observed: Option<AgentProfileDocument>,
        agent: &'static AgentDescriptor,
        locale: UiLocale,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let draft = observed
            .as_ref()
            .map(|document| document.draft.clone())
            .unwrap_or_else(|| AgentProfileDraft { managed: true, ..Default::default() });
        let command_input = cx.new(QuickOpenInput::profile_command);
        command_input.update(cx, |input, cx| {
            input.set_placeholder(agent.default_command, cx)
        });
        let prompt_input = cx.new(QuickOpenInput::profile_multiline);
        prompt_input.update(cx, |input, cx| {
            input.set_placeholder(tr(locale, "Optional instructions for every dispatched task"), cx)
        });
        let mut editor = Self {
            observed,
            agent,
            managed: draft.managed,
            config: draft.managed_config.clone(),
            name: text_field(cx, ""),
            command: new_field(cx, command_input),
            prompt: new_field(cx, prompt_input),
            description: text_field(cx, ""),
            quota_group: text_field(cx, ""),
            text: BTreeMap::new(),
            models: Vec::new(),
            personas: Vec::new(),
            discovering: None,
            discovery_note: String::new(),
            read_only: false,
        };
        let command = if draft.command.is_empty() {
            agent.default_command
        } else {
            draft.command.as_str()
        };
        let mut fits = true;
        for (input, value) in [
            (&editor.name, draft.name.as_str()),
            (&editor.command, command),
            (&editor.prompt, draft.custom_prompt.as_str()),
            (&editor.description, draft.description.as_str()),
            (&editor.quota_group, draft.quota_group.as_str()),
        ] {
            fits &= value.is_empty() || input.update(cx, |input, cx| input.set_query(value, cx));
        }
        fits &= editor.rebuild_text_options(cx);
        editor.read_only = !fits;
        editor
    }

    /// Fresh inputs for the current adapter, filled from `config`.
    fn rebuild_text_options(&mut self, cx: &mut Context<Workbench>) -> bool {
        let mut fits = true;
        self.text.clear();
        for (key, _) in text_options(self.agent) {
            let input = text_field(cx, "");
            let mut value = option_as_text(self.config.get(key));
            if key == MODEL {
                // It was once saved with its name behind a tab.
                value = listed_model_id(&value).to_owned();
            }
            fits &= value.is_empty() || input.update(cx, |input, cx| input.set_query(&value, cx));
            self.text.insert(key, input);
        }
        fits
    }

    fn option_text(&self, key: &str, cx: &App) -> String {
        self.text
            .get(key)
            .map(|input| input.read(cx).query().trim().to_owned())
            .unwrap_or_default()
    }

    fn inputs(&self) -> impl Iterator<Item = &Entity<QuickOpenInput>> {
        [
            &self.name,
            &self.command,
            &self.prompt,
            &self.description,
            &self.quota_group,
        ]
        .into_iter()
        .chain(self.text.values())
    }

    /// Everything on screen. `Err` names the first number that is not valid.
    fn draft(&self, cx: &App) -> Result<AgentProfileDraft, &'static str> {
        let mut config = self.config.clone();
        for (key, number) in text_options(self.agent) {
            let text = self.option_text(key, cx);
            let value = match number {
                Some(decimal) => parse_number(&text, decimal).map_err(|()| key)?,
                None => (!text.is_empty()).then(|| serde_json::json!(text)),
            };
            match value {
                Some(value) => config.insert(key.to_owned(), value),
                None => config.remove(key),
            };
        }
        let text = |input: &Entity<QuickOpenInput>| input.read(cx).query().trim().to_owned();
        Ok(AgentProfileDraft {
            name: text(&self.name),
            agent_type: self.agent.id.to_owned(),
            managed: self.managed,
            command: if self.managed { String::new() } else { text(&self.command) },
            custom_prompt: text(&self.prompt),
            managed_config: if self.managed { config } else { ManagedConfig::new() },
            description: text(&self.description),
            quota_group: text(&self.quota_group),
        })
    }

    fn changed(&self, cx: &App) -> bool {
        let Ok(draft) = self.draft(cx) else { return true };
        match &self.observed {
            Some(document) => {
                let mut old = document.draft.clone();
                old.command = old.command.trim().to_owned();
                old.custom_prompt = old.custom_prompt.trim().to_owned();
                if !old.managed {
                    old.managed_config.clear();
                } else if let Some(serde_json::Value::String(model)) =
                    old.managed_config.get_mut(MODEL)
                {
                    *model = listed_model_id(model).to_owned();
                }
                old != draft
            }
            None => {
                !draft.name.is_empty()
                    || !draft.custom_prompt.is_empty()
                    || !draft.managed_config.is_empty()
            }
        }
    }

    fn selected_id(&self) -> Option<&str> {
        self.observed.as_ref().map(|document| document.id.as_str())
    }
}

impl Workbench {
    fn agent_profile_bridge(&mut self, cx: &mut Context<Self>) -> Option<RuntimeCliBridge> {
        let bridge = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok());
        if bridge.is_none() {
            self.agent_profiles_ui.error =
                Some(tr(self.settings_menu_locale, "The Alera CLI was not found."));
            cx.notify();
        }
        bridge
    }

    fn agent_profiles_ready(&self) -> bool {
        !self.agent_profiles_ui.busy && !self.agent_profiles_loading
    }

    /// The page keeps an open editor, so an unsaved edit survives an outage.
    pub(super) fn note_agent_profiles_unavailable(&mut self, error: &std::io::Error) {
        let title = tr(self.settings_menu_locale, "Could not load the agent profiles.");
        self.agent_profiles_ui
            .error
            .get_or_insert_with(|| format!("{title} {error}"));
    }

    /// Match the open editor to a fresh Host list, without losing an edit.
    pub(super) fn sync_agent_profile_editor(&mut self, cx: &mut Context<Self>) {
        if self.settings_section.as_deref() != Some("agentProfiles") {
            return;
        }
        if let Some(editor) = &self.agent_profiles_ui.editor {
            let Some(document) = &editor.observed else { return };
            let current = self.agent_profiles.iter().find(|row| row.id == document.id);
            let same = current.is_some_and(|row| row.revision == Some(document.revision));
            if same || (current.is_some() && editor.changed(cx)) {
                return;
            }
            if let Some(id) = current.map(|row| row.id.clone()) {
                self.open_agent_profile(id, cx);
                return;
            }
            self.agent_profiles_ui.editor = None;
        }
        if self.agent_profiles_ui.loading.is_none() {
            if let Some(id) = self.agent_profiles.first().map(|row| row.id.clone()) {
                self.open_agent_profile(id, cx);
            }
        }
    }

    fn open_agent_profile(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(row) = self.agent_profiles.iter().find(|row| row.id == id).cloned() else {
            return;
        };
        let Some(bridge) = self.agent_profile_bridge(cx) else { return };
        let ui = &mut self.agent_profiles_ui;
        ui.request = ui.request.wrapping_add(1);
        let request = ui.request;
        ui.loading = Some(id);
        ui.error = None;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.load_agent_profile_document(&row) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.agent_profiles_ui.request != request {
                    return;
                }
                view.agent_profiles_ui.loading = None;
                match result {
                    Ok(document) => {
                        if let Some(agent) = agent_descriptor(&document.draft.agent_type) {
                            let editor = ProfileEditor::new(Some(document), agent, view.settings_menu_locale, cx);
                            view.agent_profiles_ui.editor = Some(editor);
                        }
                    }
                    Err(error) => {
                        let title =
                            tr(view.settings_menu_locale, "Could not load the agent profile.");
                        view.agent_profiles_ui.error = Some(format!("{title} {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Run `next` now, or after the user agrees to drop unsaved edits.
    fn leave_agent_profile_editor(
        &mut self,
        next: impl Fn(&mut Workbench, &mut Context<Workbench>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.agent_profiles_ready() {
            return;
        }
        let dirty = self
            .agent_profiles_ui
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.read_only && editor.changed(cx));
        if !dirty {
            next(self, cx);
            return;
        }
        let locale = self.settings_menu_locale;
        confirm_settings_action(
            tr(locale, "Discard Unsaved Changes?"),
            tr(locale, "The changes to this agent profile have not been saved."),
            tr(locale, "Discard"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| next(view, cx),
            window,
            cx,
        );
    }

    fn new_agent_profile(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.agent_profiles_ui;
        ui.request = ui.request.wrapping_add(1);
        ui.loading = None;
        ui.error = None;
        let locale = self.settings_menu_locale;
        let editor = ProfileEditor::new(None, &AGENT_DESCRIPTORS[0], locale, cx);
        self.agent_profiles_ui.editor = Some(editor);
        cx.notify();
    }

    fn set_agent_profile_adapter(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(agent) = agent_descriptor(id) else { return };
        let Some(editor) = self.agent_profiles_ui.editor.as_mut() else { return };
        // A command the user typed survives; an untouched default follows.
        let command = editor.command.read(cx).query().trim().to_owned();
        if command.is_empty()
            || AGENT_DESCRIPTORS.iter().any(|agent| agent.default_command == command)
        {
            editor.command.update(cx, |input, cx| {
                input.set_query(agent.default_command, cx);
            });
        }
        editor.agent = agent;
        editor.config = ManagedConfig::new();
        editor.models.clear();
        editor.personas.clear();
        editor.discovering = None;
        editor.discovery_note.clear();
        editor.rebuild_text_options(cx);
        cx.notify();
    }

    /// `None` clears the option, so the agent keeps its own default.
    fn set_agent_profile_option(
        &mut self,
        key: &'static str,
        value: Option<serde_json::Value>,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.agent_profiles_ui.editor.as_mut() {
            set_option(editor.agent, &mut editor.config, key, value);
            cx.notify();
        }
    }

    fn set_agent_profile_text(&mut self, key: &'static str, value: &str, cx: &mut Context<Self>) {
        if let Some(input) = self
            .agent_profiles_ui
            .editor
            .as_ref()
            .and_then(|editor| editor.text.get(key))
            .cloned()
        {
            input.update(cx, |input, cx| {
                input.set_query(value, cx);
            });
            cx.notify();
        }
    }

    fn discover_agent_profile_choices(&mut self, kind: ManagedChoiceKind, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let Some(editor) = self.agent_profiles_ui.editor.as_mut() else { return };
        if editor.discovering.is_some() {
            return;
        }
        let agent = editor.agent.id;
        let Some(installed) = self
            .installed_agent_clis
            .iter()
            .find(|cli| cli.id == agent)
            .cloned()
        else {
            editor.discovery_note = tr(locale, "The agent CLI was not found on this device.");
            cx.notify();
            return;
        };
        editor.discovering = Some(kind);
        editor.discovery_note.clear();
        let request = self.agent_profiles_ui.request;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { discover_choices(&installed, kind) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let same = view.agent_profiles_ui.request == request;
                let Some(editor) = view
                    .agent_profiles_ui
                    .editor
                    .as_mut()
                    .filter(|editor| same && editor.agent.id == agent)
                else {
                    return;
                };
                editor.discovering = None;
                match result {
                    Ok(choices) => {
                        if choices.is_empty() {
                            editor.discovery_note = tr(locale, "The agent reported no choices.");
                        }
                        match kind {
                            ManagedChoiceKind::Models => editor.models = choices,
                            ManagedChoiceKind::Personas => editor.personas = choices,
                        }
                    }
                    Err(error) => {
                        editor.discovery_note =
                            format!("{} {error}", tr(locale, "Could not read the agent choices."));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn request_agent_profile_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let Some(editor) = self.agent_profiles_ui.editor.as_ref() else { return };
        if !self.agent_profiles_ready() || editor.read_only {
            return;
        }
        let inputs = editor.inputs().cloned().collect::<Vec<_>>();
        for input in inputs {
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return;
            }
        }
        let Some(editor) = self.agent_profiles_ui.editor.as_ref() else { return };
        let agent = editor.agent;
        let old = editor.observed.as_ref().map(|document| document.draft.clone());
        let problem = match editor.draft(cx) {
            Err(_) => Err("Enter a valid number, or leave it empty."),
            Ok(draft) if draft.name.is_empty() => Err("Name is required."),
            Ok(draft) if !draft.managed && draft.command.is_empty() => Err("Command is required."),
            Ok(draft) => Ok(draft),
        };
        let draft = match problem {
            Ok(draft) => draft,
            Err(message) => {
                self.agent_profiles_ui.error = Some(tr(locale, message));
                cx.notify();
                return;
            }
        };
        if !new_risks(old.as_ref(), &draft, agent) {
            self.save_agent_profile(draft, false, cx);
            return;
        }
        let warning = risk_warning(agent, &draft.managed_config).unwrap_or_default();
        confirm_settings_action(
            tr(locale, "Confirm Reduced Protections"),
            tr(locale, &warning),
            tr(locale, "Save Anyway"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| view.save_agent_profile(draft.clone(), true, cx),
            window,
            cx,
        );
    }

    fn save_agent_profile(
        &mut self,
        draft: AgentProfileDraft,
        confirmed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(observed) = self
            .agent_profiles_ui
            .editor
            .as_ref()
            .map(|editor| editor.observed.clone())
        else {
            return;
        };
        if !self.agent_profiles_ready() {
            return;
        }
        let Some(bridge) = self.agent_profile_bridge(cx) else { return };
        self.agent_profiles_ui.busy = true;
        self.agent_profiles_ui.error = None;
        let request = self.agent_profiles_ui.request;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.save_agent_profile_document(observed.as_ref(), &draft, confirmed)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let locale = view.settings_menu_locale;
                let ui = &mut view.agent_profiles_ui;
                ui.busy = false;
                match result {
                    Ok(saved) => {
                        if let Some(editor) =
                            ui.editor.as_mut().filter(|_| ui.request == request)
                        {
                            editor.observed = Some(saved.document);
                        }
                        ui.error = saved.incomplete.map(|error| {
                            format!(
                                "{} {error}",
                                tr(locale, "The command and custom prompt were not saved.")
                            )
                        });
                        if ui.error.is_none() {
                            view.show_toast(
                                ToastTone::Success,
                                tr(locale, "Agent profile saved"),
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        let title = tr(locale, "Could not save the agent profile.");
                        ui.error = Some(format!("{title} {error}"));
                    }
                }
                view.refresh_agent_profiles(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn clone_agent_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.agent_profiles.iter().find(|row| row.id == id).cloned() else {
            return;
        };
        self.run_agent_profile_change(
            "Could not clone the agent profile.",
            "Agent profile cloned",
            move |bridge, rows| {
                let name =
                    alera_gpui_desktop::agent_profiles::suggest_clone_name(&source, rows)?;
                bridge.clone_agent_profile(&source, &name).map(|row| Some(row.id))
            },
            cx,
        );
    }

    fn move_agent_profile(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(id) = self
            .agent_profiles_ui
            .editor
            .as_ref()
            .and_then(|editor| editor.selected_id())
            .map(str::to_owned)
        else {
            return;
        };
        self.run_agent_profile_change(
            "Could not change the profile order.",
            "",
            move |bridge, rows| bridge.move_agent_profile(rows, &id, up).map(|_| None),
            cx,
        );
    }

    /// One Host change at a time. `change` returns the profile to open next;
    /// the list is read again afterwards in every case.
    fn run_agent_profile_change(
        &mut self,
        failure: &'static str,
        success: &'static str,
        change: impl FnOnce(&RuntimeCliBridge, &[AgentProfileRow]) -> std::io::Result<Option<String>>
            + Send
            + 'static,
        cx: &mut Context<Self>,
    ) {
        if !self.agent_profiles_ready() {
            return;
        }
        let Some(bridge) = self.agent_profile_bridge(cx) else { return };
        let rows = self.agent_profiles.clone();
        self.agent_profiles_ui.busy = true;
        self.agent_profiles_ui.error = None;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let opened = change(&bridge, &rows)?;
                    // Read back at once, so the editor opens the saved revision.
                    let rows = bridge.list_agent_profiles().ok();
                    Ok::<_, std::io::Error>((opened, rows))
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let locale = view.settings_menu_locale;
                view.agent_profiles_ui.busy = false;
                match result {
                    Ok((opened, rows)) => {
                        let Some(rows) = rows else {
                            view.refresh_agent_profiles(cx);
                            return;
                        };
                        view.agent_profiles = rows;
                        if !success.is_empty() {
                            view.show_toast(ToastTone::Success, tr(locale, success), cx);
                        }
                        match opened {
                            Some(id) => view.open_agent_profile(id, cx),
                            None => view.sync_agent_profile_editor(cx),
                        }
                    }
                    Err(error) => {
                        view.agent_profiles_ui.error =
                            Some(format!("{} {error}", tr(locale, failure)));
                        view.refresh_agent_profiles(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change_native_default_agent_profile(
        &mut self,
        next: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.change_shared_desktop_setting(
            "agents.defaultAgentProfileId",
            serde_json::json!(next),
            cx,
        );
    }

    /// Reads what still uses the profile first; the Host checks it again.
    fn request_agent_profile_removal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agent_profiles_ready() {
            return;
        }
        let Some((id, revision, name)) = self
            .agent_profiles_ui
            .editor
            .as_ref()
            .and_then(|editor| editor.observed.as_ref())
            .map(|document| {
                (document.id.clone(), document.revision, document.draft.name.clone())
            })
        else {
            return;
        };
        let Some(bridge) = self.agent_profile_bridge(cx) else { return };
        self.agent_profiles_ui.busy = true;
        self.agent_profiles_ui.error = None;
        cx.spawn_in(window, async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.preview_agent_profile_removal(&id, revision) })
                .await;
            let _ = owner.update_in(cx, |view, window, cx| {
                view.agent_profiles_ui.busy = false;
                match result {
                    Ok(impact) => view.confirm_agent_profile_removal(name, impact, window, cx),
                    Err(error) => {
                        let title =
                            tr(view.settings_menu_locale, "Could not delete the agent profile.");
                        view.agent_profiles_ui.error = Some(format!("{title} {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm_agent_profile_removal(
        &mut self,
        name: String,
        impact: alera_gpui_desktop::agent_profiles::AgentProfileRemovalImpact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        if impact.has_blocking_references() {
            let message = tr(locale, "{name} is still used by {automations} automations, {tabs} tabs and {runs} execution policy runs. Remove these references before deleting it.")
                .replace("{name}", &name)
                .replace("{automations}", &impact.automation_count.to_string())
                .replace("{tabs}", &impact.tab_count.to_string())
                .replace("{runs}", &impact.execution_policy_count.to_string());
            let title = tr(locale, "Agent Profile In Use");
            let close = tr(locale, "Close");
            window.open_alert_dialog(cx, move |dialog, _, _| {
                dialog
                    .title(title.clone())
                    .width(px(420.))
                    .ok_text(close.clone())
                    .description(div().text_sm().child(message.clone()))
            });
            return;
        }
        let mut message = tr(locale, "{name} will be deleted. This cannot be undone.")
            .replace("{name}", &name);
        for (used, note) in [
            (impact.is_default, "The default agent profile will be cleared."),
            (impact.has_automation_policy, "Its automation permissions will be cleared."),
        ] {
            if used {
                message = format!("{message} {}", tr(locale, note));
            }
        }
        confirm_settings_action(
            tr(locale, "Delete Agent Profile?"),
            message,
            tr(locale, "Delete"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                let impact = impact.clone();
                view.run_agent_profile_change(
                    "Could not delete the agent profile.",
                    "Agent profile deleted",
                    move |bridge, _| bridge.remove_agent_profile(&impact).map(|()| None),
                    cx,
                );
                view.refresh_shared_desktop_settings(cx);
            },
            window,
            cx,
        );
    }

    /// Run the command in a normal terminal, where a sign-in prompt can be
    /// answered. The Host creates the terminal before the command is typed.
    fn test_agent_profile_command(
        &mut self,
        command: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.open_terminal_with_command(command, cx) {
            Ok(()) => self.dismiss_native_settings(window, cx),
            Err(why) => {
                self.agent_profiles_ui.error = Some(tr(self.settings_menu_locale, why));
                cx.notify();
            }
        }
    }

    /// Creates a terminal in the shown worktree and types the command there.
    pub(super) fn open_terminal_with_command(
        &mut self,
        command: String,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let target = PaneAttachGuard::capture(
            self.workspace_generation,
            PaneSlot::Primary,
            &self.mixed_panes,
        );
        let Some(target) = target.filter(|_| !self.terminal_create_flow.is_active()) else {
            return Err("Finish opening the other terminal, then try again.");
        };
        self.create_host_terminal_in_pane(target, cx);
        match self.terminal_create_pane.as_mut() {
            Some(pending) if self.terminal_create_flow.is_active() => {
                pending.initial_command = Some(command);
                Ok(())
            }
            _ => Err("Could not open a terminal for this command."),
        }
    }

    /// Type the reviewed command into the terminal that was created for it.
    pub(super) fn run_command_in_new_terminal(
        &mut self,
        handle: String,
        command: String,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self.runtime_bridge.clone() else { return };
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.write_terminal(&handle, &command, true) })
                .await;
            if let Err(error) = result {
                let _ = owner.update(cx, |view, cx| {
                    let title = tr(view.settings_menu_locale, "Could not run the command.");
                    view.show_toast(ToastTone::Error, format!("{title} {error}"), cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn draft(config: serde_json::Value) -> AgentProfileDraft {
        AgentProfileDraft {
            agent_type: "codex".into(),
            managed: true,
            managed_config: config.as_object().cloned().unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn only_newly_reduced_protections_ask_again() {
        let codex = agent_descriptor("codex").unwrap();
        let bypass = draft(json!({"bypassApprovalsAndSandbox": true}));
        assert!(new_risks(None, &bypass, codex));
        assert!(!new_risks(Some(&bypass), &bypass, codex));
        assert!(!new_risks(Some(&bypass), &draft(json!({})), codex));
        let mut command = bypass.clone();
        command.managed = false;
        assert!(!new_risks(None, &command, codex));
    }

    #[test]
    fn every_adapter_text_option_appears_once() {
        for agent in AGENT_DESCRIPTORS {
            let keys = text_options(agent);
            let unique = keys.iter().map(|(key, _)| key).collect::<std::collections::BTreeSet<_>>();
            assert_eq!(unique.len(), keys.len(), "{}", agent.id);
        }
    }
}
