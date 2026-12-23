//! Interactive Classic-parity merge conflict resolution dialog for native GPUI.
//! Reuses `alera_gpui_desktop::git_merge_resolution` backed by `alera-core` so
//! conflict parsing, path validation, symlink guards, and empty-diff merge commits
//! behave identically across Classic and GPUI.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use alera_core::git::GitMergeConflictPreview;
use alera_gpui_desktop::git_merge_resolution::{
    abort_merge, complete_merge_commit, has_git_conflict_markers, load_conflict_preview,
    parse_merge_conflict_document, preview_has_deleted_side, read_merge_state,
    resolve_conflict_side, resolve_conflict_text, start_merge_allowing_conflicts,
    MergeConflictDocument, MergeConflictHunk, MergeHunkChoice, MergeStartOutcome,
};
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use alera_gpui_desktop::visual_tokens::{
    AGENT_BLOCKED, AGENT_DONE, AGENT_WAITING, AGENT_WORKING, BORDER, BORDER_ACTIVE, ELEVATED,
    FAINT, MUTED, PANEL, TEXT, TOOLBAR,
};
use gpui::{
    div, prelude::*, px, rgb, App, Context, Entity, Subscription, Window,
};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, WindowExt as _};

use super::{native_components, Workbench};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResolverMode {
    Conflicts,
    Compare,
    ManualEdit,
}

struct MergeResolverState {
    armed: Rc<Cell<bool>>,
    generation: u64,
    request_id: u64,
    loading_state: bool,
    loading_preview: bool,
    busy: bool,
    abort_armed: bool,
    in_progress: bool,
    branch: String,
    source_branch: Option<String>,
    target_branch: Option<String>,
    conflicted_paths: Vec<String>,
    selected_file: Option<String>,
    preview: Option<GitMergeConflictPreview>,
    document: Option<MergeConflictDocument>,
    mode: ResolverMode,
    merge_message: Option<String>,
    error: Option<String>,
    status: Option<String>,
    manual_editor: Entity<TextareaState>,
    manual_dirty: bool,
    commit_editor: Entity<TextareaState>,
    commit_initialized: bool,
    _subscriptions: Vec<Subscription>,
}

impl MergeResolverState {
    fn default_commit_message(&self) -> String {
        if let Some(msg) = self.merge_message.as_deref() {
            if !msg.trim().is_empty() {
                return msg.to_owned();
            }
        }
        match (&self.source_branch, &self.target_branch) {
            (Some(source), Some(target)) if !source.is_empty() && !target.is_empty() => {
                format!("Merge branch '{source}' into {target}")
            }
            (Some(source), _) if !source.is_empty() => format!("Merge branch '{source}'"),
            _ if !self.branch.is_empty() => format!("Merge into {}", self.branch),
            _ => "Merge changes".to_owned(),
        }
    }

    fn sync_manual_editor(&mut self, window: &mut Window, cx: &mut App) {
        if !self.manual_dirty {
            return;
        }
        let initial = self
            .document
            .as_ref()
            .map(MergeConflictDocument::build_draft_text)
            .or_else(|| {
                self.preview
                    .as_ref()
                    .and_then(|preview| preview.worktree.clone().or_else(|| preview.ours.clone()))
            })
            .unwrap_or_default();
        self.manual_editor
            .update(cx, |state, cx| state.set_value(initial, window, cx));
        self.manual_dirty = false;
    }

    fn sync_commit_editor(&mut self, window: &mut Window, cx: &mut App) {
        if self.commit_initialized || !self.in_progress || !self.conflicted_paths.is_empty() {
            return;
        }
        let initial = self.default_commit_message();
        self.commit_editor
            .update(cx, |state, cx| state.set_value(initial, window, cx));
        self.commit_initialized = true;
    }

    fn apply_preview(&mut self, preview: GitMergeConflictPreview) {
        let deleted = preview_has_deleted_side(&preview);
        let document = if !preview.is_binary && !preview.is_special && !deleted {
            preview
                .worktree
                .as_deref()
                .or(preview.ours.as_deref())
                .map(parse_merge_conflict_document)
        } else {
            None
        };
        let next_mode = if document
            .as_ref()
            .is_some_and(|doc| doc.has_hunks() && !doc.has_unparseable_markers)
        {
            ResolverMode::Conflicts
        } else if !preview.is_binary && !preview.is_special && !deleted {
            ResolverMode::ManualEdit
        } else {
            ResolverMode::Compare
        };
        self.preview = Some(preview);
        self.document = document;
        self.mode = next_mode;
        self.manual_dirty = true;
        self.loading_preview = false;
    }
}

fn is_same_workspace(owner: &gpui::WeakEntity<Workbench>, generation: u64, cx: &App) -> bool {
    owner
        .upgrade()
        .is_some_and(|entity| entity.read(cx).workspace_generation == generation)
}

