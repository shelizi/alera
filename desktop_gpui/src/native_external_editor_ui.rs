//! Native-only executable overrides, workspace mode and explicit version
//! check. The existing Host-owned editor choice is intentionally separate.
use super::*;
use alera_gpui_desktop::git_external_open::{
    check_local_external_editor, checked_local_editor_override, default_external_code_path,
    prepare_default_external_code_file_at, CodeOpenTarget, LocalExternalEditorSettings,
    LocalExternalFileLaunch, WorkspaceExternalEditorLaunch,
};

/// Explicit menu choices carry their original target type and Git row owner.
/// In particular, a disappeared file must not be reinterpreted as a folder.
#[derive(Clone)]
pub(super) enum SelectedExternalEditorTarget {
    File(PathBuf),
    Directory(PathBuf),
    /// `relative` names the file in the workspace, `row` in its repository.
    GitChange { row: alera_gpui_desktop::git_inspect::GitChangeRow, relative: PathBuf },
    EditorTab {
        identity: WorkbenchTabIdentity,
        pane: PaneSlot,
        relative: PathBuf,
        generation: u64,
    },
    QuickOpen {
        input: gpui::EntityId,
        query: String,
        relative: PathBuf,
    },
}

impl SelectedExternalEditorTarget {
    pub(super) fn relative(&self) -> &Path {
        match self {
            Self::File(path) | Self::Directory(path) => path,
            Self::GitChange { relative, .. }
            | Self::EditorTab { relative, .. }
            | Self::QuickOpen { relative, .. } => relative,
        }
    }

    pub(super) fn is_directory(&self) -> bool {
        matches!(self, Self::Directory(_))
    }

    pub(super) fn current(&self, view: &Workbench, cx: &App) -> bool {
        if view.settings_section.is_some() {
            return false;
        }
        match self {
            Self::GitChange { row, relative } => {
                if view.git_workspace_path(&row.relative) != *relative {
                    return false;
                }
                let mut options = view.git_sidebar_options.clone();
                options.filter = view.git_filter_input.read(cx).query().to_owned();
                view.git_snapshot.as_ref().is_some_and(|snapshot| {
                    layout_git_sidebar(&snapshot.visible_rows(""), &options)
                        .visible_files()
                        .contains(row)
                })
            }
            Self::EditorTab { identity, pane, relative, generation } => {
                view.mixed_tab_menu_target_is_current(identity, *pane, *generation, cx)
                    && view.mixed_editor_file(identity, cx).as_deref() == Some(view.model.root().join(relative).as_path())
            }
            Self::QuickOpen { input, query, relative } => {
                view.explorer_action.is_none()
                    && view.quick_open.as_ref().is_some_and(|field| {
                        field.entity_id() == *input && field.read(cx).query() == query && !field.read(cx).composing()
                    })
                    && view.quick_open_matches(query).contains(&view.model.root().join(relative))
            }
            Self::File(_) | Self::Directory(_) => true,
        }
    }
}

#[derive(Clone)]
enum LocalExternalOpenRequest {
    PreferredFiles { paths: Vec<PathBuf>, skip_missing: bool },
    Selected(SelectedExternalEditorTarget),
}

impl LocalExternalOpenRequest {
    fn skip_missing(&self) -> bool {
        matches!(self, Self::PreferredFiles { skip_missing: true, .. })
    }

    fn current(&self, view: &Workbench, cx: &mut Context<Workbench>) -> bool {
        match self {
            Self::PreferredFiles { .. } => true,
            Self::Selected(target) => target.current(view, cx),
        }
    }
}

enum PreparedLocalExternalOpen {
    Files(LocalExternalFileLaunch),
    Directory(WorkspaceExternalEditorLaunch),
}

