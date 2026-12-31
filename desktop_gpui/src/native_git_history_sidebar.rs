//! State of the Commits panel below the changed files. It always shows the
//! checked-out branch, whatever perspective or file the Git Graph tab shows.
use super::*;
use alera_gpui_desktop::visual_tokens::{ACCENT, FAINT};
use gpui_kit::component::IconName as LucideIcon;
use gpui_kit::component::Sizable as _;
use crate::native_spinner::Spinner;
use std::cell::RefCell;

/// Requests of the panel carry this bit, so a menu, badge or dialog target
/// resolves against the history that drew it and never against the other one.
const SIDEBAR_REQUEST: u64 = 1 << 63;
const SIDEBAR_COMMITS: usize = 50;
pub(super) const SIDEBAR_HISTORY_MIN_HEIGHT: f32 = 96.0;
pub(super) const SIDEBAR_HISTORY_MAX_HEIGHT: f32 = 520.0;

pub(super) fn is_sidebar_request(request: u64) -> bool { request & SIDEBAR_REQUEST != 0 }

pub(super) fn clamp_sidebar_history_height(height: f32) -> f32 {
    if height.is_finite() { height.clamp(SIDEBAR_HISTORY_MIN_HEIGHT, SIDEBAR_HISTORY_MAX_HEIGHT) } else { 256.0 }
}

pub(super) struct SidebarGitHistory {
    pub(super) history: Option<Arc<GitHistorySnapshot>>,
    pub(super) graph: Option<(Arc<PreparedGitGraph>, Arc<GraphViewportProjection>)>,
    /// Newest request, and the one whose result is on screen.
    request: u64,
    installed: u64,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    cancel: Arc<AtomicBool>,
    watch_pending: bool,
    pub(super) height: f32,
    /// Pointer position and height when the divider was grabbed.
    pub(super) drag: Option<(f32, f32)>,
    pub(super) scroll: gpui_kit::base::VirtualListScrollHandle,
    lookup: RefCell<Option<GitRefLookup>>,
}

impl Default for SidebarGitHistory {
    fn default() -> Self {
        Self {
            history: None, graph: None, request: SIDEBAR_REQUEST, installed: SIDEBAR_REQUEST,
            loading: false, error: None, cancel: Arc::new(AtomicBool::new(false)), watch_pending: false,
            height: 256.0, drag: None, scroll: gpui_kit::base::VirtualListScrollHandle::new(),
            lookup: RefCell::new(None),
        }
    }
}

impl SidebarGitHistory {
    pub(super) fn installed_request(&self) -> u64 { self.installed }

    /// Drop the content but keep the request counter and the chosen height.
    pub(super) fn clear(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.request = self.request.wrapping_add(1) | SIDEBAR_REQUEST;
        self.installed = self.request;
        self.history = None;
        self.graph = None;
        self.loading = false;
        self.error = None;
        self.watch_pending = false;
        self.lookup.get_mut().take();
        self.scroll = gpui_kit::base::VirtualListScrollHandle::new();
    }
}

fn sidebar_history_options(favorites: Vec<String>, repository: Option<String>) -> GitHistoryOptions {
    GitHistoryOptions { max_commits: SIDEBAR_COMMITS, favorites, git_diff_root: repository.clone(), selected_repository: repository, ..Default::default() }
}

impl Workbench {
    /// The history that drew a row, badge or menu with this request.
    pub(super) fn graph_history(&self, request: u64) -> Option<&Arc<GitHistorySnapshot>> {
        if is_sidebar_request(request) { self.git_sidebar_history.history.as_ref() } else { self.git_history.as_ref() }
    }

    pub(super) fn graph_scope(&self, request: u64) -> Option<String> {
        if is_sidebar_request(request) { self.git_scope() } else { self.git_history_options.git_diff_root.clone() }
    }

