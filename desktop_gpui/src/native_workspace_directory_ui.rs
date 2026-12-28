//! Classic's workspace storage root is owned by the existing Runtime Host.
//! Only future linked workspaces use the new setting; nothing is moved here.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorkspaceDirectorySnapshot {
    revision: i64,
    directory: Option<String>,
}

impl WorkspaceDirectorySnapshot {
    fn parse(value: &serde_json::Value) -> std::io::Result<Self> {
        let invalid = || std::io::Error::other("Invalid workspace directory readback");
        let revision = value.get("revision").and_then(serde_json::Value::as_i64)
            .filter(|revision| *revision >= 0).ok_or_else(invalid)?;
        let directory = match value.get("workspaceDirectory") {
            Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(path)) if !path.trim().is_empty()
                && path.len() <= 4096 && !path.chars().any(char::is_control) => Some(path.clone()),
            _ => return Err(invalid()),
        };
        Ok(Self { revision, directory })
    }
}

fn directory_draft(text: &str) -> Result<Option<String>, &'static str> {
    if text.len() > 4096 || text.chars().any(char::is_control) {
        return Err("Invalid workspace directory");
    }
    let text = text.trim();
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

pub(super) struct WorkspaceDirectoryUi {
    input: Entity<QuickOpenInput>,
    observed: Option<WorkspaceDirectorySnapshot>,
    busy: bool,
    picking: bool,
    status: String,
}

impl WorkspaceDirectoryUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| QuickOpenInput::with_placeholder("~/.alera/workspaces", cx));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self { input, observed: None, busy: false, picking: false, status: String::new() }
    }

    fn install(&mut self, snapshot: WorkspaceDirectorySnapshot, cx: &mut Context<Workbench>) {
        self.input.update(cx, |input, cx| input.set_query(snapshot.directory.as_deref().unwrap_or(""), cx));
        self.observed = Some(snapshot);
    }
}

impl Workbench {
    pub(super) fn refresh_workspace_directory(&mut self, cx: &mut Context<Self>) {
        if self.workspace_directory_ui.busy || self.workspace_directory_ui.picking {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.workspace_directory_ui.observed = None;
            self.workspace_directory_ui.status = "Runtime Host unavailable".into();
            cx.notify();
            return;
        };
        self.workspace_directory_ui.busy = true;
        self.workspace_directory_ui.observed = None;
        self.workspace_directory_ui.status = "Reading workspace directory…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                bridge.workspace_directory_snapshot().and_then(|value| WorkspaceDirectorySnapshot::parse(&value))
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.workspace_directory_ui;
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.install(snapshot, cx);
                        state.status.clear();
                    }
                    Err(_) => state.status = "Workspace directory unavailable; refresh to try again.".into(),
                }
                cx.notify();
            });
        }).detach();
    }

    fn save_workspace_directory(&mut self, default: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_section.as_deref() != Some("application") { return; }
        let state = &mut self.workspace_directory_ui;
        if state.busy || state.picking { return; }
        let Some(observed) = state.observed.clone() else { return; };
        if !state.input.update(cx, |input, cx| input.form_action_ready(window, cx)) { return; }
        let next = if default { None } else {
            match directory_draft(state.input.read(cx).query()) {
                Ok(value) => value,
                Err(error) => { state.status = error.into(); cx.notify(); return; }
            }
        };
        if observed.directory == next {
            state.install(observed, cx);
            state.status = "Workspace directory unchanged.".into();
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else { return; };
        state.busy = true;
        state.status = "Saving through Runtime Host…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let value = bridge.workspace_directory_set(observed.revision, next.as_deref())?;
                let snapshot = WorkspaceDirectorySnapshot::parse(&value)?;
                if snapshot.directory != next || observed.revision.checked_add(1) != Some(snapshot.revision) {
                    return Err(std::io::Error::other("Workspace directory write not confirmed"));
                }
                Ok(snapshot)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.workspace_directory_ui;
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.install(snapshot, cx);
                        state.status = "Saved. Existing workspaces are not moved.".into();
                    }
                    Err(_) => {
                        state.observed = None;
                        state.status = "Save not confirmed. Refresh the Host setting before retrying.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn browse_workspace_directory(&mut self, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let state = &mut self.workspace_directory_ui;
        if state.busy || state.picking || state.observed.is_none() { return; }
        state.picking = true;
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false, directories: true, multiple: false,
            prompt: Some(tr(locale, "Use as workspace directory").into()),
        });
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = selection.await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.workspace_directory_ui;
                state.picking = false;
                if view.settings_section.as_deref() != Some("application") {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            match path.to_str() {
                                Some(path) if directory_draft(path).is_ok() => {
                                    if state.input.update(cx, |input, cx| input.set_query(path, cx)) {
                                        state.status = "Review the selected folder and save.".into();
                                    } else {
                                        state.status = "Selected path could not be entered.".into();
                                    }
                                }
                                _ => state.status = "Selected path is invalid or not UTF-8.".into(),
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => state.status = "Directory picker unavailable.".into(),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_workspace_directory(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = &self.workspace_directory_ui;
        let ready = state.observed.is_some() && !state.busy && !state.picking;
        let changed = state.observed.as_ref().is_some_and(|snapshot|
            directory_draft(state.input.read(cx).query()).is_ok_and(|next| next != snapshot.directory));
        let locale = self.settings_menu_locale;
        div().p_4().flex().flex_col().gap_2()
            .child(native_settings_row::setting_text(tr(locale, "Workspace Directory"), tr(locale,
                "Where new linked workspaces are created on disk. Existing workspaces are not moved. Leave empty to use the default (~/.alera/workspaces).")))
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(TOOLBAR)).px_2()
                    .child(state.input.clone()))
                .child(native_components::action_button("workspace-directory-browse", tr(locale, "Browse"), false, false)
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, _, cx| view.browse_workspace_directory(cx)))))
            .when(changed || state.observed.is_none(), |panel| panel.child(div().flex().justify_end().gap_2()
                .when(state.observed.is_none(), |row| row.child(
                    native_components::compact_action("workspace-directory-refresh", tr(locale, "Refresh"), !state.busy && !state.picking)
                        .on_click(cx.listener(|view, _, _, cx| view.refresh_workspace_directory(cx)))))
                .when(changed, |row| row.child(
                    native_components::action_button("workspace-directory-save", tr(locale, "Save"), true, false)
                        .disabled(!ready)
                        .on_click(cx.listener(|view, _, window, cx| view.save_workspace_directory(false, window, cx)))))))
            .when(!state.status.is_empty(), |panel| panel.child(native_settings_row::setting_note(tr_message(locale, &state.status))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_directory_accepts_default_unicode_and_rejects_invalid_values() {
        assert_eq!(directory_draft("  ").unwrap(), None);
        assert_eq!(directory_draft(" D:\\工作區 ").unwrap().as_deref(), Some("D:\\工作區"));
        assert!(directory_draft("a\nb").is_err());
        assert!(WorkspaceDirectorySnapshot::parse(&serde_json::json!({"revision": 7, "workspaceDirectory": null})).is_ok());
        assert!(WorkspaceDirectorySnapshot::parse(&serde_json::json!({"revision": -1, "workspaceDirectory": null})).is_err());
        assert!(WorkspaceDirectorySnapshot::parse(&serde_json::json!({"revision": 7})).is_err());
    }
}