fn spawn_load_preview(
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    file_path: String,
    window_handle: gpui::AnyWindowHandle,
    cx: &mut App,
) {
    let request_id = {
        let mut s = state.borrow_mut();
        s.request_id = s.request_id.wrapping_add(1);
        s.loading_preview = true;
        s.preview = None;
        s.document = None;
        s.error = None;
        s.request_id
    };
    cx.spawn(async move |cx| {
        let file_for_worker = file_path.clone();
        let result = cx
            .background_spawn(async move { load_conflict_preview(&root, &file_for_worker) })
            .await;
        let _ = window_handle.update(cx, |_, window, cx| {
            let mut s = state.borrow_mut();
            if !s.armed.get() || s.request_id != request_id || !is_same_workspace(&owner, s.generation, cx) {
                return;
            }
            match result {
                Ok(preview) => {
                    s.apply_preview(preview);
                    s.sync_manual_editor(window, cx);
                }
                Err(error) => {
                    s.loading_preview = false;
                    s.error = Some(error);
                }
            }
            drop(s);
            let _ = owner.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}

fn spawn_refresh_state(
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    preferred_file: Option<String>,
    window_handle: gpui::AnyWindowHandle,
    cx: &mut App,
) {
    let request_id = {
        let mut s = state.borrow_mut();
        s.request_id = s.request_id.wrapping_add(1);
        s.loading_state = true;
        s.error = None;
        s.abort_armed = false;
        s.request_id
    };
    let root_for_preview = root.clone();
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move { read_merge_state(&root) })
            .await;
        let mut next_preview: Option<String> = None;
        let _ = window_handle.update(cx, |_, window, cx| {
            {
                let mut s = state.borrow_mut();
                if !s.armed.get() || s.request_id != request_id || !is_same_workspace(&owner, s.generation, cx) {
                    return;
                }
                s.loading_state = false;
                match result {
                    Ok(snapshot) => {
                        s.in_progress = snapshot.in_progress;
                        s.branch = snapshot.branch;
                        s.merge_message = snapshot.merge_message;
                        s.conflicted_paths = snapshot.conflicted_paths;
                        if let Some(preferred) = preferred_file
                            .filter(|path| s.conflicted_paths.iter().any(|item| item == path))
                        {
                            s.selected_file = Some(preferred);
                        } else if s
                            .selected_file
                            .as_ref()
                            .is_none_or(|current| !s.conflicted_paths.contains(current))
                        {
                            s.selected_file = s.conflicted_paths.first().cloned();
                        }
                        next_preview = s.selected_file.clone();
                        if next_preview.is_none() {
                            s.preview = None;
                            s.document = None;
                            s.loading_preview = false;
                        }
                        s.sync_commit_editor(window, cx);
                    }
                    Err(error) => {
                        s.error = Some(error);
                        s.loading_preview = false;
                    }
                }
            }
            if let Some(file_path) = next_preview {
                spawn_load_preview(
                    owner.clone(),
                    state.clone(),
                    root_for_preview,
                    file_path,
                    window_handle,
                    cx,
                );
            }
            let _ = owner.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}

fn refresh_workbench_git(owner: &gpui::WeakEntity<Workbench>, cx: &mut App) {
    let _ = owner.update(cx, |view, cx| {
        view.refresh_git(cx);
        if view.git_history_open {
            view.git_history_loading = false;
            view.git_history_request = view.git_history_request.wrapping_add(1);
            view.refresh_git_history(cx);
        }
        view.refresh_worktrees(cx);
    });
}

fn run_file_resolution(
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    file_path: String,
    custom_content: Option<String>,
    ours: bool,
    locale: UiLocale,
    window_handle: gpui::AnyWindowHandle,
    cx: &mut App,
) {
    {
        let mut s = state.borrow_mut();
        if s.busy || !s.armed.get() {
            return;
        }
        s.busy = true;
        s.error = None;
        s.status = None;
        s.abort_armed = false;
    }
    let root_for_refresh = root.clone();
    cx.spawn(async move |cx| {
        let target = file_path.clone();
        let result = cx
            .background_spawn(async move {
                match custom_content {
                    Some(content) => resolve_conflict_text(&root, &target, &content),
                    None => resolve_conflict_side(&root, &target, ours),
                }
            })
            .await;
        let _ = window_handle.update(cx, |_, _, cx| {
            let mut should_refresh = false;
            {
                let mut s = state.borrow_mut();
                if !s.armed.get() {
                    return;
                }
                s.busy = false;
                match result {
                    Ok(()) => {
                        s.status = Some(format!("{}: {file_path}", tr(locale, "File resolved")));
                        should_refresh = true;
                    }
                    Err(error) => s.error = Some(error),
                }
            }
            if should_refresh {
                refresh_workbench_git(&owner, cx);
                spawn_refresh_state(owner, state, root_for_refresh, None, window_handle, cx);
            } else {
                let _ = owner.update(cx, |_, cx| cx.notify());
            }
        });
    })
    .detach();
}

fn run_complete_merge_in_dialog(
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    message: String,
    locale: UiLocale,
    window_handle: gpui::AnyWindowHandle,
    cx: &mut App,
) {
    {
        let mut s = state.borrow_mut();
        if s.busy || !s.armed.get() {
            return;
        }
        s.busy = true;
        s.error = None;
    }
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move { complete_merge_commit(&root, &message) })
            .await;
        let _ = window_handle.update(cx, |_, window, cx| {
            let mut completed = None;
            {
                let mut s = state.borrow_mut();
                if !s.armed.get() {
                    return;
                }
                s.busy = false;
                match result {
                    Ok(oid) => {
                        s.armed.set(false);
                        completed = Some(oid);
                    }
                    Err(error) => s.error = Some(error),
                }
            }
            if let Some(oid) = completed {
                let same_workspace = is_same_workspace(&owner, state.borrow().generation, cx);
                if same_workspace {
                    let short = oid.chars().take(8).collect::<String>();
                    let _ = owner.update(cx, |view, cx| {
                        view.git_action_status = format!("{} ({short})", tr(locale, "Merge completed"));
                        view.git_merge_message_prefilled = false;
                        view.git_merge_abort_armed = false;
                        view.git_commit_input.update(cx, |input, cx| input.clear(cx));
                        view.git_snapshot = None;
                        view.refresh_git(cx);
                        if view.git_history_open {
                            view.git_history_loading = false;
                            view.git_history_request = view.git_history_request.wrapping_add(1);
                            view.refresh_git_history(cx);
                        }
                        view.refresh_worktrees(cx);
                        cx.notify();
                    });
                }
                window.close_dialog(cx);
            } else {
                let _ = owner.update(cx, |_, cx| cx.notify());
            }
        });
    })
    .detach();
}

fn run_abort_merge_in_dialog(
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    locale: UiLocale,
    window_handle: gpui::AnyWindowHandle,
    cx: &mut App,
) {
    {
        let mut s = state.borrow_mut();
        if s.busy || !s.armed.get() {
            return;
        }
        s.busy = true;
        s.error = None;
    }
    cx.spawn(async move |cx| {
        let result = cx.background_spawn(async move { abort_merge(&root) }).await;
        let _ = window_handle.update(cx, |_, window, cx| {
            let mut aborted = false;
            {
                let mut s = state.borrow_mut();
                if !s.armed.get() {
                    return;
                }
                s.busy = false;
                s.abort_armed = false;
                match result {
                    Ok(()) => {
                        s.armed.set(false);
                        aborted = true;
                    }
                    Err(error) => s.error = Some(error),
                }
            }
            if aborted {
                let same_workspace = is_same_workspace(&owner, state.borrow().generation, cx);
                if same_workspace {
                    let _ = owner.update(cx, |view, cx| {
                        view.git_action_status = tr(locale, "Merge aborted");
                        view.git_merge_message_prefilled = false;
                        view.git_merge_abort_armed = false;
                        view.git_snapshot = None;
                        view.refresh_git(cx);
                        if view.git_history_open {
                            view.git_history_loading = false;
                            view.git_history_request = view.git_history_request.wrapping_add(1);
                            view.refresh_git_history(cx);
                        }
                        view.refresh_worktrees(cx);
                        cx.notify();
                    });
                }
                window.close_dialog(cx);
            } else {
                let _ = owner.update(cx, |_, cx| cx.notify());
            }
        });
    })
    .detach();
}

impl Workbench {
    /// Starts a merge allowing conflict markers to land in the working tree and
    /// automatically opens the interactive conflict resolver if conflicts occur.
    pub(super) fn start_merge_and_open_conflicts(
        &mut self,
        reference: String,
        source_label: String,
        target_branch: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.git_action_busy {
            self.git_action_status = "Finish the current Git operation first".into();
            cx.notify();
            return;
        }
        if self.editor_dirty(cx) {
            self.git_action_status = "Save unsaved editor buffers before merging".into();
            cx.notify();
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_action_request = self.git_action_request.wrapping_add(1);
        let ticket = self.git_action_request;
        self.git_action_busy = true;
        self.git_sensitive_armed = None;
        self.git_conflict_confirm_armed = false;
        self.git_action_status = format!("Merging {source_label}...");
        let window_handle = window.window_handle();
        let ref_for_worker = reference.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    start_merge_allowing_conflicts(&root, &ref_for_worker)
                })
                .await;
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    if view.workspace_generation != generation || view.git_action_request != ticket {
                        return;
                    }
                    view.git_action_busy = false;
                    view.git_snapshot = None;
                    match result {
                        Ok(MergeStartOutcome::Merged(oid)) => {
                            let suffix = oid
                                .map(|id| format!(" ({})", id.chars().take(8).collect::<String>()))
                                .unwrap_or_default();
                            view.git_action_status = format!("Merged {source_label}{suffix}");
                            view.refresh_git(cx);
                            if view.git_history_open {
                                view.git_history_loading = false;
                                view.git_history_request = view.git_history_request.wrapping_add(1);
                                view.refresh_git_history(cx);
                            }
                            view.refresh_worktrees(cx);
                        }
                        Ok(MergeStartOutcome::Conflicted { message }) => {
                            view.git_action_status = message;
                            view.git_merge_message_prefilled = false;
                            view.refresh_git(cx);
                            if view.git_history_open {
                                view.git_history_loading = false;
                                view.git_history_request = view.git_history_request.wrapping_add(1);
                                view.refresh_git_history(cx);
                            }
                            view.refresh_worktrees(cx);
                            view.open_merge_conflict_resolution_dialog(
                                Some(source_label),
                                target_branch,
                                window,
                                cx,
                            );
                        }
                        Err(error) => {
                            view.git_action_status = format!("Merge refused: {error}");
                            view.refresh_git(cx);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn complete_merge_from_source_control(&mut self, cx: &mut Context<Self>) {
        if self.git_action_busy {
            return;
        }
        let message = self.git_commit_input.read(cx).query().trim().to_owned();
        if message.is_empty() {
            self.git_action_status = "Enter a commit message before completing the merge".into();
            cx.notify();
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_action_request = self.git_action_request.wrapping_add(1);
        let ticket = self.git_action_request;
        self.git_action_busy = true;
        self.git_merge_abort_armed = false;
        let locale = self.settings_menu_locale;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { complete_merge_commit(&root, &message) })
                .await;
            owner
                .update(cx, |view, cx| {
                    if view.workspace_generation != generation || view.git_action_request != ticket {
                        return;
                    }
                    view.git_action_busy = false;
                    match result {
                        Ok(oid) => {
                            let short = oid.chars().take(8).collect::<String>();
                            view.git_action_status =
                                format!("{} ({short})", tr(locale, "Merge completed"));
                            view.git_merge_message_prefilled = false;
                            view.git_commit_input.update(cx, |input, cx| input.clear(cx));
                            view.git_snapshot = None;
                            view.refresh_git(cx);
                            if view.git_history_open {
                                view.git_history_loading = false;
                                view.git_history_request = view.git_history_request.wrapping_add(1);
                                view.refresh_git_history(cx);
                            }
                            view.refresh_worktrees(cx);
                        }
                        Err(error) => {
                            view.git_action_status = format!("Merge refused: {error}");
                        }
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn abort_merge_from_source_control(&mut self, cx: &mut Context<Self>) {
        if self.git_action_busy {
            return;
        }
        let locale = self.settings_menu_locale;
        if !self.git_merge_abort_armed {
            self.git_merge_abort_armed = true;
            self.git_action_status = tr(
                locale,
                "Aborting restores the repository to its pre-merge state. Click Confirm Abort Merge again to abort.",
            )
            .to_owned();
            cx.notify();
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_action_request = self.git_action_request.wrapping_add(1);
        let ticket = self.git_action_request;
        self.git_action_busy = true;
        self.git_merge_abort_armed = false;
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { abort_merge(&root) }).await;
            owner
                .update(cx, |view, cx| {
                    if view.workspace_generation != generation || view.git_action_request != ticket {
                        return;
                    }
                    view.git_action_busy = false;
                    match result {
                        Ok(()) => {
                            view.git_action_status = tr(locale, "Merge aborted").to_owned();
                            view.git_merge_message_prefilled = false;
                            view.git_snapshot = None;
                            view.refresh_git(cx);
                            if view.git_history_open {
                                view.git_history_loading = false;
                                view.git_history_request = view.git_history_request.wrapping_add(1);
                                view.refresh_git_history(cx);
                            }
                            view.refresh_worktrees(cx);
                        }
                        Err(error) => {
                            view.git_action_status = format!("Abort failed: {error}");
                        }
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_merge_conflict_resolution_dialog(
        &mut self,
        source_branch: Option<String>,
        target_branch: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let locale = self.settings_menu_locale;
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let armed = Rc::new(Cell::new(true));
        let manual_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr(locale, "Edit the merged content directly, then save to mark the file resolved."))
                .rows(14)
                .submit_on_enter(false)
        });
        let commit_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr(locale, "Merge Commit Message"))
                .rows(4)
                .submit_on_enter(false)
        });
        let subscriptions = vec![
            cx.observe(&manual_editor, |_: &mut Workbench, _, cx| cx.notify()),
            cx.observe(&commit_editor, |_: &mut Workbench, _, cx| cx.notify()),
        ];
        let state = Rc::new(RefCell::new(MergeResolverState {
            armed: armed.clone(),
            generation,
            request_id: 0,
            loading_state: true,
            loading_preview: false,
            busy: false,
            abort_armed: false,
            in_progress: true,
            branch: target_branch.clone().unwrap_or_default(),
            source_branch,
            target_branch,
            conflicted_paths: Vec::new(),
            selected_file: None,
            preview: None,
            document: None,
            mode: ResolverMode::Conflicts,
            merge_message: None,
            error: None,
            status: None,
            manual_editor,
            manual_dirty: false,
            commit_editor,
            commit_initialized: false,
            _subscriptions: subscriptions,
        }));
        let owner = cx.entity().downgrade();
        let window_handle = window.window_handle();
        spawn_refresh_state(
            owner.clone(),
            state.clone(),
            root.clone(),
            None,
            window_handle,
            cx,
        );
        window.open_dialog(cx, move |dialog, window, cx| {
            let valid_workspace = owner
                .upgrade()
                .is_some_and(|entity| entity.read(cx).workspace_generation == generation);
            let (
                title_text,
                branch_label,
                conflicted_paths,
                selected_file,
                in_progress,
                loading_state,
                loading_preview,
                busy,
                abort_armed,
                mode,
                preview,
                document,
                error,
                status,
                manual_editor,
                commit_editor,
                manual_text,
                commit_text,
            ) = {
                let s = state.borrow();
                let title_text = if s.in_progress && s.conflicted_paths.is_empty() && !s.loading_state {
                    tr(locale, "All Conflicts Resolved")
                } else {
                    tr(locale, "Resolve Merge Conflicts")
                };
                let branch_label = match (&s.source_branch, &s.target_branch) {
                    (Some(source), Some(target)) if !source.is_empty() && !target.is_empty() => {
                        format!("{source} -> {target}")
                    }
                    _ if !s.branch.is_empty() => s.branch.clone(),
                    _ => String::new(),
                };
                let manual_text = s.manual_editor.read(cx).value().to_string();
                let commit_text = s.commit_editor.read(cx).value().to_string();
                (
                    title_text,
                    branch_label,
                    s.conflicted_paths.clone(),
                    s.selected_file.clone(),
                    s.in_progress,
                    s.loading_state,
                    s.loading_preview,
                    s.busy,
                    s.abort_armed,
                    s.mode,
                    s.preview.clone(),
                    s.document.clone(),
                    s.error.clone(),
                    s.status.clone(),
                    s.manual_editor.clone(),
                    s.commit_editor.clone(),
                    manual_text,
                    commit_text,
                )
            };
            let viewport = window.viewport_size();
            let width = (f32::from(viewport.width) - 48.).clamp(480., 1040.);
            let body_height = (f32::from(viewport.height) - 210.).clamp(280., 560.);
            let close_armed = armed.clone();
            let cancel_armed = armed.clone();
            let footer_armed = armed.clone();
            let abort_state = state.clone();
            let abort_owner = owner.clone();
            let abort_root = root.clone();
            let refresh_state = state.clone();
            let refresh_owner = owner.clone();
            let refresh_root = root.clone();

            let file_list = div()
                .id("merge-resolver-file-list")
                .w(px(228.))
                .flex_shrink_0()
                .h_full()
                .overflow_y_scroll()
                .border_r_1()
                .border_color(rgb(BORDER))
                .bg(rgb(PANEL))
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .children(conflicted_paths.iter().enumerate().map(|(idx, path)| {
                    let selected = selected_file.as_deref() == Some(path.as_str());
                    let file_name = path.rsplit('/').next().unwrap_or(path.as_str()).to_owned();
                    let click_state = state.clone();
                    let click_owner = owner.clone();
                    let click_root = root.clone();
                    let click_path = path.clone();
                    div()
                        .id(("merge-conflict-file", idx))
                        .w_full()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .border_1()
                        .border_color(rgb(if selected { BORDER_ACTIVE } else { BORDER }))
                        .bg(rgb(if selected { ELEVATED } else { PANEL }))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().text_color(rgb(TEXT)).truncate().child(file_name))
                                .child(div().text_xs().text_color(rgb(MUTED)).truncate().child(path.clone())),
                        )
                        .child(native_components::status_tag("C", ELEVATED, AGENT_WAITING))
                        .on_click(move |_, _, cx| {
                            if click_state.borrow().busy {
                                return;
                            }
                            click_state.borrow_mut().selected_file = Some(click_path.clone());
                            spawn_load_preview(
                                click_owner.clone(),
                                click_state.clone(),
                                click_root.clone(),
                                click_path.clone(),
                                window_handle,
                                cx,
                            );
                        })
                }));

            let detail_pane = if !valid_workspace {
                div().p_4().text_sm().text_color(rgb(MUTED)).child("Workspace changed. Close and reopen the resolver.")
            } else if loading_state {
                div().p_4().text_sm().text_color(rgb(MUTED)).child("Loading merge conflict state...")
            } else if !in_progress {
                div().p_4().flex().flex_col().gap_2()
                    .child(div().text_sm().text_color(rgb(AGENT_DONE)).child(tr(locale, "No merge conflicts remain.")))
            } else if conflicted_paths.is_empty() {
                let complete_state = state.clone();
                let complete_owner = owner.clone();
                let complete_root = root.clone();
                let can_complete = !busy && !commit_text.trim().is_empty();
                let msg_to_commit = commit_text.clone();
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_base().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(AGENT_DONE)).child(tr(locale, "All Conflicts Resolved")))
                    .child(div().text_sm().text_color(rgb(MUTED)).child(tr(locale, "All merge conflicts are resolved. Commit to complete the merge.")))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Merge Commit Message")))
                    .child(Textarea::new(&commit_editor).w_full().h(px(120.)))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(
                                native_components::action_button("merge-dialog-complete", tr(locale, "Complete Merge"), true, false)
                                    .disabled(!can_complete)
                                    .on_click(move |_, _, cx| {
                                        run_complete_merge_in_dialog(
                                            complete_owner.clone(),
                                            complete_state.clone(),
                                            complete_root.clone(),
                                            msg_to_commit.clone(),
                                            locale,
                                            window_handle,
                                            cx,
                                        );
                                    }),
                            ),
                    )
            } else if loading_preview {
                div().p_4().text_sm().text_color(rgb(MUTED)).child("Loading file preview...")
            } else if let (Some(file_path), Some(preview)) = (selected_file.clone(), preview) {
                render_file_pane(
                    file_path,
                    preview,
                    document,
                    mode,
                    busy,
                    locale,
                    &manual_editor,
                    &manual_text,
                    owner.clone(),
                    state.clone(),
                    root.clone(),
                    window_handle,
                )
            } else {
                div().p_4().text_sm().text_color(rgb(MUTED)).child(tr(locale, "No unresolved conflicts"))
            };

            let footer_warning = abort_armed.then(|| {
                tr(
                    locale,
                    "Aborting restores the repository to its pre-merge state. Click Confirm Abort Merge again to abort.",
                )
            });

            dialog
                .title(title_text)
                .w(px(width))
                .centered()
                .close_button(true)
                .overlay_closable(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, _| {
                    cancel_armed.set(false);
                    true
                })
                .on_close(move |_, _, _| close_armed.set(false))
                .child(
                    div()
                        .id("merge-conflict-resolution-dialog")
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(TOOLBAR))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .when(!branch_label.is_empty(), |row| {
                                            row.child(native_components::status_tag(branch_label, ELEVATED, TEXT))
                                        })
                                        .child(
                                            div().text_xs().text_color(rgb(MUTED)).child(
                                                if conflicted_paths.is_empty() && in_progress {
                                                    tr(locale, "No unresolved conflicts")
                                                } else {
                                                    format!("{} conflict(s)", conflicted_paths.len())
                                                },
                                            ),
                                        ),
                                )
                                .when(!conflicted_paths.is_empty(), |row| {
                                    row.child(native_components::status_tag(
                                        tr(locale, "Merge in Progress"),
                                        ELEVATED,
                                        AGENT_WAITING,
                                    ))
                                }),
                        )
                        .when_some(error, |col, message| {
                            col.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(AGENT_BLOCKED))
                                    .bg(rgb(ELEVATED))
                                    .text_xs()
                                    .text_color(rgb(AGENT_BLOCKED))
                                    .child(message),
                            )
                        })
                        .when_some(status, |col, message| {
                            col.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(AGENT_WORKING))
                                    .bg(rgb(ELEVATED))
                                    .text_xs()
                                    .text_color(rgb(TEXT))
                                    .child(message),
                            )
                        })
                        .child(
                            div()
                                .h(px(body_height))
                                .w_full()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .overflow_hidden()
                                .flex()
                                .when(!conflicted_paths.is_empty(), |row| row.child(file_list))
                                .child(div().min_w_0().flex_1().h_full().overflow_hidden().child(detail_pane)),
                        )
                        .when_some(footer_warning, |col, warning| {
                            col.child(div().text_xs().text_color(rgb(AGENT_BLOCKED)).child(warning))
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .pt_1()
                                .child(
                                    native_components::action_button(
                                        "merge-dialog-abort",
                                        tr(
                                            locale,
                                            if abort_armed { "Confirm Abort Merge" } else { "Abort Merge" },
                                        ),
                                        false,
                                        true,
                                    )
                                    .disabled(busy || !in_progress)
                                    .on_click(move |_, _, cx| {
                                        let already_armed = {
                                            let mut s = abort_state.borrow_mut();
                                            if s.abort_armed {
                                                true
                                            } else {
                                                s.abort_armed = true;
                                                false
                                            }
                                        };
                                        if already_armed {
                                            run_abort_merge_in_dialog(
                                                abort_owner.clone(),
                                                abort_state.clone(),
                                                abort_root.clone(),
                                                locale,
                                                window_handle,
                                                cx,
                                            );
                                        } else {
                                            let _ = abort_owner.update(cx, |_, cx| cx.notify());
                                        }
                                    }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            native_components::action_button("merge-dialog-refresh", tr(locale, "Refresh"), false, false)
                                                .disabled(busy)
                                                .on_click(move |_, _, cx| {
                                                    spawn_refresh_state(
                                                        refresh_owner.clone(),
                                                        refresh_state.clone(),
                                                        refresh_root.clone(),
                                                        None,
                                                        window_handle,
                                                        cx,
                                                    );
                                                }),
                                        )
                                        .child(
                                            native_components::action_button(
                                                "merge-dialog-close",
                                                tr(locale, if conflicted_paths.is_empty() { "Done" } else { "Close" }),
                                                false,
                                                false,
                                            )
                                            .on_click(move |_, window, cx| {
                                                footer_armed.set(false);
                                                window.close_dialog(cx);
                                            }),
                                        ),
                                ),
                        ),
                )
        });
        cx.notify();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_file_pane(
    file_path: String,
    preview: GitMergeConflictPreview,
    document: Option<MergeConflictDocument>,
    mode: ResolverMode,
    busy: bool,
    locale: UiLocale,
    manual_editor: &Entity<TextareaState>,
    manual_text: &str,
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    window_handle: gpui::AnyWindowHandle,
) -> gpui::Div {
    let deleted_side = preview_has_deleted_side(&preview);
    let can_text_edit = !preview.is_binary && !preview.is_special && !deleted_side;
    let has_parsed_hunks = document
        .as_ref()
        .is_some_and(|doc| doc.has_hunks() && !doc.has_unparseable_markers);
    let kind_label = if preview.is_special {
        tr(locale, "Special")
    } else if preview.is_binary {
        tr(locale, "Binary")
    } else if deleted_side {
        tr(locale, "Delete/Modify")
    } else if preview.base.is_none() {
        tr(locale, "Add/Add")
    } else {
        tr(locale, "Text Conflict")
    };
    let tab_owner = owner.clone();
    let tab_armed = state.borrow().armed.clone();
    let tab_path = file_path.clone();

    let header = div()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        .bg(rgb(TOOLBAR))
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(TEXT)).truncate().child(file_path.clone()))
                        .child(native_components::status_tag(kind_label, ELEVATED, MUTED)),
                )
                .child(
                    native_components::compact_action("merge-compare-tab", tr(locale, "Compare in Tab"), !busy)
                        .on_click(move |_, window, cx| {
                            tab_armed.set(false);
                            window.close_dialog(cx);
                            let _ = tab_owner.update(cx, |view, cx| {
                                view.open_index_git_conflict(PathBuf::from(&tab_path), cx);
                            });
                        }),
                ),
        )
        .when(can_text_edit, |col| {
            let s_conflicts = state.clone();
            let o_conflicts = owner.clone();
            let s_compare = state.clone();
            let o_compare = owner.clone();
            let s_manual = state.clone();
            let o_manual = owner.clone();
            let progress = document.as_ref().filter(|doc| doc.has_hunks()).map(|doc| {
                format!("{}/{}", doc.resolved_count(), doc.hunk_count())
            });
            col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                native_components::choice_button(
                                    "merge-mode-conflicts",
                                    tr(locale, "Conflicts"),
                                    mode == ResolverMode::Conflicts,
                                    has_parsed_hunks && !busy,
                                )
                                .on_click(move |_, _, cx| {
                                    s_conflicts.borrow_mut().mode = ResolverMode::Conflicts;
                                    let _ = o_conflicts.update(cx, |_, cx| cx.notify());
                                }),
                            )
                            .child(
                                native_components::choice_button(
                                    "merge-mode-compare",
                                    tr(locale, "Compare"),
                                    mode == ResolverMode::Compare,
                                    !busy,
                                )
                                .on_click(move |_, _, cx| {
                                    s_compare.borrow_mut().mode = ResolverMode::Compare;
                                    let _ = o_compare.update(cx, |_, cx| cx.notify());
                                }),
                            )
                            .child(
                                native_components::choice_button(
                                    "merge-mode-manual",
                                    tr(locale, "Manual Edit"),
                                    mode == ResolverMode::ManualEdit,
                                    !busy,
                                )
                                .on_click(move |_, window, cx| {
                                    {
                                        let mut s = s_manual.borrow_mut();
                                        s.mode = ResolverMode::ManualEdit;
                                        s.manual_dirty = true;
                                        s.sync_manual_editor(window, cx);
                                    }
                                    let _ = o_manual.update(cx, |_, cx| cx.notify());
                                }),
                            ),
                    )
                    .when_some(progress, |row, text| {
                        row.child(div().text_xs().text_color(rgb(MUTED)).child(text))
                    }),
            )
        });

    let body = if preview.is_special {
        div()
            .flex_1()
            .p_4()
            .text_sm()
            .text_color(rgb(AGENT_WAITING))
            .child(tr(locale, "Symlink or submodule conflicts must be resolved manually outside this dialog."))
    } else if preview.is_binary {
        let ours_owner = owner.clone();
        let ours_state = state.clone();
        let ours_root = root.clone();
        let ours_file = file_path.clone();
        let theirs_owner = owner.clone();
        let theirs_state = state.clone();
        let theirs_root = root.clone();
        let theirs_file = file_path.clone();
        div()
            .flex_1()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().text_color(rgb(MUTED)).child(tr(locale, "Binary conflict file. Accept Current or Accept Incoming to resolve, or resolve externally.")))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        native_components::action_button("merge-bin-ours", tr(locale, "Accept Current"), false, false)
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                run_file_resolution(ours_owner.clone(), ours_state.clone(), ours_root.clone(), ours_file.clone(), None, true, locale, window_handle, cx);
                            }),
                    )
                    .child(
                        native_components::action_button("merge-bin-theirs", tr(locale, "Accept Incoming"), false, false)
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                run_file_resolution(theirs_owner.clone(), theirs_state.clone(), theirs_root.clone(), theirs_file.clone(), None, false, locale, window_handle, cx);
                            }),
                    ),
            )
    } else if deleted_side {
        let ours_deleted = preview.ours.is_none();
        let status_line = tr(
            locale,
            if ours_deleted { "Deleted on current branch" } else { "Deleted on incoming branch" },
        );
        let surviving_text = preview
            .ours
            .as_deref()
            .or(preview.theirs.as_deref())
            .unwrap_or_default()
            .to_owned();
        let ours_owner = owner.clone();
        let ours_state = state.clone();
        let ours_root = root.clone();
        let ours_file = file_path.clone();
        let theirs_owner = owner.clone();
        let theirs_state = state.clone();
        let theirs_root = root.clone();
        let theirs_file = file_path.clone();
        div()
            .flex_1()
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().text_color(rgb(AGENT_WAITING)).child(status_line))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Choose a side to keep or delete this file.")))
            .child(code_box("merge-deleted-preview", &surviving_text, Some(220.)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "merge-delete-ours",
                            tr(locale, if ours_deleted { "Delete File" } else { "Keep Current" }),
                            false,
                            ours_deleted,
                        )
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            run_file_resolution(ours_owner.clone(), ours_state.clone(), ours_root.clone(), ours_file.clone(), None, true, locale, window_handle, cx);
                        }),
                    )
                    .child(
                        native_components::action_button(
                            "merge-delete-theirs",
                            tr(locale, if ours_deleted { "Keep Incoming" } else { "Delete File" }),
                            false,
                            !ours_deleted,
                        )
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            run_file_resolution(theirs_owner.clone(), theirs_state.clone(), theirs_root.clone(), theirs_file.clone(), None, false, locale, window_handle, cx);
                        }),
                    ),
            )
    } else {
        match mode {
            ResolverMode::Conflicts => render_conflicts_mode(
                file_path,
                document,
                busy,
                locale,
                owner,
                state,
                root,
                window_handle,
            ),
            ResolverMode::Compare => render_compare_mode(
                file_path,
                preview,
                busy,
                locale,
                owner,
                state,
                root,
                window_handle,
            ),
            ResolverMode::ManualEdit => render_manual_mode(
                file_path,
                document.is_some_and(|doc| doc.has_unparseable_markers),
                busy,
                locale,
                manual_editor,
                manual_text,
                owner,
                state,
                root,
                window_handle,
            ),
        }
    };

    div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
}

