use super::*;
use alera_core::native_ai_assist_contract::{
    NativeAiAssistOperation::ReadingDiff, NativeAiAssistSnapshot,
};
use alera_core::reading_diff::committed_review::{Anchor, ReviewResult, Severity, Side};
use crate::native_git_compare_viewport::CompareViewportOwner;
use alera_gpui_desktop::{
    git_branch_compare::{raw_compared_diff_cancellable, BranchFileComparison},
    native_i18n::{tr, UiLocale},
    reading_diff::{finding_file_index, generate, generate_code_review, CommittedReviewCache, CommittedReviewKey, ReviewMode as AiMode, ReviewResultSlots, ScopedReviewReturn},
    runtime_bridge::RuntimeCliBridge,
    visual_tokens::{AGENT_BLOCKED, BORDER, MUTED, PANEL, TEXT},
};
use std::sync::atomic::{AtomicBool, Ordering};

enum AiSource {
    Inline(Vec<u8>),
    Committed {
        root: PathBuf,
        snapshot: Arc<BranchFileComparison>,
        index: Option<usize>,
    },
}

impl AiSource {
    fn cache_key(&self) -> Option<CommittedReviewKey> {
        match self {
            Self::Committed { root, snapshot, index } => CommittedReviewKey::new(root, snapshot, *index),
            Self::Inline(_) => None,
        }
    }
}

#[derive(Clone)]
pub(crate) enum AiResult {
    Reading {
        summary: String,
        lines: Arc<Vec<String>>,
    },
    CodeReview(Arc<ReviewResult>),
}

pub(crate) type ReadingReopenCache = CommittedReviewCache<AiResult>;

impl AiResult {
    fn heap_bytes(&self) -> usize {
        const ARC_COUNTS: usize = 2 * std::mem::size_of::<usize>();
        fn strings(values: &Vec<String>) -> usize {
            values.capacity() * std::mem::size_of::<String>()
                + values.iter().map(String::capacity).sum::<usize>()
        }
        match self {
            Self::Reading { summary, lines } => summary.capacity() + ARC_COUNTS
                + std::mem::size_of::<Vec<String>>() + strings(lines),
            Self::CodeReview(review) => ARC_COUNTS + std::mem::size_of::<ReviewResult>()
                + strings(&review.summaries)
                + review.findings.capacity() * std::mem::size_of::<alera_core::reading_diff::committed_review::Finding>()
                + review.findings.iter().map(|f| f.anchor.path.capacity() + f.anchor.evidence.capacity()
                    + f.title.capacity() + f.explanation.capacity() + f.suggestion.capacity()).sum::<usize>(),
        }
    }
}

type ReviewReturn = ScopedReviewReturn<BranchFileComparison, (Arc<ReviewResult>, Option<Severity>)>;

pub(crate) struct Reading {
    stop: Arc<AtomicBool>,
    pending: bool,
    mode: AiMode,
    review: Option<(RuntimeCliBridge, NativeAiAssistSnapshot)>,
    reviewed_locale: Option<&'static str>,
    results: ReviewResultSlots<AiResult>,
    show: bool,
    severity_filter: Option<Severity>,
    failure: Option<String>,
    finding_jump: Option<Anchor>,
    review_return: Option<Arc<ReviewReturn>>,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            pending: false,
            mode: AiMode::ReadingDiff,
            review: None,
            reviewed_locale: None,
            results: ReviewResultSlots::default(),
            show: false,
            severity_filter: None,
            failure: None,
            finding_jump: None,
            review_return: None,
        }
    }
}

impl Reading {
    fn clear_request(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.stop = Arc::new(AtomicBool::new(false));
        self.pending = false;
        self.review = None;
        self.reviewed_locale = None;
        self.failure = None;
    }