    /// Whether actions prepared for this request still target displayed data.
    pub(super) fn graph_request_live(&self, request: u64) -> bool {
        if is_sidebar_request(request) {
            self.git_history_sidebar_open && self.git_sidebar_history.installed == request
                && self.git_sidebar_history.history.is_some()
        } else if self.git_history_loading {
            self.git_history_open
                && self.git_history_background_loading
                && self.git_graph_render_cache.as_ref().is_some_and(|cache| {
                    cache.retains_perspective(
                        self.workspace_generation,
                        &self.git_history_options,
                    ) && (request == self.git_history_request || cache.history_request == request)
                })
        } else {
            self.git_history_open
                && self.git_history_error.is_none()
                && (self.git_history_request == request
                    || self.git_graph_render_cache.as_ref().is_some_and(|cache| {
                        cache.history_request == request
                            && cache.retains_perspective(
                                self.workspace_generation,
                                &self.git_history_options,
                            )
                    }))
        }
    }

    pub(super) fn graph_favorites_for(&self, request: u64) -> &[String] {
        if is_sidebar_request(request) { &self.git_history_options.favorites } else { self.git_history_options.graph_favorites() }
    }

    pub(super) fn can_edit_graph_favorites_for(&self, request: u64) -> bool {
        if is_sidebar_request(request) { self.can_edit_root_git_favorites() } else { self.can_edit_graph_git_favorites() }
    }

    pub(super) fn persist_graph_favorite_for(&mut self, request: u64, key: String, cx: &mut Context<Self>) {
        if is_sidebar_request(request) { self.persist_root_git_favorite(key, cx) } else { self.persist_shared_git_favorite(key, cx) }
    }

    /// One ref index per surface: both can be on screen in the same frame.
    pub(super) fn exact_git_ref_lookup(&self, history: &Arc<GitHistorySnapshot>) -> std::cell::Ref<'_, GitRefLookup> {
        let sidebar = self.git_sidebar_history.history.as_ref().is_some_and(|current| Arc::ptr_eq(current, history));
        let slot = if sidebar { &self.git_sidebar_history.lookup } else { &self.git_ref_lookup };
        if slot.borrow().as_ref().is_none_or(|lookup| !lookup.belongs_to(history)) {
            *slot.borrow_mut() = Some(GitRefLookup::new(history));
        }
        std::cell::Ref::map(slot.borrow(), |lookup| lookup.as_ref().expect("ref lookup initialized"))
    }

    pub(super) fn toggle_git_history(&mut self, cx: &mut Context<Self>) {
        self.git_history_sidebar_open = !self.git_history_sidebar_open;
        if self.git_history_sidebar_open {
            self.refresh_sidebar_git_history(cx);
        } else {
            self.git_sidebar_commit_inspector.close();
            self.git_sidebar_history.clear();
        }
        cx.notify();
    }

    pub(super) fn refresh_sidebar_git_history(&mut self, cx: &mut Context<Self>) {
        if !self.git_history_sidebar_open { return; }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let scope = self.git_scope();
        let options = sidebar_history_options(self.git_history_options.favorites.clone(), scope.clone());
        self.git_sidebar_commit_inspector.prepare_refresh(generation, scope.as_deref());
        let state = &mut self.git_sidebar_history;
        state.cancel.store(true, Ordering::Release);
        state.cancel = Arc::new(AtomicBool::new(false));
        state.request = state.request.wrapping_add(1) | SIDEBAR_REQUEST;
        state.loading = true;
        let request = state.request;
        let cancelled = Arc::clone(&state.cancel);
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let cancelled = || cancelled.load(Ordering::Acquire);
                let history = GitHistorySnapshot::load_filtered_reusing_cancellable(&root, &options, None, &cancelled)?;
                let graph = Arc::new(PreparedGitGraph::new_cancellable_reusing(
                    &history, options.merged_visibility, false, None, &cancelled,
                ).ok_or_else(|| "Git Graph preparation cancelled".to_owned())?);
                let rows = Arc::new((0..graph.rows.len()).collect::<Vec<_>>());
                let projection = Arc::new(GraphViewportProjection::new(rows, &graph, history.tracking_boundaries(&options, "")));
                Ok::<_, String>((history, graph, projection))
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_sidebar_history.request != request { return; }
                let state = &mut view.git_sidebar_history;
                state.loading = false;
                state.installed = request;
                let again = std::mem::take(&mut state.watch_pending);
                match result {
                    Ok((history, graph, projection)) => {
                        let same_repository = history.repository_relative_root.is_some() && state.history.as_ref()
                            .is_none_or(|previous| previous.repository_relative_root == history.repository_relative_root);
                        view.git_sidebar_commit_inspector.reconcile_history(
                            generation, request, scope.as_deref(), history.commits.iter().map(|row| row.oid.as_str()), same_repository,
                        );
                        state.error = None;
                        state.graph = Some((graph, projection));
                        state.history = Some(Arc::new(history));
                        view.start_next_sidebar_commit_files(cx);
                    }
                    Err(error) => {
                        view.git_sidebar_commit_inspector.close();
                        state.history = None;
                        state.graph = None;
                        state.error = Some(error);
                    }
                }
                if again { view.refresh_sidebar_git_history(cx); }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    /// Git refs moved outside the app. A running read may predate the change,
    /// so it is followed by one more instead of being trusted.
    pub(super) fn git_refs_changed(&mut self, cx: &mut Context<Self>) {
        if self.git_history_open {
            if self.git_history_loading {
                self.git_history_watch_pending = true;
            } else {
                self.refresh_git_history_background(cx);
            }
        }
        if self.git_history_sidebar_open {
            if self.git_sidebar_history.loading { self.git_sidebar_history.watch_pending = true; } else { self.refresh_sidebar_git_history(cx); }
        }
    }

    /// Reread both histories after a Git action of this window. Reads that
    /// started before the action are superseded.
    pub(super) fn refresh_git_histories(&mut self, cx: &mut Context<Self>) {
        if self.git_history_open { self.refresh_git_history(cx); }
        self.refresh_sidebar_git_history(cx);
    }
}

