//! Host-authoritative Text Actions settings pane. No speculative local
//! mutations: the Host revision must match and the CLI returns readback.
use super::*;
use alera_gpui_desktop::text_action_bridge::{
    TextActionConfig, TextActionEdit, TextActionSettingsSnapshot,
};
use std::sync::atomic::AtomicBool;

#[path = "native_settings_text_actions_ui.rs"]
mod native_settings_text_actions_ui;

struct Draft {
    revision: i64,
    id: Option<String>,
    enabled: bool,
    /// Name, prompt and switch as saved, to notice unsaved edits.
    original: (String, String, bool),
}

pub(super) struct TextActionSettingsUi {
    snapshot: Option<TextActionSettingsSnapshot>,
    busy: bool,
    request: u64,
    status: String,
    draft: Option<Draft>,
    name: Entity<QuickOpenInput>,
    prompt: Entity<QuickOpenInput>,
}

impl TextActionSettingsUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let name = cx.new(|cx| QuickOpenInput::with_placeholder("", cx));
        let prompt = cx.new(QuickOpenInput::text_action_prompt);
        for input in [&name, &prompt] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        Self {
            snapshot: None,
            busy: false,
            request: 0,
            status: String::new(),
            draft: None,
            name,
            prompt,
        }
    }
}

impl Workbench {
    pub(super) fn refresh_text_action_settings(&mut self, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let changed = self.text_action_draft_changed(cx);
        let state = &mut self.text_action_settings;
        if state.busy || changed {
            return;
        }
        let selected = state.draft.as_ref().and_then(|draft| draft.id.clone());
        let hint = tr(locale, "Describe the replacement to generate.");
        state.prompt.update(cx, |input, cx| input.set_placeholder(hint, cx));
        state.busy = true;
        state.request = state.request.wrapping_add(1);
        let request = state.request;
        state.status = "Loading...".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    RuntimeCliBridge::discover()?.text_action_settings(&AtomicBool::new(false))
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.text_action_settings;
                if state.request != request {
                    return;
                }
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.status.clear();
                        state.snapshot = Some(snapshot);
                        view.sync_text_action_draft(selected, cx);
                    }
                    Err(error) => {
                        state.snapshot = None;
                        state.status = format!("{} {error}", tr(locale, "Could not load the text actions."));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn begin_text_action_draft(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let state = &mut self.text_action_settings;
        if state.busy {
            return;
        }
        let Some(snapshot) = state.snapshot.as_ref() else {
            return;
        };
        let action = match id.as_deref() {
            Some(id) => {
                let Some(action) = snapshot.actions.iter().find(|action| action.id == id) else {
                    return;
                };
                Some(action.clone())
            }
            None => None,
        };
        let name = action.as_ref().map_or("", |action| action.name.as_str());
        let prompt = action.as_ref().map_or("", |action| action.prompt.as_str());
        if name.len() > 512 || prompt.len() > 16 * 1024 {
            state.draft = None;
            state.status = "This action is too long for this editor. Edit it in Alera Classic.".into();
            cx.notify();
            return;
        }
        if !state.name.update(cx, |input, cx| input.set_query(name, cx))
            || !state
                .prompt
                .update(cx, |input, cx| input.set_query(prompt, cx))
        {
            state.draft = None;
            state.status = "This action cannot be edited here. Edit it in Alera Classic.".into();
            cx.notify();
            return;
        }
        state.status.clear();
        state.draft = Some(Draft {
            revision: snapshot.revision,
            id,
            enabled: action.as_ref().is_none_or(|action| action.enabled),
            original: (
                name.to_owned(),
                prompt.to_owned(),
                action.as_ref().is_none_or(|action| action.enabled),
            ),
        });
        cx.notify();
    }

    fn save_text_action_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.text_action_settings;
        if state.busy || state.snapshot.is_none() {
            return;
        }
        let Some(draft) = state.draft.as_ref() else {
            return;
        };
        if state.snapshot.as_ref().map(|snapshot| snapshot.revision) != Some(draft.revision) {
            return;
        }
        if !state
            .name
            .update(cx, |input, cx| input.form_action_ready(window, cx))
            || !state
                .prompt
                .update(cx, |input, cx| input.form_action_ready(window, cx))
        {
            state.status = "Finish typing before saving.".into();
            cx.notify();
            return;
        }
        let name = state.name.read(cx).query().trim().to_owned();
        let prompt = state.prompt.read(cx).query().trim().to_owned();
        if name.is_empty() || prompt.is_empty() {
            state.status = "Name and prompt are required.".into();
            cx.notify();
            return;
        }
        let edit = match draft.id.as_ref() {
            Some(id) => TextActionEdit::Update {
                id: id.clone(),
                name,
                prompt,
                enabled: draft.enabled,
            },
            None => TextActionEdit::Create { name, prompt },
        };
        self.apply_text_action_edit(edit, cx);
    }

    fn apply_text_action_edit(&mut self, edit: TextActionEdit, cx: &mut Context<Self>) {
        let state = &mut self.text_action_settings;
        if state.busy || self.settings_section.is_none() {
            return;
        }
        let Some(snapshot) = state.snapshot.as_ref() else {
            return;
        };
        let revision = snapshot.revision;
        let known = snapshot
            .actions
            .iter()
            .map(|action| action.id.clone())
            .collect::<Vec<_>>();
        let selected = state.draft.as_ref().and_then(|draft| draft.id.clone());
        state.busy = true;
        state.request = state.request.wrapping_add(1);
        let request = state.request;
        state.status = "Saving".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                RuntimeCliBridge::discover()?.edit_text_action_settings(revision, &edit)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.text_action_settings;
                if state.request != request { return; }
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.status.clear();
                        let created = snapshot
                            .actions
                            .iter()
                            .map(|action| &action.id)
                            .find(|id| !known.contains(id))
                            .cloned();
                        state.snapshot = Some(snapshot);
                        view.sync_text_action_draft(created.or(selected), cx);
                    }
                    Err(error) => {
                        // A timeout or conflict has uncertain readback. Never
                        // retry against the old revision or silently erase a draft.
                        state.snapshot = None;
                        state.status = format!(
                            "{} {error}",
                            tr(view.settings_menu_locale, "The change was not confirmed. Refresh before trying again."),
                        );
                    }
                }
                cx.notify();
            });
        }).detach();
    }
}
