//! Shared read-only comparison find controls, used by dialogs, pinned tabs and native tests.
use crate::native_git_compare_viewport::{
    CompareFindNext, CompareFindPrevious, CompareHideFind, CompareShowFind, CompareViewport,
};
use crate::quick_open_ui::QuickOpenInput;
use alera_gpui_desktop::native_i18n::{tr, tr_message, UiLocale};
use alera_gpui_desktop::visual_tokens::{BORDER, MUTED, TOOLBAR};
use gpui::Focusable;
use gpui::{div, prelude::*, px, rgb, App, Context, Entity, Window};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    Disableable as _, Icon, Sizable as _,
};
use gpui_kit::assets::IconName;
use std::{cell::{Cell, RefCell}, rc::Rc};

fn find_button(id: String, icon: IconName, label: String, enabled: bool) -> Button {
    Button::new(id).compact().ghost().w(px(24.)).h(px(24.)).p_0()
        .flex_shrink_0().child(Icon::new(icon).with_size(px(14.))).tooltip(label)
        .disabled(!enabled)
}

/// The scan owns only a bounded prefix-count vector. The same state survives
/// page/layout switches, but a new immutable index or query invalidates it.
/// A cancelled worker retains its slot until it actually exits.
#[derive(Default)]
struct PagedFindState {
    index: Option<std::sync::Arc<alera_gpui_desktop::git_file_split_diff::PagedFullFileIndex>>,
    query: String,
    case_sensitive: bool,
    running: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    counts: Option<alera_gpui_desktop::git_file_split_diff::PagedSearchCounts>,
    current: Option<usize>,
    jump: bool,
    reveal: bool,
    failed: bool,
}

impl PagedFindState {
    fn cancel(&mut self) {
        if let Some(token) = &self.running {
            token.store(true, std::sync::atomic::Ordering::Release);
        }
    }

    fn bind(&mut self, index: Option<std::sync::Arc<alera_gpui_desktop::git_file_split_diff::PagedFullFileIndex>>, query: &str, case_sensitive: bool) {
        let same_index = match (&self.index, &index) {
            (None, None) => true,
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            _ => false,
        };
        if same_index && self.query == query && self.case_sensitive == case_sensitive {
            return;
        }
        self.cancel();
        self.index = index;
        self.query = query.to_owned();
        self.case_sensitive = case_sensitive;
        self.counts = None;
        self.current = None;
        self.jump = false;
        self.reveal = true;
        self.failed = false;
    }

    fn target(&self) -> Option<(usize, usize)> {
        self.counts.as_ref()?.target(self.current?)
    }

    fn suspend(&mut self) {
        self.jump = false;
        self.reveal = false;
    }

    fn step(&mut self, previous: bool) {
        if let Some(counts) = &self.counts {
            self.current = counts.step(self.current, previous);
            self.reveal = true;
            self.jump = self.current.is_some();
        }
    }

    fn finish(
        &mut self, token: &std::sync::Arc<std::sync::atomic::AtomicBool>,
        result: Result<alera_gpui_desktop::git_file_split_diff::PagedSearchCounts, String>,
    ) {
        if !self.running.as_ref().is_some_and(|running| std::sync::Arc::ptr_eq(running, token)) {
            return;
        }
        self.running = None;
        if token.load(std::sync::atomic::Ordering::Acquire) { return; }
        match result {
            Ok(counts) => {
                self.current = counts.step(None, false);
                self.jump = self.reveal && self.current.is_some();
                self.counts = Some(counts);
            }
            Err(_) => self.failed = true,
        }
    }
}

impl Drop for PagedFindState {
    fn drop(&mut self) { self.cancel(); }
}

#[derive(Clone)]
pub(super) struct CompareFindUi {
    pub(super) input: Entity<QuickOpenInput>,
    visible: Rc<Cell<bool>>,
    retired: Rc<Cell<bool>>,
    focus_requested: Rc<Cell<bool>>,
    case_sensitive: Rc<Cell<bool>>,
    paged: Rc<RefCell<PagedFindState>>,
}