#[allow(clippy::too_many_arguments)]
fn render_conflicts_mode(
    file_path: String,
    document: Option<MergeConflictDocument>,
    busy: bool,
    locale: UiLocale,
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    window_handle: gpui::AnyWindowHandle,
) -> gpui::Div {
    let Some(doc) = document else {
        return div().p_4().text_sm().text_color(rgb(MUTED)).child(tr(locale, "No unresolved conflicts"));
    };
    let all_ours_state = state.clone();
    let all_ours_owner = owner.clone();
    let all_theirs_state = state.clone();
    let all_theirs_owner = owner.clone();
    let merged_output = doc.build_merged_text();
    let can_apply = !busy && merged_output.is_some();
    let apply_owner = owner.clone();
    let apply_state = state.clone();
    let apply_root = root.clone();
    let apply_file = file_path.clone();

    let hunks_view = div()
        .id("merge-hunks-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .children(doc.segments.iter().enumerate().map(|(seg_idx, segment)| {
            match segment {
                alera_gpui_desktop::git_merge_resolution::MergeSegment::Text(text) => {
                    code_box(("merge-plain", seg_idx), text, Some(110.)).into_any_element()
                }
                alera_gpui_desktop::git_merge_resolution::MergeSegment::Conflict(hunk) => {
                    render_hunk_card(hunk, busy, locale, owner.clone(), state.clone()).into_any_element()
                }
            }
        }));

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .px_3()
                .py_1()
                .border_b_1()
                .border_color(rgb(BORDER))
                .flex()
                .items_center()
                .gap_2()
                .child(
                    native_components::compact_action("merge-all-ours", tr(locale, "Accept All Current"), !busy)
                        .on_click(move |_, window, cx| {
                            {
                                let mut s = all_ours_state.borrow_mut();
                                if let Some(doc) = &mut s.document {
                                    doc.resolve_all(MergeHunkChoice::Current);
                                    s.manual_dirty = true;
                                }
                                s.sync_manual_editor(window, cx);
                            }
                            let _ = all_ours_owner.update(cx, |_, cx| cx.notify());
                        }),
                )
                .child(
                    native_components::compact_action("merge-all-theirs", tr(locale, "Accept All Incoming"), !busy)
                        .on_click(move |_, window, cx| {
                            {
                                let mut s = all_theirs_state.borrow_mut();
                                if let Some(doc) = &mut s.document {
                                    doc.resolve_all(MergeHunkChoice::Incoming);
                                    s.manual_dirty = true;
                                }
                                s.sync_manual_editor(window, cx);
                            }
                            let _ = all_theirs_owner.update(cx, |_, cx| cx.notify());
                        }),
                ),
        )
        .child(hunks_view)
        .child(
            div()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(BORDER))
                .bg(rgb(TOOLBAR))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{}/{} {}",
                        doc.resolved_count(),
                        doc.hunk_count(),
                        tr(locale, "Conflicts")
                    )),
                )
                .child(
                    native_components::action_button("merge-apply-resolved", tr(locale, "Apply & Mark Resolved"), true, false)
                        .disabled(!can_apply)
                        .on_click(move |_, _, cx| {
                            let Some(content) = merged_output.clone() else {
                                return;
                            };
                            run_file_resolution(
                                apply_owner.clone(),
                                apply_state.clone(),
                                apply_root.clone(),
                                apply_file.clone(),
                                Some(content),
                                true,
                                locale,
                                window_handle,
                                cx,
                            );
                        }),
                ),
        )
}