impl PreparedLocalExternalOpen {
    fn launch(self) -> Result<String, String> {
        let name = |editor| if editor == "zed" { "Zed" } else { "VS Code" };
        match self {
            Self::Files(plan) => {
                plan.launch()?;
                Ok(format!("Opened {} file(s) in {}", plan.targets.len(), name(plan.editor)))
            }
            Self::Directory(plan) => {
                plan.launch()?;
                Ok(format!("Opened folder in {}", name(plan.editor)))
            }
        }
    }
}

/// Each implicit activation retains its original UI owner until the worker
/// returns. Explicit Git, replace and semantic-navigation actions bypass it.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum CodeOpenSource {
    Explorer,
    QuickOpen { input: gpui::EntityId, query: String },
    Search { hit: WorktreeContentMatch, ticket: u64, inputs: (String, String, String) },
}

impl CodeOpenSource {
    fn current(&self, view: &Workbench, path: &Path, generation: u64,
        window: &mut Window, cx: &mut Context<Workbench>) -> bool {
        match self {
            Self::Explorer => view.explorer_selection.as_deref() == Some(path)
                && view.right_sidebar_visible && view.right_sidebar_view == RightSidebarView::Explorer
                && view.settings_section.is_none() && view.quick_open.is_none()
                && !window.has_active_dialog(cx),
            Self::QuickOpen { input, query } => {
                view.quick_open_input_is_current(*input, generation, query, window, cx)
                    && view.quick_open_matches(query).iter().any(|candidate| candidate == path)
            }
            Self::Search { hit, ticket, inputs } => view.content_request == *ticket
                && view.right_sidebar_visible && view.right_sidebar_view == RightSidebarView::Search
                && view.content_search_input_snapshot(cx) == *inputs
                && !view.content_search_inputs_composing(cx)
                && view.workspace_replace.is_none() && view.settings_section.is_none()
                && view.quick_open.is_none() && !window.has_active_dialog(cx)
                && view.content_matches.iter().any(|item| item == hit)
                && !view.worktree_removals.iter().any(|target| hit.root.starts_with(target))
                && hit.checked_path().is_ok_and(|checked| checked == path),
        }
    }

    fn open_internal(&self, view: &mut Workbench, path: &Path,
        window: &mut Window, cx: &mut Context<Workbench>) -> bool {
        match self {
            Self::Explorer => {
                view.click_explorer_file_internal(path, window, cx);
                view.editor_instance_for_path(path, cx).is_some()
                    || view.detached_editor_for_path(path, cx).is_some()
            }
            Self::QuickOpen { .. } => view.choose_quick_open_path_internal(path, window, cx),
            Self::Search { hit, .. } => view.open_checked_search_hit(hit, window, cx),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct EditorDiscoveryKey {
    generation: u64,
    root: PathBuf,
    prefs: LocalExternalEditorSettings,
}

pub(super) struct ExternalEditorUi {
    input: Entity<QuickOpenInput>,
    draft: Option<&'static str>,
    expected: Option<LocalExternalEditorSettings>,
    busy: bool,
    status: String,
    version: String,
    implicit_request: u64,
    implicit_pending: Option<(u64, PathBuf, CodeOpenSource)>,
    implicit_last_launch: Option<(u64, PathBuf, std::time::Instant)>,
    discovery_pending: bool,
    discovered: Option<(EditorDiscoveryKey, std::time::Instant, Vec<&'static str>)>,
}

impl ExternalEditorUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            input: cx.new(|cx| QuickOpenInput::with_placeholder("Absolute executable path", cx)),
            draft: None,
            expected: None,
            busy: false,
            status: String::new(),
            version: String::new(),
            implicit_request: 0,
            implicit_pending: None,
            implicit_last_launch: None,
            discovery_pending: false,
            discovered: None,
        }
    }
}

impl Workbench {
    fn editor_discovery_key(&self) -> EditorDiscoveryKey {
        EditorDiscoveryKey {
            generation: self.workspace_generation,
            root: self.model.root().to_path_buf(),
            prefs: self.native_settings.external_editor_local.clone(),
        }
    }