impl CompareFindUi {
    pub(super) fn new<T: 'static>(locale: UiLocale, cx: &mut Context<T>) -> Self {
        let input = cx.new(QuickOpenInput::new);
        input.update(cx, |input, cx| {
            input.set_placeholder(tr(locale, "Find in comparison"), cx);
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self {
            input,
            visible: Rc::new(Cell::new(false)),
            retired: Rc::new(Cell::new(false)),
            focus_requested: Rc::new(Cell::new(false)),
            case_sensitive: Rc::new(Cell::new(false)),
            paged: Rc::new(RefCell::new(PagedFindState::default())),
        }
    }

    pub(super) fn is_visible(&self) -> bool {
        self.visible.get()
    }

    /// Explicitly retire a removed Graph owner even if the previous frame
    /// still holds a cloned button or keyboard listener.
    pub(super) fn retire(&self) {
        self.retired.set(true);
        self.visible.set(false);
        self.focus_requested.set(false);
        self.paged.borrow_mut().bind(None, "", false);
    }

    fn ready(&self, window: &mut Window, cx: &mut App) -> bool {
        self.input
            .update(cx, |input, cx| input.form_action_ready(window, cx))
    }

    pub(super) fn show(&self, window: &mut Window, cx: &mut App) {
        if self.retired.get() { return; }
        self.visible.set(true);
        self.focus_requested.set(true);
        window.focus(&self.input.focus_handle(cx), cx);
    }

    fn hide(&self, viewport: &CompareViewport, window: &mut Window, cx: &mut App) {
        if self.visible.get() && self.ready(window, cx) {
            self.visible.set(false);
            self.focus_requested.set(false);
            self.paged.borrow_mut().bind(None, "", false);
            window.focus(&viewport.focus, cx);
        }
    }

    fn navigate(
        &self,
        viewport: &CompareViewport,
        previous: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.visible.get() && self.ready(window, cx) {
            let mut paged = self.paged.borrow_mut();
            if paged.index.is_some() {
                if paged.query == self.input.read(cx).query() && paged.case_sensitive == self.case_sensitive.get() {
                    paged.step(previous);
                }
            } else {
                drop(paged);
                viewport.step_search(previous, window);
            }
        }
    }

    /// Only the paged Graph full-file renderer uses this path. A scan runs
    /// off the UI thread; input changes cancel the active job and coalesce
    /// to the newest query. The weak state prevents a closed file retaining
    /// its search controller or accepting a late result.
    pub(super) fn refresh_paged<T: 'static>(
        &self,
        index: std::sync::Arc<alera_gpui_desktop::git_file_split_diff::PagedFullFileIndex>,
        page: usize,
        viewport: &CompareViewport,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Option<usize> {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        if self.retired.get() { return None; }
        let query = if self.visible.get() { self.input.read(cx).query().to_owned() } else { String::new() };
        let case_sensitive = self.case_sensitive.get();
        let mut state = self.paged.borrow_mut();
        state.bind(Some(index.clone()), &query, case_sensitive);
        if !query.is_empty() && state.running.is_none() && state.counts.is_none() && !state.failed {
            let token = Arc::new(AtomicBool::new(false));
            state.running = Some(token.clone());
            let weak = Rc::downgrade(&self.paged);
            let worker = token.clone();
            let term = query.clone();
            cx.spawn(async move |view, cx| {
                let result = cx.background_spawn(async move {
                    index.search_counts(&term, case_sensitive, || {
                        if worker.load(Ordering::Acquire) { Err("Full-file search cancelled".into()) } else { Ok(()) }
                    })
                }).await;
                view.update(cx, |_, cx| {
                    if let Some(state) = weak.upgrade() {
                        state.borrow_mut().finish(&token, result);
                        cx.notify();
                    }
                }).ok();
            }).detach();
        }
        let target = state.target();
        let selected = target.filter(|(target_page, _)| *target_page == page).map(|(_, local)| local);
        let jump = if state.jump {
            match target {
                Some((target_page, _)) if target_page != page => Some(target_page),
                _ => { state.jump = false; None }
            }
        } else { None };
        let reveal = state.reveal;
        drop(state);
        viewport.refresh_paged_search(&query, case_sensitive, selected, reveal, window);
        jump
    }

    /// Explicit difference navigation takes precedence over an earlier find jump.
    /// Preserve query/results; only suppress automatic reveal until a new search intent.
    pub(super) fn suspend_page_jump(&self) {
        self.paged.borrow_mut().suspend();
    }

    pub(super) fn wants_page(&self, page: Option<usize>, cx: &App) -> bool {
        let state = self.paged.borrow();
        self.visible.get() && state.jump && state.query == self.input.read(cx).query()
            && state.case_sensitive == self.case_sensitive.get()
            && state.target().is_some_and(|(target, _)| Some(target) == page)
    }

    pub(super) fn reject_page(&self, page: Option<usize>, cx: &App) {
        if self.wants_page(page, cx) {
            self.paged.borrow_mut().jump = false;
        }
    }

    pub(super) fn search_summary(&self, viewport: &CompareViewport, locale: UiLocale) -> (String, bool) {
        let state = self.paged.borrow();
        if state.index.is_none() {
            let (current, count) = viewport.search_count();
            return (format!("{current}/{count}"), count > 0);
        }
        if state.failed {
            return (tr(locale, "Full-file search failed"), false);
        }
        if state.running.is_some() && !state.query.is_empty() && state.counts.is_none() {
            return (tr(locale, "Searching full file..."), false);
        }
        let count = state.counts.as_ref().map_or(0, |counts| counts.count());
        (format!("{}/{count}", state.current.map_or(0, |i| i + 1)), count > 0)
    }

    pub(super) fn refresh(&self, viewport: &CompareViewport, window: &mut Window, cx: &App) {
        if self.retired.get() { return; }
        self.paged.borrow_mut().bind(None, "", false);
        let query = if self.visible.get() {
            self.input.read(cx).query()
        } else {
            ""
        };
        viewport.refresh_search(query, self.case_sensitive.get(), window);
    }
}

pub(super) fn render_compare_find_toolbar<T: 'static>(
    find: &CompareFindUi,
    viewport: &CompareViewport,
    scope: &str,
    locale: UiLocale,
    window: &mut Window,
    cx: &mut Context<T>,
) -> gpui::AnyElement {
    if !find.is_visible() {
        return div().h(px(0.)).into_any_element();
    }

    // The native Input owns a different focus handle once first mounted.
    // Hand off after the toolbar's render cycle rather than relying on its
    // not-yet-mounted proxy handle.
    if find.focus_requested.replace(false) {
        let find = find.clone();
        cx.defer_in(window, move |_, window, cx| {
            if find.is_visible() {
                window.focus(&find.input.focus_handle(cx), cx);
            }
        });
    }
    let (summary, has_matches) = find.search_summary(viewport, locale);
    let previous = (find.clone(), viewport.clone());
    let next = (find.clone(), viewport.clone());
    let close = (find.clone(), viewport.clone());
    let case = find.clone();
    let case_sensitive = case.case_sensitive.get();
    let toolbar_scope = format!("{scope}-find");
    let input_row = crate::native_git_compare_viewport::compare_toolbar_row(&toolbar_scope, &["input", "count"])
        .flex().items_center().gap_1().h(px(28.)).flex_1().min_w(px(136.))
        .child(div().flex_1().min_w_0().overflow_hidden().child(find.input.clone()))
        .child(div().flex_shrink_0().max_w(px(52.)).truncate()
            .text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &summary)));
    let actions = crate::native_git_compare_viewport::compare_toolbar_row(&toolbar_scope, &["prev", "next", "case", "close"])
        .flex().items_center().justify_end().gap_1().flex_shrink_0().h(px(28.))
        .child(
            find_button(
                format!("compare-find-prev-{scope}"),
                IconName::ChevronUp,
                tr(locale, "Previous match"),
                has_matches,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                previous.0.navigate(&previous.1, true, window, cx);
                cx.notify();
            })),
        )
        .child(
            find_button(
                format!("compare-find-next-{scope}"),
                IconName::ChevronDown,
                tr(locale, "Next match"),
                has_matches,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                next.0.navigate(&next.1, false, window, cx);
                cx.notify();
            })),
        )
        .child(
            Button::new(format!("compare-find-case-{scope}")).compact()
                .w(px(26.)).h(px(24.)).p_0().flex_shrink_0().label("Aa")
                .when(case_sensitive, |button| button.secondary())
                .when(!case_sensitive, |button| button.ghost())
                .tooltip(tr(locale, if case_sensitive { "Match case on" } else { "Match case off" }))
            .on_click(cx.listener(move |_, _, window, cx| {
                if case.ready(window, cx) {
                    case.case_sensitive.set(!case.case_sensitive.get());
                    cx.notify();
                }
            })),
        )
        .child(
            find_button(
                format!("compare-find-close-{scope}"),
                IconName::X,
                tr(locale, "Close find"),
                true,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                close.0.hide(&close.1, window, cx);
                cx.notify();
            })),
        );
    // Wrap the action group as a whole rather than squeezing the input
    // to a few pixels. The input row always retains a readable field.
    div().id(format!("compare-find-{scope}")).key_context("AleraGpuiCompareFind")
        .flex().flex_wrap().min_w_0().items_center().flex_shrink_0()
        .gap_1().px_1().py_1().bg(rgb(TOOLBAR))
        .border_b_1().border_color(rgb(BORDER))
        .child(input_row).child(actions).into_any_element()
}