    fn current_result(&self) -> Option<&AiResult> {
        self.results.get(self.mode)
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

enum Output {
    Review(RuntimeCliBridge, NativeAiAssistSnapshot),
    Done(i64, AiResult),
}

fn work(
    review: Option<(RuntimeCliBridge, NativeAiAssistSnapshot)>,
    mode: AiMode,
    source: Option<AiSource>,
    locale_tag: &'static str,
    stop: &AtomicBool,
) -> std::io::Result<Output> {
    let Some((bridge, s)) = review else {
        let bridge = RuntimeCliBridge::discover()?;
        let s = bridge.ai_assist_settings()?;
        if !s.enabled
            || !s.initialized
            || !s.operation_agent_available(ReadingDiff)
            || !s.operations.contains_key(&ReadingDiff)
            || !matches!(
                s.effective_operation_agent(ReadingDiff),
                "codex" | "claude" | "copilot" | "pi" | "grok" | "vibe"
            )
        {
            return Err(std::io::Error::other(
                "Enable AI Assist and select Codex, Claude, Copilot, Pi, Grok or Vibe for Reading Diff",
            ));
        }
        return Ok(Output::Review(bridge, s));
    };
    let source = source.ok_or_else(|| std::io::Error::other("Missing diff source"))?;
    let committed = matches!(&source, AiSource::Committed { .. });
    let raw = match source {
        AiSource::Inline(bytes) => bytes,
        AiSource::Committed {
            root,
            snapshot,
            index,
        } => raw_compared_diff_cancellable(&root, &snapshot, index, stop)
            .map_err(std::io::Error::other)?,
    };
    if raw.is_empty() {
        return Err(std::io::Error::other("No textual differences available"));
    }
    let result = match mode {
        AiMode::ReadingDiff => {
            let result = generate(
                &raw,
                65536,
                &s.operations[&ReadingDiff].instructions,
                Some(locale_tag),
                stop,
                |prompt, cancel| bridge.reading_diff_plan(s.revision, prompt, cancel),
            )?;
            let text = String::from_utf8(result.reading_diff)
                .map_err(|_| std::io::Error::other("Invalid reading diff"))?;
            let summary = format!(
                "{} · {}/{}",
                result.summary, result.retained_changed_lines, result.changed_lines
            );
            AiResult::Reading {
                summary,
                lines: Arc::new(text.lines().map(str::to_owned).collect()),
            }
        }
        AiMode::CodeReview => {
            let result = generate_code_review(
                &raw,
                65536,
                Some(locale_tag),
                stop,
                |prompt, cancel| bridge.reading_diff_plan(s.revision, prompt, cancel),
            )?;
            AiResult::CodeReview(Arc::new(result))
        }
    };
    if stop.load(Ordering::Acquire) {
        return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "AI comparison canceled"));
    }
    // The provider call can outlive a Settings edit. Check the live local
    // settings before publishing or keeping a committed result.
    if committed && bridge.ai_assist_settings()? != s {
        return Err(std::io::Error::other("AI Assist settings changed; request the comparison again"));
    }
    Ok(Output::Done(s.revision, result))
}

#[derive(Clone, Copy)]
enum Target {
    Range(u64),
    Graph,
    File(u64),
}

fn severity_label(severity: Severity, locale: UiLocale) -> String {
    tr(
        locale,
        match severity {
            Severity::Critical => "Critical",
            Severity::High => "High",
            Severity::Medium => "Medium",
            Severity::Low => "Low",
        },
    )
}

fn severity_color(severity: Severity) -> u32 {
    match severity {
        Severity::Critical | Severity::High => AGENT_BLOCKED,
        Severity::Medium => 0xE2B340,
        Severity::Low => MUTED,
    }
}

fn side_label(side: Side, locale: UiLocale) -> String {
    tr(
        locale,
        match side {
            Side::Before => "before",
            Side::After => "after",
        },
    )
}

