//! Rows of the Commits panel and the bounded file lists of its expanded commits.
use super::*;
use alera_gpui_desktop::git_branch_compare::{
    compare_commit_files_with_stats, range_comparison_root, CommitFileLineStats,
};
use alera_gpui_desktop::visual_tokens::{ACCENT, FAINT};
use gpui_kit::component::Sizable as _;
use crate::native_spinner::Spinner;
use std::rc::Rc;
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
        view.workspace_generation == self.generation && view.graph_request_live(self.history_request)
    }

    fn current_in(&self, view: &Workbench) -> bool {
        self.matches_context(view)
            && view.graph_history(self.history_request).is_some_and(|history| history.commits.iter().any(|commit| commit.oid == self.oid))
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
    pub(super) result: Option<Result<SidebarCommitSnapshot, String>>,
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

    pub(super) fn expanded(&self, oid: &str) -> bool {
        self.entries.iter().any(|entry| entry.key.oid == oid)
    }

    pub(super) fn entry(&self, oid: &str) -> Option<&SidebarCommitEntry> {
        self.entries.iter().find(|entry| entry.key.oid == oid)
    }

    fn insert(&mut self, key: SidebarCommitKey) -> bool {
        if self.entries.len() >= MAX_EXPANDED_COMMITS || self.entries.iter().any(|entry| entry.key == key) {
            return false;
        }
        self.ticket = self.ticket.wrapping_add(1);
        let result=self.take_cached(&key).map(Ok);
        self.entries.insert(0, SidebarCommitEntry {
            key, ticket: self.ticket, result,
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

}

impl Drop for SidebarCommitInspector {
    fn drop(&mut self) { self.close(); }
}

impl Workbench {
    fn toggle_sidebar_commit_files(&mut self, oid: String, request: u64, cx: &mut Context<Self>) {
        let key = SidebarCommitKey { generation: self.workspace_generation, history_request: request, scope: self.graph_scope(request), oid };
        if !key.current_in(self) { return; }
        let locale = self.settings_menu_locale;
        let inspector = &mut self.git_sidebar_commit_inspector;
        if let Some(ticket) = inspector.entries.iter().find(|entry| entry.key == key).map(|entry| entry.ticket) {
            inspector.remove(&key, ticket);
        } else if !inspector.insert(key) {
            self.model.set_info_status(tr(locale, "Collapse a commit before expanding another"));
        }
        self.start_next_sidebar_commit_files(cx);
        cx.notify();
    }

    pub(super) fn start_next_sidebar_commit_files(&mut self, cx: &mut Context<Self>) {
        if !self.git_history_sidebar_open { return; }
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

    /// Commits panel body: one 28px row per commit, with the files of every
    /// expanded commit directly below it.
    pub(super) fn render_sidebar_git_history(&mut self, width: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let message = |text: String| div().size_full().flex().items_center().justify_center().px_2()
            .text_size(px(12.)).text_color(rgb(MUTED)).child(text).into_any_element();
        let Some((graph, projection)) = self.git_sidebar_history.graph.clone() else {
            return if self.git_sidebar_history.error.is_some() && !self.git_sidebar_history.loading {
                message(tr(locale, "Could not load commits"))
            } else {
                div().size_full().flex().items_center().justify_center()
                    .child(Spinner::new().with_size(px(16.)).color(rgb(ACCENT).into())).into_any_element()
            };
        };
        if projection.len() == 0 { return message(tr(locale, "No commits yet")); }
        let request = self.git_sidebar_history.installed_request();
        let mut rows = Vec::with_capacity(projection.len());
        for position in 0..projection.len() {
            rows.push(SidebarRow::Entry(position));
            let Some(GraphViewportEntry::Commit(index)) = projection.entry(position) else { continue; };
            let Some(entry) = graph.rows.get(index).and_then(|row| self.git_sidebar_commit_inspector.entry(&row.commit.oid)) else { continue; };
            rows.push(SidebarRow::Meta(index));
            match &entry.result {
                Some(Ok(snapshot)) if !snapshot.comparison.files.is_empty() => {
                    rows.extend((0..snapshot.comparison.files.len()).map(|file| SidebarRow::File { commit: index, file }));
                    rows.push(SidebarRow::OpenAll(index));
                }
                _ => rows.push(SidebarRow::Note(index)),
            }
        }
        let sizes = Rc::new(rows.iter().map(|row| gpui::size(px(0.), px(row.height()))).collect::<Vec<_>>());
        let lanes = graph.lane_count.max(1);
        // Wide merges keep room for the subject; ordinary graphs use Classic's 16px lanes.
        let pitch = (width * 0.45 / (lanes as f32 + 1.)).clamp(2., 16.);
        let list = gpui_kit::base::v_virtual_list(cx.entity(), "git-sidebar-commits", sizes, move |view, range, _, cx| {
            range.filter_map(|index| rows.get(index).copied()).map(|row| {
                // A refresh may replace the history between layout and paint.
                if view.git_sidebar_history.installed_request() != request { return div().into_any_element(); }
                view.render_sidebar_row(row, &graph, &projection, width, pitch, request, cx)
            }).collect::<Vec<_>>()
        }).track_scroll(&self.git_sidebar_history.scroll).size_full().pb(px(8.));
        let loading = self.git_sidebar_history.loading;
        div().size_full().relative().child(list)
            .when(loading, |body| body.child(div().absolute().top(px(8.)).right(px(8.))
                .child(Spinner::new().with_size(px(12.)).color(rgb(ACCENT).into()))))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_sidebar_row(
        &mut self, row: SidebarRow, graph: &Arc<PreparedGitGraph>, projection: &Arc<GraphViewportProjection>,
        width: f32, pitch: f32, request: u64, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let commit = |index: usize| graph.rows.get(index);
        match row {
            SidebarRow::Entry(position) => match projection.entry(position) {
                Some(GraphViewportEntry::Commit(index)) => commit(index)
                    .map(|row| self.render_sidebar_commit(index, row, width, pitch, request, cx)),
                Some(GraphViewportEntry::Boundary { anchor, boundary }) => commit(anchor).map(|row| {
                    let lanes = row.topology.as_ref().map_or(1, |row| row.lane_colors_before.len());
                    self.render_graph_tracking_boundary(
                        boundary, row.topology.clone(), native_git_graph_ui::GraphRailViewport::fit(lanes, pitch), request, true, cx,
                    )
                }),
                None => None,
            },
            SidebarRow::Meta(index) => commit(index).map(|row| self.render_sidebar_commit_meta(&row.commit).into_any_element()),
            SidebarRow::Note(index) => commit(index).map(|row| self.render_sidebar_commit_note(&row.commit.oid).into_any_element()),
            SidebarRow::File { commit: index, file } => commit(index)
                .and_then(|row| self.render_sidebar_commit_file(index, &row.commit.oid, &row.commit.subject, file, cx)),
            SidebarRow::OpenAll(index) => commit(index).map(|row| {
                let oid = row.commit.oid.clone();
                let subject = row.commit.subject.clone();
                details_row(("git-sidebar-open-all", index)).h(px(OPEN_ALL_HEIGHT)).cursor_pointer()
                    .hover(|style| style.bg(rgb(PANEL)))
                    .child(icon(UiIcon::External, 13., MUTED))
                    .child(label_small(MUTED).child(tr(self.settings_menu_locale, "Open All Changes")))
                    .children(native_git_graph_rows_ui::smoke_probe(|| format!("sidebar-open-all:{oid}")))
                    .on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
                        view.open_commit_tab(oid.clone(), subject.clone(), view.git_scope(), None, false, Self::is_open_beside_modifier(&event.modifiers()), cx);
                    }))
                    .into_any_element()
            }),
        }.unwrap_or_else(|| div().into_any_element())
    }

    fn render_sidebar_commit(
        &mut self, index: usize, row: &PreparedGitGraphRow, width: f32, pitch: f32, request: u64, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        crate::native_git_graph_workbench_smoke::record_sidebar_commit(index);
        let locale = self.settings_menu_locale;
        let oid = row.commit.oid.clone();
        let expanded = self.git_sidebar_commit_inspector.expanded(&oid);
        let lanes = row.topology.as_ref().map_or(1, |lanes| lanes.lane_colors_before.len().max(lanes.lane_colors_after.len()).max(1));
        let rail = native_git_graph_ui::GraphRailViewport::fit(lanes, pitch);
        let (visible, badge_width) = badge_budget(width - 14., rail.width, row.labels.len());
        let hidden = row.labels.len() - visible;
        let badges = self.render_graph_ref_badges(&oid, &row.labels, visible, badge_width, request, true, cx);
        let overflow = (hidden > 0).then(|| Self::kit_git_graph_ref_overflow_menu(
            cx.entity().downgrade(), oid.clone(), Arc::clone(&row.labels), visible, self.workspace_generation, request,
        ));
        let target = GraphCommitTarget::commit(self, request, oid.clone(), row.commit.subject.clone());
        let parents = row.commit.parents;
        let menu = || Self::kit_git_graph_commit_menu(cx.entity().downgrade(), target.clone(), parents, locale);
        let (menu, button_menu) = (menu(), menu());
        div().id(("git-sidebar-commit", index)).h(px(COMMIT_HEIGHT)).w_full().min_w_0().relative()
            .pl(px(8.)).pr(px(6.)).flex().items_center().gap(px(4.)).cursor_pointer()
            .when(row.is_head, |item| item.bg(rgb(native_git_graph_rows_ui::HEAD_ROW_BACKGROUND))
                .child(native_git_graph_rows_ui::head_row_accent(true, oid.clone())))
            .hover(|style| style.bg(rgb(ELEVATED)))
            .child(native_git_graph_ui::graph_lane_with_density(row.topology.clone(), lanes, parents > 1, row.is_head, rail))
            .child(icon(if expanded { UiIcon::ChevronDown } else { UiIcon::ChevronRight }, 14., FAINT).flex_shrink_0())
            .child(div().flex_1().min_w_0().flex().items_center().gap(px(4.))
                .children(badges)
                .when_some(overflow, |line, menu| line.child(
                    Button::new(("git-sidebar-ref-overflow", index)).ghost().compact().w(px(24.)).h(px(20.)).p_0().flex_shrink_0()
                        .child(label_small(FAINT).child(format!("+{hidden}"))).dropdown_menu(menu)
                        .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                            view.native_popup_menu_open = *open;
                            cx.notify();
                        }))))
                .child(div().id(("git-sidebar-commit-subject", index)).relative().flex_1().min_w_0().truncate()
                    .text_size(px(12.)).line_height(px(16.)).text_color(rgb(TEXT))
                    .tooltip({
                        let detail = native_git_graph_rows_ui::commit_metadata_tooltip(&row.commit);
                        move |window, cx| gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window, cx)
                    })
                    .child(row.commit.subject.clone())
                    .children(native_git_graph_rows_ui::smoke_probe(|| format!("sidebar-subject:{oid}")))))
            .child(div().flex_shrink_0().on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Button::new(("git-sidebar-commit-actions", index)).ghost().compact().w(px(30.)).h(px(26.)).p_0()
                    .tooltip(tr(locale, "Commit Actions")).child(icon(UiIcon::More, 16., MUTED)).dropdown_menu(button_menu)
                    .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                        view.native_popup_menu_open = *open;
                        cx.notify();
                    }))))
            .on_click(cx.listener(move |view, _, _, cx| view.toggle_sidebar_commit_files(oid.clone(), request, cx)))
            .context_menu(menu)
            .into_any_element()
    }

    fn render_sidebar_commit_meta(&self, commit: &alera_gpui_desktop::git_history::GitCommitRow) -> impl IntoElement {
        let date = chrono::DateTime::<chrono::Utc>::from_timestamp(commit.timestamp, 0)
            .map(|date| date.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string());
        let meta = [Some(commit.author.trim().to_owned()).filter(|name| !name.is_empty()), date]
            .into_iter().flatten().collect::<Vec<_>>().join(" · ");
        details_row("git-sidebar-commit-meta").h(px(META_HEIGHT)).child(label_small(FAINT).truncate().child(meta))
    }

    fn render_sidebar_commit_note(&self, oid: &str) -> impl IntoElement {
        let locale = self.settings_menu_locale;
        let (color, text) = match self.git_sidebar_commit_inspector.entry(oid).and_then(|entry| entry.result.as_ref()) {
            Some(Err(error)) => (AGENT_BLOCKED, tr(locale, error)),
            Some(Ok(_)) => (TEXT, tr(locale, "No file changes")),
            None => (TEXT, tr(locale, "Loading files...")),
        };
        details_row("git-sidebar-commit-note").h(px(NOTE_HEIGHT))
            .child(div().min_w_0().truncate().text_size(px(12.)).text_color(rgb(color)).child(text))
    }

    fn render_sidebar_commit_file(
        &self, commit: usize, oid: &str, subject: &str, index: usize, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let entry = self.git_sidebar_commit_inspector.entry(oid)?;
        let snapshot = entry.result.as_ref()?.as_ref().ok()?;
        let file = snapshot.comparison.files.get(index)?;
        let stats = snapshot.stats.get(index).copied().flatten();
        let path = file.new_path.as_ref().or(file.old_path.as_ref())?.clone();
        let label = match (&file.old_path, &file.new_path) {
            (Some(old), Some(new)) if old != new => format!("{} -> {}", slash_path(old), slash_path(new)),
            _ => slash_path(&path),
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let (letter, color) = native_git_changes_ui::status_letter(file.status);
        let count = |value: usize, sign: char, color: u32| (value > 0).then(|| label_small(color).flex_shrink_0().child(format!("{sign}{value}")));
        let menu = self.sidebar_commit_file_menu(snapshot.root.clone(), file.working_relative_path().map(Path::to_path_buf), cx);
        let oid = oid.to_owned();
        let subject = subject.to_owned();
        Some(details_row((gpui::ElementId::from(("git-sidebar-commit-file", commit)), index.to_string())).h(px(FILE_HEIGHT)).cursor_pointer()
            .hover(|style| style.bg(rgb(PANEL)))
            .child(explorer_file_icon_element(&name, false, false, 14., MUTED).flex_shrink_0())
            .child(div().flex_1().min_w_0().truncate().font_family("JetBrains Mono").text_size(px(11.)).text_color(rgb(MUTED)).child(label))
            .children(stats.and_then(|stats| count(stats.additions, '+', AGENT_DONE)))
            .children(stats.and_then(|stats| count(stats.deletions, '-', AGENT_BLOCKED)))
            .child(label_small(color).w(px(12.)).flex_shrink_0().text_center().child(letter))
            .children(native_git_graph_rows_ui::smoke_probe(|| format!("sidebar-file:{oid}:{index}")))
            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
                let beside = Self::is_open_beside_modifier(&event.modifiers());
                view.open_commit_tab(oid.clone(), subject.clone(), view.git_scope(), Some(path.clone()), beside || event.click_count() < 2, beside, cx);
            }))
            .context_menu(menu)
            .into_any_element())
    }

    /// Actions on the file as it exists now. The menu is empty for a file
    /// that is gone from the workspace, so nothing opens in that case.
    fn sidebar_commit_file_menu(
        &self, repository: PathBuf, relative: Option<PathBuf>, cx: &mut Context<Self>,
    ) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut Context<gpui_kit::component::menu::PopupMenu>) -> gpui_kit::component::menu::PopupMenu + 'static {
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        move |mut menu, _, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let resolve = |view: &Workbench| -> Option<(PathBuf, PathBuf)> {
                if view.workspace_generation != generation { return None; }
                let path = alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(view.model.root(), &repository, relative.as_deref()?)?;
                let root = dunce::canonicalize(view.model.root()).ok()?;
                let inside = path.strip_prefix(&root).ok()?.to_path_buf();
                Some((path, inside))
            };
            let Some((path, inside)) = owner.upgrade().and_then(|view| resolve(view.read(cx))) else {
                return menu.item(PopupMenuItem::new(tr(locale, "This file is no longer in the workspace")).disabled(true));
            };
            for (label, beside) in [("Open File", false), ("Open in Other Pane", true)] {
                let owner = owner.clone();
                let path = path.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation != generation { return; }
                        let opened = if beside { view.open_file_beside(&path, window, cx) } else { view.open_main_working_editor_path(&path, cx).is_ok() };
                        if opened { view.persist_session(); }
                        cx.notify();
                    });
                }));
            }
            let owner = owner.clone();
            menu.item(PopupMenuItem::new(tr(locale, "View File History")).on_click(move |_, _, cx| {
                let _ = owner.update(cx, |view, cx| {
                    if view.workspace_generation == generation { view.open_git_change_file_history(&inside, cx); }
                });
            }))
        }
    }
}

