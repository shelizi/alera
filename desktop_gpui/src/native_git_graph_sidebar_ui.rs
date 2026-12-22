//! Bounded, independent sidebar history inspections of immutable commits.
use super::*;
use alera_gpui_desktop::git_branch_compare::{
    compare_commit_files_with_stats, range_comparison_root, CommitFileLineStats,
};
use crate::native_compared_file_ui::{compared_file_row_with_stats, ComparedFileAction, COMPARED_FILE_ROW_HEIGHT};
use std::sync::atomic::{AtomicBool as CancelFlag, Ordering as CancelOrdering};

const MAX_EXPANDED_COMMITS: usize = 12;
const MAX_CACHED_COMMITS: usize = 12;
const MAX_CACHED_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SidebarCommitKey {
    pub(super) generation: u64,
    pub(super) history_request: u64,
    pub(super) scope: Option<String>,
    pub(super) oid: String,
}

impl SidebarCommitKey {
    fn matches_context(&self, view: &Workbench) -> bool {
        view.git_history_sidebar_open
            && !view.git_history_loading
            && view.workspace_generation == self.generation
            && view.git_history_request == self.history_request
            && view.git_history_options.git_diff_root == self.scope
    }

    fn current_in(&self, view: &Workbench) -> bool {
        self.matches_context(view)
            && view.git_history.as_ref().is_some_and(|history| history.commits.iter().any(|commit| commit.oid == self.oid))
    }

    fn matches_scope(&self, generation: u64, scope: Option<&str>) -> bool {
        self.generation == generation && self.scope.as_deref() == scope
    }
}

#[derive(Clone)]
pub(super) struct SidebarCommitSnapshot {
    pub(super) root: PathBuf,
    pub(super) comparison: Arc<BranchFileComparison>,
    pub(super) stats: Arc<Vec<Option<CommitFileLineStats>>>,
}

impl SidebarCommitSnapshot {
    /// Conservative retained-inventory budget (not the Git blob read budget).
    fn retained_bytes(&self) -> usize {
        let comparison = &self.comparison;
        let paths = comparison.files.iter().flat_map(|file|[file.old_path.as_ref(), file.new_path.as_ref()]).flatten()
            .fold(0usize, |bytes,path| bytes.saturating_add(path.capacity()));
        let strings = [&comparison.current_branch,&comparison.selected_branch,&comparison.merge_base_oid,
            &comparison.source_oid,&comparison.source_branch,&comparison.target_oid,&comparison.target_branch]
            .iter().map(|s|s.capacity()).sum::<usize>();
        std::mem::size_of::<BranchFileComparison>()
            .saturating_add(comparison.files.capacity().saturating_mul(std::mem::size_of::<alera_gpui_desktop::git_branch_compare::ComparedFile>()))
            .saturating_add(self.stats.capacity().saturating_mul(std::mem::size_of::<Option<CommitFileLineStats>>()))
            .saturating_add(paths)
            .saturating_add(strings)
            .saturating_add(self.root.capacity())
    }
}

struct CachedSidebarCommit {
    key: SidebarCommitKey,
    snapshot: SidebarCommitSnapshot,
    bytes: usize,
}

pub(super) struct SidebarCommitEntry {
    pub(super) key: SidebarCommitKey,
    pub(super) ticket: u64,
    subject: String,
    pub(super) result: Option<Result<SidebarCommitSnapshot, String>>,
    pub(super) scroll: UniformListScrollHandle,
}

#[derive(Clone)]
struct SidebarCommitJob {
    key: SidebarCommitKey,
    ticket: u64,
    workspace: PathBuf,
    cancelled: Arc<CancelFlag>,
}

impl SidebarCommitJob {
    fn load(&self) -> Result<SidebarCommitSnapshot, String> {
        let cancelled = || self.cancelled.load(CancelOrdering::Acquire);
        if cancelled() { return Err("Commit inspection cancelled".into()); }
        let root = range_comparison_root(&self.workspace, self.key.scope.as_deref())?;
        let (comparison, stats) = compare_commit_files_with_stats(&root, &self.key.oid, cancelled)?;
        Ok(SidebarCommitSnapshot { root, comparison: Arc::new(comparison), stats: Arc::new(stats) })
    }
}

#[derive(Default)]
pub(super) struct SidebarCommitInspector {
    entries: Vec<SidebarCommitEntry>,
    cached: Vec<CachedSidebarCommit>,
    ticket: u64,
    running: Option<SidebarCommitJob>,
}