impl Workbench {
    fn jump_to_review_finding(
        &mut self,
        target: Target,
        ticket: u64,
        expected_review: &Arc<ReviewResult>,
        anchor: Anchor,
        cx: &mut Context<Self>,
    ) {
        let active = match target {
            Target::Graph => self.git_graph_center_open,
            Target::Range(instance) => self.active_branch_range_tab == Some(instance),
            Target::File(_) => false,
        };
        if !active || !self.reading_state(target, ticket).is_some_and(|state| {
            state.show && matches!(state.current_result(), Some(AiResult::CodeReview(review)) if Arc::ptr_eq(review, expected_review))
        }) {
            return;
        }
        let Some((AiSource::Committed { snapshot, index, .. }, _, _)) = self.reading_source(target, ticket) else {
            return;
        };
        let Some(file) = finding_file_index(&snapshot.files, index, &anchor) else {
            self.review_location_unavailable(target, ticket, cx);
            return;
        };
        let return_review = if index.is_none() {
            self.reading_state(target, ticket).and_then(|state| {
                let (revision, locale, AiResult::CodeReview(review)) = state.results.entry(AiMode::CodeReview)? else { return None; };
                Some(Arc::new(ReviewReturn::new(&snapshot, revision, locale, (review.clone(), state.severity_filter))))
            })
        } else {
            None
        };
        let state = match target {
            Target::Graph => {
                self.git_graph_compare_full = false;
                if index.is_none() {
                    self.preview_git_compared_file(file, false, cx);
                    if self.git_diff_request == ticket || self.git_graph_compare_selected != Some(file) {
                        return;
                    }
                }
                &mut self.git_reading
            }
            Target::Range(instance) => {
                if let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) {
                    tab.full = false;
                }
                if index.is_none() {
                    self.load_branch_range_file(instance, file, cx);
                }
                let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance
                    && tab.selected == Some(file) && !tab.show_all
                    && (index.is_some() || tab.file_request != ticket)) else { return; };
                &mut tab.reading
            }
            Target::File(_) => return,
        };
        // A later comparison selection drops the per-ticket state and this pending jump.
        state.show = false;
        state.finding_jump = Some(anchor);
        if return_review.is_some() {
            state.review_return = return_review;
        }
        state.failure = None;
        cx.notify();
    }

    fn review_target_active(&self, target: Target) -> bool {
        match target {
            Target::Graph => self.git_graph_center_open,
            Target::Range(instance) => self.active_branch_range_tab == Some(instance),
            Target::File(_) => false,
        }
    }

    fn return_to_review(
        &mut self, target: Target, ticket: u64, saved: Arc<ReviewReturn>, cx: &mut Context<Self>,
    ) {
        let generation = self.workspace_generation;
        let locale = self.settings_menu_locale.tag();
        if !self.review_target_active(target) {
            return;
        }
        let Some((AiSource::Committed { snapshot, index: Some(_), .. }, _, _)) = self.reading_source(target, ticket) else { return; };
        let Some(state) = self.reading_state(target, ticket) else { return; };
        if state.pending || state.review.is_some() || !saved.matches(&snapshot, locale)
            || !state.review_return.as_ref().is_some_and(|current| Arc::ptr_eq(current, &saved))
        {
            return;
        }
        state.clear_request();
        state.pending = true;
        let stop = state.stop.clone();
        cx.notify();
        cx.spawn(async move |view, cx| {
            // Check current local settings, never call the agent or reload the reviewed patch.
            let worker = stop.clone();
            let output = cx.background_spawn(async move {
                work(None, AiMode::CodeReview, None, locale, &worker)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                let active = view.review_target_active(target);
                let matching_locale = view.settings_menu_locale.tag() == locale;
                let matching_source = matches!(view.reading_source(target, ticket),
                    Some((AiSource::Committed { snapshot: current, index: Some(_), .. }, _, _))
                        if Arc::ptr_eq(&snapshot, &current));
                let unavailable = tr(view.settings_menu_locale, "The previous review is no longer available.");
                let Some(state) = view.reading_state(target, ticket)
                    .filter(|state| Arc::ptr_eq(&state.stop, &stop))
                    .filter(|state| state.review_return.as_ref().is_some_and(|current| Arc::ptr_eq(current, &saved)))
                else { return; };
                state.clear_request();
                if !active || !matching_locale || !matching_source {
                    state.review_return = None;
                    cx.notify();
                    return;
                }
                let available = match output {
                    Ok(Output::Review(_, settings)) => saved.result(&snapshot, settings.revision, locale)
                        .map(|(review, filter)| (settings.revision, review.clone(), *filter)),
                    _ => None,
                };
                let Some((revision, review, filter)) = available else {
                    state.review_return = None;
                    state.failure = Some(unavailable);
                    cx.notify();
                    return;
                };
                // Load the original All Changes view first. Install only in its new ticket,
                // not in the outgoing file state, even while the preview is loading.
                let destination = match target {
                    Target::Graph => {
                        view.preview_git_compared_all(cx);
                        (view.git_diff_request != ticket && view.git_graph_compare_all
                            && view.git_graph_compare_selected.is_none()
                            && view.git_branch_comparison.as_ref().is_some_and(|current| Arc::ptr_eq(current, &snapshot)))
                            .then_some(&mut view.git_reading)
                    }
                    Target::Range(id) => {
                        view.load_branch_range_all(id, cx);
                        view.git_branch_range_tabs.iter_mut()
                            .find(|tab| tab.instance == id && tab.file_request != ticket && tab.show_all
                                && tab.selected.is_none()
                                && tab.snapshot.as_ref().is_some_and(|current| Arc::ptr_eq(current, &snapshot)))
                            .map(|tab| &mut tab.reading)
                    }
                    Target::File(_) => None,
                };
                if let Some(state) = destination {
                    state.mode = AiMode::CodeReview;
                    state.results.put(AiMode::CodeReview, revision, locale, AiResult::CodeReview(review));
                    state.severity_filter = filter;
                    state.show = true;
                    cx.notify();
                }
            }).ok();
        }).detach();
    }

    fn review_location_unavailable(&mut self, target: Target, ticket: u64, cx: &mut Context<Self>) {
        let message = tr(self.settings_menu_locale, "The exact review line is not available in this preview.");
        if let Some(state) = self.reading_state(target, ticket) {
            state.failure = Some(message);
            cx.notify();
        }
    }

    pub(crate) fn apply_review_finding_jump(
        &mut self,
        owner: CompareViewportOwner,
        reveal: impl FnOnce(&Anchor) -> bool,
        cx: &mut Context<Self>,
    ) {
        let (target, ticket) = match owner {
            CompareViewportOwner::Graph(ticket) => (Target::Graph, ticket),
            CompareViewportOwner::BranchRange(instance, ticket) => (Target::Range(instance), ticket),
            _ => return,
        };
        let Some(anchor) = self.reading_state(target, ticket).and_then(|state| state.finding_jump.take()) else {
            return;
        };
        if !reveal(&anchor) {
            self.review_location_unavailable(target, ticket, cx);
        }
    }

    fn reading_state(&mut self, target: Target, ticket: u64) -> Option<&mut Reading> {
        match target {
            Target::Range(id) => self
                .git_branch_range_tabs
                .iter_mut()
                .find(|t| t.instance == id && t.file_request == ticket && !t.file_loading)
                .map(|t| &mut t.reading),
            Target::File(id) => self.working_diffs.get_mut(id).filter(|tab| tab.view.shows(ticket))
                .map(|tab| &mut tab.view.reading),
            Target::Graph => (self.git_diff_request == ticket
                && !self.git_diff_loading)
                .then_some(&mut self.git_reading),
        }
    }

    fn reading_source(&self, target: Target, ticket: u64) -> Option<(AiSource, bool, usize)> {
        if let Target::Range(id) = target {
            let tab = self
                .git_branch_range_tabs
                .iter()
                .find(|t| t.instance == id && t.file_request == ticket && !t.file_loading)?;
            let (Some(root), Some(snapshot)) = (tab.root.clone(), tab.snapshot.clone()) else {
                return None;
            };
            if snapshot.files.is_empty() || (!tab.show_all && tab.selected.is_none()) {
                return None;
            }
            let index = (!tab.show_all).then_some(tab.selected).flatten();
            let count = snapshot.files.len();
            return Some((
                AiSource::Committed {
                    root,
                    snapshot,
                    index,
                },
                true,
                if tab.show_all { count } else { 1 },
            ));
        }
        if self.git_diff_request != ticket || self.git_diff_loading {
            return None;
        }
        match target {
            Target::Graph
                if self.git_graph_compare_center
                    && !self.git_branch_compare_loading
                    && (self.git_graph_compare_selected.is_some()
                        || self.git_graph_compare_all) =>
            {
                let root = self.git_branch_comparison_root.clone()?;
                let snapshot = self.git_branch_comparison.clone()?;
                if snapshot.files.is_empty() {
                    return None;
                }
                let index = (!self.git_graph_compare_all)
                    .then_some(self.git_graph_compare_selected)
                    .flatten();
                let count = snapshot.files.len();
                Some((
                    AiSource::Committed {
                        root,
                        snapshot,
                        index,
                    },
                    true,
                    if self.git_graph_compare_all { count } else { 1 },
                ))
            }
            Target::File(id) => {
                let tab = self.working_diffs.get(id).filter(|tab| tab.view.shows(ticket))?;
                let all_changes = tab.key.target == alera_gpui_desktop::git_working_diff_tabs::WorkingDiffTarget::AllChanges;
                Some((AiSource::Inline(tab.view.reading_patch(all_changes)?), false, 1))
            }
            _ => None,
        }
    }

    pub(crate) fn working_diff_reading_ui(
        &self,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        let Some(tab) = self.working_diffs.get(instance) else { return (None, None); };
        self.reading_controls(Target::File(instance), tab.view.content(), &tab.view.reading, cx)
    }

    pub(crate) fn center_reading_ui(
        &self,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        self.reading_controls(Target::Graph, self.git_diff_request, &self.git_reading, cx)
    }

    fn run_reading(
        &mut self,
        target: Target,
        ticket: u64,
        mode: AiMode,
        confirm: bool,
        regenerate: bool,
        cx: &mut Context<Self>,
    ) {
        let generation = self.workspace_generation;
        let locale_tag = self.settings_menu_locale.tag();
        let Some((source, supports_code_review, _)) = self.reading_source(target, ticket) else {
            return;
        };
        if mode == AiMode::CodeReview && !supports_code_review {
            return;
        }
        let committed = matches!(&source, AiSource::Committed { .. });
        let cache_key = source.cache_key();
        let source_for_worker = confirm.then_some(source);
        let Some(state) = self.reading_state(target, ticket) else {
            return;
        };
        if state.pending || (confirm && (state.review.is_none() || state.mode != mode)) {
            return;
        }
        if confirm && state.reviewed_locale != Some(locale_tag) {
            state.clear_request();
            state.show = false;
            cx.notify();
            return;
        }
        let review = if confirm { state.review.take() } else { None };
        state.clear_request();
        state.mode = mode;
        state.show = false;
        state.severity_filter = None;
        state.pending = true;
        let stop = state.stop.clone();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let worker = stop.clone();
            let result = cx
                .background_spawn(async move {
                    work(review, mode, source_for_worker, locale_tag, &worker)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                let active_locale = view.settings_menu_locale.tag();
                let matching_source = !committed || (view.review_target_active(target)
                    && view.reading_source(target, ticket).is_some_and(|(source, _, _)| {
                        matches!(&source, AiSource::Committed { .. }) && source.cache_key() == cache_key
                    }));
                if !view.reading_state(target, ticket).is_some_and(|s| Arc::ptr_eq(&s.stop, &stop)) {
                    return;
                }
                if active_locale != locale_tag || !matching_source {
                    if let Some(state) = view.reading_state(target, ticket) {
                        state.clear_request();
                        state.show = false;
                    }
                    cx.notify();
                    return;
                }
                let cached = match (&result, cache_key.as_ref()) {
                    (Ok(Output::Review(_, s)), Some(key)) if !regenerate => {
                        view.git_reading_reopen.lookup(key, mode, s.revision, locale_tag)
                    }
                    _ => None,
                };
                if let (Ok(Output::Done(revision, ai_result)), Some(key)) = (&result, cache_key) {
                    view.git_reading_reopen.insert(key, mode, *revision, locale_tag,
                        ai_result.clone(), ai_result.heap_bytes());
                }
                let Some(state) = view.reading_state(target, ticket) else { return; };
                state.pending = false;
                match result {
                    Ok(Output::Review(b, s)) => {
                        state.results.retain_compatible(s.revision, locale_tag);
                        if let Some(cached) = cached {
                            state.results.put(mode, s.revision, locale_tag, cached);
                        }
                        if !regenerate && state.current_result().is_some() {
                            state.show = true;
                        } else {
                            state.review = Some((b, s));
                            state.reviewed_locale = Some(locale_tag);
                        }
                    }
                    Ok(Output::Done(revision, ai_result)) => {
                        state.results.put(mode, revision, locale_tag, ai_result);
                        state.show = true;
                    }
                    Err(e) => {
                        state.failure = Some(e.to_string());
                        state.show = !committed && state.current_result().is_some();
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn reading_ui(
        &self,
        tab: &NativeBranchRangeTab,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        self.reading_controls(
            Target::Range(tab.instance),
            tab.file_request,
            &tab.reading,
            cx,
        )
    }

    fn reading_controls(
        &self,
        target: Target,
        ticket: u64,
        state: &Reading,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        // It works through the Host, which a view of another worktree has not.
        let source = self.reading_source(target, ticket).filter(|_| !self.read_only_view);
        let Some((source, supports_code_review, scope_count)) = source else {
            return (None, None);
        };
        let is_all_scope = matches!(source, AiSource::Committed { index: None, .. });
        let key = match target {
            Target::Range(id) => id as usize,
            Target::Graph => usize::MAX - 1,
            Target::File(_) => usize::MAX,
        };
        let confirm = state.review.is_some();
        let has_result = state.current_result().is_some();
        let stop = state.stop.clone();
        let other = stop.clone();
        let switch_stop = stop.clone();
        let locale = self.settings_menu_locale;
        let mut bar = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_2()
            .py_1()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(BORDER))
            .text_xs();

        if !state.pending && !confirm {
            if let AiSource::Committed { snapshot, index: Some(_), .. } = &source {
                if let Some(saved) = state.review_return.as_ref().filter(|saved| saved.matches(snapshot, locale.tag())) {
                    let saved = saved.clone();
                    bar = bar.child(
                        native_components::action_button(("reading-back-to-review", key),
                            tr(locale, "Back to review"), false, false)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.return_to_review(target, ticket, saved.clone(), cx);
                            })),
                    );
                }
            }
        }
        if !state.pending {
            if confirm {
                let active_mode = state.mode;
                let title = match active_mode {
                    AiMode::ReadingDiff => "Send diff",
                    AiMode::CodeReview => "Run review",
                };
                bar = bar.child(
                    native_components::action_button(
                        ("reading-confirm", key),
                        tr(locale, title),
                        true,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view
                            .reading_state(target, ticket)
                            .is_some_and(|s| Arc::ptr_eq(&stop, &s.stop))
                        {
                            view.run_reading(target, ticket, active_mode, true, false, cx);
                        }
                    })),
                );
            } else if has_result {
                let active_mode = state.mode;
                let regenerate_stop = stop.clone();
                let toggle_label = if state.show {
                    "Original diff"
                } else {
                    match active_mode {
                        AiMode::ReadingDiff => "Reading diff",
                        AiMode::CodeReview => "Code review",
                    }
                };
                bar = bar.child(
                    native_components::action_button(
                        ("reading-toggle", key),
                        tr(locale, toggle_label),
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(t) = view
                            .reading_state(target, ticket)
                            .filter(|s| Arc::ptr_eq(&stop, &s.stop))
                        {
                            t.show = !t.show;
                            cx.notify();
                        }
                    })),
                );
                bar = bar.child(
                    native_components::action_button(
                        ("reading-regenerate", key),
                        tr(locale, "Regenerate"),
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view
                            .reading_state(target, ticket)
                            .is_some_and(|s| Arc::ptr_eq(&regenerate_stop, &s.stop))
                        {
                            view.run_reading(target, ticket, active_mode, false, true, cx);
                        }
                    })),
                );
                if supports_code_review {
                    let other_mode = match active_mode {
                        AiMode::ReadingDiff => AiMode::CodeReview,
                        AiMode::CodeReview => AiMode::ReadingDiff,
                    };
                    let other_label = match other_mode {
                        AiMode::ReadingDiff => "AI Reading Diff",
                        AiMode::CodeReview => "AI Code Review",
                    };
                    bar = bar.child(
                        native_components::action_button(
                            ("reading-switch-mode", key),
                            tr(locale, other_label),
                            false,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if view
                                .reading_state(target, ticket)
                                .is_some_and(|s| Arc::ptr_eq(&switch_stop, &s.stop))
                            {
                                view.run_reading(target, ticket, other_mode, false, false, cx);
                            }
                        })),
                    );
                }
            } else {
                let review_stop = stop.clone();
                bar = bar.child(
                    native_components::action_button(
                        ("reading-start", key),
                        tr(locale, "AI Reading Diff"),
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view
                            .reading_state(target, ticket)
                            .is_some_and(|s| Arc::ptr_eq(&stop, &s.stop))
                        {
                            view.run_reading(target, ticket, AiMode::ReadingDiff, false, false, cx);
                        }
                    })),
                );
                if supports_code_review {
                    bar = bar.child(
                        native_components::action_button(
                            ("code-review-start", key),
                            tr(locale, "AI Code Review"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if view
                                .reading_state(target, ticket)
                                .is_some_and(|s| Arc::ptr_eq(&review_stop, &s.stop))
                            {
                                view.run_reading(target, ticket, AiMode::CodeReview, false, false, cx);
                            }
                        })),
                    );
                }
            }
        }
        if state.pending || confirm || has_result {
            bar = bar.child(
                native_components::action_button(
                    ("reading-dismiss", key),
                    tr(locale, if state.pending || confirm { "Cancel" } else { "Clear" }),
                    false,
                    false,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    let key = view.reading_source(target, ticket)
                        .and_then(|(source, _, _)| source.cache_key());
                    if let Some(t) = view
                        .reading_state(target, ticket)
                        .filter(|s| Arc::ptr_eq(&other, &s.stop))
                    {
                        let clear_mode = (!t.pending && t.review.is_none()).then_some(t.mode);
                        if let Some(mode) = clear_mode {
                            t.results.clear(mode);
                            t.review_return = None;
                        }
                        t.clear_request();
                        t.show = t.current_result().is_some();
                        if let (Some(key), Some(mode)) = (key, clear_mode) {
                            view.git_reading_reopen.remove(&key, mode);
                        }
                        cx.notify();
                    }
                })),
            );
        }

        let scope_label = if is_all_scope {
            format!("{} ({scope_count})", tr(locale, "All changes"))
        } else {
            tr(locale, "Selected file diff")
        };
        let message = if let Some((_, s)) = &state.review {
            format!(
                "{} · {} -> {} / {}",
                tr(
                    locale,
                    match state.mode {
                        AiMode::ReadingDiff => "AI Reading Diff",
                        AiMode::CodeReview => "AI Code Review",
                    }
                ),
                scope_label,
                s.effective_operation_agent(ReadingDiff),
                s.effective_operation_model(ReadingDiff)
                    .unwrap_or("default")
            )
        } else if state.pending {
            tr(locale, "Loading...")
        } else if let Some(failure) = &state.failure {
            failure.clone()
        } else if let Some(result) = state.current_result() {
            match result {
                AiResult::Reading { summary, .. } => summary.clone(),
                AiResult::CodeReview(review) => {
                    format!(
                        "{}: {}",
                        tr(locale, "Findings"),
                        review.findings.len()
                    )
                }
            }
        } else {
            String::new()
        };
        bar = bar.child(
            div()
                .id(("reading-summary", key))
                .flex_1()
                .min_w_0()
                .max_h(px(82.))
                .overflow_y_scroll()
                .text_color(rgb(if state.failure.is_some() {
                    AGENT_BLOCKED
                } else {
                    TEXT
                }))
                .child(tr_message(locale, &message)),
        );

        let body = state
            .current_result()
            .filter(|_| state.show)
            .map(|result| match result {
                AiResult::Reading { lines, .. } => {
                    let rows = lines.clone();
                    gpui::uniform_list(
                        ("reading-lines", key),
                        rows.len(),
                        cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                            range
                                .filter_map(|i| rows.get(i))
                                .map(|line| {
                                    div()
                                        .h(px(21.))
                                        .px_2()
                                        .font_family("JetBrains Mono")
                                        .text_xs()
                                        .whitespace_nowrap()
                                        .text_color(rgb(
                                            native_action_dialog_ui::git_patch_line_color(line),
                                        ))
                                        .child(line.clone())
                                        .into_any_element()
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .into_any_element()
                }
                AiResult::CodeReview(review) => {
                    self.render_code_review_body(target, ticket, key, state, review, locale, cx)
                }
            });
        (Some(bar.into_any_element()), body)
    }

    fn render_code_review_body(
        &self,
        target: Target,
        ticket: u64,
        key: usize,
        state: &Reading,
        review: &Arc<ReviewResult>,
        locale: UiLocale,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active_filter = state.severity_filter;
        let stop = state.stop.clone();
        let mut filters = div().flex().items_center().flex_wrap().gap_1();
        let all_stop = stop.clone();
        filters = filters.child(
            native_components::choice_button(
                ("review-filter-all", key),
                format!("{} ({})", tr(locale, "All"), review.findings.len()),
                active_filter.is_none(),
                true,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(t) = view
                    .reading_state(target, ticket)
                    .filter(|s| Arc::ptr_eq(&all_stop, &s.stop))
                {
                    t.severity_filter = None;
                    cx.notify();
                }
            })),
        );
        for (idx, severity) in [
            Severity::Critical,
            Severity::High,
            Severity::Medium,
            Severity::Low,
        ]
        .into_iter()
        .enumerate()
        {
            let count = review
                .findings
                .iter()
                .filter(|item| item.severity == severity)
                .count();
            let filter_stop = stop.clone();
            filters = filters.child(
                native_components::choice_button(
                    ("review-filter-sev", key.wrapping_mul(8).wrapping_add(idx)),
                    format!("{} ({count})", severity_label(severity, locale)),
                    active_filter == Some(severity),
                    true,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(t) = view
                        .reading_state(target, ticket)
                        .filter(|s| Arc::ptr_eq(&filter_stop, &s.stop))
                    {
                        t.severity_filter = Some(severity);
                        cx.notify();
                    }
                })),
            );
        }

        let visible_findings = review
            .findings
            .iter()
            .enumerate()
            .filter(|(_, finding)| active_filter.is_none_or(|sev| finding.severity == sev))
            .collect::<Vec<_>>();

        let mut content = div()
            .id(("code-review-body", key))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(
                        locale,
                        "Review uses the original committed diff. Binary and metadata-only changes are not reviewed, and findings require human verification.",
                    )),
            );

        if review.skipped_chunks > 0 {
            content = content.child(
                div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "{}: {}",
                    tr(locale, "Skipped chunks without textual changes"),
                    review.skipped_chunks
                )),
            );
        }

        if !review.findings.is_empty() {
            content = content.child(filters);
        }

        if visible_findings.is_empty() {
            content = content.child(
                div().text_xs().text_color(rgb(MUTED)).child(tr(
                    locale,
                    if review.findings.is_empty() {
                        "No actionable findings were returned for the reviewed textual diff."
                    } else {
                        "No findings match the selected severity."
                    },
                )),
            );
        } else {
            for (index, finding) in visible_findings {
                let anchor = &finding.anchor;
                let location = format!(
                    "{}:{} ({})",
                    anchor.path,
                    anchor.line,
                    side_label(anchor.side, locale)
                );
                let mut location = div().flex().flex_wrap().items_center().gap_2().child(
                    div().font_family("JetBrains Mono").text_xs().text_color(rgb(MUTED))
                        .child(location),
                );
                if matches!(target, Target::Graph | Target::Range(_)) {
                    let anchor = anchor.clone();
                    let review = review.clone();
                    location = location.child(native_components::compact_action(
                        ("review-finding-line", key.wrapping_mul(1024).wrapping_add(index)),
                        tr(locale, "Show in diff"),
                        true,
                    ).on_click(cx.listener(move |view, _, _, cx| {
                        view.jump_to_review_finding(target, ticket, &review, anchor.clone(), cx);
                    })));
                }
                content = content.child(
                    div()
                        .p_3()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .bg(rgb(PANEL))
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
                                        .text_xs()
                                        .text_color(rgb(severity_color(finding.severity)))
                                        .child(severity_label(finding.severity, locale)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .text_color(rgb(TEXT))
                                        .child(finding.title.clone()),
                                ),
                        )
                        .child(location)
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .child(finding.explanation.clone()),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .font_family("JetBrains Mono")
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .child(anchor.evidence.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(format!(
                                    "{}: {}",
                                    tr(locale, "Suggested fix"),
                                    finding.suggestion
                                )),
                        ),
                );
            }
        }

        if active_filter.is_none() && !review.summaries.is_empty() {
            let mut summaries = div()
                .pt_2()
                .border_t_1()
                .border_color(rgb(BORDER))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "Review summaries")),
                );
            for summary in &review.summaries {
                summaries = summaries.child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT))
                        .child(summary.clone()),
                );
            }
            content = content.child(summaries);
        }

        content.into_any_element()
    }
}