pub(super) fn bind_compare_find_actions<T: 'static>(
    root: gpui::Stateful<gpui::Div>,
    find: &CompareFindUi,
    viewport: &CompareViewport,
    cx: &mut Context<T>,
) -> gpui::Stateful<gpui::Div> {
    let show = find.clone();
    let close = (find.clone(), viewport.clone());
    let previous = (find.clone(), viewport.clone());
    let next = (find.clone(), viewport.clone());
    root.key_context("AleraGpuiFileCompare")
        .on_action(cx.listener(move |_, _: &CompareShowFind, window, cx| {
            show.show(window, cx);
            cx.notify();
        }))
        .on_action(cx.listener(move |_, _: &CompareHideFind, window, cx| {
            close.0.hide(&close.1, window, cx);
            cx.notify();
        }))
        .on_action(cx.listener(move |_, _: &CompareFindPrevious, window, cx| {
            previous.0.navigate(&previous.1, true, window, cx);
            cx.notify();
        }))
        .on_action(cx.listener(move |_, _: &CompareFindNext, window, cx| {
            next.0.navigate(&next.1, false, window, cx);
            cx.notify();
        }))
}

#[cfg(test)]
mod paged_tests {
    use super::*;
    use alera_gpui_desktop::git_file_split_diff::build_paged_full_file_index;
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