fn render_hunk_card(
    hunk: &MergeConflictHunk,
    busy: bool,
    locale: UiLocale,
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
) -> gpui::Div {
    let idx = hunk.index;
    let resolved = hunk.resolved_text();
    let choice_btn = |id: &'static str, label: String, choice: Option<MergeHunkChoice>, active: bool| {
        let s = state.clone();
        let o = owner.clone();
        native_components::choice_button((id, idx), label, active, !busy).on_click(move |_, window, cx| {
            {
                let mut st = s.borrow_mut();
                if let Some(doc) = &mut st.document {
                    doc.resolve_hunk(idx, choice);
                    st.manual_dirty = true;
                }
                st.sync_manual_editor(window, cx);
            }
            let _ = o.update(cx, |_, cx| cx.notify());
        })
    };

    let body = if let Some(text) = resolved {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().text_color(rgb(AGENT_DONE)).child(tr(locale, "Resolved Output")))
            .child(code_box(("merge-hunk-resolved", idx), &text, Some(160.)))
    } else {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div().min_w_0().flex_1().flex().flex_col().gap_1()
                            .child(div().text_xs().text_color(rgb(AGENT_WORKING)).child(tr(locale, "Current (Ours)")))
                            .child(code_box(("merge-hunk-ours", idx), &hunk.ours, Some(160.))),
                    )
                    .child(
                        div().min_w_0().flex_1().flex().flex_col().gap_1()
                            .child(div().text_xs().text_color(rgb(AGENT_DONE)).child(tr(locale, "Incoming (Theirs)")))
                            .child(code_box(("merge-hunk-theirs", idx), &hunk.theirs, Some(160.))),
                    ),
            )
            .when_some(hunk.base.as_ref(), |col, base| {
                col.child(
                    div().flex().flex_col().gap_1()
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Base")))
                        .child(code_box(("merge-hunk-base", idx), base, Some(110.))),
                )
            })
    };

    div()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(if hunk.choice.is_some() { AGENT_DONE } else { AGENT_WAITING }))
        .bg(rgb(ELEVATED))
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(format!("Conflict #{}", idx + 1)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(choice_btn("hunk-ours", tr(locale, "Accept Current"), Some(MergeHunkChoice::Current), hunk.choice == Some(MergeHunkChoice::Current)))
                        .child(choice_btn("hunk-theirs", tr(locale, "Accept Incoming"), Some(MergeHunkChoice::Incoming), hunk.choice == Some(MergeHunkChoice::Incoming)))
                        .child(choice_btn("hunk-both", tr(locale, "Accept Both"), Some(MergeHunkChoice::BothCurrentFirst), hunk.choice == Some(MergeHunkChoice::BothCurrentFirst)))
                        .when(hunk.base.is_some(), |row| {
                            row.child(choice_btn("hunk-base", tr(locale, "Keep Base"), Some(MergeHunkChoice::Base), hunk.choice == Some(MergeHunkChoice::Base)))
                        })
                        .when(hunk.choice.is_some(), |row| {
                            row.child(choice_btn("hunk-undo", tr(locale, "Undo"), None, false))
                        }),
                ),
        )
        .child(body)
}

