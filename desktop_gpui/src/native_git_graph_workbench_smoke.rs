//! Opt-in debug-only acceptance of the real Workbench, with an owned Git
//! fixture and no user session/settings/Host startup. The regular widgets,
//! file-row listeners, workers, viewport and keyboard dispatch are used.
use super::*;
use alera_gpui_desktop::git_compare_search::CompareFindLane;
use gpui_kit::base::ScrollbarHandle;
use native_git_compare_viewport::{CompareViewport, CompareViewportKey, CompareViewportOwner};

pub(super) struct Fixture {
    pub root: PathBuf,
    pub target: String,
    base: String,
    index: Vec<u8>,
}

impl Fixture {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!("alera-graph-smoke-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        // The guard is created before Git operations, so failures also clean up.
        let mut fixture = Self {
            root,
            target: String::new(),
            base: String::new(),
            index: Vec::new(),
        };
        let repo = git2::Repository::init(&fixture.root)?;
        repo.config()?.set_bool("core.autocrlf", false)?;
        let sig = git2::Signature::now("Alera smoke", "smoke@example.invalid")?;
        let before: String = (1..=12_000)
            .map(|line| match line {
                520 => "prefix needle\n".to_owned(),
                4500 => "let needle = 1;\n".to_owned(),
                11000 => "tail marker\n".to_owned(),
                _ => format!("record {line:05} unchanged source line\n"),
            })
            .collect();
        let after = before
            .replace("let needle = 1;", "let NEEDLE = 2;")
            .replace(
                "record 02000 unchanged source line",
                "record 02000 revised source line",
            )
            .replace(
                "record 04600 unchanged source line",
                "record 04600 revised source line",
            )
            .replace(
                "record 10000 unchanged source line",
                "record 10000 revised source line",
            );
        let commit = |large: &str,
                      small: &str,
                      message: &str,
                      parent: Option<git2::Oid>|
         -> Result<git2::Oid, Box<dyn std::error::Error>> {
            std::fs::write(fixture.root.join("a-large.txt"), large)?;
            std::fs::write(fixture.root.join("b-small.txt"), small)?;
            let mut index = repo.index()?;
            index.add_path(Path::new("a-large.txt"))?;
            index.add_path(Path::new("b-small.txt"))?;
            index.write()?;
            let tree = repo.find_tree(index.write_tree()?)?;
            let parent = parent.map(|oid| repo.find_commit(oid)).transpose()?;
            let parents: Vec<_> = parent.iter().collect();
            Ok(repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)?)
        };
        let base = commit(&before, "old small\n", "fixture base", None)?;
        fixture.base = base.to_string();
        repo.branch("fixture-base", &repo.find_commit(base)?, false)?;
        let target = commit(&after, "small unique\n", "fixture target", Some(base))?;
        fixture.target = target.to_string();
        fixture.index = std::fs::read(repo.path().join("index"))?;
        std::fs::write(
            fixture.root.join("a-large.txt"),
            "dirty worktree sentinel\n",
        )?;
        std::fs::write(
            fixture.root.join("b-small.txt"),
            "dirty worktree sentinel\n",
        )?;
        Ok(fixture)
    }

    fn verify_untouched(&self) -> Result<(), String> {
        let repo = git2::Repository::open(&self.root).map_err(|e| e.to_string())?;
        require(
            repo.head()
                .ok()
                .and_then(|head| head.target())
                .map(|oid| oid.to_string())
                .as_deref()
                == Some(&self.target),
            "HEAD changed",
        )?;
        require(
            std::fs::read(repo.path().join("index")).map_err(|e| e.to_string())? == self.index,
            "Git index changed",
        )?;
        for file in ["a-large.txt", "b-small.txt"] {
            require(
                std::fs::read_to_string(self.root.join(file)).map_err(|e| e.to_string())?
                    == "dirty worktree sentinel\n",
                "working file changed",
            )?;
        }
        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn require(ok: bool, message: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn click(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let modifiers = gpui::Modifiers::default();
    window.dispatch_event(
        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position,
            modifiers,
            pressed_button: None,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
        cx,
    );
}

fn key(chord: &'static str, window: &mut Window, cx: &mut App) {
    window.dispatch_keystroke(gpui::Keystroke::parse(chord).unwrap(), cx);
}

/// Click the center of a real laid-out control. Refuse tiny or off-window
/// targets instead of guessing screen coordinates or invoking listeners.
fn click_toolbar(
    scope: &str,
    control: &str,
    window: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    let bounds = native_git_compare_viewport::smoke_toolbar_bounds(scope, control)
        .ok_or_else(|| format!("missing toolbar target {scope}/{control}"))?;
    let size = window.viewport_size();
    require(
        bounds.size.width >= px(20.)
            && bounds.size.height >= px(20.)
            && bounds.left() >= px(0.)
            && bounds.top() >= px(0.)
            && bounds.right() <= size.width
            && bounds.bottom() <= size.height,
        &format!("invalid toolbar target {scope}/{control}: {bounds:?}, window={size:?}"),
    )?;
    click(
        gpui::point(
            bounds.left() + bounds.size.width / 2.,
            bounds.top() + bounds.size.height / 2.,
        ),
        window,
        cx,
    );
    Ok(())
}

fn graph_scope(view: &Workbench, full: bool, split: bool) -> String {
    CompareViewportKey {
        owner: CompareViewportOwner::Graph(view.git_diff_request),
        full,
        split,
    }
    .scope()
}

fn viewport(view: &Workbench, full: bool, split: bool) -> Option<CompareViewport> {
    view.git_compare_viewports
        .get(&CompareViewportKey {
            owner: CompareViewportOwner::Graph(view.git_diff_request),
            full,
            split,
        })
        .cloned()
}

fn find(view: &Workbench) -> Option<native_git_compare_find_ui::CompareFindUi> {
    view.git_compare_find
        .get(&CompareViewportOwner::Graph(view.git_diff_request))
        .cloned()
}

fn ready(view: &Workbench, index: usize) -> bool {
    view.git_graph_compare_center
        && !view.git_diff_loading
        && !view.git_branch_compare_loading
        && view.git_graph_compare_selected == Some(index)
}

fn page(view: &Workbench) -> Option<usize> {
    view.git_graph_compare_patch.full_page.map(|info| info.page)
}

fn range_state(
    view: &Workbench,
    instance: u64,
) -> Option<native_branch_range_ui::BranchRangeSmokeState> {
    view.git_branch_range_tabs
        .iter()
        .find(|tab| tab.instance == instance)?
        .smoke_state()
}

fn range_viewport(
    view: &Workbench,
    owner: CompareViewportOwner,
    full: bool,
    split: bool,
) -> Option<CompareViewport> {
    view.git_compare_viewports
        .get(&CompareViewportKey { owner, full, split })
        .cloned()
}

fn range_find(
    view: &Workbench,
    owner: CompareViewportOwner,
) -> Option<native_git_compare_find_ui::CompareFindUi> {
    view.git_compare_find.get(&owner).cloned()
}

fn current_range_head(view: &Workbench) -> Option<String> {
    let current = view
        .git_history
        .as_ref()?
        .branches
        .iter()
        .find(|branch| branch.current && !branch.remote)?;
    Some(format!("refs/heads/{}", current.name))
}

pub(super) struct Scenario {
    step: usize,
    waited: usize,
    burst_dispatched: usize,
    range_first: u64,
    range_second: u64,
    range_cached_patch: Option<Arc<native_git_graph_compare_ui::CenterBranchPatch>>,
    fold_was_expanded: bool,
    stale_picker: Option<std::rc::Rc<native_git_graph_compare_ui::CommittedFilePicker>>,
}

impl Scenario {
    pub fn new() -> Self {
        Self {
            step: 0,
            waited: 0,
            burst_dispatched: 0,
            range_first: 0,
            range_second: 0,
            range_cached_patch: None,
            fold_was_expanded: false,
            stale_picker: None,
        }
    }

    pub fn tick(
        &mut self,
        fixture: &Fixture,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        let advanced = self
            .advance(fixture, entity, window, cx)
            .map_err(|error| format!("step {}: {error}", self.step))?;
        if advanced {
            self.step += 1;
            self.waited = 0;
        } else {
            self.waited += 1;
            if self.waited > 140 {
                let view = entity.read(cx);
                return Err(format!("step {} timed out: selected={:?} page={:?} history={:?} history_loaded={} history_loading={} graph_cache={} graph_open={} tab_open={} pane={:?} viewport={:?} graph_bounds={:?} preview_loading={} branch_loading={} diff={:?}",
                    self.step, view.git_graph_compare_selected, page(view), view.git_history_error,
                    view.git_history.is_some(), view.git_history_loading, view.git_graph_render_cache.is_some(),
                    view.git_graph_center_open, view.git_history_tab_open, view.mixed_panes.active_in(PaneSlot::Primary),
                    window.viewport_size(), view.git_center_graph_scroll.0.borrow().base_handle.bounds(),
                    view.git_diff_loading, view.git_branch_compare_loading,
                    view.git_diff.as_deref().map(|s| s.chars().take(160).collect::<String>())));
            }
        }
        Ok(self.step >= 118)
    }

    fn advance(
        &mut self,
        fixture: &Fixture,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        let view = entity.read(cx);
        match self.step {
            0 => {
                require(
                    view.runtime_bridge.is_none()
                        && view.session_store.is_none()
                        && view.native_settings_store.is_none(),
                    "fixture was not isolated",
                )?;
                entity.update(cx, |view, cx| view.open_center_git_graph(cx));
            }
            1 => {
                if view.git_history_loading || view.git_history.is_none() {
                    return Ok(false);
                }
                let Some(cache) = &view.git_graph_render_cache else {
                    return Ok(false);
                };
                require(
                    cache
                        .prepared
                        .rows
                        .first()
                        .is_some_and(|row| row.commit.oid == fixture.target),
                    "expected target at top of Graph",
                )?;
                let bounds = view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                if bounds.size.height < px(28.) || bounds.size.width < px(100.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(70.), bounds.top() + px(14.)),
                    window,
                    cx,
                );
            }
            2 => {
                if !ready(view, 0) {
                    return Ok(false);
                }
                let comparison = view
                    .git_branch_comparison
                    .as_ref()
                    .ok_or("missing commit comparison")?;
                require(
                    comparison.target_oid == fixture.target && comparison.files.len() == 2,
                    "commit comparison snapshot wrong",
                )?;
                require(
                    view.git_diff.as_ref().is_some_and(|text| {
                        text.contains("NEEDLE")
                            && !text.contains("small unique")
                            && !text.contains("dirty worktree")
                    }),
                    "selected patch not isolated",
                )?;
                require(
                    view.git_graph_compare_patch.full_deferred(),
                    "full projection was not lazy",
                )?;
                if viewport(view, false, false).is_none() {
                    return Ok(false);
                }
                println!("PASS real Workbench Graph row click, automatic first-file selection and lazy patch");
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_full = true;
                    view.git_graph_compare_split = true;
                    view.ensure_graph_full_preview(cx);
                    cx.notify();
                });
            }
            3 => {
                if page(view) != Some(0) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                if bounds.size.height < px(50.) || bounds.size.width < px(80.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("ctrl-f", window, cx);
            }
            4 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            5 => {
                if page(view) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true)
                    || vp.search_count() != (1, 1)
                {
                    return Ok(false);
                }
                require(
                    vp.search_ranges(7, CompareFindLane::Left) == vec![(7..13, true)],
                    "incorrect left hit",
                )?;
                require(
                    vp.search_ranges(7, CompareFindLane::Right) == vec![(7..13, true)],
                    "incorrect right hit",
                )?;
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "search focus lost on real automatic page load",
                )?;
                println!(
                    "PASS real Workbench cross-page Ctrl+F and precise shared context highlight"
                );
                key("enter", window, cx);
            }
            6 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true)
                    || vp.search_count() != (1, 2)
                {
                    return Ok(false);
                }
                key("enter", window, cx);
            }
            7 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("3/3".into(), true)
                    || vp.search_count() != (2, 2)
                {
                    return Ok(false);
                }
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_split = false;
                    cx.notify();
                });
            }
            8 => {
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("3/3".into(), true)
                    || vp.search_count() != (2, 2)
                {
                    return Ok(false);
                }
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "layout toggle lost focus",
                )?;
                key("shift-enter", window, cx);
            }
            9 => {
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                if vp.search_count() != (1, 2) {
                    return Ok(false);
                }
                key("shift-enter", window, cx);
            }
            10 => {
                if page(view) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                println!("PASS real Workbench Enter/Shift+Enter and unified layout ordinal");
                let bounds = view
                    .git_graph_compare_files_scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds();
                let y = native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 1.5;
                require(bounds.size.height > px(y), "second file not visible")?;
                click(
                    gpui::point(bounds.left() + px(50.), bounds.top() + px(y)),
                    window,
                    cx,
                );
            }
            11 => {
                if !ready(view, 1) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    view.git_diff.as_ref().is_some_and(|text| {
                        text.contains("small unique") && !text.contains("NEEDLE")
                    }),
                    "wrong second file patch",
                )?;
                require(
                    vp.search_count() == (0, 0) && find(view).is_some_and(|f| !f.is_visible()),
                    "search leaked across file switch",
                )?;
                let bounds = view
                    .git_graph_compare_files_scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds();
                click(
                    gpui::point(
                        bounds.left() + px(50.),
                        bounds.top() + px(native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 0.5),
                    ),
                    window,
                    cx,
                );
            }
            12 => {
                if !ready(view, 0) || page(view) != Some(1) {
                    return Ok(false);
                }
                require(
                    find(view).is_some_and(|f| !f.is_visible()),
                    "cached file restored stale search",
                )?;
                window.resize(size(px(900.), px(680.)));
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_full = false;
                    cx.notify();
                });
            }
            13 => {
                let Some(vp) = viewport(view, false, false) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.width > px(80.),
                    "narrow diff viewport collapsed",
                )?;
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_split = true;
                    cx.notify();
                });
            }
            14 => {
                let Some(vp) = viewport(view, false, true) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.width > px(80.),
                    "narrow split patch collapsed",
                )?;
                println!("PASS real Workbench native file clicks, cached page, narrow layout and all four modes");
                entity.update(cx, |view, cx| {
                    view.close_center_branch_compare(cx);
                    view.compare_git_graph_center_branch(
                        "fixture-base".into(),
                        CompareDirection::SelectedToCurrent,
                        view.workspace_generation,
                        cx,
                    );
                });
            }
            15 => {
                if !ready(view, 0) {
                    return Ok(false);
                }
                let comparison = view
                    .git_branch_comparison
                    .as_ref()
                    .ok_or("branch comparison absent")?;
                require(
                    comparison.basis
                        == alera_gpui_desktop::git_branch_compare::ComparisonBasis::BranchTips
                        && comparison.target_oid == fixture.target
                        && comparison.files.len() == 2,
                    "branch comparison did not share correct immutable source",
                )?;
                require(
                    view.git_diff.as_ref().is_some_and(|text| {
                        text.contains("NEEDLE") && !text.contains("dirty worktree")
                    }),
                    "branch patch wrong",
                )?;
                println!("PASS real Workbench branch-tip comparison reuses committed navigator");
                require(
                    view.git_comparison_discovery.is_idle(),
                    "branch discovery slot not retired",
                )?;
                self.burst_dispatched = view.git_comparison_discovery.dispatched();
                entity.update(cx, |view, cx| {
                    // A single UI turn deliberately queues alternating real
                    // commits faster than any completion can apply.
                    for index in 0..128 {
                        let oid = if index % 2 == 0 {
                            &fixture.base
                        } else {
                            &fixture.target
                        };
                        view.preview_git_graph_commit(oid.clone(), cx);
                    }
                    // Repeated clicks on the same pending selection must not
                    // retire its ticket or allocate another pending job.
                    let ticket = view.git_diff_request;
                    for _ in 0..32 {
                        view.preview_git_graph_commit(fixture.target.clone(), cx);
                    }
                    assert_eq!(view.git_diff_request, ticket);
                    assert_eq!(
                        view.git_comparison_discovery.dispatched(),
                        self.burst_dispatched + 1
                    );
                });
            }
            16 => {
                if !ready(view, 0) || !view.git_comparison_discovery.is_idle() {
                    return Ok(false);
                }
                let snapshot = view
                    .git_branch_comparison
                    .as_ref()
                    .ok_or("missing final snapshot")?;
                require(
                    snapshot.target_oid == fixture.target
                        && snapshot.basis == ComparisonBasis::CommitParent,
                    "obsolete discovery replaced latest commit",
                )?;
                require(
                    view.git_comparison_discovery.dispatched() == self.burst_dispatched + 2,
                    "comparison discovery did not coalesce burst",
                )?;
                require(
                    view.git_diff
                        .as_ref()
                        .is_some_and(|text| text.contains("NEEDLE")),
                    "latest selected-file patch missing",
                )?;
                println!("PASS real Workbench 128 alternating selections + 32 duplicates: only 2 discovery workers");
                self.burst_dispatched = view.git_comparison_discovery.dispatched();
                entity.update(cx, |view, cx| {
                    for index in 0..32 {
                        let oid = if index % 2 == 0 {
                            &fixture.base
                        } else {
                            &fixture.target
                        };
                        view.preview_git_graph_commit(oid.clone(), cx);
                    }
                    view.close_center_git_graph(cx);
                });
            }
            17 => {
                require(
                    !view.git_history_tab_open
                        && !view.git_graph_compare_center
                        && view.git_branch_comparison.is_none(),
                    "closed comparison reappeared",
                )?;
                require(
                    view.git_compare_find
                        .keys()
                        .all(|key| !matches!(key, CompareViewportOwner::Graph(_))),
                    "closed Graph retained find owner",
                )?;
                // Ensure background results have time to arrive before the final check.
            }
            18 => {
                require(
                    !view.git_history_tab_open
                        && !view.git_graph_compare_center
                        && view.git_branch_comparison.is_none(),
                    "late worker reopened closed Graph",
                )?;
                if self.waited < 8 || !view.git_comparison_discovery.is_idle() {
                    return Ok(false);
                }
                require(
                    view.git_comparison_discovery.dispatched() == self.burst_dispatched + 1,
                    "close started pending discovery",
                )?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench close during request burst; HEAD, Git index and dirty files unchanged");
            }
            19 => {
                entity.update(cx, |view, cx| view.open_center_git_graph(cx));
            }
            20 => {
                if view.git_history_loading {
                    return Ok(false);
                }
                let Some(head) = current_range_head(view) else {
                    return Ok(false);
                };
                entity.update(cx, |view, cx| {
                    assert!(view.open_branch_range_tab(
                        "refs/heads/fixture-base".into(),
                        head,
                        None,
                        cx
                    ));
                    self.range_first = view.active_branch_range_tab.unwrap();
                });
            }
            21 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(_) = range_viewport(view, state.owner, false, false) else {
                    return Ok(false);
                };
                require(
                    state.selected == 0
                        && state.snapshot.source_oid == fixture.base
                        && state.snapshot.target_oid == fixture.target
                        && state.snapshot.files.len() == 2,
                    "range snapshot incorrect",
                )?;
                require(
                    !state.full
                        && !state.split
                        && state.patch.full_deferred()
                        && state.text.contains("NEEDLE")
                        && !state.text.contains("dirty worktree"),
                    "initial range projection incorrect",
                )?;
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        None,
                        Some(true),
                        cx,
                    )
                });
            }
            22 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if range_viewport(view, state.owner, false, true).is_none() {
                    return Ok(false);
                }
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        Some(true),
                        None,
                        cx,
                    )
                });
            }
            23 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(0) {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                if bounds.size.height < px(50.) || bounds.size.width < px(80.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("ctrl-f", window, cx);
            }
            24 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(find) = range_find(view, state.owner) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            25 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, true),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                require(
                    vp.search_ranges(7, CompareFindLane::Left) == vec![(7..13, true)]
                        && vp.search_ranges(7, CompareFindLane::Right) == vec![(7..13, true)],
                    "range context highlight incorrect",
                )?;
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        None,
                        Some(false),
                        cx,
                    )
                });
            }
            26 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "range mode switch lost search focus",
                )?;
                key("enter", window, cx);
            }
            27 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(8) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true) {
                    return Ok(false);
                }
                println!(
                    "PASS pinned Branch Range all four layouts and native cross-page Ctrl+F/Enter"
                );
                self.range_cached_patch = Some(state.patch.clone());
                let head = current_range_head(view).ok_or("missing current branch")?;
                entity.update(cx, |view, cx| {
                    assert!(view.open_branch_range_tab(
                        "refs/heads/fixture-base".into(),
                        head,
                        None,
                        cx
                    ));
                    self.range_second = view.active_branch_range_tab.unwrap();
                });
            }
            28 => {
                let Some(first) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(second) = range_state(view, self.range_second) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, second.owner, false, false) else {
                    return Ok(false);
                };
                let Some(find) = range_find(view, second.owner) else {
                    return Ok(false);
                };
                require(
                    first.owner != second.owner
                        && first.full
                        && !first.split
                        && !second.full
                        && !second.split
                        && !find.is_visible()
                        && vp.search_count() == (0, 0),
                    "range tabs shared mode or search state",
                )?;
                require(
                    Arc::ptr_eq(&first.patch, self.range_cached_patch.as_ref().unwrap()),
                    "first tab projection changed",
                )?;
                entity.update(cx, |view, cx| {
                    view.focus_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_first),
                        window,
                        cx,
                    )
                });
            }
            29 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if !find.is_visible()
                    || find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true)
                {
                    return Ok(false);
                }
                let bounds = state.files_scroll.0.borrow().base_handle.bounds();
                let y = native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 1.5;
                if bounds.size.height < px(y) || bounds.size.width < px(80.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(50.), bounds.top() + px(y)),
                    window,
                    cx,
                );
            }
            30 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.selected != 1 {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                require(
                    state.full
                        && !state.split
                        && state.text.contains("small unique")
                        && !state.text.contains("NEEDLE")
                        && !find.is_visible()
                        && vp.search_count() == (0, 0),
                    "range file selection leaked old search or mode",
                )?;
                let bounds = state.files_scroll.0.borrow().base_handle.bounds();
                click(
                    gpui::point(
                        bounds.left() + px(50.),
                        bounds.top() + px(native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 0.5),
                    ),
                    window,
                    cx,
                );
            }
            31 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.selected != 0 {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                require(
                    Arc::ptr_eq(&state.patch, self.range_cached_patch.as_ref().unwrap())
                        && state.patch.full_page.map(|p| p.page) == Some(8)
                        && vp.search_count() == (0, 0),
                    "range cache did not preserve page or retire old search",
                )?;
                println!("PASS independent pinned tabs, native file clicks, retained mode and cached page");
                self.range_cached_patch = None;
                require(
                    state
                        .patch
                        .full_index
                        .as_ref()
                        .is_some_and(|index| index.change_count() == 4),
                    "expected four global blocks",
                )?;
                let bounds = vp.horizontal.viewport_bounds();
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("f7", window, cx);
            }
            32 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(8) || vp.selected.get() != Some(1)
                {
                    return Ok(false);
                }
                key("f7", window, cx);
            }
            33 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(19) {
                    return Ok(false);
                }
                require(
                    vp.selected.get() == Some(0) && vp.focus.is_focused(window),
                    "range cross-page selection/focus lost",
                )?;
                key("shift-f7", window, cx);
            }
            34 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(8) {
                    return Ok(false);
                }
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "previous page did not select last block",
                )?;
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        None,
                        Some(true),
                        cx,
                    )
                });
            }
            35 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "range layout switch lost selected block or focus",
                )?;
                key("shift-f7", window, cx);
            }
            36 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                if vp.selected.get() != Some(0) {
                    return Ok(false);
                }
                key("shift-f7", window, cx);
            }
            37 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "range reverse cross-page focus lost",
                )?;
                println!("PASS pinned Branch Range native F7/Shift+F7 across empty pages, last block and layout switch");
                entity.update(cx, |view, cx| {
                    view.request_branch_range_page(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        0,
                        false,
                        cx,
                    );
                    view.close_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_first),
                        cx,
                    );
                    view.close_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_second),
                        cx,
                    );
                });
            }
            38 => {
                if self.waited < 8 {
                    return Ok(false);
                }
                require(
                    view.git_branch_range_tabs.is_empty()
                        && view
                            .git_compare_find
                            .keys()
                            .all(|key| !matches!(key, CompareViewportOwner::BranchRange(_, _)))
                        && view.git_compare_viewports.keys().all(|key| {
                            !matches!(key.owner, CompareViewportOwner::BranchRange(_, _))
                        }),
                    "closed range retained state or late preview",
                )?;
                fixture.verify_untouched()?;
                println!("PASS closed pinned range tabs retired preview/find/viewport state; Git unchanged");
            }
            39 => {
                window.resize(size(px(900.), px(680.)));
                entity.update(cx, |view, cx| {
                    view.open_center_git_graph(cx);
                    view.git_graph_compare_full = true;
                    view.git_graph_compare_split = true;
                    view.preview_git_graph_commit(fixture.target.clone(), cx);
                });
            }
            40 => {
                if !ready(view, 0) || page(view) != Some(0) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                if bounds.size.width < px(150.) || bounds.size.height < px(96.) {
                    if self.waited == 8 {
                        println!(
                            "compact Graph full-file waiting for usable bounds: {:?}",
                            bounds.size
                        );
                    }
                    return Ok(false);
                }
                println!(
                    "PASS compact Graph at {:?}: full split viewport {:?}",
                    window.viewport_size(),
                    bounds.size
                );
                require(
                    vp.changes.is_empty(),
                    "initial page unexpectedly has changes",
                )?;
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("f7", window, cx);
            }
            41 => {
                if page(view) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph first cross-page focus lost",
                )?;
                key("f7", window, cx);
            }
            42 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph second page selection incorrect",
                )?;
                key("f7", window, cx);
            }
            43 => {
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                if page(view) != Some(8) || vp.selected.get() != Some(1) {
                    return Ok(false);
                }
                key("f7", window, cx);
            }
            44 => {
                if page(view) != Some(19) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph final block focus lost",
                )?;
                key("f7", window, cx);
                key("shift-f7", window, cx);
            }
            45 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "Graph reverse page did not select last block",
                )?;
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_split = false;
                    cx.notify();
                });
            }
            46 => {
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "Graph layout switch lost navigation",
                )?;
                key("shift-f7", window, cx);
            }
            47 => {
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                if vp.selected.get() != Some(0) {
                    return Ok(false);
                }
                key("shift-f7", window, cx);
            }
            48 => {
                if page(view) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph first block reverse navigation lost focus",
                )?;
                key("shift-f7", window, cx);
            }
            49 => {
                require(
                    page(view) == Some(3),
                    "previous difference wrapped past beginning",
                )?;
                if self.waited < 4 {
                    return Ok(false);
                }
                println!("PASS Graph native F7/Shift+F7 whole-file navigation, exact reverse selection, layout/focus and bounded ends");
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.height >= px(96.),
                    "compact unified viewport too short",
                )?;
                key("ctrl-f", window, cx);
            }
            50 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                require(
                    bounds.size.width >= px(150.) && bounds.size.height >= px(72.),
                    &format!("compact Graph search viewport too small: {:?}", bounds.size),
                )?;
                println!("PASS compact Graph with find visible: {:?}", bounds.size);
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            51 => {
                if page(view) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "compact find lost focus",
                )?;
                key("enter", window, cx);
            }
            52 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true) {
                    return Ok(false);
                }
                key("escape", window, cx);
            }
            53 => {
                if find(view).is_some_and(|find| find.is_visible()) {
                    return Ok(false);
                }
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_full = false;
                    view.git_graph_compare_split = false;
                    cx.notify();
                });
            }
            54 => {
                let Some(vp) = viewport(view, false, false) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.height >= px(96.),
                    "compact differences viewport too short",
                )?;
                println!("PASS compact Graph Ctrl+F/Enter/Escape and differences layout");
                fixture.verify_untouched()?;
            }
            55 => {
                if !ready(view, 0) || view.git_graph_compare_full || view.git_graph_compare_split {
                    return Ok(false);
                }
                click_toolbar("graph-mode", "content", window, cx)?;
            }
            56 => {
                if !view.git_graph_compare_full || page(view) != Some(8) {
                    return Ok(false);
                }
                let Some(_) = viewport(view, true, false) else {
                    return Ok(false);
                };
                click_toolbar("graph-mode", "layout", window, cx)?;
            }
            57 => {
                if !view.git_graph_compare_split || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "next", window, cx)?;
            }
            58 => {
                if page(view) != Some(9) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "prev", window, cx)?;
            }
            59 => {
                if page(view) != Some(8) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "menu", window, cx)?;
            }
            60 => {
                // All five advanced actions are enabled on page nine.
                // Select the second (Last page) through Kit's native menu.
                key("down", window, cx);
                key("down", window, cx);
                key("enter", window, cx);
            }
            61 => {
                if page(view) != Some(23) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "next", window, cx)?;
            }
            62 => {
                if self.waited < 4 {
                    return Ok(false);
                }
                require(
                    page(view) == Some(23),
                    "disabled last-page next button changed selection",
                )?;
                click_toolbar("graph-page", "menu", window, cx)?;
            }
            63 => {
                key("down", window, cx); // First page (Last page is disabled).
                key("enter", window, cx);
            }
            64 => {
                if page(view) != Some(0) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "prev", window, cx)?;
            }
            65 => {
                if self.waited < 4 {
                    return Ok(false);
                }
                require(
                    page(view) == Some(0),
                    "disabled first-page previous button changed selection",
                )?;
                click_toolbar("graph-page", "menu", window, cx)?;
            }
            66 => {
                key("down", window, cx); // Last page, skips disabled first page.
                key("down", window, cx); // First change page.
                key("enter", window, cx);
            }
            67 => {
                if page(view) != Some(3) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "next",
                    window,
                    cx,
                )?;
            }
            68 => {
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                if vp.selected.get() != Some(0) {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "next",
                    window,
                    cx,
                )?;
            }
            69 => {
                if page(view) != Some(8) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "find",
                    window,
                    cx,
                )?;
            }
            70 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                let scope = format!("{}-find", graph_scope(view, true, true));
                let input = native_git_compare_viewport::smoke_toolbar_bounds(&scope, "input")
                    .ok_or("missing find input geometry")?;
                require(
                    input.size.width >= px(80.),
                    &format!("find input too narrow: {:?}", input.size),
                )?;
                println!("PASS compact native find input width {:?}", input.size);
                require(
                    find.input.read(cx).query() == "needle",
                    "reopened find lost its query",
                )?;
            }
            71 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if page(view) != Some(1)
                    || find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true)
                {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "case",
                    window,
                    cx,
                )?;
            }
            72 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/2".into(), true) {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "next",
                    window,
                    cx,
                )?;
            }
            73 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if page(view) != Some(8)
                    || find.search_summary(&vp, UiLocale::English) != ("2/2".into(), true)
                {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "prev",
                    window,
                    cx,
                )?;
            }
            74 => {
                if page(view) != Some(1) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "close",
                    window,
                    cx,
                )?;
            }
            75 => {
                if find(view).is_some_and(|find| find.is_visible()) {
                    return Ok(false);
                }
                // A page containing only unchanged rows intentionally has
                // no folds. Jump to the first changed block before testing.
                if page(view) == Some(1) {
                    if !view
                        .git_graph_preview_queue
                        .manual_page_pending(view.git_diff_request)
                    {
                        click_toolbar(
                            &format!("{}-nav", graph_scope(view, true, true)),
                            "next",
                            window,
                            cx,
                        )?;
                    }
                    return Ok(false);
                }
                if page(view) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(vp.has_folds(), "missing folds on changed page")?;
                let was_expanded = vp.all_expanded();
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "fold",
                    window,
                    cx,
                )?;
                self.fold_was_expanded = was_expanded;
            }
            76 => {
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.all_expanded() != self.fold_was_expanded,
                    "fold button did not toggle",
                )?;
                println!("PASS compact Graph measured native mode/page/nav/find/case/fold buttons and dropdown keyboard selection");
                let head = current_range_head(view).ok_or("missing current branch")?;
                entity.update(cx, |view, cx| {
                    assert!(view.open_branch_range_tab(
                        "refs/heads/fixture-base".into(),
                        head,
                        None,
                        cx
                    ));
                    self.range_first = view.active_branch_range_tab.unwrap();
                    assert!(view
                        .mixed_panes
                        .split_with(&WorkbenchTabIdentity::GitBranchCompare(self.range_first)));
                    view.mixed_panes.set_axis(PaneAxis::Vertical);
                    cx.notify();
                });
            }
            77 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(graph), Some(range)) = (
                    viewport(view, true, true),
                    range_viewport(view, state.owner, false, false),
                ) else {
                    return Ok(false);
                };
                let gb = graph.horizontal.viewport_bounds();
                let rb = range.horizontal.viewport_bounds();
                if self.waited < 4 {
                    return Ok(false);
                }
                println!(
                    "stacked 900x680 measured Graph={:?}, Range={:?}",
                    gb.size, rb.size
                );
                require(
                    gb.size.height >= px(72.) && rb.size.height >= px(72.),
                    &format!(
                        "stacked pane viewport starvation: Graph {:?}, Range {:?}",
                        gb.size, rb.size
                    ),
                )?;
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "content",
                    window,
                    cx,
                )?;
            }
            78 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if !state.full
                    || state.patch.full_page.map(|p| p.page) != Some(0)
                    || range_viewport(view, state.owner, true, false).is_none()
                {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "layout",
                    window,
                    cx,
                )?;
            }
            79 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if !state.split || range_viewport(view, state.owner, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("range-{}-page", self.range_first),
                    "menu",
                    window,
                    cx,
                )?;
            }
            80 => {
                key("down", window, cx);
                key("down", window, cx);
                key("enter", window, cx);
            }
            81 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                require(
                    bounds.size.height >= px(72.),
                    &format!("stacked range full split viewport {:?}", bounds.size),
                )?;
                require(page(view) == Some(3), "range page menu changed Graph")?;
                println!("PASS stacked pinned Range native mode/page popup, viewport {:?}; Graph unchanged", bounds.size);
                click_toolbar("graph-header", "switch", window, cx)?;
            }
            82 => {
                if !view.git_graph_compact_history_only {
                    return Ok(false);
                }
                let bounds = view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                require(
                    bounds.size.height >= px(48.),
                    &format!("short-pane history inaccessible: {:?}", bounds.size),
                )?;
                click_toolbar("graph-header", "switch", window, cx)?;
            }
            83 => {
                if view.git_graph_compact_history_only {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    page(view) == Some(3) && vp.horizontal.viewport_bounds().size.height >= px(72.),
                    "short-pane Graph switch lost current comparison",
                )?;
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    state.patch.full_page.map(|p| p.page) == Some(3),
                    "Graph switch changed Range",
                )?;
                println!("PASS stacked Graph native history/compare toggle preserves independent snapshots and pages");
                entity.update(cx, |view, cx| {
                    view.mixed_panes.set_axis(PaneAxis::Horizontal);
                    cx.notify();
                });
            }
            84 => {
                if !view.mixed_panes.has_secondary()
                    || view.mixed_panes.axis() != PaneAxis::Horizontal
                {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(graph), Some(range)) = (
                    viewport(view, true, true),
                    range_viewport(view, state.owner, true, true),
                ) else {
                    return Ok(false);
                };
                if self.waited < 3 {
                    return Ok(false);
                }
                let gb = graph.horizontal.viewport_bounds().size;
                let rb = range.horizontal.viewport_bounds().size;
                let gl = graph.horizontal.visible_code_width();
                let rl = range.horizontal.visible_code_width();
                require(gb.width >= px(150.) && rb.width >= px(150.) && gl >= px(32.) && rl >= px(32.)
                    && gb.height >= px(96.) && rb.height >= px(96.),
                    &format!("horizontal split too narrow: Graph {gb:?} lane {gl:?}, Range {rb:?} lane {rl:?}"))?;
                println!("PASS horizontal 900x680 split Graph {gb:?} lane {gl:?}, Range {rb:?} lane {rl:?}");
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            85 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                // No pointer click on the input: autofocus must work.
                require(
                    picker.input.read(cx).query().is_empty(),
                    "new picker query not empty",
                )?;
                key("up", window, cx);
                key("down", window, cx);
            }
            86 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.smoke_selection() != (Some(1), 2) {
                    return Ok(false);
                }
                key("down", window, cx); // bounded at last result
                require(
                    picker.smoke_selection() == (Some(1), 2),
                    "picker navigation wrapped",
                )?;
                key("enter", window, cx);
            }

            87 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                if !ready(view, 1) {
                    return Ok(false);
                }
                require(
                    view.git_diff.as_ref().is_some_and(|diff| {
                        diff.contains("small unique") && !diff.contains("dirty worktree")
                    }),
                    "filtered Graph picker chose wrong file",
                )?;
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    state.selected == 0 && state.patch.full_page.map(|p| p.page) == Some(3),
                    "Graph picker changed Range",
                )?;
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            88 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(1), 2)
                {
                    return Ok(false);
                }
                require(
                    picker.input.read(cx).query().is_empty(),
                    "reopened picker retained old query",
                )?;
                for letter in ["l", "a", "r", "g", "e"] {
                    key(letter, window, cx);
                }
            }
            89 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.input.read(cx).query() != "large"
                    || picker.smoke_selection() != (Some(0), 1)
                {
                    return Ok(false);
                }
                key("enter", window, cx);
            }

            90 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                if !ready(view, 0) || page(view) != Some(3) || window.has_active_dialog(cx) {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "picker",
                    window,
                    cx,
                )?;
            }
            91 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                for letter in ["s", "m", "a", "l", "l"] {
                    key(letter, window, cx);
                }
            }
            92 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.input.read(cx).query() != "small"
                    || picker.smoke_selection() != (Some(1), 1)
                {
                    return Ok(false);
                }
                if self.waited < 4 {
                    return Ok(false);
                }
                let bounds = native_git_compare_viewport::smoke_toolbar_bounds(
                    "committed-file-picker-viewport",
                    "list",
                )
                .ok_or("missing range picker")?;
                require(
                    bounds.size.height >= px(56.) && bounds.size.width >= px(200.),
                    "modal file list too small",
                )?;
                click(
                    gpui::point(bounds.left() + px(80.), bounds.top() + px(14.)),
                    window,
                    cx,
                );
            }

            93 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.selected != 1 {
                    return Ok(false);
                }
                require(
                    state.text.contains("small unique") && page(view) == Some(3) && ready(view, 0),
                    "Range picker affected Graph",
                )?;
                println!(
                    "PASS narrow Graph and Range filtered modal file selection and cached page"
                );
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "find",
                    window,
                    cx,
                )?;
            }
            94 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            95 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if page(view) != Some(1)
                    || find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true)
                {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let scope = CompareViewportKey {
                    owner: state.owner,
                    full: true,
                    split: true,
                }
                .scope();
                click_toolbar(&format!("{scope}-nav"), "find", window, cx)?;
            }
            96 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(find) = range_find(view, state.owner) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["u", "n", "i", "q", "u", "e"] {
                    key(letter, window, cx);
                }
            }
            97 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(rv), Some(rf), Some(gv), Some(gf)) = (
                    range_viewport(view, state.owner, true, true),
                    range_find(view, state.owner),
                    viewport(view, true, true),
                    find(view),
                ) else {
                    return Ok(false);
                };
                if rf.search_summary(&rv, UiLocale::English) != ("1/1".into(), true) {
                    return Ok(false);
                }
                require(
                    gf.is_visible()
                        && gf.search_summary(&gv, UiLocale::English) == ("1/3".into(), true)
                        && gf.input.read(cx).query() == "needle"
                        && rf.input.read(cx).query() == "unique",
                    "parallel find state leaked",
                )?;
                let gs = graph_scope(view, true, true);
                let rs = CompareViewportKey {
                    owner: state.owner,
                    full: true,
                    split: true,
                }
                .scope();
                for scope in [gs, rs] {
                    let bounds = native_git_compare_viewport::smoke_toolbar_bounds(
                        &format!("{scope}-find"),
                        "input",
                    )
                    .ok_or("missing narrow find")?;
                    require(
                        bounds.size.width >= px(80.),
                        &format!("narrow search width {:?}", bounds.size),
                    )?;
                    println!("PASS parallel find input {scope} {:?}", bounds.size);
                }
                println!("PASS simultaneous independent find controllers in horizontal split");
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            98 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                let Some(state) = picker.input.read(cx).smoke_single_state() else {
                    return Ok(false);
                };
                state.update(cx, |state, cx| {
                    gpui::EntityInputHandler::replace_and_mark_text_in_range(
                        state,
                        Some(0..0),
                        "\u{4e2d}",
                        None,
                        window,
                        cx,
                    )
                });
            }
            99 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("IME picker unexpectedly closed".into());
                };
                if !picker.input.read(cx).composing() {
                    return Ok(false);
                }
                require(
                    picker.input.read(cx).query().is_empty(),
                    "preedit leaked into committed picker query",
                )?;
                key("down", window, cx);
                key("enter", window, cx);
                require(
                    picker.smoke_selection() == (Some(0), 2),
                    "IME navigation changed file selection",
                )?;
            }
            100 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("IME Enter closed picker".into());
                };
                require(
                    ready(view, 0) && page(view) == Some(1),
                    "IME Enter selected a file",
                )?;
                let state = picker
                    .input
                    .read(cx)
                    .smoke_single_state()
                    .ok_or("missing native input")?;
                state.update(cx, |state, cx| {
                    gpui::EntityInputHandler::replace_and_mark_text_in_range(
                        state, None, "", None, window, cx,
                    )
                });
            }
            101 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("IME cancel closed picker".into());
                };
                if picker.input.read(cx).composing() {
                    return Ok(false);
                }
                key("ctrl-a", window, cx);
                key("backspace", window, cx);
                for letter in ["m", "i", "s", "s", "i", "n", "g"] {
                    key(letter, window, cx);
                }
            }
            102 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("empty search closed picker".into());
                };
                if picker.input.read(cx).query() != "missing"
                    || picker.smoke_selection() != (None, 0)
                {
                    return Ok(false);
                }
                key("down", window, cx);
                key("enter", window, cx);
                require(
                    picker.smoke_selection() == (None, 0),
                    "empty search manufactured a selection",
                )?;
            }
            103 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("no-match Enter closed picker".into());
                };
                require(
                    picker.smoke_selection() == (None, 0)
                        && ready(view, 0)
                        && page(view) == Some(1),
                    "no-match Enter changed Graph",
                )?;
                key("escape", window, cx);
            }
            104 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                if view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    ready(view, 0) && page(view) == Some(1) && state.selected == 1,
                    "picker cancellation changed file or page",
                )?;
                require(
                    find(view).is_some_and(|find| {
                        find.is_visible() && find.input.read(cx).query() == "needle"
                    }) && range_find(view, state.owner).is_some_and(|find| {
                        find.is_visible() && find.input.read(cx).query() == "unique"
                    }),
                    "picker cancellation changed independent find queries",
                )?;
                println!("PASS native committed picker autofocus, bounded Up/Down, Enter, filtered click, IME preedit and empty-result Escape");
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            105 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                self.stale_picker = Some(picker.clone());
                for letter in ["s", "m", "a", "l", "l"] {
                    key(letter, window, cx);
                }
            }
            106 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("picker closed before resize".into());
                };
                if picker.input.read(cx).query() != "small"
                    || picker.smoke_selection() != (Some(1), 1)
                {
                    return Ok(false);
                }
                window.resize(size(px(1400.), px(900.)));
            }
            107 => {
                if window.viewport_size().width < px(1300.) || self.waited < 3 {
                    return Ok(false);
                }
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("resize closed picker".into());
                };
                require(
                    picker.input.read(cx).focus_handle(cx).is_focused(window)
                        && picker.smoke_selection() == (Some(1), 1)
                        && picker.input.read(cx).query() == "small",
                    "resize lost picker focus or filter",
                )?;
                require(
                    ready(view, 0) && page(view) == Some(1),
                    "resize changed Graph page",
                )?;
                let bounds = native_compared_file_ui::smoke_picker_original_bounds(1)
                    .ok_or("missing original button bounds")?;
                require(
                    bounds.size.width >= px(16.)
                        && bounds.size.height >= px(16.)
                        && bounds.right() <= window.viewport_size().width
                        && bounds.bottom() <= window.viewport_size().height,
                    "original button out of window",
                )?;
                click(
                    gpui::point(
                        bounds.left() + bounds.size.width / 2.,
                        bounds.top() + bounds.size.height / 2.,
                    ),
                    window,
                    cx,
                );
            }
            108 => {
                if !view.git_original_active || view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                let Some(original) = view.git_original_tabs.active() else {
                    return Ok(false);
                };
                let Some(bounds) = native_git_compare_viewport::smoke_toolbar_bounds(
                    "git-original-readonly-view",
                    "content",
                ) else {
                    return Ok(false);
                };
                require(
                    bounds.size.width >= px(150.) && bounds.size.height >= px(96.),
                    "original tab not rendered",
                )?;
                let repo = git2::Repository::open(&fixture.root).map_err(|e| e.to_string())?;
                let tree = repo
                    .find_commit(git2::Oid::from_str(&fixture.base).map_err(|e| e.to_string())?)
                    .and_then(|c| c.tree())
                    .map_err(|e| e.to_string())?;
                let expected = tree
                    .get_path(Path::new("b-small.txt"))
                    .map_err(|e| e.to_string())?
                    .id()
                    .to_string();
                require(
                    original.snapshot.relative == Path::new("b-small.txt")
                        && original.snapshot.content == "old small\n"
                        && original.snapshot.blob_oid == expected,
                    "Graph original differs from immutable source blob",
                )?;
                require(
                    ready(view, 0) && page(view) == Some(1),
                    "original action also selected diff row",
                )?;
                let instance = original.instance;
                println!("PASS actual Graph original button and visible read-only source blob, resize retained picker focus");
                entity.update(cx, |view, cx| view.close_git_original_tab(instance, cx));
                window.resize(size(px(900.), px(680.)));
            }
            109 => {
                if view.git_original_active
                    || window.viewport_size().width > px(910.)
                    || self.waited < 5
                {
                    return Ok(false);
                }
                require(
                    ready(view, 0)
                        && page(view) == Some(1)
                        && find(view).is_some_and(|f| {
                            f.is_visible() && f.input.read(cx).query() == "needle"
                        }),
                    "closing original lost Graph state",
                )?;
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "picker",
                    window,
                    cx,
                )?;
            }
            110 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(1), 2)
                {
                    return Ok(false);
                }
                let old = self.stale_picker.clone().ok_or("missing retired picker")?;
                let request = view.git_original_request;
                entity.update(cx, |view, cx| {
                    view.choose_committed_picker_file(
                        &old,
                        "small",
                        1,
                        native_compared_file_ui::ComparedFileAction::Preview,
                        window,
                        cx,
                    );
                    view.choose_committed_picker_file(
                        &old,
                        "small",
                        1,
                        native_compared_file_ui::ComparedFileAction::Original,
                        window,
                        cx,
                    );
                });
                let view = entity.read(cx);
                require(
                    view.git_committed_file_picker
                        .as_ref()
                        .is_some_and(|active| std::rc::Rc::ptr_eq(active, &picker))
                        && view.git_original_request == request
                        && ready(view, 0)
                        && page(view) == Some(1),
                    "retired picker action affected a new modal",
                )?;
                for letter in ["s", "m", "a", "l", "l"] {
                    key(letter, window, cx);
                }
            }
            111 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.input.read(cx).query() != "small"
                    || picker.smoke_selection() != (Some(1), 1)
                    || self.waited < 4
                {
                    return Ok(false);
                }
                let bounds = native_compared_file_ui::smoke_picker_original_bounds(1)
                    .ok_or("missing Range original button")?;
                click(
                    gpui::point(
                        bounds.left() + bounds.size.width / 2.,
                        bounds.top() + bounds.size.height / 2.,
                    ),
                    window,
                    cx,
                );
            }
            112 => {
                if !view.git_original_active || view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                let Some(original) = view.git_original_tabs.active() else {
                    return Ok(false);
                };
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    original.snapshot.relative == Path::new("b-small.txt")
                        && original.snapshot.content == "old small\n"
                        && original
                            .snapshot
                            .revision_label
                            .as_deref()
                            .is_some_and(|s| s.starts_with("MERGE BASE")),
                    "Range original is not merge-base blob",
                )?;
                require(
                    state.selected == 1 && ready(view, 0) && page(view) == Some(1),
                    "Range original changed diff selection",
                )?;
                require(view.mixed_panes.has_secondary(), "original closed split")?;
                let instance = original.instance;
                println!(
                    "PASS Range original source blob and retired Graph picker callback rejection"
                );
                entity.update(cx, |view, cx| view.close_git_original_tab(instance, cx));
            }
            113 => {
                if view.git_original_active || self.waited < 4 {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    ready(view, 0)
                        && page(view) == Some(1)
                        && range_find(view, state.owner).is_some_and(|f| {
                            f.is_visible() && f.input.read(cx).query() == "unique"
                        }),
                    "closing original lost comparison state",
                )?;
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "picker",
                    window,
                    cx,
                )?;
            }
            114 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(1), 2)
                {
                    return Ok(false);
                }
                let request = view.git_original_request;
                entity.update(cx, |view, cx| {
                    view.close_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_first),
                        cx,
                    );
                    view.choose_committed_picker_file(
                        &picker,
                        "",
                        1,
                        native_compared_file_ui::ComparedFileAction::Original,
                        window,
                        cx,
                    );
                    view.choose_committed_picker_file(
                        &picker,
                        "",
                        1,
                        native_compared_file_ui::ComparedFileAction::Preview,
                        window,
                        cx,
                    );
                });
                let view = entity.read(cx);
                require(
                    view.git_original_request == request
                        && range_state(view, self.range_first).is_none()
                        && ready(view, 0)
                        && page(view) == Some(1),
                    "stale snapshot action escaped validation",
                )?;
            }
            115 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("invalid picker was lost before dismissal".into());
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                key("enter", window, cx);
                key("escape", window, cx);
            }
            116 => {
                if view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                require(
                    ready(view, 0) && page(view) == Some(1) && !view.git_original_active,
                    "invalidated picker affected surviving Graph",
                )?;
                println!(
                    "PASS source invalidation, stale actions and Escape; monitor scale factor {}",
                    window.scale_factor()
                );
                entity.update(cx, |view, cx| {
                    view.unsplit_mixed_panes(cx);
                    cx.notify();
                });
            }
            117 => {
                if view.mixed_panes.has_secondary() {
                    return Ok(false);
                }
                fixture.verify_untouched()?;
            }
            _ => return Err("invalid smoke step".into()),
        }
        Ok(true)
    }
}