    #[test]
    fn paged_find_state_coalesces_queries_and_ignores_stale_completion() {
        let text = format!("needle\n{}other\n{}needle\n", "context\n".repeat(512), "context\n".repeat(512));
        let index = Arc::new(build_paged_full_file_index("", &text, text.clone(), || Ok(())).unwrap());
        let mut state = PagedFindState::default();
        state.bind(Some(index.clone()), "needle", false);
        let stale = Arc::new(AtomicBool::new(false));
        state.running = Some(stale.clone());
        state.bind(Some(index.clone()), "other", false);
        assert!(stale.load(Ordering::Acquire));
        assert!(state.running.is_some());
        state.finish(&stale, index.search_counts("needle", false, || Ok(())));
        assert!(state.running.is_none());
        assert!(state.counts.is_none());
        let current = Arc::new(AtomicBool::new(false));
        state.running = Some(current.clone());
        state.finish(&stale, index.search_counts("needle", false, || Ok(())));
        assert!(state.running.is_some());
        state.finish(&current, index.search_counts("other", false, || Ok(())));
        assert_eq!(state.target(), Some((1, 0)));
        assert!(state.jump);
        state.bind(Some(index.clone()), "other", false);
        assert_eq!(state.target(), Some((1, 0)));
        state.bind(Some(index.clone()), "needle", false);
        let current = Arc::new(AtomicBool::new(false));
        state.running = Some(current.clone());
        state.finish(&current, index.search_counts("needle", false, || Ok(())));
        assert_eq!(state.target(), Some((0, 0)));
        state.step(false);
        assert_eq!(state.target(), Some((2, 0)));
        state.step(true);
        assert_eq!(state.target(), Some((0, 0)));
        state.step(true);
        assert_eq!(state.target(), Some((2, 0)));
        state.bind(None, "", false);
        assert!(state.target().is_none());
        assert!(!state.jump);
    }