impl SidebarCommitInspector {
    pub(super) fn close(&mut self) {
        if let Some(job) = &self.running { job.cancelled.store(true, CancelOrdering::Release); }
        // A cancelled worker still owns the sole slot until completion.
        self.entries.clear();
        self.cached.clear();
    }

    /// Stop obsolete work before a refresh; keep only same-scope immutable
    /// inventories until the replacement history confirms their membership.
    pub(super) fn prepare_refresh(&mut self, generation: u64, scope: Option<&str>) {
        if let Some(job) = &self.running { job.cancelled.store(true, CancelOrdering::Release); }
        self.entries.retain(|entry| entry.key.matches_scope(generation,scope));
        self.cached.retain(|entry| entry.key.matches_scope(generation,scope));
    }

    pub(super) fn reconcile_history<'a>(&mut self, generation: u64, request: u64, scope: Option<&str>, commits: impl Iterator<Item=&'a str>, same_repository: bool) {
        if !same_repository {
            self.close();
            return;
        }
        if self.entries.is_empty() && self.cached.is_empty() { return; }
        let ids: std::collections::HashSet<&str> = commits.collect();
        self.entries.retain(|entry|entry.key.matches_scope(generation,scope) && ids.contains(entry.key.oid.as_str()));
        self.cached.retain(|entry|entry.key.matches_scope(generation,scope) && ids.contains(entry.key.oid.as_str()));
        for entry in &mut self.entries {
            self.ticket=self.ticket.wrapping_add(1);
            entry.ticket=self.ticket;
            entry.key.history_request=request;
        }
        for entry in &mut self.cached { entry.key.history_request=request; }
    }

    fn take_cached(&mut self, key: &SidebarCommitKey) -> Option<SidebarCommitSnapshot> {
        let index=self.cached.iter().position(|entry| &entry.key==key)?;
        Some(self.cached.remove(index).snapshot)
    }

    fn remember(&mut self, key: SidebarCommitKey, snapshot: SidebarCommitSnapshot) {
        let bytes=snapshot.retained_bytes().saturating_add(key.oid.capacity())
            .saturating_add(key.scope.as_ref().map_or(0,|scope|scope.capacity()))
            .saturating_add(std::mem::size_of::<CachedSidebarCommit>());
        if bytes>MAX_CACHED_BYTES { return; }
        self.cached.retain(|entry|entry.key!=key);
        self.cached.insert(0,CachedSidebarCommit{key,snapshot,bytes});
        while self.cached.len()>MAX_CACHED_COMMITS || self.cached.iter().map(|entry|entry.bytes).sum::<usize>()>MAX_CACHED_BYTES {
            self.cached.pop();
        }
    }

    pub(super) fn has_open(&self) -> bool { !self.entries.is_empty() }

    pub(super) fn expanded(&self, oid: &str) -> bool {
        self.entries.iter().any(|entry| entry.key.oid == oid)
    }

    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub(super) fn entry(&self, oid: &str) -> Option<&SidebarCommitEntry> {
        self.entries.iter().find(|entry| entry.key.oid == oid)
    }

    fn insert(&mut self, key: SidebarCommitKey, subject: String) -> bool {
        if self.entries.len() >= MAX_EXPANDED_COMMITS || self.entries.iter().any(|entry| entry.key == key) {
            return false;
        }
        self.ticket = self.ticket.wrapping_add(1);
        let result=self.take_cached(&key).map(Ok);
        self.entries.insert(0, SidebarCommitEntry {
            key, ticket: self.ticket, subject, result, scroll: UniformListScrollHandle::new(),
        });
        true
    }

    fn remove(&mut self, key: &SidebarCommitKey, ticket: u64) -> bool {
        let Some(index) = self.entries.iter().position(|entry| &entry.key == key && entry.ticket == ticket) else { return false; };
        if let Some(job) = &self.running {
            if &job.key == key && job.ticket == ticket {
                job.cancelled.store(true, CancelOrdering::Release);
            }
        }
        let entry=self.entries.remove(index);
        if let Some(Ok(snapshot))=entry.result { self.remember(entry.key,snapshot); }
        true
    }

    fn start_next(&mut self, workspace: PathBuf) -> Option<SidebarCommitJob> {
        if self.running.is_some() { return None; }
        // Latest expansion appears first visually; dispatch pending work FIFO.
        let entry = self.entries.iter().rev().find(|entry| entry.result.is_none())?;
        let job = SidebarCommitJob {
            key: entry.key.clone(), ticket: entry.ticket, workspace, cancelled: Arc::new(CancelFlag::new(false)),
        };
        self.running = Some(job.clone());
        Some(job)
    }

    fn finish(&mut self, job: &SidebarCommitJob, result: Result<SidebarCommitSnapshot, String>, current: bool) -> bool {
        if !self.running.as_ref().is_some_and(|running| Arc::ptr_eq(&running.cancelled, &job.cancelled)) {
            return false;
        }
        self.running = None;
        if current && !job.cancelled.load(CancelOrdering::Acquire) {
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == job.key && entry.ticket == job.ticket) {
                entry.result = Some(result);
            }
        } else if !current && !job.cancelled.load(CancelOrdering::Acquire) {
            self.remove(&job.key, job.ticket);
        }
        // A refresh deliberately cancelled the old worker but may retain the
        // pending entry. Its replacement starts only after history installs.
        true
    }

    fn snapshot(&self, key: &SidebarCommitKey, ticket: u64) -> Option<SidebarCommitSnapshot> {
        self.entries.iter().find(|entry| &entry.key == key && entry.ticket == ticket)?.result.as_ref()?.as_ref().ok().cloned()
    }
}

