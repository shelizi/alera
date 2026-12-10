//! Host-authoritative Text Actions settings pane. No speculative local
//! mutations: the Host revision must match and the CLI returns readback.
use super::*;
use alera_gpui_desktop::text_action_bridge::{
    TextActionConfig, TextActionEdit, TextActionSettingsSnapshot,
};
use std::sync::atomic::AtomicBool;
use gpui_kit::component::switch::Switch;

struct Draft {
    revision: i64,
    id: Option<String>,
    enabled: bool,
}

pub(super) struct TextActionSettingsUi {
    snapshot: Option<TextActionSettingsSnapshot>,
    busy: bool,
    request: u64,
    status: String,
    draft: Option<Draft>,
    confirm_delete: Option<String>,
    name: Entity<QuickOpenInput>,
    prompt: Entity<QuickOpenInput>,
}

impl TextActionSettingsUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let name = cx.new(|cx| QuickOpenInput::with_placeholder("Action name", cx));
        let prompt = cx.new(|cx| QuickOpenInput::text_action_prompt(cx));
        Self {
            snapshot: None,
            busy: false,
            request: 0,
            status: String::new(),
            draft: None,
            confirm_delete: None,
            name,
            prompt,
        }
    }
}

impl Workbench {
    pub(super) fn refresh_text_action_settings(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.text_action_settings;
        if state.busy || state.draft.is_some() {
            return;
        }
        state.busy = true;
        state.confirm_delete = None;
        state.request = state.request.wrapping_add(1);
        let request = state.request;
        state.status = "Loading Classic Text Actions…".into();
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
                        state.status = format!(
                            "{} action(s) · Host revision {}",
                            snapshot.actions.len(),
                            snapshot.revision
                        );
                        state.snapshot = Some(snapshot);
                    }
                    Err(error) => {
                        state.snapshot = None;
                        state.status = format!("Text Actions unavailable: {error}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn begin_text_action_draft(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let state = &mut self.text_action_settings;
        if state.busy || state.draft.is_some() {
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
            state.status = "This action exceeds Native edit limits; edit it in Classic".into();
            cx.notify();
            return;
        }
        if !state.name.update(cx, |input, cx| input.set_query(name, cx))
            || !state
                .prompt
                .update(cx, |input, cx| input.set_query(prompt, cx))
        {
            state.status = "Could not open action draft".into();
            cx.notify();
            return;
        }
        state.confirm_delete = None;
        state.draft = Some(Draft {
            revision: snapshot.revision,
            id,
            enabled: action.as_ref().is_none_or(|action| action.enabled),
        });
        cx.notify();
    }

    fn cancel_text_action_draft(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.text_action_settings;
        if state.busy {
            return;
        }
        state.draft = None;
        state.confirm_delete = None;
        state.name.update(cx, |input, cx| input.clear(cx));
        state.prompt.update(cx, |input, cx| input.clear(cx));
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
            state.status = "Finish IME composition before saving".into();
            cx.notify();
            return;
        }
        let name = state.name.read(cx).query().trim().to_owned();
        let prompt = state.prompt.read(cx).query().trim().to_owned();
        if name.is_empty() || prompt.is_empty() {
            state.status = "Action name and instruction are required".into();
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
        state.busy = true;
        state.confirm_delete = None;
        state.request = state.request.wrapping_add(1);
        let request = state.request;
        state.status = "Saving through Runtime Host…".into();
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
                        state.status = format!("Saved · Host revision {}", snapshot.revision);
                        state.snapshot = Some(snapshot);
                        state.draft = None;
                        state.name.update(cx, |input, cx| input.clear(cx));
                        state.prompt.update(cx, |input, cx| input.clear(cx));
                    }
                    Err(error) => {
                        // A timeout or conflict has uncertain readback. Never
                        // retry against the old revision or silently erase a draft.
                        state.snapshot = None;
                        state.status = format!("Save not confirmed: {error}. Cancel draft and refresh before retrying.");
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn render_text_action_settings_row(
        &self,
        action: &TextActionConfig,
        index: usize,
        count: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let state = &self.text_action_settings;
        let ready = !state.busy && state.draft.is_none();
        let revision = state.snapshot.as_ref().map(|snapshot| snapshot.revision);
        let edit_id = action.id.clone();
        let delete_id = action.id.clone();
        let confirmed = state.confirm_delete.as_deref() == Some(action.id.as_str());
        let up_id = action.id.clone();
        let down_id = action.id.clone();
        let agent = action
            .agent_override
            .as_deref()
            .unwrap_or("Inherit AI Assist");
        let model = action.model_override.as_deref().unwrap_or("Default model");
        div()
            .id(("native-text-action-row", index))
            .px_2()
            .py_2()
            .border_b_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(action.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(if action.enabled {
                                "Enabled"
                            } else {
                                "Disabled"
                            }),
                    )
                    .child(
                        native_components::compact_action(
                            ("text-action-up", index),
                            "↑",
                            ready && index > 0,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if view
                                .text_action_settings
                                .snapshot
                                .as_ref()
                                .map(|s| s.revision)
                                == revision
                                && view.text_action_settings.draft.is_none()
                            {
                                view.apply_text_action_edit(
                                    TextActionEdit::Move {
                                        id: up_id.clone(),
                                        direction: -1,
                                    },
                                    cx,
                                );
                            }
                        })),
                    )
                    .child(
                        native_components::compact_action(
                            ("text-action-down", index),
                            "↓",
                            ready && index + 1 < count,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if view
                                .text_action_settings
                                .snapshot
                                .as_ref()
                                .map(|s| s.revision)
                                == revision
                                && view.text_action_settings.draft.is_none()
                            {
                                view.apply_text_action_edit(
                                    TextActionEdit::Move {
                                        id: down_id.clone(),
                                        direction: 1,
                                    },
                                    cx,
                                );
                            }
                        })),
                    )
                    .child(
                        native_components::compact_action(
                            ("text-action-edit", index),
                            "Edit",
                            ready,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if view
                                .text_action_settings
                                .snapshot
                                .as_ref()
                                .map(|s| s.revision)
                                == revision
                            {
                                view.begin_text_action_draft(Some(edit_id.clone()), cx);
                            }
                        })),
                    )
                    .child(
                        native_components::compact_action(
                            ("text-action-remove", index),
                            if confirmed {
                                "Confirm delete"
                            } else {
                                "Delete"
                            },
                            ready,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let state = &mut view.text_action_settings;
                            if state.busy
                                || state.draft.is_some()
                                || state.snapshot.as_ref().map(|s| s.revision) != revision
                            {
                                return;
                            }
                            if state.confirm_delete.as_deref() == Some(delete_id.as_str()) {
                                view.apply_text_action_edit(
                                    TextActionEdit::Delete {
                                        id: delete_id.clone(),
                                    },
                                    cx,
                                );
                            } else {
                                state.confirm_delete = Some(delete_id.clone());
                                state.status = "Click Confirm delete to remove this action".into();
                                cx.notify();
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .truncate()
                    .child(format!("{agent} · {model}")),
            )
            .into_any_element()
    }

    pub(super) fn render_text_action_settings(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = &self.text_action_settings;
        let ready = !state.busy && state.draft.is_none();
        let count = state.snapshot.as_ref().map_or(0, |s| s.actions.len());
        let mut panel = div()
            .id("native-text-action-settings")
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().child("Text Actions"))
                    .child(
                        native_components::compact_action("text-actions-refresh", "Refresh", ready)
                            .on_click(
                                cx.listener(|view, _, _, cx| view.refresh_text_action_settings(cx)),
                            ),
                    )
                    .child(
                        native_components::compact_action(
                            "text-actions-add",
                            "+ New action",
                            ready && state.snapshot.is_some() && count < 256,
                        )
                        .on_click(
                            cx.listener(|view, _, _, cx| view.begin_text_action_draft(None, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(if state.status.is_empty() {
                        "Load the Classic Runtime Host configuration".to_owned()
                    } else {
                        state.status.clone()
                    }),
            );
        if let Some(snapshot) = state.snapshot.as_ref() {
            if snapshot.actions.is_empty() {
                panel = panel.child(
                    div()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child("No Text Actions"),
                );
            }
            for (index, action) in snapshot.actions.iter().enumerate() {
                panel = panel.child(self.render_text_action_settings_row(action, index, count, cx));
            }
        }
        if let Some(draft) = state.draft.as_ref().filter(|_| !state.busy) {
            panel = panel.child(div().p_2().border_1().border_color(rgb(BORDER)).rounded_md().flex().flex_col().gap_2()
                .child(div().text_sm().child(if draft.id.is_some() {"Edit action"} else {"Create action"}))
                .child(state.name.clone())
                .child(state.prompt.clone())
                .child(div().text_xs().text_color(rgb(MUTED)).child("Existing Agent, Model and Reasoning overrides are preserved; new actions inherit AI Assist."))
                .when(draft.id.is_some(), |panel| panel.child(Switch::new("text-action-enabled")
                    .label("Enabled").checked(draft.enabled)
                    .on_change(cx.listener(|view, next, _, cx| {
                        if !view.text_action_settings.busy {
                            if let Some(draft) = view.text_action_settings.draft.as_mut() {draft.enabled = *next;}
                            cx.notify();
                        }
                    }))))
                .child(div().flex().items_center().gap_2()
                    .child(native_components::compact_action("text-action-save", "Save", !state.busy && state.snapshot.is_some())
                        .on_click(cx.listener(|view, _, window, cx| view.save_text_action_draft(window,cx))))
                    .child(native_components::compact_action("text-action-cancel", "Cancel", !state.busy)
                        .on_click(cx.listener(|view, _, _, cx| view.cancel_text_action_draft(cx))))));
        }
        panel.into_any_element()
    }
}