impl Workbench {
    /// Resize divider, "COMMITS" header and, when open, the list below the
    /// changed files.
    pub(super) fn render_sidebar_history_section(&mut self, width: f32, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let open = self.git_history_sidebar_open;
        let loading = self.git_sidebar_history.loading;
        let count = self.git_sidebar_history.history.as_ref()
            .map(|history| format!("{}{}", history.commits.len(), if history.truncated { "+" } else { "" }));
        let header_button = |id: &'static str, tooltip: String, child: gpui::AnyElement| {
            Button::new(id).ghost().compact().w(px(30.)).h(px(30.)).p_0().flex_shrink_0()
                .bg(rgb(PANEL)).border_1().border_color(rgb(BORDER)).rounded(px(6.)).tooltip(tooltip).child(child)
        };
        let header = div().id("git-history-footer-toggle").h(px(SECTION_HEADER_HEIGHT)).w_full().min_w_0().flex_shrink_0()
            .px(px(8.)).flex().items_center().gap(px(6.)).bg(rgb(TOOLBAR)).cursor_pointer().hover(|style| style.bg(rgb(PANEL)))
            .child(icon(if open { UiIcon::ChevronDown } else { UiIcon::ChevronRight }, 14., MUTED))
            .child(div().min_w_0().truncate().text_size(px(10.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(MUTED))
                .child(tr(locale, "Commits").to_uppercase()))
            .children(count.map(|count| div().text_size(px(10.)).text_color(rgb(FAINT)).child(count)))
            .child(div().flex_1())
            .child(header_button("git-graph-expand-center", tr(locale, "Open Commit Graph"), icon(UiIcon::Maximize, 14., MUTED).into_any_element())
                .on_click(cx.listener(|view, _, _, cx| {
                    cx.stop_propagation();
                    view.open_center_git_graph(cx);
                })))
            .child(header_button("git-history-refresh", tr(locale, "Refresh Commits"), if loading {
                Spinner::new().icon(LucideIcon::RefreshCw).with_size(px(15.)).color(rgb(MUTED).into()).into_any_element()
            } else {
                icon(UiIcon::Refresh, 15., MUTED).into_any_element()
            }).disabled(loading).on_click(cx.listener(|view, _, _, cx| {
                cx.stop_propagation();
                if view.git_history_sidebar_open { view.refresh_sidebar_git_history(cx); } else { view.toggle_git_history(cx); }
            })))
            .on_click(cx.listener(|view, _, _, cx| view.toggle_git_history(cx)));
        let dragging = self.git_sidebar_history.drag.is_some();
        let handle = div().id("git-history-resize").group("git-history-resize").h(px(6.)).w_full().flex_shrink_0()
            .flex().items_center().bg(rgb(TOOLBAR)).cursor_row_resize()
            .child(div().h(px(2.)).w_full().bg(rgb(if dragging { ACCENT } else { BORDER }))
                .when(!dragging, |line| line.group_hover("git-history-resize", |style| style.bg(rgb(FAINT)))))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                let shown = view.sidebar_history_height(window);
                view.git_sidebar_history.drag = Some((f32::from(event.position.y), shown));
                cx.stop_propagation();
                cx.notify();
            }));
        let height = self.sidebar_history_height(window);
        let body = open.then(|| self.render_sidebar_git_history(width, cx));
        div().id("git-graph-panel").w_full().min_w_0().flex_shrink_0().flex().flex_col()
            .when(open, |panel| panel.child(handle))
            .when(!open, |panel| panel.child(div().h(px(1.)).w_full().bg(rgb(BORDER))))
            .child(header)
            .children(body.map(|body| div().h(px(height)).w_full().min_h_0().overflow_hidden().bg(rgb(PANEL)).child(body)))
            .into_any_element()
    }

    /// The chosen height, less when a short window would hide the file list.
    fn sidebar_history_height(&self, window: &Window) -> f32 {
        let available = (f32::from(window.viewport_size().height) - 420.).max(SIDEBAR_HISTORY_MIN_HEIGHT);
        self.git_sidebar_history.height.min(available)
    }

    /// Follow the divider. Returns whether the pointer belongs to it.
    pub(super) fn drag_sidebar_history(&mut self, event: &gpui::MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let Some((start, height)) = self.git_sidebar_history.drag else { return false; };
        if event.pressed_button == Some(gpui::MouseButton::Left) {
            self.git_sidebar_history.height = clamp_sidebar_history_height(height + start - f32::from(event.position.y));
        } else {
            self.git_sidebar_history.drag = None;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_requests_stay_apart_from_graph_requests_after_wrapping() {
        let mut state = SidebarGitHistory::default();
        assert!(is_sidebar_request(state.installed_request()));
        state.request = u64::MAX;
        state.clear();
        assert!(is_sidebar_request(state.installed_request()));
        assert!(!is_sidebar_request(1));
    }

    #[test]
    fn panel_shows_the_checked_out_branch_only() {
        let options = sidebar_history_options(vec!["main".into()], None);
        assert!(!options.all_branches && !options.favorites_only);
        assert!(options.selected_ref.is_none() && options.file_path.is_none() && options.git_diff_root.is_none());
        assert_eq!(options.max_commits, 50);
    }

    #[test]
    fn panel_height_keeps_the_classic_limits() {
        assert_eq!(clamp_sidebar_history_height(10.), 96.);
        assert_eq!(clamp_sidebar_history_height(900.), 520.);
        assert_eq!(clamp_sidebar_history_height(300.), 300.);
        assert_eq!(clamp_sidebar_history_height(f32::NAN), 256.);
    }
}