impl Drop for SidebarCommitInspector {
    fn drop(&mut self) { self.close(); }
}

impl Workbench {
    pub(super) fn toggle_sidebar_commit_files(&mut self, oid: String, subject: String, generation: u64, history_request: u64, cx: &mut Context<Self>) {
        let key = SidebarCommitKey {
            generation, history_request, scope: self.git_history_options.git_diff_root.clone(), oid,
        };
        if !key.current_in(self) { return; }
        let inspector = &mut self.git_sidebar_commit_inspector;
        if let Some(ticket) = inspector.entries.iter().find(|entry| entry.key == key).map(|entry| entry.ticket) {
            inspector.remove(&key, ticket);
        } else if !inspector.insert(key, subject) {
            self.model.set_status(format!("Up to {MAX_EXPANDED_COMMITS} expanded commits; collapse one to open another"));
        }
        self.start_next_sidebar_commit_files(cx);
        cx.notify();
    }

    pub(super) fn start_next_sidebar_commit_files(&mut self, cx: &mut Context<Self>) {
        if self.git_history_loading || !self.git_history_sidebar_open { return; }
        let Some(job) = self.git_sidebar_commit_inspector.start_next(self.model.root().to_path_buf()) else { return; };
        let worker = job.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { worker.load() }).await;
            owner.update(cx, |view, cx| {
                let current = job.key.current_in(view);
                if !view.git_sidebar_commit_inspector.finish(&job, result, current) { return; }
                view.start_next_sidebar_commit_files(cx);
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Reuse the already-discovered exact commit/parent tree inventory.
    /// Only an explicit file/open-all action opens the center graph.
    pub(super) fn open_sidebar_commit_file(&mut self, key: &SidebarCommitKey, ticket: u64, snapshot: &Arc<BranchFileComparison>, index: usize, original: bool, cx: &mut Context<Self>) {
        if !key.current_in(self) || index >= snapshot.files.len() { return; }
        let Some(current) = self.git_sidebar_commit_inspector.snapshot(key, ticket) else { return; };
        if !Arc::ptr_eq(&current.comparison, snapshot) || current.comparison.target_oid != key.oid { return; }
        self.open_center_git_graph(cx);
        self.advance_git_diff_request();
        self.git_graph_range_anchor = None;
        self.git_graph_selected_commit = Some(key.oid.clone());
        self.git_branch_compare_loading = false;
        self.git_graph_compare_center = true;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_patch();
        self.git_graph_compare_scope = key.scope.clone();
        self.git_graph_compare_files_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.git_file_diff_paging = None;
        self.center_git_diff_source = None;
        self.center_git_diff_hunk = None;
        self.center_git_diff_rows = Arc::new(Vec::new());
        self.git_branch_comparison_root = Some(current.root);
        self.git_diff = Some(current.comparison.summary());
        self.git_branch_comparison = Some(current.comparison);
        self.git_diff_loading = false;
        self.preview_git_compared_file(index, false, cx);
        if original { self.open_git_compared_original_tab(index, cx); }
        cx.notify();
    }

    pub(super) fn render_sidebar_commit_inspector(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let inspector = &self.git_sidebar_commit_inspector;
        if !inspector.has_open() { return None; }
        let mut group = div().id("git-sidebar-commit-inspectors").flex().flex_col().w_full().min_w_0().flex_shrink_0();
        for entry in &inspector.entries {
            if entry.key.matches_context(self) {
                group = group.child(self.render_sidebar_commit_entry(entry, cx));
            }
        }
        Some(group.into_any_element())
    }

    fn render_sidebar_commit_entry(&self, entry: &SidebarCommitEntry, cx: &mut Context<Self>) -> gpui::AnyElement {
        let key = entry.key.clone();
        let ticket = entry.ticket;
        let close_key = key.clone();
        let title = format!("{} · {}", key.oid.chars().take(8).collect::<String>(), entry.subject);
        let mut panel = div().id(("git-sidebar-commit-inspector",ticket as usize)).w_full().min_w_0().flex_shrink_0()
            .flex().flex_col().gap_1().p_1().bg(rgb(PANEL)).border_t_1().border_color(rgb(BORDER))
            .child(div().flex().items_center().gap_1().min_w_0()
                .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(TEXT)).child(title))
                .child(icon_button(("git-sidebar-commit-inspector-close",ticket as usize), UiIcon::Close, "Collapse commit files", false)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.git_sidebar_commit_inspector.remove(&close_key,ticket);
                        view.start_next_sidebar_commit_files(cx);
                        cx.notify();
                    }))));
        match entry.result.as_ref() {
            None => panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child("Loading commit files…")),
            Some(Err(error)) => panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(format!("Cannot load commit files: {error}"))),
            Some(Ok(snapshot)) if snapshot.comparison.files.is_empty() => panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child("No file changes")),
            Some(Ok(snapshot)) => {
                let snapshot = snapshot.clone();
                let count = snapshot.comparison.files.len();
                let all = snapshot.comparison.clone();
                let all_key = key.clone();
                let button = Button::new(("git-sidebar-commit-open-all",ticket as usize)).compact().outline()
                    .label(format!("Open All Changes · {count}"))
                    .on_click(cx.listener(move |view, _, _, cx| view.open_sidebar_commit_file(&all_key, ticket, &all, 0, false, cx)));
                #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                let button = if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1") {
                    let probe_key = format!("sidebar-open-all:{}", key.oid);
                    div().relative().child(button).child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
                        crate::native_git_graph_workbench_smoke::record_graph_subject(probe_key.clone(),bounds);
                    }).absolute().inset_0()).into_any_element()
                } else { button.into_any_element() };
                #[cfg(not(all(feature="workbench-graph-smoke",debug_assertions)))]
                let button = button.into_any_element();
                panel = panel.child(button).child(
                    gpui::uniform_list(("git-sidebar-commit-virtual-files",ticket as usize), count,
                        cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                            if !key.matches_context(view) || !view.git_sidebar_commit_inspector.snapshot(&key,ticket).is_some_and(|current| Arc::ptr_eq(&current.comparison, &snapshot.comparison)) {
                                return Vec::new();
                            }
                            range.filter_map(|index| snapshot.comparison.files.get(index).map(|file| (index, file)))
                                .map(|(index, file)| {
                                    let owner = cx.entity().downgrade();
                                    let menu_owner = owner.clone();
                                    let comparison = snapshot.comparison.clone();
                                    let menu_comparison = comparison.clone();
                                    let menu_root = snapshot.root.clone();
                                    let key = key.clone();
                                    let menu_key = key.clone();
                                    let stats = snapshot.stats.get(index).copied().flatten();
                                    let status = file.status;
                                    let working_relative = file.working_relative_path().map(Path::to_path_buf);
                                    let row = compared_file_row_with_stats(index, file, stats, move |action, _, cx| {
                                        let _ = owner.update(cx, |view, cx| view.open_sidebar_commit_file(
                                            &key, ticket, &comparison, index, matches!(action, ComparedFileAction::Original), cx
                                        ));
                                    });
                                    div()
                                        .id(("git-sidebar-commit-file-menu", index))
                                        .w_full()
                                        .child(row)
                                        .context_menu(move |mut menu, _, cx| {
                                            let locale = menu_owner
                                                .upgrade()
                                                .map(|entity| entity.read(cx).settings_menu_locale)
                                                .unwrap_or_else(|| UiLocale::from_preference("system"));
                                            let preview_owner = menu_owner.clone();
                                            let preview_key = menu_key.clone();
                                            let preview_comparison = menu_comparison.clone();
                                            menu = menu.item(
                                                gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                    locale,
                                                    "Preview changes",
                                                ))
                                                .on_click(move |_, _, cx| {
                                                    let _ = preview_owner.update(cx, |view, cx| {
                                                        view.open_sidebar_commit_file(
                                                            &preview_key,
                                                            ticket,
                                                            &preview_comparison,
                                                            index,
                                                            false,
                                                            cx,
                                                        );
                                                    });
                                                }),
                                            );
                                            if status != "A" {
                                                let original_owner = menu_owner.clone();
                                                let original_key = menu_key.clone();
                                                let original_comparison = menu_comparison.clone();
                                                menu = menu.item(
                                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                        locale,
                                                        "Open committed source-side original as a read-only tab",
                                                    ))
                                                    .on_click(move |_, _, cx| {
                                                        let _ = original_owner.update(cx, |view, cx| {
                                                            view.open_sidebar_commit_file(
                                                                &original_key,
                                                                ticket,
                                                                &original_comparison,
                                                                index,
                                                                true,
                                                                cx,
                                                            );
                                                        });
                                                    }),
                                                );
                                            }
                                            let resolved = working_relative.as_ref().and_then(|rel| {
                                                let entity = menu_owner.upgrade()?;
                                                let view = entity.read(cx);
                                                let path = alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                                                    view.model.root(),
                                                    &menu_root,
                                                    rel,
                                                )?;
                                                let workspace_root = dunce::canonicalize(view.model.root()).ok()?;
                                                let workspace_rel = path.strip_prefix(&workspace_root).ok()?.to_path_buf();
                                                Some((path, workspace_rel))
                                            });
                                            if let Some((_, workspace_rel)) = resolved {
                                                let open_owner = menu_owner.clone();
                                                let open_key = menu_key.clone();
                                                let open_comparison = menu_comparison.clone();
                                                let open_root = menu_root.clone();
                                                let open_rel = working_relative.clone();
                                                menu = menu.separator().item(
                                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                        locale,
                                                        "Open File",
                                                    ))
                                                    .on_click(move |_, _, cx| {
                                                        let _ = open_owner.update(cx, |view, cx| {
                                                            if !open_key.matches_context(view)
                                                                || !view
                                                                    .git_sidebar_commit_inspector
                                                                    .snapshot(&open_key, ticket)
                                                                    .is_some_and(|current| {
                                                                        Arc::ptr_eq(&current.comparison, &open_comparison)
                                                                    })
                                                            {
                                                                return;
                                                            }
                                                            let Some(rel) = open_rel.as_deref() else { return; };
                                                            let Some(path) = alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                                                                view.model.root(),
                                                                &open_root,
                                                                rel,
                                                            ) else {
                                                                view.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                                                                cx.notify();
                                                                return;
                                                            };
                                                            if view.open_main_working_editor_path(&path, cx).is_ok() {
                                                                view.persist_session();
                                                            }
                                                            cx.notify();
                                                        });
                                                    }),
                                                );
                                                let beside_owner = menu_owner.clone();
                                                let beside_key = menu_key.clone();
                                                let beside_comparison = menu_comparison.clone();
                                                let beside_root = menu_root.clone();
                                                let beside_rel = working_relative.clone();
                                                menu = menu.item(
                                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                        locale,
                                                        "Open in Other Pane",
                                                    ))
                                                    .on_click(move |_, window, cx| {
                                                        let _ = beside_owner.update(cx, |view, cx| {
                                                            if !beside_key.matches_context(view)
                                                                || !view
                                                                    .git_sidebar_commit_inspector
                                                                    .snapshot(&beside_key, ticket)
                                                                    .is_some_and(|current| {
                                                                        Arc::ptr_eq(&current.comparison, &beside_comparison)
                                                                    })
                                                            {
                                                                return;
                                                            }
                                                            let Some(rel) = beside_rel.as_deref() else { return; };
                                                            let Some(path) = alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                                                                view.model.root(),
                                                                &beside_root,
                                                                rel,
                                                            ) else {
                                                                view.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                                                                cx.notify();
                                                                return;
                                                            };
                                                            if view.open_file_beside(&path, window, cx) {
                                                                view.persist_session();
                                                            }
                                                            cx.notify();
                                                        });
                                                    }),
                                                );
                                                let history_owner = menu_owner.clone();
                                                let history_key = menu_key.clone();
                                                let history_comparison = menu_comparison.clone();
                                                menu = menu.item(
                                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                        locale,
                                                        "View File History",
                                                    ))
                                                    .on_click(move |_, _, cx| {
                                                        let _ = history_owner.update(cx, |view, cx| {
                                                            if !history_key.matches_context(view)
                                                                || !view
                                                                    .git_sidebar_commit_inspector
                                                                    .snapshot(&history_key, ticket)
                                                                    .is_some_and(|current| {
                                                                        Arc::ptr_eq(&current.comparison, &history_comparison)
                                                                    })
                                                            {
                                                                return;
                                                            }
                                                            view.right_sidebar_view = RightSidebarView::Git;
                                                            view.right_sidebar_visible = true;
                                                            view.save_sidebar_layout(cx);
                                                            view.open_git_change_file_history(&workspace_rel, cx);
                                                        });
                                                    }),
                                                );
                                            }
                                            menu
                                        })
                                }).collect::<Vec<_>>()
                        })
                    ).track_scroll(&entry.scroll).h(px(COMPARED_FILE_ROW_HEIGHT * count.min(5) as f32)).w_full().flex_shrink_0()
                );
            }
        }
        panel.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(oid: &str) -> SidebarCommitKey {
        SidebarCommitKey { generation: 1, history_request: 2, scope: Some("nested".into()), oid: oid.into() }
    }

    #[test]
    fn multiple_expansions_keep_independent_tickets_and_one_worker() {
        let mut inspector = SidebarCommitInspector::default();
        let a = key("a");
        let b = key("b");
        assert!(inspector.insert(a.clone(), "a".into()));
        let first = inspector.start_next("fixture".into()).unwrap();
        assert!(inspector.insert(b.clone(), "b".into()));
        assert!(inspector.expanded("a") && inspector.expanded("b"));
        assert!(inspector.start_next("fixture".into()).is_none());
        assert!(inspector.remove(&a, first.ticket));
        assert!(first.cancelled.load(CancelOrdering::Acquire));
        assert!(inspector.insert(a.clone(), "reopened".into()));
        assert!(inspector.start_next("fixture".into()).is_none());
        assert!(inspector.finish(&first, Err("old result".into()), true));
        assert!(inspector.snapshot(&a, first.ticket).is_none());
        let second = inspector.start_next("fixture".into()).unwrap();
        assert_eq!(second.key, b);
        assert!(!inspector.finish(&first, Err("duplicate".into()), true));
        assert!(inspector.finish(&second, Err("b result".into()), true));
        let third = inspector.start_next("fixture".into()).unwrap();
        assert_eq!(third.key, a);
        assert_ne!(third.ticket, first.ticket);
        assert!(inspector.expanded("b"));
        inspector.close();
        assert!(third.cancelled.load(CancelOrdering::Acquire));
        assert!(!inspector.has_open());
        assert!(inspector.finish(&third, Err("stale".into()), false));
    }

    fn fixture_snapshot(oid: &str) -> SidebarCommitSnapshot {
        use alera_gpui_desktop::git_branch_compare::ComparisonBasis;
        SidebarCommitSnapshot {
            root:"fixture".into(),
            comparison:Arc::new(BranchFileComparison{
                current_branch:String::new(),selected_branch:oid.into(),direction:CompareDirection::CurrentToSelected,
                basis:ComparisonBasis::CommitParent,merge_base_oid:String::new(),source_oid:"parent".into(),
                source_branch:"parent".into(),target_oid:oid.into(),target_branch:oid.into(),
                ahead:0,behind:0,files:Vec::new(),
            }),
            stats:Arc::new(Vec::new()),
        }
    }

    #[test]
    fn collapsed_ready_snapshot_reopens_without_a_discovery_worker() {
        let mut inspector=SidebarCommitInspector::default();
        let key=key("a");
        let snapshot=fixture_snapshot("a");
        assert!(inspector.insert(key.clone(),"a".into()));
        let job=inspector.start_next("fixture".into()).unwrap();
        assert!(inspector.finish(&job,Ok(snapshot.clone()),true));
        assert!(inspector.remove(&key,job.ticket));
        assert_eq!(inspector.cached.len(),1);
        assert!(inspector.insert(key.clone(),"a".into()));
        let entry=inspector.entries.first().unwrap();
        assert_ne!(entry.ticket,job.ticket);
        assert!(Arc::ptr_eq(&entry.result.as_ref().unwrap().as_ref().unwrap().comparison,&snapshot.comparison));
        assert!(inspector.snapshot(&key,job.ticket).is_none());
        assert!(inspector.start_next("fixture".into()).is_none());
        inspector.close();
        assert!(inspector.cached.is_empty());
    }

    #[test]
    fn refresh_retains_loaded_entries_and_restarts_only_pending_members() {
        let mut inspector=SidebarCommitInspector::default();
        let a=key("a"); let b=key("b"); let c=key("c");
        let snapshot=fixture_snapshot("a");
        inspector.insert(a.clone(),"a".into());
        let first=inspector.start_next("fixture".into()).unwrap();
        assert!(inspector.finish(&first,Ok(snapshot.clone()),true));
        inspector.insert(b.clone(),"b".into());
        inspector.insert(c.clone(),"c".into());
        let pending=inspector.start_next("fixture".into()).unwrap();
        assert_eq!(pending.key,b);
        inspector.prepare_refresh(1,Some("nested"));
        assert!(pending.cancelled.load(CancelOrdering::Acquire));
        assert!(inspector.finish(&pending,Err("cancelled".into()),false));
        assert!(inspector.expanded("b"));
        inspector.reconcile_history(1,3,Some("nested"),["a","b"].into_iter(),true);
        assert!(!inspector.expanded("c"));
        let a_new=SidebarCommitKey{history_request:3,..a.clone()};
        let a_entry=inspector.entries.iter().find(|entry|entry.key==a_new).unwrap();
        assert!(Arc::ptr_eq(&inspector.snapshot(&a_new,a_entry.ticket).unwrap().comparison,&snapshot.comparison));
        assert!(inspector.snapshot(&a,first.ticket).is_none());
        let next=inspector.start_next("fixture".into()).unwrap();
        assert_eq!(next.key.oid,"b");
        assert_eq!(next.key.history_request,3);
        assert_ne!(next.ticket,pending.ticket);
        assert!(!inspector.finish(&pending,Err("duplicate".into()),true));
        let ticket=a_entry_ticket(&inspector,&a_new); assert!(inspector.remove(&a_new,ticket));
        inspector.reconcile_history(1,4,Some("nested"),["b"].into_iter(),true);
        assert!(inspector.cached.is_empty());
        inspector.prepare_refresh(1,None);
        assert!(!inspector.has_open());
        assert!(next.cancelled.load(CancelOrdering::Acquire));
    }

    fn a_entry_ticket(inspector:&SidebarCommitInspector,key:&SidebarCommitKey)->u64{
        inspector.entries.iter().find(|entry|&entry.key==key).unwrap().ticket
    }

    #[test]
    fn collapsed_cache_evicts_oldest_and_rejects_oversized_inventories() {
        let mut inspector=SidebarCommitInspector::default();
        for index in 0..=MAX_CACHED_COMMITS {
            let oid=index.to_string();
            inspector.remember(key(&oid),fixture_snapshot(&oid));
        }
        assert_eq!(inspector.cached.len(),MAX_CACHED_COMMITS);
        assert!(inspector.take_cached(&key("0")).is_none());
        assert!(inspector.take_cached(&key(&MAX_CACHED_COMMITS.to_string())).is_some());
        let mut oversized=fixture_snapshot("oversized");
        oversized.root=PathBuf::with_capacity(MAX_CACHED_BYTES+1);
        inspector.remember(key("oversized"),oversized);
        assert!(inspector.take_cached(&key("oversized")).is_none());
        inspector.reconcile_history(1,3,Some("nested"),["1","2"].into_iter(),false);
        assert!(inspector.cached.is_empty());
    }

    #[test]
    fn expansion_budget_is_explicit_and_does_not_evict_open_commits() {
        let mut inspector = SidebarCommitInspector::default();
        for index in 0..MAX_EXPANDED_COMMITS {
            assert!(inspector.insert(key(&index.to_string()), String::new()));
        }
        assert!(!inspector.insert(key("overflow"), String::new()));
        assert!(inspector.expanded("0"));
        let oldest = inspector.entries.last().unwrap().ticket;
        assert!(inspector.remove(&key("0"), oldest));
        assert!(inspector.insert(key("overflow"), String::new()));
    }
}