#[allow(clippy::too_many_arguments)]
fn render_compare_mode(
    file_path: String,
    preview: GitMergeConflictPreview,
    busy: bool,
    locale: UiLocale,
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    window_handle: gpui::AnyWindowHandle,
) -> gpui::Div {
    let ours_owner = owner.clone();
    let ours_state = state.clone();
    let ours_root = root.clone();
    let ours_file = file_path.clone();
    let theirs_owner = owner.clone();
    let theirs_state = state.clone();
    let theirs_root = root.clone();
    let theirs_file = file_path.clone();
    let deleted = tr(locale, "(deleted)");
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .p_3()
                .flex()
                .gap_2()
                .child(
                    div().min_w_0().flex_1().flex().flex_col().gap_1()
                        .child(div().text_xs().text_color(rgb(AGENT_WORKING)).child(tr(locale, "Current (Ours)")))
                        .child(code_box("cmp-ours", preview.ours.as_deref().unwrap_or(deleted.as_str()), None)),
                )
                .when_some(preview.base.as_ref(), |row, base| {
                    row.child(
                        div().min_w_0().flex_1().flex().flex_col().gap_1()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Base")))
                            .child(code_box("cmp-base", base, None)),
                    )
                })
                .child(
                    div().min_w_0().flex_1().flex().flex_col().gap_1()
                        .child(div().text_xs().text_color(rgb(AGENT_DONE)).child(tr(locale, "Incoming (Theirs)")))
                        .child(code_box("cmp-theirs", preview.theirs.as_deref().unwrap_or(deleted.as_str()), None)),
                ),
        )
        .child(
            div()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(BORDER))
                .bg(rgb(TOOLBAR))
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    native_components::action_button("merge-cmp-ours", tr(locale, "Accept Current"), false, false)
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            run_file_resolution(ours_owner.clone(), ours_state.clone(), ours_root.clone(), ours_file.clone(), None, true, locale, window_handle, cx);
                        }),
                )
                .child(
                    native_components::action_button("merge-cmp-theirs", tr(locale, "Accept Incoming"), false, false)
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            run_file_resolution(theirs_owner.clone(), theirs_state.clone(), theirs_root.clone(), theirs_file.clone(), None, false, locale, window_handle, cx);
                        }),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_manual_mode(
    file_path: String,
    unparseable: bool,
    busy: bool,
    locale: UiLocale,
    manual_editor: &Entity<TextareaState>,
    manual_text: &str,
    owner: gpui::WeakEntity<Workbench>,
    state: Rc<RefCell<MergeResolverState>>,
    root: PathBuf,
    window_handle: gpui::AnyWindowHandle,
) -> gpui::Div {
    let has_markers = has_git_conflict_markers(manual_text);
    let can_save = !busy && !has_markers;
    let content = manual_text.to_owned();
    div()
        .flex_1()
        .min_h_0()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .when(unparseable, |col| {
            col.child(
                div().text_xs().text_color(rgb(AGENT_WAITING)).child(tr(
                    locale,
                    "Conflict markers could not be parsed cleanly. Edit the merged result manually.",
                )),
            )
        })
        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(
            locale,
            "Edit the merged content directly, then save to mark the file resolved.",
        )))
        .child(Textarea::new(manual_editor).w_full().flex_1().min_h(px(220.)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_xs().text_color(rgb(if has_markers { AGENT_BLOCKED } else { AGENT_DONE })).child(tr(
                    locale,
                    if has_markers {
                        "Conflict markers are still present in the editor."
                    } else {
                        "Merged result has no conflict markers."
                    },
                )))
                .child(
                    native_components::action_button("merge-manual-save", tr(locale, "Save & Mark Resolved"), true, false)
                        .disabled(!can_save)
                        .on_click(move |_, _, cx| {
                            run_file_resolution(
                                owner.clone(),
                                state.clone(),
                                root.clone(),
                                file_path.clone(),
                                Some(content.clone()),
                                true,
                                locale,
                                window_handle,
                                cx,
                            );
                        }),
                ),
        )
}

fn code_box(id: impl Into<gpui::ElementId>, text: &str, max_height: Option<f32>) -> gpui::Stateful<gpui::Div> {
    let base = div()
        .id(id)
        .w_full()
        .overflow_y_scroll()
        .overflow_x_scroll()
        .p_2()
        .rounded_sm()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(PANEL))
        .text_xs()
        .font_family("JetBrains Mono")
        .text_color(rgb(if text.is_empty() { FAINT } else { TEXT }))
        .child(if text.is_empty() { "(empty)".to_owned() } else { text.to_owned() });
    if let Some(limit) = max_height {
        base.max_h(px(limit))
    } else {
        base.flex_1().min_h_0()
    }
}