const COMMIT_HEIGHT: f32 = 28.;
const META_HEIGHT: f32 = 20.;
const NOTE_HEIGHT: f32 = 26.;
const FILE_HEIGHT: f32 = 24.;
const OPEN_ALL_HEIGHT: f32 = 26.;

#[derive(Clone, Copy)]
enum SidebarRow {
    /// Position in the graph projection: a commit or a tracking boundary.
    Entry(usize),
    Meta(usize),
    Note(usize),
    File { commit: usize, file: usize },
    OpenAll(usize),
}

impl SidebarRow {
    fn height(self) -> f32 {
        match self {
            Self::Entry(_) => COMMIT_HEIGHT,
            Self::Meta(_) => META_HEIGHT,
            Self::Note(_) => NOTE_HEIGHT,
            Self::File { .. } => FILE_HEIGHT,
            Self::OpenAll(_) => OPEN_ALL_HEIGHT,
        }
    }
}

/// Rows below an expanded commit share Classic's indent and darker surface.
fn details_row(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    div().id(id).relative().w_full().min_w_0().pl(px(40.)).pr(px(8.)).flex().items_center().gap(px(6.)).bg(rgb(TOOLBAR))
}

fn label_small(color: u32) -> gpui::Div {
    div().text_size(px(10.)).line_height(px(14.)).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(color))
}