    #[test]
    fn explicit_difference_navigation_suppresses_pending_find_reveal_but_retains_results() {
        let text = format!("{}needle\n", "context\n".repeat(1000));
        let index = Arc::new(build_paged_full_file_index("", &text, text.clone(), || Ok(())).unwrap());
        let mut state = PagedFindState::default();
        state.bind(Some(index.clone()), "needle", false);
        let token = Arc::new(AtomicBool::new(false));
        state.running = Some(token.clone());
        state.suspend();
        state.finish(&token, index.search_counts("needle", false, || Ok(())));
        assert_eq!(state.target(), Some((1, 0)));
        assert!(!state.jump && !state.reveal);
        state.bind(Some(index.clone()), "needle", false);
        assert!(!state.jump && !state.reveal);
        state.step(false);
        assert!(state.jump && state.reveal);
        state.suspend();
        assert_eq!(state.target(), Some((1, 0)));
        assert!(!state.jump && !state.reveal);
        state.bind(Some(index), "new query", false);
        assert!(state.reveal && !state.jump);
    }

    #[test]
    fn retired_find_and_rapid_query_updates_never_accept_stale_counts() {
        let text = "needle old\n".repeat(2000);
        let index = Arc::new(build_paged_full_file_index("", &text, text.clone(), || Ok(())).unwrap());
        let mut state = PagedFindState::default();
        state.bind(Some(index.clone()), "first", false);
        let stale = Arc::new(AtomicBool::new(false));
        state.running = Some(stale.clone());
        for i in 0..128 {
            state.bind(Some(index.clone()), &format!("query-{i}"), i % 2 == 0);
            assert!(stale.load(Ordering::Acquire));
            assert!(Arc::ptr_eq(state.running.as_ref().unwrap(), &stale));
            assert!(state.target().is_none());
        }
        state.finish(&stale, index.search_counts("needle", false, || Ok(())));
        assert!(state.running.is_none() && state.counts.is_none());
        state.bind(Some(index.clone()), "needle", false);
        let fresh = Arc::new(AtomicBool::new(false));
        state.running = Some(fresh.clone());
        state.finish(&stale, index.search_counts("needle", false, || Ok(())));
        assert!(Arc::ptr_eq(state.running.as_ref().unwrap(), &fresh));
        // Retiring the owner must cancel a worker even if a prior-frame
        // listener still owns another Rc to the search controller.
        state.bind(None, "", false);
        assert!(fresh.load(Ordering::Acquire));
        state.finish(&fresh, index.search_counts("needle", false, || Ok(())));
        assert!(state.counts.is_none() && state.target().is_none() && !state.jump);
    }

}