    /// Prewarm without filesystem or executable probing on the UI thread.
    /// Keep at most one worker and discard results for changed settings.
    pub(super) fn refresh_external_editor_discovery(&mut self, cx: &mut Context<Self>) {
        if self.external_editor_ui.discovery_pending
            || self.external_editor_ui.busy
            || self.settings_shared_busy
            || self.settings_shared_error.is_some()
            || !matches!(self.settings_extra_values.get("editor.externalEditor")
                .and_then(serde_json::Value::as_str), Some("zed" | "vscode"))
        {
            return;
        }
        let key = self.editor_discovery_key();
        if self.external_editor_ui.discovered.as_ref().is_some_and(|(previous, time, _)| {
            previous == &key && time.elapsed() < std::time::Duration::from_secs(30)
        }) {
            return;
        }
        self.external_editor_ui.discovery_pending = true;
        let store = self.native_settings_store.clone();
        cx.spawn(async move |owner, cx| {
            let worker_key = key.clone();
            let installed = cx.background_spawn(async move {
                if store.is_some_and(|store| {
                    !store.read().is_ok_and(|saved| saved.external_editor_local == worker_key.prefs)
                }) {
                    return Vec::new();
                }
                alera_gpui_desktop::git_external_open::installed_local_external_editors(
                    &worker_key.root, &worker_key.prefs,
                )
            }).await;
            let _ = owner.update(cx, |view, cx| {
                view.external_editor_ui.discovery_pending = false;
                if view.editor_discovery_key() == key {
                    view.external_editor_ui.discovered = Some((key, std::time::Instant::now(), installed));
                }
                cx.notify();
            });
        }).detach();
    }

    /// Only display installations belonging to this exact workspace/settings.
    /// A cached answer is advisory and cannot bypass launch-time resolution.
    pub(super) fn installed_external_editor_menu_order(&self, preferred: &str) -> Option<Vec<&'static str>> {
        let key = self.editor_discovery_key();
        self.external_editor_ui.discovered.as_ref()
            .filter(|(previous, _, _)| previous == &key)
            .map(|(_, _, installed)| {
                alera_gpui_desktop::git_external_open::local_external_editor_menu_order(preferred, installed)
            })
    }

    fn begin_external_editor_override(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if self.external_editor_ui.busy {
            return;
        }
        let prefs = self.native_settings.external_editor_local.clone();
        let value = prefs
            .executable_paths
            .get(kind)
            .map(String::as_str)
            .unwrap_or("");
        if !self
            .external_editor_ui
            .input
            .update(cx, |input, cx| input.set_query(value, cx))
        {
            return;
        }
        self.external_editor_ui.draft = Some(kind);
        self.external_editor_ui.expected = Some(prefs);
        self.external_editor_ui.status.clear();
        cx.notify();
    }

    fn save_external_editor_override(
        &mut self,
        clear: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.external_editor_ui;
        if state.busy {
            return;
        }
        let (Some(kind), Some(expected)) = (state.draft, state.expected.clone()) else {
            return;
        };
        if !clear
            && !state
                .input
                .update(cx, |input, cx| input.form_action_ready(window, cx))
        {
            return;
        }
        let draft = state.input.read(cx).query().trim().to_owned();
        if !clear && draft.is_empty() {
            self.external_editor_ui.status =
                tr(self.settings_menu_locale, "Enter an executable path.");
            cx.notify();
            return;
        }
        let mut next = expected.clone();
        if clear {
            next.executable_paths.remove(kind);
        } else {
            next.executable_paths.insert(kind.into(), draft);
        }
        self.persist_external_editor_settings(expected, next, (!clear).then_some(kind), cx);
    }