fn slash_path(path: &Path) -> String { path.to_string_lossy().replace('\\', "/") }

/// Classic's single-line budget: badges may shrink to 40px and are dropped one
/// at a time before the subject falls below 48px.
fn badge_budget(row_width: f32, lanes_width: f32, count: usize) -> (usize, f32) {
    let fixed = lanes_width + 4. + 14. + 4. + 48. + 30.;
    for visible in (1..=count.min(2)).rev() {
        let mut reserved = fixed + visible as f32 * 4.;
        if count > visible { reserved += 4. + 24.; }
        let width = (row_width - reserved) / visible as f32;
        if width >= 40. { return (visible, width.min(160.)); }
    }
    (0, 0.)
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
        assert!(inspector.insert(a.clone()));
        let first = inspector.start_next("fixture".into()).unwrap();
        assert!(inspector.insert(b.clone()));
        assert!(inspector.expanded("a") && inspector.expanded("b"));
        assert!(inspector.start_next("fixture".into()).is_none());
        assert!(inspector.remove(&a, first.ticket));
        assert!(first.cancelled.load(CancelOrdering::Acquire));
        assert!(inspector.insert(a.clone()));
        assert!(inspector.start_next("fixture".into()).is_none());
        assert!(inspector.finish(&first, Err("old result".into()), true));
        assert!(loaded(&inspector,&a,first.ticket).is_none());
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
        assert!(inspector.entries.is_empty());
        assert!(inspector.finish(&third, Err("stale".into()), false));
    }

    fn loaded<'a>(inspector: &'a SidebarCommitInspector, key: &SidebarCommitKey, ticket: u64) -> Option<&'a SidebarCommitSnapshot> {
        inspector.entries.iter().find(|entry| &entry.key == key && entry.ticket == ticket)?.result.as_ref()?.as_ref().ok()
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
        assert!(inspector.insert(key.clone()));
        let job=inspector.start_next("fixture".into()).unwrap();
        assert!(inspector.finish(&job,Ok(snapshot.clone()),true));
        assert!(inspector.remove(&key,job.ticket));
        assert_eq!(inspector.cached.len(),1);
        assert!(inspector.insert(key.clone()));
        let entry=inspector.entries.first().unwrap();
        assert_ne!(entry.ticket,job.ticket);
        assert!(Arc::ptr_eq(&entry.result.as_ref().unwrap().as_ref().unwrap().comparison,&snapshot.comparison));
        assert!(loaded(&inspector,&key,job.ticket).is_none());
        assert!(inspector.start_next("fixture".into()).is_none());
        inspector.close();
        assert!(inspector.cached.is_empty());
    }

    #[test]
    fn refresh_retains_loaded_entries_and_restarts_only_pending_members() {
        let mut inspector=SidebarCommitInspector::default();
        let a=key("a"); let b=key("b"); let c=key("c");
        let snapshot=fixture_snapshot("a");
        inspector.insert(a.clone());
        let first=inspector.start_next("fixture".into()).unwrap();
        assert!(inspector.finish(&first,Ok(snapshot.clone()),true));
        inspector.insert(b.clone());
        inspector.insert(c.clone());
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
        assert!(Arc::ptr_eq(&loaded(&inspector,&a_new,a_entry.ticket).unwrap().comparison,&snapshot.comparison));
        assert!(loaded(&inspector,&a,first.ticket).is_none());
        let next=inspector.start_next("fixture".into()).unwrap();
        assert_eq!(next.key.oid,"b");
        assert_eq!(next.key.history_request,3);
        assert_ne!(next.ticket,pending.ticket);
        assert!(!inspector.finish(&pending,Err("duplicate".into()),true));
        let ticket=a_entry_ticket(&inspector,&a_new); assert!(inspector.remove(&a_new,ticket));
        inspector.reconcile_history(1,4,Some("nested"),["b"].into_iter(),true);
        assert!(inspector.cached.is_empty());
        inspector.prepare_refresh(1,None);
        assert!(inspector.entries.is_empty());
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
            assert!(inspector.insert(key(&index.to_string())));
        }
        assert!(!inspector.insert(key("overflow")));
        assert!(inspector.expanded("0"));
        let oldest = inspector.entries.last().unwrap().ticket;
        assert!(inspector.remove(&key("0"), oldest));
        assert!(inspector.insert(key("overflow")));
    }
}
