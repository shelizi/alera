//! Bounded, independent sidebar history inspections of immutable commits.
use super::*;
use alera_gpui_desktop::git_branch_compare::{
    compare_commit_files_with_stats, range_comparison_root, CommitFileLineStats,
};
use crate::native_compared_file_ui::{compared_file_row_with_stats, ComparedFileAction, COMPARED_FILE_ROW_HEIGHT};
use std::sync::atomic::{AtomicBool as CancelFlag, Ordering as CancelOrdering};

const MAX_EXPANDED_COMMITS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SidebarCommitKey {
    pub(super) generation: u64,
    pub(super) history_request: u64,
    pub(super) scope: Option<String>,
    pub(super) oid: String,
}

impl SidebarCommitKey {
    fn current_in(&self, view: &Workbench) -> bool {
        view.git_history_sidebar_open
            && !view.git_history_loading
            && view.workspace_generation == self.generation
            && view.git_history_request == self.history_request
            && view.git_history_options.git_diff_root == self.scope
            && view.git_history.as_ref().is_some_and(|history| history.commits.iter().any(|commit| commit.oid == self.oid))
    }
}

#[derive(Clone)]
pub(super) struct SidebarCommitSnapshot {
    pub(super) root: PathBuf,
    pub(super) comparison: Arc<BranchFileComparison>,
    pub(super) stats: Arc<Vec<Option<CommitFileLineStats>>>,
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
    ticket: u64,
    running: Option<SidebarCommitJob>,
}

impl SidebarCommitInspector {
    pub(super) fn close(&mut self) {
        if let Some(job) = &self.running { job.cancelled.store(true, CancelOrdering::Release); }
        // A cancelled worker still owns the sole slot until completion.
        self.entries.clear();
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
        self.entries.insert(0, SidebarCommitEntry {
            key, ticket: self.ticket, subject, result: None, scroll: UniformListScrollHandle::new(),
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
        self.entries.remove(index);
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
        } else if !current {
            self.remove(&job.key, job.ticket);
        }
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

    fn start_next_sidebar_commit_files(&mut self, cx: &mut Context<Self>) {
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
            if entry.key.current_in(self) {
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
                            if !key.current_in(view) || !view.git_sidebar_commit_inspector.snapshot(&key,ticket).is_some_and(|current| Arc::ptr_eq(&current.comparison, &snapshot.comparison)) {
                                return Vec::new();
                            }
                            range.filter_map(|index| snapshot.comparison.files.get(index).map(|file| (index, file)))
                                .map(|(index, file)| {
                                    let owner = cx.entity().downgrade();
                                    let comparison = snapshot.comparison.clone();
                                    let key = key.clone();
                                    let stats = snapshot.stats.get(index).copied().flatten();
                                    compared_file_row_with_stats(index, file, stats, move |action, _, cx| {
                                        let _ = owner.update(cx, |view, cx| view.open_sidebar_commit_file(
                                            &key, ticket, &comparison, index, matches!(action, ComparedFileAction::Original), cx
                                        ));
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