    fn persist_external_editor_settings(
        &mut self,
        expected: LocalExternalEditorSettings,
        mut next: LocalExternalEditorSettings,
        normalize: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if self.external_editor_ui.busy {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            return;
        };
        let root = self.model.root().to_path_buf();
        self.external_editor_ui.busy = true;
        self.external_editor_ui.status.clear();
        self.external_editor_ui.version.clear();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    if let Some(kind) = normalize {
                        let path = next
                            .executable_paths
                            .get(kind)
                            .ok_or("Executable path missing")?;
                        let exact = checked_local_editor_override(path, &root)?;
                        next.executable_paths.insert(kind.into(), exact);
                    }
                    store
                        .compare_and_set_external_editor(&expected, &next, &root)
                        .map(|settings| settings.external_editor_local)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.external_editor_ui;
                state.busy = false;
                match result {
                    Ok(saved) => {
                        view.native_settings.external_editor_local = saved;
                        state.draft = None;
                        state.expected = None;
                        state.input.update(cx, |input, cx| input.clear(cx));
                    }
                    Err(error) => {
                        state.status = format!("External editor setting not saved: {error}");
                    }
                }
                view.refresh_external_editor_discovery(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn change_custom_editor_executable(
        &mut self,
        kind: &'static str,
        custom: bool,
        cx: &mut Context<Self>,
    ) {
        if self.external_editor_ui.busy {
            return;
        }
        if custom {
            self.begin_external_editor_override(kind, cx);
            return;
        }
        self.external_editor_ui.draft = None;
        self.external_editor_ui.expected = None;
        let expected = self.native_settings.external_editor_local.clone();
        let mut next = expected.clone();
        if next.executable_paths.remove(kind).is_some() {
            self.persist_external_editor_settings(expected, next, None, cx);
        }
        cx.notify();
    }

    /// "Reset Editor" for the options kept on this device.
    pub(super) fn reset_external_editor_settings(&mut self, cx: &mut Context<Self>) {
        if self.external_editor_ui.busy {
            return;
        }
        self.external_editor_ui.draft = None;
        self.external_editor_ui.expected = None;
        let expected = self.native_settings.external_editor_local.clone();
        let next = LocalExternalEditorSettings::default();
        if next != expected {
            self.persist_external_editor_settings(expected, next, None, cx);
        }
    }

    fn change_external_window_mode(&mut self, new_window: bool, cx: &mut Context<Self>) {
        let expected = self.native_settings.external_editor_local.clone();
        let mut next = expected.clone();
        next.new_window = new_window;
        if next != expected {
            self.persist_external_editor_settings(expected, next, None, cx);
        }
    }

    fn change_auto_open_new_workspaces(&mut self, cx: &mut Context<Self>) {
        if self.external_editor_ui.busy || self.external_editor_ui.draft.is_some() {
            return;
        }
        let expected = self.native_settings.external_editor_local.clone();
        let mut next = expected.clone();
        next.auto_open_new_workspaces = !expected.auto_open_new_workspaces;
        self.persist_external_editor_settings(expected, next, None, cx);
    }

    fn change_default_code_open_target(&mut self, cx: &mut Context<Self>) {
        if self.external_editor_ui.busy || self.external_editor_ui.draft.is_some() {
            return;
        }
        let expected = self.native_settings.external_editor_local.clone();
        let mut next = expected.clone();
        next.code_open_target = match expected.code_open_target {
            CodeOpenTarget::Alera => CodeOpenTarget::External,
            CodeOpenTarget::External => CodeOpenTarget::Alera,
        };
        self.persist_external_editor_settings(expected, next, None, cx);
    }

    pub(super) fn cancel_implicit_code_open(&mut self) {
        self.external_editor_ui.implicit_request = self.external_editor_ui.implicit_request.wrapping_add(1);
        self.external_editor_ui.implicit_pending = None;
    }

    pub(super) fn request_explorer_code_open(
        &mut self, path: &Path, permanent: bool, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool {
        self.request_default_code_open(path, CodeOpenSource::Explorer, permanent, window, cx)
    }

    /// Common path for ordinary Explorer, Quick Open, and content search
    /// activation. Existing live buffers always keep their internal owner.
    pub(super) fn request_default_code_open(
        &mut self,
        path: &Path,
        source: CodeOpenSource,
        permanent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let root = self.model.root().to_path_buf();
        let (launch_root, position) = match &source {
            CodeOpenSource::Search { hit, .. } =>
                (hit.root.clone(), Some((hit.hit.line as u64, hit.hit.column as u64))),
            _ => (root.clone(), None),
        };
        let generation = self.workspace_generation;
        let prefs = self.native_settings.external_editor_local.clone();
        let preferred = self.settings_extra_values.get("editor.externalEditor")
            .and_then(serde_json::Value::as_str).map(str::to_owned);
        let eligible = prefs.code_open_target == CodeOpenTarget::External
            && default_external_code_path(path)
            && path.strip_prefix(&launch_root).is_ok()
            && !self.worktree_removals.iter().any(|target| launch_root.starts_with(target))
            && self.editor_instance_for_path(path, cx).is_none()
            && self.detached_editor_for_path(path, cx).is_none()
            && !self.settings_shared_busy
            && self.settings_shared_error.is_none()
            && self.native_settings_store.is_some()
            && preferred.as_deref().is_some_and(|kind| matches!(kind, "zed" | "vscode"));
        if !eligible {
            self.cancel_implicit_code_open();
            return false;
        }
        // Revalidate even when the caller just checked the visible result.
        if !source.current(self, path, generation, window, cx) {
            self.cancel_implicit_code_open();
            return true;
        }
        let state = &mut self.external_editor_ui;
        let path = path.to_path_buf();
        if state.implicit_pending.as_ref().is_some_and(|(g, pending, owner)| *g == generation && pending == &path && owner == &source) {
            return true;
        }
        if matches!(&source, CodeOpenSource::Explorer) && permanent
            && state.implicit_last_launch.as_ref().is_some_and(|(g, previous, at)| {
            *g == generation && previous == &path && at.elapsed() < std::time::Duration::from_millis(500)
        }) {
            return true;
        }
        state.implicit_request = state.implicit_request.wrapping_add(1);
        let request = state.implicit_request;
        state.implicit_pending = Some((generation, path.clone(), source.clone()));
        let relative = path.strip_prefix(&launch_root).unwrap().to_path_buf();
        let preferred = preferred.unwrap();
        let store = self.native_settings_store.clone().unwrap();
        let handle = window.window_handle();
        self.model.set_status("Resolving default code editor…");
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let local = prefs.clone();
            let selected = preferred.clone();
            let result = cx.background_spawn(async move {
                if !store.read().is_ok_and(|saved| saved.external_editor_local == local) {
                    return Err("Local external editor settings changed; reopen Settings".into());
                }
                prepare_default_external_code_file_at(&launch_root, &relative, &selected, &local, position)
            }).await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    if view.external_editor_ui.implicit_request != request {
                        return;
                    }
                    view.external_editor_ui.implicit_pending = None;
                    if view.workspace_generation != generation || view.model.root() != root
                        || !source.current(view, &path, generation, window, cx)
                        || view.external_editor_ui.implicit_request != request
                    {
                        return;
                    }
                    let live_owner = view.editor_instance_for_path(&path, cx).is_some()
                        || view.detached_editor_for_path(&path, cx).is_some();
                    if live_owner || view.native_settings.external_editor_local != prefs
                        || view.settings_extra_values.get("editor.externalEditor")
                            .and_then(serde_json::Value::as_str) != Some(preferred.as_str())
                        || view.settings_shared_busy || view.settings_shared_error.is_some()
                    {
                        source.open_internal(view, &path, window, cx);
                        return;
                    }
                    let fallback_reason = match result {
                        Ok(Some(plan)) => match plan.launch() {
                            Ok(()) => {
                                if matches!(&source, CodeOpenSource::Explorer) {
                                    view.external_editor_ui.implicit_last_launch =
                                        Some((generation, path.clone(), std::time::Instant::now()));
                                }
                                if matches!(&source, CodeOpenSource::QuickOpen { .. }) {
                                    view.close_quick_open_dialog(window, cx);
                                }
                                view.model.set_status(format!("Opened in {}", if plan.editor == "zed" { "Zed" } else { "VS Code" }));
                                cx.notify();
                                return;
                            }
                            Err(error) => Some(error),
                        },
                        Ok(None) => None,
                        Err(error) => Some(error),
                    };
                    let opened = source.open_internal(view, &path, window, cx);
                    if let Some(error) = fallback_reason {
                        if opened {
                            view.model.set_status(format!("External editor unavailable: {error}. Opened in Alera instead."));
                            cx.notify();
                        }
                    }
                });
            });
        }).detach();
        true
    }

    fn run_external_editor_version_check(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if self.external_editor_ui.busy {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            return;
        };
        let expected = self.native_settings.external_editor_local.clone();
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.external_editor_ui.busy = true;
        self.external_editor_ui.version = format!("Checking {kind} --version…");
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let prefs = expected.clone();
            let result = cx
                .background_spawn(async move {
                    if !store
                        .read()
                        .is_ok_and(|saved| saved.external_editor_local == prefs)
                    {
                        return Err("Local editor settings changed; refresh before checking".into());
                    }
                    check_local_external_editor(&root, kind, &prefs)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.external_editor_ui.busy = false;
                if view.workspace_generation != generation
                    || view.native_settings.external_editor_local != expected
                {
                    view.external_editor_ui.version =
                        "External editor context changed; check again".into();
                } else {
                    view.external_editor_ui.version = match result {
                        Ok(version) => format!("{kind}: {version}"),
                        Err(error) => format!("{kind}: {error}"),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_external_editor_local_row(
        &self,
        title: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use native_settings_row::{
            divided_rows, setting_dropdown, setting_note, setting_row,
            setting_switch_row, CONTROL_WIDTH, WIDE_CONTROL_WIDTH,
        };
        let state = &self.external_editor_ui;
        let prefs = &self.native_settings.external_editor_local;
        let ready = !state.busy && self.native_settings_store.is_some();
        let settled = ready && state.draft.is_none();
        let locale = self.settings_menu_locale;
        let (kind, short, display, command) = match self
            .settings_extra_values
            .get("editor.externalEditor")
            .and_then(serde_json::Value::as_str)
        {
            Some("vscode") => ("vscode", "VS Code", "Visual Studio Code", "code"),
            _ => ("zed", "Zed", "Zed", "zed"),
        };
        let text = |key: &str| {
            tr(locale, key)
                .replace("{editor}", short)
                .replace("{product}", display)
                .replace("{command}", command)
        };
        let row = match title {
            "Default Code Open Target" => setting_row(
                text(title),
                text("Choose where normal editable source and text files open. Dedicated Alera previews stay internal."),
                CONTROL_WIDTH,
                setting_dropdown(
                    "external-editor-code-target",
                    if prefs.code_open_target == CodeOpenTarget::External { "external" } else { "alera" },
                    [
                        ("alera".to_owned(), "Alera".into()),
                        ("external".to_owned(), text("External Editor").into()),
                    ],
                    settled,
                    cx.listener(|view, _: &str, _, cx| view.change_default_code_open_target(cx)),
                ),
            ),
            "Custom Executable" => {
                let saved = prefs.executable_paths.get(kind).cloned();
                let editing = state.draft == Some(kind);
                let mut rows = vec![setting_switch_row(
                    "external-editor-custom",
                    text("Custom {editor} Executable"),
                    text("Off uses the {command} command from the local command environment."),
                    saved.is_some() || editing,
                    ready,
                    cx.listener(move |view, custom: &bool, _, cx| {
                        view.change_custom_editor_executable(kind, *custom, cx);
                    }),
                )
                .into_any_element()];
                if editing {
                    rows.push(
                        setting_row(
                            text("{editor} Executable"),
                            text("Full path to the {product} CLI executable or portable install directory."),
                            WIDE_CONTROL_WIDTH,
                            div()
                                .w_full()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .p_2()
                                .child(state.input.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    native_components::compact_action(
                                        "external-editor-cancel",
                                        text("Cancel"),
                                        ready,
                                    )
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        if !view.external_editor_ui.busy {
                                            view.external_editor_ui.draft = None;
                                            view.external_editor_ui.expected = None;
                                            view.external_editor_ui.status.clear();
                                            cx.notify();
                                        }
                                    })),
                                )
                                .when(saved.is_some(), |actions| {
                                    actions.child(native_components::graph_review_action(
                                        "external-editor-auto",
                                        ready,
                                        native_components::compact_action(
                                            "external-editor-auto",
                                            text("Use Automatic"),
                                            ready,
                                        )
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.save_external_editor_override(true, window, cx)
                                        })),
                                    ))
                                })
                                .child(native_components::graph_review_action(
                                    "external-editor-save",
                                    ready,
                                    native_components::compact_action(
                                        "external-editor-save",
                                        text("Save"),
                                        ready,
                                    )
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.save_external_editor_override(false, window, cx)
                                    })),
                                )),
                        )
                        .into_any_element(),
                    );
                } else if let Some(path) = saved {
                    rows.push(
                        setting_row(
                            text("{editor} Executable"),
                            text("Full path to the {product} CLI executable or portable install directory."),
                            WIDE_CONTROL_WIDTH,
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .child(div().flex_1().min_w_0().truncate().text_xs().child(path))
                                .child(native_components::graph_review_action(
                                    if kind == "zed" {
                                        "external-editor-configure-zed"
                                    } else {
                                        "external-editor-configure-vscode"
                                    },
                                    ready,
                                    native_components::compact_action(
                                        "external-editor-configure",
                                        text("Edit"),
                                        ready,
                                    )
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.begin_external_editor_override(kind, cx)
                                    })),
                                )),
                        )
                        .into_any_element(),
                    );
                }
                if !state.status.is_empty() {
                    rows.push(
                        div()
                            .p_4()
                            .child(setting_note(native_settings_row::setting_status(locale, &state.status)))
                            .into_any_element(),
                    );
                }
                divided_rows(rows)
            }
            "Open Workspaces in New Window" => setting_switch_row(
                "external-editor-window-mode",
                text(title),
                text("Open each Alera worktree as a separate {editor} window instead of reusing the last one."),
                prefs.new_window,
                settled,
                cx.listener(|view, next: &bool, _, cx| {
                    view.change_external_window_mode(*next, cx);
                }),
            ),
            "Auto-open New Workspaces Externally" => setting_switch_row(
                "external-editor-auto-workspace",
                text(title),
                text("After Alera creates a linked workspace, open that workspace in {product} automatically."),
                prefs.auto_open_new_workspaces,
                settled,
                cx.listener(|view, _: &bool, _, cx| view.change_auto_open_new_workspaces(cx)),
            ),
            "Check External Editor" => setting_row(
                text("Check {editor}"),
                text("Run a non-destructive version check with the current executable setting."),
                CONTROL_WIDTH,
                native_components::graph_review_action(
                    if kind == "zed" {
                        "external-editor-check-zed"
                    } else {
                        "external-editor-check-vscode"
                    },
                    settled,
                    native_components::action_button(
                        "external-editor-check",
                        text("Check {editor}"),
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.run_external_editor_version_check(kind, cx)
                    })),
                ),
            )
            .when(!state.version.is_empty(), |row| {
                row.child(setting_note(state.version.clone()))
            }),
            _ => div(),
        };
        row.when(self.native_settings_store.is_none(), |row| {
            row.child(div().px_4().pb_4().child(setting_note(text("Settings unavailable"))))
        })
        .into_any_element()
    }

    /// Explicit local Git/user file launch. Resolve on a worker, then fence
    /// the launch against the live workspace and preference. MCP explicit
    /// editor calls remain separate and cannot supply custom paths.
    pub(super) fn open_local_external_files(
        &mut self,
        paths: Vec<PathBuf>,
        preferred: String,
        skip_missing: bool,
        cx: &mut Context<Self>,
    ) {
        self.open_local_external_request(
            LocalExternalOpenRequest::PreferredFiles { paths, skip_missing }, preferred, cx,
        );
    }

    pub(super) fn open_selected_local_external_target(
        &mut self,
        target: SelectedExternalEditorTarget,
        editor: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.open_local_external_request(
            LocalExternalOpenRequest::Selected(target), editor.to_owned(), cx,
        );
    }

    fn open_local_external_request(
        &mut self,
        request: LocalExternalOpenRequest,
        preferred: String,
        cx: &mut Context<Self>,
    ) {
        let skip_missing = request.skip_missing();
        let exact = matches!(&request, LocalExternalOpenRequest::Selected(_));
        let setting = self.settings_extra_values.get("editor.externalEditor")
            .and_then(serde_json::Value::as_str).map(str::to_owned);
        if self.settings_shared_busy || self.settings_shared_error.is_some()
            || !matches!(setting.as_deref(), Some("zed" | "vscode"))
            || (!exact && setting.as_deref() != Some(preferred.as_str()))
            || !request.current(self, cx)
        {
            self.model.set_status("External editor settings unavailable or changed; retry");
            if skip_missing {
                self.git_action_status = "External editor settings unavailable or changed; retry".into();
            }
            cx.notify();
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let prefs = self.native_settings.external_editor_local.clone();
        let store = self.native_settings_store.clone();
        self.model.set_status("Resolving external editor…");
        if skip_missing {
            self.git_action_status = "Resolving changed files…".into();
        }
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let local = prefs.clone();
            let launch_root = root.clone();
            let selected = preferred.clone();
            let worker_request = request.clone();
            let result = cx
                .background_spawn(async move {
                    if store.is_some_and(|store| {
                        !store.read().is_ok_and(|saved| saved.external_editor_local == local)
                    }) {
                        return Err("Local external editor settings changed; reopen Settings and retry".into());
                    }
                    use alera_gpui_desktop::git_external_open as external;
                    match worker_request {
                        LocalExternalOpenRequest::PreferredFiles { paths, skip_missing } => {
                            let paths = if skip_missing {
                                paths.into_iter().filter(|relative| {
                                    external::checked_workspace_file(&launch_root, relative).is_ok()
                                }).collect()
                            } else {
                                paths
                            };
                            external::prepare_local_external_files(
                                &launch_root, &paths, &selected, &local, None, None,
                            ).map(PreparedLocalExternalOpen::Files)
                        }
                        LocalExternalOpenRequest::Selected(target) if target.is_directory() => {
                            external::prepare_selected_local_external_directory(
                                &launch_root, target.relative(), &selected, &local,
                            ).map(PreparedLocalExternalOpen::Directory)
                        }
                        LocalExternalOpenRequest::Selected(target) => {
                            external::prepare_selected_local_external_file(
                                &launch_root, target.relative(), &selected, &local,
                            ).map(PreparedLocalExternalOpen::Files)
                        }
                    }
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.model.root() != root {
                    return;
                }
                if view.settings_extra_values.get("editor.externalEditor")
                    .and_then(serde_json::Value::as_str) != setting.as_deref()
                    || view.native_settings.external_editor_local != prefs
                    || view.settings_shared_busy
                    || view.settings_shared_error.is_some()
                    || !request.current(view, cx)
                {
                    view.model.set_status("External editor context changed; retry");
                    if skip_missing {
                        view.git_action_status = "External editor context changed; retry".into();
                    }
                    cx.notify();
                    return;
                }
                let message = match result.and_then(PreparedLocalExternalOpen::launch) {
                    Ok(message) => message,
                    Err(error) => format!("External editor unavailable: {error}"),
                };
                if skip_missing {
                    view.git_action_status = message.clone();
                }
                view.model.set_status(message);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_external_editor_smoke.rs"]
pub(crate) mod smoke;
