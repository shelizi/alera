//! Opt-in smoke test of the actual GPUI Kit adapters, with no test-support
//! dependency, Host, OS mouse/keyboard injection, clipboard or real accounts.
//! Run: cargo run --offline --features kit-interaction-smoke --example kit_component_smoke
//! The native window is intentionally hidden; this is not OS IME or FPS QA.
#![allow(dead_code, unused_imports)]
extern crate gpui_kit as gpui;
#[path = "../src/native_compared_file_ui.rs"]
mod native_compared_file_ui;
#[path = "../src/native_branch_picker_ui.rs"]
mod native_branch_picker_ui;
#[path = "../src/dashboard_lane_ui.rs"]
mod dashboard_lane_ui;
#[path = "../src/native_components.rs"]
mod native_components;
#[path = "../src/native_file_icons.rs"]
mod native_file_icons;
#[path = "../src/native_ui_icons.rs"]
mod native_ui_icons;
#[path = "../src/native_ui_theme.rs"]
mod native_ui_theme;
#[path = "../src/native_ui_language.rs"]
mod native_ui_language;
#[path = "../src/quick_open_ui.rs"]
mod quick_open_ui;
#[path = "../src/win_ime.rs"]
mod win_ime;

use alera_gpui_desktop::visual_tokens::{
    clamp_projects_sidebar_width, SIDEBAR_RESIZE_HANDLE_WIDTH,
};
use alera_gpui_desktop::{
    workbench_panes::{PaneSlot, WorkbenchPaneLayout},
    workbench_tabs::WorkbenchTabIdentity,
};
use alera_gpui_desktop::{
    git_inspect::{GitChangeArea, GitChangeRow},
    git_sidebar_layout::{layout_git_sidebar, section_actions, GitSidebarEntry, GitSidebarOptions, GitSidebarViewMode},
};
use alera_gpui_desktop::{
    workspace_sidebar_order::{append_sidebar_virtual_group, visible_worktree_rows, SidebarAgentLayout, SidebarVirtualKind, SidebarVirtualRow, SidebarWorktreeRow},
    worktree_manager::WorktreeEntry,
};
use alera_gpui_desktop::{
    project_search::ContentMatch,
    worktree_content_search::{reference_starts_file, WorktreeContentMatch, CONTENT_RESULT_ROW_HEIGHT, REFERENCE_HEADER_HEIGHT, REFERENCE_RESULT_ROW_HEIGHT},
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui::EntityInputHandler;
use gpui::{
    div, point, prelude::*, px, size, App, Bounds, Context, Entity, Focusable, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render,
    Window, WindowBounds, WindowOptions,
};
use gpui_kit::component::{
    list::ListItem,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
    popover::Popover,
    resizable::{resize_handle, HandleEdge},
    WindowExt, Sizable as _,
};
use quick_open_ui::QuickOpenInput;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct FixtureDrag(u32);

#[derive(Clone)]
struct PaneDrag {
    identity: WorkbenchTabIdentity,
    generation: u64,
}

fn fixture_tabs() -> [WorkbenchTabIdentity; 3] {
    [
        WorkbenchTabIdentity::Editor {
            editor_epoch: 1,
            instance: 11,
        },
        WorkbenchTabIdentity::GitFileCompare(12),
        WorkbenchTabIdentity::GitHistory,
    ]
}

fn fixture_panes() -> WorkbenchPaneLayout {
    let ids = fixture_tabs();
    let mut panes = WorkbenchPaneLayout::new();
    panes.reconcile(&ids);
    panes.move_to(&ids[2], PaneSlot::Secondary);
    panes.activate(&ids[0]);
    panes
}

struct DragPreview;

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("Fixture")
    }
}

struct GitVirtualFixture {
    changes: Vec<GitChangeRow>,
    options: GitSidebarOptions,
    clicked: Option<GitSidebarEntry>,
    bulk_count: usize,
}

impl GitVirtualFixture {
    fn new() -> Self {
        let changes = [GitChangeArea::Staged, GitChangeArea::Changes]
            .into_iter()
            .flat_map(|area| (0..1024).map(move |index| GitChangeRow {
                relative: format!("src/file-{index:05}.rs").into(),
                label: "M",
                area,
                previous: None,
                submodule: None,
            }))
            .collect();
        Self {
            changes,
            options: GitSidebarOptions { view: GitSidebarViewMode::Tree, ..Default::default() },
            clicked: None,
            bulk_count: 0,
        }
    }
}

struct SidebarVirtualFixture {
    groups: usize,
    collapsed: std::collections::HashSet<usize>,
    rows: Vec<SidebarVirtualRow>,
    clicked: Option<SidebarVirtualKind>,
}

impl SidebarVirtualFixture {
    fn new() -> Self {
        let mut fixture = Self { groups: 60, collapsed: Default::default(), rows: Vec::new(), clicked: None };
        fixture.rebuild();
        fixture
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        for group in 0..self.groups {
            let workspaces: Vec<_> = (0..12).map(|index| SidebarWorktreeRow {
                entry: WorktreeEntry {
                    path: format!("project-{group}/workspace-{index}").into(),
                    branch: Some(format!("branch-{index}")),
                    detached: false, locked: false, prunable: false, is_primary: index == 0,
                },
                depth: usize::from(index == 1),
                section_header: if index == 0 { Some("Pinned".into()) } else if index == 6 { Some("Others".into()) } else { None },
            }).collect();
            let visible: Vec<_> = visible_worktree_rows(workspaces, &Default::default()).collect();
            append_sidebar_virtual_group(&mut self.rows, group, self.collapsed.contains(&group), false, &visible, &[], |_| SidebarAgentLayout {
                summaries: vec![false, true, false], icons_per_line: None, detailed_rows: true,
            });
        }
    }
}

struct SearchVirtualFixture {
    hits: std::sync::Arc<Vec<WorktreeContentMatch>>,
    references: bool,
    clicked: Option<WorktreeContentMatch>,
}

impl SearchVirtualFixture {
    fn new() -> Self {
        Self {
            hits: std::sync::Arc::new((0..1000).map(|i| WorktreeContentMatch {
                root: format!("worktree-{}", i / 100).into(),
                branch: None,
                hit: ContentMatch {
                    path: format!("src/file-{:02}.rs", (i / 10) % 10).into(),
                    line: i % 10 + 1,
                    column: 4,
                    snippet: "needle · text result".into(),
                    snippet_match: 0..6,
                },
            }).collect()),
            references: false,
            clicked: None,
        }
    }
}

struct HistoryMeasuredFixture {
    count: usize,
    revision: u64,
    list: gpui::ListState,
    requested: Rc<RefCell<Vec<usize>>>,
    located: bool,
    width: f32,
    active: Option<(u64, usize)>,
    initial_height: f32,
}

impl HistoryMeasuredFixture {
    fn new() -> Self {
        Self {
            count: 30, revision: 1,
            list: gpui::ListState::new(30, gpui::ListAlignment::Top, px(48.)),
            requested: Rc::new(RefCell::new(Vec::new())),
            located: false, width: 400., active: None, initial_height: 0.,
        }
    }
}

struct TranscriptMeasuredFixture {
    count: usize,
    origin: i64,
    list: gpui::ListState,
    requested: Rc<RefCell<Vec<i64>>>,
    active: bool,
}

impl TranscriptMeasuredFixture {
    fn new() -> Self {
        Self { count: 300, origin: 0,
            list: gpui::ListState::new(300, gpui::ListAlignment::Top, px(64.)),
            requested: Rc::new(RefCell::new(Vec::new())), active: true }
    }
}

struct DashboardMeasuredFixture {
    lanes: [dashboard_lane_ui::MeasuredLane<u32, String>; 6],
    requested: Rc<RefCell<Vec<(usize, u32)>>>,
    collapsed: [bool; 6],
    clicked: Option<u32>,
    anchor: u32,
    old_height: gpui::Pixels,
}

impl DashboardMeasuredFixture {
    fn new() -> Self {
        let mut lanes: [dashboard_lane_ui::MeasuredLane<u32, String>; 6] = std::array::from_fn(|_| dashboard_lane_ui::MeasuredLane::new());
        for (rank, lane) in lanes.iter_mut().enumerate() {
            lane.reconcile((0..128u32).filter(|key| *key as usize % 6 == rank)
                .map(|key| dashboard_lane_ui::LaneRow {
                    key,
                    layout: format!("Progress {key}").repeat(2 + key as usize % 3),
                }).collect(), true);
        }
        Self { lanes, requested: Rc::new(RefCell::new(Vec::new())),
            collapsed: [false; 6], clicked: None, anchor: 0, old_height: px(0.) }
    }
}

struct BranchPickerFixture {
    viewport: Rc<native_branch_picker_ui::BranchPickerViewport>,
    rows: Rc<Vec<native_branch_picker_ui::BranchPickerRow>>,
    selected: Rc<RefCell<Option<(String, bool)>>>,
    favorites: Rc<RefCell<std::collections::HashSet<String>>>,
}

impl BranchPickerFixture {
    fn new() -> Self {
        use native_branch_picker_ui::BranchPickerRow;
        let mut rows = (0..340).map(|index| BranchPickerRow {
            name: format!("topic-{index:02}"),
            remote: false,
            label: format!("Local topic-{index:02}"),
        }).collect::<Vec<_>>();
        rows.push(BranchPickerRow { name: "origin/shared".into(), remote: false, label: "Local origin/shared".into() });
        rows.push(BranchPickerRow { name: "origin/shared".into(), remote: true, label: "Remote origin/shared".into() });
        Self {
            viewport: Rc::new(native_branch_picker_ui::BranchPickerViewport::new()),
            rows: Rc::new(rows),
            selected: Rc::new(RefCell::new(None)),
            favorites: Rc::new(RefCell::new(std::collections::HashSet::new())),
        }
    }
}

struct ComparedFilesFixture {
    snapshot: std::sync::Arc<alera_gpui_desktop::git_branch_compare::BranchFileComparison>,
    center_scroll: gpui::UniformListScrollHandle,
    sidebar_scroll: gpui::UniformListScrollHandle,
    requested: Rc<RefCell<Vec<(bool, usize)>>>,
    actions: Vec<(bool, usize, native_compared_file_ui::ComparedFileAction)>,
}

impl ComparedFilesFixture {
    fn new() -> Self {
        use alera_gpui_desktop::git_branch_compare::{BranchFileComparison, ComparedFile, CompareDirection, ComparisonBasis};
        let files = (0..128).map(|index| {
            let path = std::path::PathBuf::from(format!("src/module-{index:03}.rs"));
            ComparedFile { old_path: Some(path.clone()), new_path: Some(path), status: "M" }
        }).collect();
        Self {
            snapshot: std::sync::Arc::new(BranchFileComparison {
                current_branch: "main".into(), selected_branch: "topic".into(),
                direction: CompareDirection::CurrentToSelected, basis: ComparisonBasis::BranchTips,
                merge_base_oid: "base".into(), source_oid: "source".into(), target_oid: "target".into(),
                source_branch: "main".into(), target_branch: "topic".into(), ahead: 1, behind: 2, files,
            }),
            center_scroll: gpui::UniformListScrollHandle::new(),
            sidebar_scroll: gpui::UniformListScrollHandle::new(),
            requested: Rc::new(RefCell::new(Vec::new())),
            actions: Vec::new(),
        }
    }
}

struct Harness {
    row_clicks: usize,
    child_clicks: usize,
    disabled_clicks: usize,
    drag_clicks: usize,
    dropped: Vec<u32>,
    popup_open: bool,
    popup_changes: Vec<bool>,
    dialog_confirmed: Rc<Cell<usize>>,
    dialog_cancelled: Rc<Cell<usize>>,
    dialog_closed: Rc<Cell<usize>>,
    resize_width: f32,
    resize_start: Option<(f32, f32)>,
    resize_finishes: usize,
    panes: WorkbenchPaneLayout,
    pane_generation: u64,
    pane_drops: usize,
    rejected_drops: usize,
    menu_openings: usize,
    menu_actions: Vec<WorkbenchTabIdentity>,
    menu_disabled_actions: usize,
    bench: Option<(usize, bool, bool)>,
    bench_renders: usize,
    bench_times: Vec<(usize, bool, bool, f64)>,
    virtual_list: bool,
    git_virtual: Option<GitVirtualFixture>,
    project_virtual: Option<SidebarVirtualFixture>,
    search_virtual: Option<SearchVirtualFixture>,
    history_measured: Option<HistoryMeasuredFixture>,
    transcript_measured: Option<TranscriptMeasuredFixture>,
    dashboard_measured: Option<DashboardMeasuredFixture>,
    branch_picker: Option<BranchPickerFixture>,
    compared_files: Option<ComparedFilesFixture>,
    graph_ref_menu_fixture: bool,
    graph_ref_menu_openings: Vec<&'static str>,
    graph_ref_menu_actions: Vec<&'static str>,
    project_virtual_scroll: gpui_kit::base::VirtualListScrollHandle,
    virtual_count: usize,
    virtual_row_height: f32,
    virtual_scroll: gpui::UniformListScrollHandle,
    virtual_ranges: Rc<RefCell<Vec<std::ops::Range<usize>>>>,
    virtual_clicked: Option<usize>,
    query: Entity<QuickOpenInput>,
    prompt: Entity<QuickOpenInput>,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.graph_ref_menu_fixture {
            let ref_owner = cx.entity().downgrade();
            let commit_owner = ref_owner.clone();
            let overflow_owner = ref_owner.clone();
            return div().w_full().h_full().p_2().child(
                div().id("fixture-graph-commit").w(px(420.)).h(px(32.)).flex().items_center().gap_2().px_2()
                    .child(div().id("fixture-graph-ref").w(px(110.)).h(px(28.)).flex().items_center()
                        .child("v1.0.0")
                        .context_menu(move |menu, _, cx| {
                            let _ = ref_owner.update(cx, |view, _| view.graph_ref_menu_openings.push("tag"));
                            let owner = ref_owner.clone();
                            menu.item(PopupMenuItem::new("Tag action").on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |view, _| view.graph_ref_menu_actions.push("tag"));
                            }))
                        }))
                    .child(Button::new("fixture-ref-overflow").small().ghost().label("+81").w(px(58.))
                        .dropdown_menu(move |menu, window, cx| {
                            let _ = overflow_owner.update(cx, |view, _| view.graph_ref_menu_openings.push("overflow"));
                            let owner = overflow_owner.clone();
                            menu.submenu("Refs 81–81", window, cx, move |menu, _, _| {
                                let owner = owner.clone();
                                menu.item(PopupMenuItem::new("Inspect final ref").on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |view, _| view.graph_ref_menu_actions.push("overflow-last"));
                                }))
                            })
                        }))
                    .child(div().flex_1().child("Commit subject"))
                    .on_click(cx.listener(|view,_,_,_| view.graph_ref_menu_actions.push("commit-click")))
                    .context_menu(move |menu, _, cx| {
                        let _ = commit_owner.update(cx, |view, _| view.graph_ref_menu_openings.push("commit"));
                        let owner = commit_owner.clone();
                        menu.item(PopupMenuItem::new("Commit action").on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |view, _| view.graph_ref_menu_actions.push("commit"));
                        }))
                    })
            ).into_any_element();
        }
        if let Some(fixture) = &self.compared_files {
            let mut board = div().flex().gap_3().p_2().h(px(256.)).w_full();
            for center in [true, false] {
                let snapshot = fixture.snapshot.clone();
                let requested = fixture.requested.clone();
                let scroll = if center { &fixture.center_scroll } else { &fixture.sidebar_scroll };
                let count = snapshot.files.len();
                board = board.child(div().w(px(360.)).h_full().flex_shrink_0().child(
                    gpui::uniform_list(if center { "fixture-center-compare" } else { "fixture-sidebar-compare" }, count,
                        cx.processor(move |view: &mut Harness, range: std::ops::Range<usize>, _, cx| {
                            if !native_compared_file_ui::matches_comparison_snapshot(
                                view.compared_files.as_ref().map(|fixture| &fixture.snapshot), &snapshot,
                            ) {
                                return Vec::new();
                            }
                            range.map(|index| {
                                requested.borrow_mut().push((center, index));
                                let expected = snapshot.clone();
                                let owner = cx.entity().downgrade();
                                native_compared_file_ui::compared_file_row(Default::default(), index, &snapshot.files[index], false, center, true,
                                    move |action, _, cx| {
                                        let _ = owner.update(cx, |view, cx| {
                                            if let Some(fixture) = view.compared_files.as_mut() {
                                                if native_compared_file_ui::matches_comparison_snapshot(Some(&fixture.snapshot), &expected) {
                                                    fixture.actions.push((center, index, action));
                                                    cx.notify();
                                                }
                                            }
                                        });
                                    })
                            }).collect::<Vec<_>>()
                        })
                    ).track_scroll(scroll).size_full()
                ));
            }
            return board.into_any_element();
        }
        if let Some(fixture) = &self.dashboard_measured {
            let mut board = div().flex().gap_1().p_2().h(px(280.)).w_full();
            for (rank, lane) in fixture.lanes.iter().enumerate() {
                let rows = lane.rows.clone();
                let requested = fixture.requested.clone();
                let mut column = div().id(("fixture-dashboard-lane", rank))
                    .w(px(154.)).h_full().flex_shrink_0().flex().flex_col()
                    .child(div().h(px(22.)).text_xs().child(format!("State {rank} · {}", rows.len())));
                if !fixture.collapsed[rank] && !rows.is_empty() {
                    column = column.child(gpui::list(lane.list.clone(),
                        cx.processor(move |_: &mut Harness, index: usize, _, cx| {
                            let row = &rows[index];
                            let key = row.key;
                            let snapshot = rows.clone();
                            requested.borrow_mut().push((rank, key));
                            div().id(format!("fixture-agent:{key}")).w_full().min_w_0().pb_2()
                                .child(div().w_full().min_w_0().flex().flex_col().gap_1().p_1()
                                    .child(native_components::compact_action("fixture-agent-select", format!("Agent {key}"), true)
                                        .w_full().on_click(cx.listener(move |this, _, _, cx| {
                                            let fixture = this.dashboard_measured.as_mut().unwrap();
                                            if Rc::ptr_eq(&fixture.lanes[rank].rows, &snapshot)
                                                && fixture.lanes[rank].rows.get(index).is_some_and(|row| row.key == key)
                                            {
                                                fixture.clicked = Some(key);
                                                cx.notify();
                                            }
                                        })))
                                    .child(div().w_full().min_w_0().text_sm().child(row.layout.clone())))
                                .into_any_element()
                        })
                    ).flex_1().min_h_0().w_full());
                }
                board = board.child(column);
            }
            return board.into_any_element();
        }
        if let Some(fixture) = &self.history_measured {
            let list = fixture.list.clone();
            let width = fixture.width;
            let requested = fixture.requested.clone();
            let revision = fixture.revision;
            let located = fixture.located;
            return div().relative().size_full().child(
                div().absolute().left(px(20.)).top(px(20.)).w(px(width)).h(px(240.))
                    .child(gpui::list(list, cx.processor(move |_: &mut Harness, index: usize, _, cx| {
                        requested.borrow_mut().push(index);
                        let report = "Worktree preview and progress details ".repeat(1 + index % 4);
                        div().id(("measured-history-card", index)).w_full().min_w_0().pb_2()
                            .child(div().w_full().min_w_0().flex().flex_col().gap_1().p_2()
                                .child(div().text_sm().child(format!("History result {index}")))
                                .child(div().text_xs().whitespace_normal().child(report))
                                .when(located && index == 0, |card| card.child(div().h(px(28.)).child("Open verified Tab")))
                                .child(native_components::compact_action(("fixture-history-resume", index), "Resume Session", true)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let fixture = this.history_measured.as_mut().unwrap();
                                        if fixture.revision != revision || index >= fixture.count || window.has_active_dialog(cx) {
                                            return;
                                        }
                                        fixture.active = Some((revision, index));
                                        let owner = cx.entity().downgrade();
                                        let input = this.query.clone();
                                        input.update(cx, |input, cx| input.clear(cx));
                                        let first_focus = Cell::new(true);
                                        window.open_dialog(cx, move |dialog, window, cx| {
                                            if first_focus.replace(false) {
                                                window.focus(&input.read(cx).focus_handle(cx), cx);
                                            }
                                            let owner = owner.clone();
                                            dialog.title("Fixture exact Resume").w(px(420.)).centered()
                                                .on_ok(|_, _, _| false)
                                                .on_cancel(move |_, _, cx| {
                                                    let _ = owner.update(cx, |view, cx| {
                                                        let fixture = view.history_measured.as_mut().unwrap();
                                                        if fixture.active == Some((revision, index)) {
                                                            fixture.active = None;
                                                        }
                                                        cx.notify();
                                                    });
                                                    true
                                                })
                                                .child(div().text_sm().child(format!("Selected source {index}")))
                                                .child(input.clone())
                                        });
                                        cx.notify();
                                    }))))
                            .into_any_element()
                    })).size_full()),
            ).into_any_element();
        }
        if let Some(fixture) = &self.search_virtual {
            let hits = fixture.hits.clone();
            let ranges = self.virtual_ranges.clone();
            let references = fixture.references;
            let count = hits.len();
            let sizes = Rc::new((0..count).map(|i| size(px(0.), px(REFERENCE_RESULT_ROW_HEIGHT
                + if reference_starts_file(&hits, i) { REFERENCE_HEADER_HEIGHT } else { 0. }))).collect::<Vec<_>>());
            let render_range = move |_: &mut Harness, range: std::ops::Range<usize>, _: &mut Window, cx: &mut Context<Harness>| {
                ranges.borrow_mut().push(range.clone());
                range.map(|index| {
                    let hit = hits[index].clone();
                    let snapshot = hits.clone();
                    let row_height = if references { REFERENCE_RESULT_ROW_HEIGHT } else { CONTENT_RESULT_ROW_HEIGHT };
                    let header = references && reference_starts_file(&hits, index);
                    div().w_full().min_w_0().flex().flex_col()
                        .h(px(row_height + if header { REFERENCE_HEADER_HEIGHT } else { 0. }))
                        .when(header, |row| row.child(div().h(px(REFERENCE_HEADER_HEIGHT)).child(hit.hit.path.display().to_string())))
                        .child(ListItem::new(("fixture-search-hit", index)).w_full().h(px(row_height)).py_0()
                            .child(div().flex().flex_col().min_w_0()
                                .child(div().truncate().child(format!("{}:{}", hit.hit.path.display(), hit.hit.line)))
                                .child(div().text_xs().truncate().child(hit.hit.snippet.clone()))
                                .when(!references, |row| row.child(div().text_xs().truncate().child(hit.root.display().to_string()))))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let fixture = this.search_virtual.as_mut().unwrap();
                                if std::sync::Arc::ptr_eq(&fixture.hits, &snapshot) {
                                    fixture.clicked = Some(hit.clone());
                                    cx.notify();
                                }
                            })))
                }).collect::<Vec<_>>()
            };
            let list = if references {
                gpui_kit::base::v_virtual_list(cx.entity(), "fixture-references-virtual", sizes, render_range)
                    .track_scroll(&self.project_virtual_scroll).size_full().into_any_element()
            } else {
                gpui::uniform_list("fixture-content-virtual", count, cx.processor(render_range))
                    .track_scroll(&self.virtual_scroll).size_full().into_any_element()
            };
            return div().relative().size_full().child(
                div().absolute().left(px(20.)).top(px(20.)).w(px(400.)).h(px(240.)).child(list)
            ).into_any_element();
        }
        if let Some(fixture) = &self.project_virtual {
            let rows = fixture.rows.clone();
            let sizes = Rc::new(rows.iter().map(|row| size(px(0.), px(row.height as f32))).collect::<Vec<_>>());
            let ranges = self.virtual_ranges.clone();
            return div().relative().size_full().child(
                div().absolute().left(px(20.)).top(px(20.)).w(px(400.)).h(px(240.))
                    .child(gpui_kit::base::v_virtual_list(
                        cx.entity(), "fixture-project-virtual", sizes,
                        move |_, range, _, cx| {
                            ranges.borrow_mut().push(range.clone());
                            range.map(|index| {
                                let row = rows[index];
                                ListItem::new(("fixture-project-row", index))
                                    .w_full().h(px(row.height as f32)).py_0().px_2()
                                    .child(div().flex().flex_col().min_w_0()
                                        .child(div().truncate().child(format!("{:?}", row.kind)))
                                        .when(row.height == 44, |column| column.child(div().text_xs().truncate().child("Agent progress summary"))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let fixture = this.project_virtual.as_mut().unwrap();
                                        fixture.clicked = Some(row.kind);
                                        if let SidebarVirtualKind::Project { group } = row.kind {
                                            if !fixture.collapsed.insert(group) {
                                                fixture.collapsed.remove(&group);
                                            }
                                            fixture.rebuild();
                                        }
                                        cx.notify();
                                    }))
                            }).collect::<Vec<_>>()
                        },
                    ).track_scroll(&self.project_virtual_scroll).size_full()),
            ).into_any_element();
        }
        if let Some(fixture) = &self.git_virtual {
            let entries = layout_git_sidebar(&fixture.changes, &fixture.options).entries;
            let count = entries.len();
            let changes = fixture.changes.clone();
            let ranges = self.virtual_ranges.clone();
            return div().relative().size_full().child(
                div().absolute().left(px(20.)).top(px(20.)).w(px(400.)).h(px(240.))
                    .child(gpui::uniform_list(
                        "fixture-git-virtual",
                        count,
                        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                            ranges.borrow_mut().push(range.clone());
                            range.map(|index| {
                                let entry = entries[index].clone();
                                let label = match &entry {
                                    GitSidebarEntry::Section { key, .. } => format!("{key:?}"),
                                    GitSidebarEntry::Folder { key, .. } => key.1.display().to_string(),
                                    GitSidebarEntry::File { change, .. } => format!("{:?} {}", change.area, change.relative.display()),
                                    _ => String::new(),
                                };
                                let stage_count = match &entry {
                                    GitSidebarEntry::Section { key, .. } => section_actions(&changes, *key).stage.len(),
                                    _ => 0,
                                };
                                ListItem::new(("fixture-git-row", index))
                                    .w_full().h(px(28.)).py_0().px_2()
                                    .child(div().w_full().flex().items_center()
                                        .child(div().flex_1().min_w_0().truncate().child(label))
                                        .when(stage_count > 0, |row| row.child(
                                            Button::new(("fixture-stage-all", index)).label("Stage").w(px(72.)).h(px(24.))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.git_virtual.as_mut().unwrap().bulk_count = stage_count;
                                                    cx.notify();
                                                }))
                                        )))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let fixture = this.git_virtual.as_mut().unwrap();
                                        fixture.clicked = Some(entry.clone());
                                        if let GitSidebarEntry::Section { key, .. } = &entry {
                                            if !fixture.options.collapsed_sections.insert(*key) {
                                                fixture.options.collapsed_sections.remove(key);
                                            }
                                        }
                                        cx.notify();
                                    }))
                            }).collect::<Vec<_>>()
                        }),
                    ).track_scroll(&self.virtual_scroll).size_full()),
            ).into_any_element();
        }
        if self.virtual_list {
            let ranges = self.virtual_ranges.clone();
            let count = self.virtual_count;
            let row_height = self.virtual_row_height;
            return div()
                .relative()
                .size_full()
                .child(
                    div()
                        .absolute()
                        .left(px(20.))
                        .top(px(20.))
                        .w(px(400.))
                        .h(px(240.))
                        .child(
                            gpui::uniform_list(
                                ("fixture-virtual-list", count),
                                count,
                                cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                                    ranges.borrow_mut().push(range.clone());
                                    range
                                        .map(|index| {
                                            ListItem::new(("fixture-virtual-row", index))
                                                .w_full()
                                                .h(px(row_height))
                                                .py_0()
                                                .px_2()
                                                .child(format!("file-{index:05}.rs"))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.virtual_clicked = Some(index);
                                                    cx.notify();
                                                }))
                                        })
                                        .collect::<Vec<_>>()
                                }),
                            )
                            .track_scroll(&self.virtual_scroll)
                            .size_full(),
                        ),
                )
                .into_any_element();
        }
        if let Some((total, kit, bounded)) = self.bench {
            self.bench_renders += 1;
            // Fixed-height rows; only benchmark layout/prepaint/paint CPU work.
            // Bounded mode emulates a viewport window; it is not a virtualizer.
            let count = if bounded { total.min(28) } else { total };
            return div()
                .id("fixture-bench")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .children((0..count).map(|i| {
                            let label = format!("file-{i:05}.rs");
                            let content = div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().size(px(12.)).flex_shrink_0().bg(gpui::rgb(0x708090)))
                                .child(div().min_w_0().truncate().child(label.clone()));
                            if kit {
                                ListItem::new(("fixture-bench-kit", i))
                                    .h(px(24.))
                                    .py_0()
                                    .px_2()
                                    .w_full()
                                    .flex_shrink_0()
                                    .selected(i == 3)
                                    .accessibility_label(label)
                                    .child(content)
                                    .on_click(|_, _, _| {})
                                    .into_any_element()
                            } else {
                                div()
                                    .id(("fixture-bench-div", i))
                                    .h(px(24.))
                                    .px_2()
                                    .w_full()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .bg(gpui::rgb(if i == 3 { 0x303b4a } else { 0x202020 }))
                                    .hover(|style| style.bg(gpui::rgb(0x303b4a)))
                                    .child(content)
                                    .on_click(|_, _, _| {})
                                    .into_any_element()
                            }
                        })),
                )
                .into_any_element();
        }
        div()
            .relative()
            .size_full()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some((start_x, start_width)) = this.resize_start else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.resize_start = None;
                    this.resize_finishes += 1;
                } else {
                    this.resize_width = clamp_projects_sidebar_width(
                        start_width + f32::from(event.position.x) - start_x,
                        f32::from(window.viewport_size().width),
                        220.0,
                    );
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resize_start.take().is_some() {
                        this.resize_finishes += 1;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resize_start.take().is_some() {
                        this.resize_finishes += 1;
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(410. + self.resize_width))
                    .top(px(200.))
                    .w(px(SIDEBAR_RESIZE_HANDLE_WIDTH))
                    .h(px(80.))
                    .child(
                        resize_handle::<(), Harness>("smoke-sidebar-band", gpui::Axis::Horizontal)
                            .inside(HandleEdge::Leading)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.resize_start =
                                        Some((f32::from(event.position.x), this.resize_width));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(20.))
                    .w(px(360.))
                    .child(
                        ListItem::new("smoke-row")
                            .w_full()
                            .h(px(40.))
                            .px_2()
                            .py_0()
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .child(div().flex_1().child("File row"))
                                    .child(
                                        native_components::compact_action(
                                            "smoke-nested",
                                            "Open",
                                            true,
                                        )
                                        .w(px(100.))
                                        .h(px(28.))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.child_clicks += 1;
                                            }),
                                        ),
                                    ),
                            )
                            .on_click(cx.listener(|this, _, _, _| this.row_clicks += 1)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(80.))
                    .w(px(180.))
                    .child(
                        native_components::choice_button("smoke-disabled", "Disabled", true, false)
                            .w_full()
                            .h(px(32.))
                            .on_click(cx.listener(|this, _, _, _| this.disabled_clicks += 1)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(135.))
                    .w(px(180.))
                    .child(
                        Popover::new("smoke-popover")
                            .trigger(
                                native_components::select_trigger(
                                    "smoke-trigger",
                                    "Choices",
                                    self.popup_open,
                                )
                                .w_full()
                                .h(px(32.)),
                            )
                            .open(self.popup_open)
                            .w(px(180.))
                            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                                this.popup_open = *open;
                                this.popup_changes.push(*open);
                                cx.notify();
                            }))
                            .child(div().h(px(40.)).child("Synthetic option")),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(410.))
                    .top(px(20.))
                    .w(px(200.))
                    .child(
                        ListItem::new("smoke-drag-row")
                            .w_full()
                            .h(px(40.))
                            .child("Drag fixture")
                            .on_click(cx.listener(|this, _, _, _| this.drag_clicks += 1))
                            .on_drag(FixtureDrag(42), |_, _, _, cx| cx.new(|_| DragPreview)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(410.))
                    .top(px(90.))
                    .w(px(200.))
                    .child(
                        native_components::tab_chip_shell("smoke-drop-tab", true)
                            .w_full()
                            .child("Drop fixture")
                            .on_drop(cx.listener(|this, payload: &FixtureDrag, _, _| {
                                this.dropped.push(payload.0);
                            })),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(235.))
                    .w(px(360.))
                    .child(self.query.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(300.))
                    .w(px(360.))
                    .child(self.prompt.clone()),
            )
            .child(self.render_pane_fixture(PaneSlot::Primary, 410., cx))
            .child(self.render_pane_fixture(PaneSlot::Secondary, 710., cx))
            .into_any_element()
    }
}

impl Harness {
    fn render_pane_fixture(
        &self,
        slot: PaneSlot,
        x: f32,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let owner = cx.entity().downgrade();
        let generation = self.pane_generation;
        div()
            .absolute()
            .left(px(x))
            .top(px(375.))
            .w(px(280.))
            .h(px(42.))
            .id((
                "fixture-pane",
                if slot == PaneSlot::Primary {
                    0usize
                } else {
                    1usize
                },
            ))
            .flex()
            .items_center()
            .children(self.panes.tabs_in(slot).iter().cloned().map(|id| {
                let label = match &id {
                    WorkbenchTabIdentity::Editor { .. } => "Editor",
                    WorkbenchTabIdentity::GitFileCompare(_) => "Compare",
                    _ => "Graph",
                };
                let selected = self.panes.active_in(slot) == Some(&id);
                let click_id = id.clone();
                let drop_id = id.clone();
                let menu_id = id.clone();
                let menu_owner = owner.clone();
                native_components::tab_chip_shell(format!("fixture-tab-{id:?}"), selected)
                    .w(px(122.))
                    .child(
                        div()
                            .id(format!("fixture-title-{id:?}"))
                            .w(px(90.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.panes.activate(&click_id);
                                cx.notify();
                            }))
                            .on_drag(
                                PaneDrag {
                                    identity: id,
                                    generation,
                                },
                                |_, _, _, cx| cx.new(|_| DragPreview),
                            )
                            .on_drop(cx.listener(move |this, drag: &PaneDrag, _, cx| {
                                if drag.generation != this.pane_generation
                                    || !this.panes.tabs_in(slot).contains(&drop_id)
                                    || ![PaneSlot::Primary, PaneSlot::Secondary].into_iter().any(
                                        |pane| this.panes.tabs_in(pane).contains(&drag.identity),
                                    )
                                {
                                    this.rejected_drops += 1;
                                    return;
                                }
                                if !this.panes.tabs_in(slot).contains(&drag.identity) {
                                    this.panes.move_to(&drag.identity, slot);
                                }
                                this.panes.reorder_within(&drag.identity, &drop_id);
                                this.panes.activate(&drag.identity);
                                this.pane_drops += 1;
                                cx.notify();
                            }))
                            .context_menu(move |menu, _, cx| {
                                let _ = menu_owner.update(cx, |this, _| this.menu_openings += 1);
                                let disabled_owner = menu_owner.clone();
                                let action_owner = menu_owner.clone();
                                let target = menu_id.clone();
                                menu.item(
                                    PopupMenuItem::new("Unavailable").disabled(true).on_click(
                                        move |_, _, cx| {
                                            let _ = disabled_owner.update(cx, |this, _| {
                                                this.menu_disabled_actions += 1
                                            });
                                        },
                                    ),
                                )
                                .item(
                                    PopupMenuItem::new("Inspect exact tab").on_click(
                                        move |_, _, cx| {
                                            let _ = action_owner.update(cx, |this, cx| {
                                                if this.pane_generation == generation
                                                    && this.panes.tabs_in(slot).contains(&target)
                                                {
                                                    this.menu_actions.push(target.clone());
                                                    cx.notify();
                                                }
                                            });
                                        },
                                    ),
                                )
                            }),
                    )
            }))
            .into_any_element()
    }
}

fn click(window: &mut Window, cx: &mut App, x: f32, y: f32) {
    let position = point(px(x), px(y));
    let modifiers = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            modifiers,
            pressed_button: None,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
        cx,
    );
}

fn key(window: &mut Window, cx: &mut App, key: &'static str) {
    window.dispatch_keystroke(Keystroke::parse(key).expect("valid fixture key"), cx);
}

fn check(ok: bool, name: &str) -> Result<(), String> {
    if ok {
        println!("PASS {name}");
        Ok(())
    } else {
        Err(format!("FAIL {name}"))
    }
}

fn step(
    step: usize,
    model: &Entity<Harness>,
    window: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    // Draw the real Root and components even though the OS window is hidden.
    window.draw(cx).clear(cx);
    match step {
        0 => {
            let viewport = window.viewport_size();
            println!(
                "fixture viewport={viewport:?} visibility={:?}",
                window.visibility()
            );
            if viewport.width < px(600.) || viewport.height < px(450.) {
                return Err(format!("hidden viewport too small: {viewport:?}"));
            }
            click(window, cx, 70., 40.);
        }
        1 => {
            println!(
                "row click={} nested click={}",
                model.read(cx).row_clicks,
                model.read(cx).child_clicks
            );
            check(
                model.read(cx).row_clicks == 1 && model.read(cx).child_clicks == 0,
                "row click targets only the ListItem",
            )?;
            click(window, cx, 320., 40.);
        }
        2 => {
            check(
                model.read(cx).row_clicks == 1 && model.read(cx).child_clicks == 1,
                "nested Button does not activate its parent row",
            )?;
            click(window, cx, 80., 96.);
        }
        3 => {
            check(
                model.read(cx).disabled_clicks == 0,
                "disabled Kit button rejects click",
            )?;
            click(window, cx, 80., 150.);
        }
        4 => {
            check(
                model.read(cx).popup_open && model.read(cx).popup_changes == [true],
                "controlled Popover opens on trigger click",
            )?;
            click(window, cx, 580., 440.);
        }
        5 => {
            check(
                !model.read(cx).popup_open && model.read(cx).popup_changes == [true, false],
                "outside click closes Popover exactly once",
            )?;
            click(window, cx, 110., 251.);
        }
        6 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).focus_handle(cx).is_focused(window),
                "Kit single-line input receives click focus",
            )?;
            check(
                input.update(cx, |input, cx| input.navigation_ready(window, cx)),
                "focused native search accepts list navigation",
            )?;
            for k in ["a", "b", "c", "backspace"] {
                key(window, cx, k);
            }
        }
        7 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).query() == "ab",
                "native key events and Backspace update search query",
            )?;
            input.update(cx, |input, cx| {
                input.set_query("fixture-reset", cx);
            });
            check(
                !input.update(cx, |input, cx| input.form_action_ready(window, cx)),
                "pending programmatic input update blocks submit",
            )?;
        }
        8 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).query() == "fixture-reset"
                    && input.update(cx, |input, cx| input.form_action_ready(window, cx)),
                "render reconciles programmatic input reset",
            )?;
            click(window, cx, 110., 320.);
        }
        9 => {
            let query = model.read(cx).query.clone();
            let prompt = model.read(cx).prompt.clone();
            check(
                !query.update(cx, |input, cx| input.navigation_ready(window, cx)),
                "unfocused search cannot intercept result navigation",
            )?;
            check(
                prompt.read(cx).focus_handle(cx).is_focused(window),
                "multiline native input receives focus",
            )?;
            for k in ["a", "enter", "b"] {
                key(window, cx, k);
            }
        }
        10 => {
            let prompt = model.read(cx).prompt.clone();
            check(
                prompt.read(cx).query() == "a\nb",
                "native multiline input preserves Enter newline",
            )?;
            window.dispatch_keystroke(
                Keystroke {
                    modifiers: Modifiers::default(),
                    key: "你".into(),
                    key_char: Some("你".into()),
                },
                cx,
            );
        }
        11 => {
            let prompt = model.read(cx).prompt.clone();
            check(
                prompt.read(cx).query() == "a\nb你",
                "committed Unicode reaches the multiline adapter",
            )?;
            let position = point(px(450.), px(40.));
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(470.), px(48.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        12 => {
            check(
                cx.has_active_drag(),
                "Kit ListItem starts a real typed drag",
            )?;
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(470.), px(106.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        13 => {
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: point(px(470.), px(106.)),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        }
        14 => {
            check(
                model.read(cx).dropped == [42],
                "shared tab shell receives the exact drag payload once",
            )?;
            check(
                model.read(cx).drag_clicks == 0 && !cx.has_active_drag(),
                "completed drag neither fires source click nor leaves active drag",
            )?;
        }
        15 => {
            let input = model.read(cx).query.clone();
            input.update(cx, |input, cx| {
                input.set_query("base", cx);
            });
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        16 => {
            let input = model.read(cx).query.clone();
            let state = input
                .read(cx)
                .smoke_single_state()
                .expect("mounted single line");
            state.update(cx, |state, cx| {
                EntityInputHandler::replace_and_mark_text_in_range(
                    state,
                    Some(4..4),
                    "ㄋ",
                    None,
                    window,
                    cx,
                );
            });
        }
        17 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).query() == "base",
                "IME preedit stays out of the committed search query",
            )?;
            check(
                !input.update(cx, |input, cx| input.form_action_ready(window, cx)),
                "IME composition blocks form submission",
            )?;
            check(
                !input.update(cx, |input, cx| input.navigation_ready(window, cx)),
                "IME composition blocks search result navigation",
            )?;
            let state = input.read(cx).smoke_single_state().unwrap();
            state.update(cx, |state, cx| {
                EntityInputHandler::replace_text_in_range(state, None, "你", window, cx);
            });
        }
        18 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).query() == "base你"
                    && input.update(cx, |input, cx| input.form_action_ready(window, cx)),
                "IME committed candidate publishes once and releases submit guard",
            )?;
            let state = input.read(cx).smoke_single_state().unwrap();
            state.update(cx, |state, cx| {
                EntityInputHandler::replace_and_mark_text_in_range(
                    state,
                    Some(5..5),
                    "ㄏ",
                    None,
                    window,
                    cx,
                );
            });
        }
        19 => {
            let input = model.read(cx).query.clone();
            let state = input.read(cx).smoke_single_state().unwrap();
            state.update(cx, |state, cx| {
                EntityInputHandler::replace_and_mark_text_in_range(
                    state, None, "", None, window, cx,
                );
            });
        }
        20 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).query() == "base你"
                    && input.update(cx, |input, cx| input.form_action_ready(window, cx)),
                "cancelled IME preedit leaves committed text unchanged",
            )?;
            let state = input.read(cx).smoke_single_state().unwrap();
            state.update(cx, |state, cx| {
                EntityInputHandler::replace_and_mark_text_in_range(
                    state,
                    Some(5..5),
                    "好",
                    None,
                    window,
                    cx,
                );
            });
        }
        21 => {
            let input = model.read(cx).query.clone();
            let state = input.read(cx).smoke_single_state().unwrap();
            state.update(cx, |state, cx| {
                EntityInputHandler::unmark_text(state, window, cx)
            });
        }
        22 => {
            let input = model.read(cx).query.clone();
            let ready = input.update(cx, |input, cx| input.form_action_ready(window, cx));
            check(
                !ready || input.read(cx).query() == "base你好",
                "unmark-only commit cannot submit stale text",
            )?;
        }
        23 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).query() == "base你好"
                    && input.update(cx, |input, cx| input.form_action_ready(window, cx)),
                "unmark-only commit reconciles the native and adapter values",
            )?;
            let confirm = model.read(cx).dialog_confirmed.clone();
            let cancel = model.read(cx).dialog_cancelled.clone();
            let closed = model.read(cx).dialog_closed.clone();
            window.open_alert_dialog(cx, move |dialog, _, _| {
                let confirm = confirm.clone();
                let cancel = cancel.clone();
                let closed = closed.clone();
                dialog
                    .confirm()
                    .title("Synthetic confirmation")
                    .description("No production actions")
                    .on_ok(move |_, _, _| {
                        confirm.set(confirm.get() + 1);
                        true
                    })
                    .on_cancel(move |_, _, _| {
                        cancel.set(cancel.get() + 1);
                        true
                    })
                    .on_close(move |_, _, _| closed.set(closed.get() + 1))
            });
        }
        24 => {
            let input = model.read(cx).query.clone();
            check(
                window.has_active_dialog(cx) && !input.read(cx).focus_handle(cx).is_focused(window),
                "AlertDialog takes focus away from background input",
            )?;
            key(window, cx, "escape");
        }
        25 => {
            check(
                !window.has_active_dialog(cx)
                    && model.read(cx).dialog_cancelled.get() == 1
                    && model.read(cx).dialog_confirmed.get() == 0
                    && model.read(cx).dialog_closed.get() == 1,
                "Escape cancels modal exactly once without confirming",
            )?;
        }
        26 => {
            let input = model.read(cx).query.clone();
            check(
                input.read(cx).focus_handle(cx).is_focused(window),
                "closed modal restores the original input focus",
            )?;
            let position = point(px(652.), px(235.));
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
        }
        27 => {
            check(
                model.read(cx).resize_start.is_some(),
                "Kit resize band starts Workbench-style width drag",
            )?;
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(702.), px(235.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        28 => {
            let expected =
                clamp_projects_sidebar_width(290., f32::from(window.viewport_size().width), 220.);
            check(
                (model.read(cx).resize_width - expected).abs() < 0.01,
                "sidebar move applies Classic width clamp",
            )?;
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: point(px(702.), px(235.)),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        }
        29 => {
            check(
                model.read(cx).resize_start.is_none() && model.read(cx).resize_finishes == 1,
                "sidebar release clears drag and triggers one persistence callback",
            )?;
        }
        30 => {
            // Drag the editor title from the primary strip onto the Graph title.
            let position = point(px(445.), px(395.));
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(465.), px(400.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        31 => {
            check(
                cx.has_active_drag(),
                "mixed tab title starts typed drag with context menu attached",
            )?;
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(750.), px(395.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        32 => {
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: point(px(750.), px(395.)),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        }
        33 => {
            let ids = fixture_tabs();
            let h = model.read(cx);
            check(
                h.pane_drops == 1
                    && h.panes.tabs_in(PaneSlot::Primary) == [ids[1].clone()]
                    && h.panes.tabs_in(PaneSlot::Secondary).len() == 2
                    && h.panes.tabs_in(PaneSlot::Secondary).contains(&ids[0])
                    && h.panes.active_in(PaneSlot::Secondary) == Some(&ids[0]),
                "cross-pane drag moves one exact identity and selects it",
            )?;
            check(
                !cx.has_active_drag(),
                "cross-pane drag releases native active drag",
            )?;
            // Right-click the sole primary tab, while the secondary editor is selected.
            let position = point(px(445.), px(395.));
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        }
        34 => {
            check(
                model.read(cx).menu_openings == 1,
                "right click opens one native context menu",
            )?;
            key(window, cx, "down");
            key(window, cx, "enter");
        }
        35 => {
            let h = model.read(cx);
            check(
                h.menu_actions == [fixture_tabs()[1].clone()] && h.menu_disabled_actions == 0,
                "context menu keyboard skips disabled entry and targets exact clicked tab",
            )?;
            check(
                h.panes.active_in(PaneSlot::Secondary) == Some(&fixture_tabs()[0]),
                "right click does not change the other pane selection",
            )?;
            // Begin a second drag, then invalidate its generation before the drop.
            let position = point(px(445.), px(395.));
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(465.), px(400.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        36 => {
            check(cx.has_active_drag(), "second tab drag begins")?;
            model.update(cx, |this, cx| {
                this.pane_generation += 1;
                cx.notify();
            });
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(750.), px(395.)),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                }),
                cx,
            );
        }
        37 => {
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: point(px(750.), px(395.)),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        }
        38 => {
            let h = model.read(cx);
            check(
                h.pane_drops == 1
                    && h.rejected_drops == 1
                    && h.panes.tabs_in(PaneSlot::Primary) == [fixture_tabs()[1].clone()],
                "late drag from old workspace generation cannot move a tab",
            )?;
        }
        39..=74 => {
            // Three sizes, six alternating eager/viewport-bounded samples per
            // representation (three repetitions). Each sample rebuilds the view.
            let sample = step - 39;
            let total = [128, 512, 1024][sample / 12];
            let kit = sample % 2 == 1;
            let bounded = (sample % 12) / 2 % 2 == 1;
            model.update(cx, |this, cx| {
                this.bench = Some((total, kit, bounded));
                cx.notify();
            });
            window.refresh();
            let before = model.read(cx).bench_renders;
            let start = Instant::now();
            window.draw(cx).clear(cx);
            let millis = start.elapsed().as_secs_f64() * 1000.;
            check(
                model.read(cx).bench_renders > before,
                "benchmark actually rebuilds native layout",
            )?;
            model.update(cx, |this, _| {
                this.bench_times.push((total, kit, bounded, millis))
            });
        }
        75 => {
            for total in [128, 512, 1024] {
                for bounded in [false, true] {
                    let median = |kit| {
                        let mut times: Vec<_> = model
                            .read(cx)
                            .bench_times
                            .iter()
                            .filter(|(n, k, b, _)| *n == total && *k == kit && *b == bounded)
                            .map(|(_, _, _, ms)| *ms)
                            .collect();
                        times.sort_by(f64::total_cmp);
                        times[times.len() / 2]
                    };
                    println!(
                        "LAYOUT rows={total} bounded={bounded} div_ms={:.3} kit_ms={:.3}",
                        median(false),
                        median(true)
                    );
                }
            }
        }
        76 => {
            model.update(cx, |this, cx| {
                this.bench = None;
                this.virtual_list = true;
                this.virtual_ranges.borrow_mut().clear();
                cx.notify();
            });
        }
        77 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(
                !ranges.is_empty()
                    && ranges.iter().all(|range| range.len() <= 14)
                    && ranges.iter().any(|range| range.contains(&0)),
                "native uniform list builds only visible rows at top",
            )?;
            drop(ranges);
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll
                    .scroll_to_item_strict(1023, gpui::ScrollStrategy::Bottom);
                cx.notify();
            });
        }
        78 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(
                !ranges.is_empty()
                    && ranges.iter().all(|range| range.len() <= 14)
                    && ranges.iter().any(|range| range.contains(&1023)),
                "native uniform list reaches final row without materializing 1024 rows",
            )?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        79 => {
            check(
                model.read(cx).virtual_clicked == Some(1023),
                "virtualized last row dispatches its exact index",
            )?;
        }
        80 => {
            // Match the production Explorer tree cap and fixed Kit row height.
            model.update(cx, |this, cx| {
                this.virtual_count = 4000;
                this.virtual_row_height = 28.;
                this.virtual_clicked = None;
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                cx.notify();
            });
        }
        81 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            let max = ranges.iter().map(|range| range.len()).max().unwrap_or(0);
            check(max > 0 && max <= 12 && ranges.iter().any(|range| range.contains(&0)),
                "Explorer 4000-row fixture realizes only viewport rows")?;
            println!("EXPLORER_VIRTUAL rows=4000 viewport=240 row_height=28 max_requested={max}");
            drop(ranges);
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item(3999, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        82 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(!ranges.is_empty() && ranges.iter().all(|range| range.len() <= 12)
                && ranges.iter().any(|range| range.contains(&3999)),
                "Explorer keyboard Nearest reaches the final logical row")?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        83 => {
            check(model.read(cx).virtual_clicked == Some(3999),
                "Explorer last logical row dispatches the exact index")?;
            // Change presentation to a 200-result filter using the same
            // UniformListScrollHandle, as the real Explorer does.
            model.update(cx, |this, cx| {
                this.virtual_count = 200;
                this.virtual_clicked = None;
                this.virtual_ranges.borrow_mut().clear();
                cx.notify();
            });
        }
        84 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.len() > 1 && range.end <= 200),
                "Explorer filter shrink does not leave the viewport empty")?;
            drop(ranges);
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item(0, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        85 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.len() > 1 && range.contains(&0)),
                "Explorer keyboard navigation reveals first filtered row")?;
            drop(ranges);
            click(window, cx, 100., 34.);
        }
        86 => {
            check(model.read(cx).virtual_clicked == Some(0),
                "Explorer filtered first row dispatches correct index")?;
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item(199, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        87 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.len() > 1 && range.contains(&199)),
                "Explorer filter remains navigable to its final result")?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        88 => {
            check(model.read(cx).virtual_clicked == Some(199),
                "Explorer filtered last row dispatches correct index")?;
        }
        89 => {
            model.update(cx, |this, cx| {
                this.git_virtual = Some(GitVirtualFixture::new());
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                cx.notify();
            });
        }
        90 => {
            let view = model.read(cx);
            let fixture = view.git_virtual.as_ref().unwrap();
            let layout = layout_git_sidebar(&fixture.changes, &fixture.options);
            let ranges = view.virtual_ranges.borrow();
            let max = ranges.iter().map(|range| range.len()).max().unwrap_or(0);
            check(layout.entries.len() == 2052 && layout.visible_files().len() == 2048
                && max > 0 && max <= 12 && ranges.iter().any(|range| range.contains(&0)),
                "Git tree keeps all logical rows while realizing only viewport rows")?;
            println!("GIT_VIRTUAL rows={} files={} max_requested={max}", layout.entries.len(), layout.visible_files().len());
            drop(ranges);
            click(window, cx, 100., 34.);
        }
        91 => {
            let fixture = model.read(cx).git_virtual.as_ref().unwrap();
            let layout = layout_git_sidebar(&fixture.changes, &fixture.options);
            check(fixture.options.collapsed_sections.contains(&Some(GitChangeArea::Staged))
                && layout.visible_files().len() == 1024 && layout.total == 2048,
                "Git virtual section collapse preserves total and hides only its descendants")?;
            let last = layout.entries.len() - 1;
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item(last, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        92 => {
            let fixture = model.read(cx).git_virtual.as_ref().unwrap();
            let last = layout_git_sidebar(&fixture.changes, &fixture.options).entries.len() - 1;
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.contains(&last)) && ranges.iter().all(|range| range.len() <= 12),
                "Git virtual list reaches final changed file after collapse")?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        93 => {
            let fixture = model.read(cx).git_virtual.as_ref().unwrap();
            let layout = layout_git_sidebar(&fixture.changes, &fixture.options);
            check(fixture.clicked.as_ref() == layout.entries.last(),
                "Git virtual click resolves exact file and staging area")?;
            model.update(cx, |this, cx| {
                let fixture = this.git_virtual.as_mut().unwrap();
                fixture.options.filter = "file-00000.rs".into();
                fixture.options.collapsed_sections.clear();
                fixture.clicked = None;
                this.virtual_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                cx.notify();
            });
        }
        94 => {
            let fixture = model.read(cx).git_virtual.as_ref().unwrap();
            let layout = layout_git_sidebar(&fixture.changes, &fixture.options);
            let files = layout.visible_files();
            check(layout.total == 2048 && layout.matches == 2 && files.len() == 2
                && files[0].relative == files[1].relative && files[0].area != files[1].area,
                "Git filter retains independent staged and unstaged identities")?;
            // Two section/folder/file groups, with Changes section at index 3.
            click(window, cx, 378., 20. + 3. * 28. + 14.);
        }
        95 => {
            let fixture = model.read(cx).git_virtual.as_ref().unwrap();
            check(fixture.bulk_count == 1024 && fixture.clicked.is_none()
                && fixture.options.collapsed_sections.is_empty(),
                "Git nested Stage button uses all unfiltered section paths without toggling section")?;
        }
        96 => {
            model.update(cx, |this, cx| {
                this.git_virtual = None;
                this.project_virtual = Some(SidebarVirtualFixture::new());
                this.virtual_ranges.borrow_mut().clear();
                cx.notify();
            });
        }
        97 => {
            let view = model.read(cx);
            let fixture = view.project_virtual.as_ref().unwrap();
            let ranges = view.virtual_ranges.borrow();
            let max = ranges.iter().map(|range| range.len()).max().unwrap_or(0);
            check(fixture.rows.len() == 3000 && max > 0 && max <= 14
                && ranges.iter().any(|range| range.contains(&0)),
                "Kit variable-height sidebar realizes bounded rows for 60 projects")?;
            println!("SIDEBAR_VIRTUAL projects=60 workspaces=720 agents=2160 rows=3000 max_requested={max}");
            drop(ranges);
            click(window, cx, 100., 36.);
        }
        98 => {
            let fixture = model.read(cx).project_virtual.as_ref().unwrap();
            check(fixture.clicked == Some(SidebarVirtualKind::Project { group: 0 })
                && fixture.rows.len() == 2951 && fixture.collapsed.contains(&0),
                "Kit virtual project collapse hides exactly its descendants")?;
            let last = fixture.rows.len()-1;
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.project_virtual_scroll.scroll_to_item(last, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        99 => {
            let view = model.read(cx);
            let last = view.project_virtual.as_ref().unwrap().rows.len()-1;
            let ranges = view.virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.contains(&last)) && ranges.iter().all(|range| range.len() <= 14),
                "Kit heterogeneous list reaches the final Agent row")?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        100 => {
            let fixture = model.read(cx).project_virtual.as_ref().unwrap();
            check(fixture.clicked == Some(SidebarVirtualKind::Agent { group: 59, workspace: 11, agent: 2 }),
                "Kit virtual last Agent resolves exact project/workspace/session index")?;
            model.update(cx, |this, cx| {
                let fixture = this.project_virtual.as_mut().unwrap();
                fixture.groups = 1;
                fixture.collapsed.clear();
                fixture.clicked = None;
                fixture.rebuild();
                this.virtual_ranges.borrow_mut().clear();
                this.project_virtual_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            });
        }
        101 => {
            let view = model.read(cx);
            let ranges = view.virtual_ranges.borrow();
            check(view.project_virtual.as_ref().unwrap().rows.len() == 50
                && ranges.iter().any(|range| range.len() > 1 && range.contains(&0)),
                "Kit virtual sidebar filter shrink resets viewport to first result")?;
            drop(ranges);
            click(window, cx, 100., 20. + 36. + 22. + 28. + 28. + 22.);
        }
        102 => {
            let fixture = model.read(cx).project_virtual.as_ref().unwrap();
            check(fixture.clicked == Some(SidebarVirtualKind::Agent { group: 0, workspace: 0, agent: 1 }),
                "Kit double-height Agent summary receives the correct click")?;
        }
        103 => {
            model.update(cx, |this, cx| {
                this.project_virtual = None;
                this.search_virtual = Some(SearchVirtualFixture::new());
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                cx.notify();
            });
        }
        104 => {
            let view = model.read(cx);
            let fixture = view.search_virtual.as_ref().unwrap();
            let ranges = view.virtual_ranges.borrow();
            let max = ranges.iter().map(|range| range.len()).max().unwrap_or(0);
            check(fixture.hits.len() == 1000 && max > 0 && max <= 6
                && ranges.iter().any(|range| range.contains(&0)),
                "Content search realizes only viewport rows of all 1000 hits")?;
            println!("CONTENT_VIRTUAL rows=1000 viewport=240 max_requested={max}");
            drop(ranges);
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.virtual_scroll.scroll_to_item(999, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        105 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.contains(&999)) && ranges.iter().all(|range| range.len() <= 6),
                "Content virtual list reaches hit beyond the previous 80-result cap")?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        106 => {
            let fixture = model.read(cx).search_virtual.as_ref().unwrap();
            check(fixture.clicked.as_ref() == fixture.hits.last(),
                "Content search last click preserves original worktree and exact line")?;
            model.update(cx, |this, cx| {
                let fixture = this.search_virtual.as_mut().unwrap();
                fixture.references = true;
                fixture.clicked = None;
                this.virtual_ranges.borrow_mut().clear();
                this.project_virtual_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            });
        }
        107 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            let max = ranges.iter().map(|range| range.len()).max().unwrap_or(0);
            check(max > 0 && max <= 9 && ranges.iter().any(|range| range.contains(&0)),
                "Reference search uses heterogeneous file headers and bounded viewport rows")?;
            println!("REFERENCES_VIRTUAL rows=1000 viewport=240 max_requested={max}");
            drop(ranges);
            model.update(cx, |this, cx| {
                this.virtual_ranges.borrow_mut().clear();
                this.project_virtual_scroll.scroll_to_item(999, gpui::ScrollStrategy::Nearest);
                cx.notify();
            });
        }
        108 => {
            let ranges = model.read(cx).virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.contains(&999)) && ranges.iter().all(|range| range.len() <= 9),
                "Reference virtual list reaches exact last match")?;
            drop(ranges);
            click(window, cx, 100., 248.);
        }
        109 => {
            let fixture = model.read(cx).search_virtual.as_ref().unwrap();
            check(fixture.clicked.as_ref() == fixture.hits.last(),
                "Reference search last click keeps the exact file and line")?;
            model.update(cx, |this, cx| {
                let fixture = this.search_virtual.as_mut().unwrap();
                fixture.hits = std::sync::Arc::new(fixture.hits.iter().take(2).cloned().collect());
                fixture.clicked = None;
                this.virtual_ranges.borrow_mut().clear();
                this.project_virtual_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            });
        }
        110 => {
            let view = model.read(cx);
            let ranges = view.virtual_ranges.borrow();
            check(ranges.iter().any(|range| range.start == 0 && range.end == 2),
                "Reference filter shrink resets from last page to new first result")?;
            drop(ranges);
            // The file header is not part of the selectable result.
            click(window, cx, 100., 20. + REFERENCE_HEADER_HEIGHT + 18.);
        }
        111 => {
            let fixture = model.read(cx).search_virtual.as_ref().unwrap();
            check(fixture.clicked.as_ref() == fixture.hits.first(),
                "Reference header and first result use their exact click geometry")?;
        }
        112 => {
            model.update(cx, |this, cx| {
                this.search_virtual = None;
                this.history_measured = Some(HistoryMeasuredFixture::new());
                cx.notify();
            });
        }
        113 => {
            let fixture = model.read(cx).history_measured.as_ref().unwrap();
            let requested: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            let first = fixture.list.bounds_for_item(0).ok_or("First measured card missing")?;
            let second = fixture.list.bounds_for_item(1).ok_or("Second measured card missing")?;
            check(requested.len() <= 8 && requested.contains(&0) && second.size.height > first.size.height,
                "History measured list preserves variable preview height and realizes only visible cards")?;
            println!("HISTORY_MEASURED rows=30 viewport=240 distinct_requested={}", requested.len());
            let old_height = first.size.height;
            model.update(cx, |this, cx| {
                let fixture = this.history_measured.as_mut().unwrap();
                fixture.located = true;
                fixture.list.remeasure_items(0..1);
                fixture.requested.borrow_mut().clear();
                fixture.initial_height = f32::from(old_height);
                cx.notify();
            });
        }
        114 => {
            let view = model.read(cx);
            let fixture = view.history_measured.as_ref().unwrap();
            let first = fixture.list.bounds_for_item(0).ok_or("Remeasured first card missing")?;
            check(f32::from(first.size.height) >= fixture.initial_height + 28.,
                "History card remeasures when verified Tab action changes height")?;
            click(window, cx, 100., f32::from(first.bottom()) - 20.);
        }
        115 => {
            let dialog_active = window.has_active_dialog(cx);
            let view = model.read(cx);
            let fixture = view.history_measured.as_ref().unwrap();
            check(fixture.active == Some((1, 0)) && dialog_active
                && view.query.read(cx).focus_handle(cx).is_focused(window),
                "History Resume opens an independent Kit dialog and focuses Profile input")?;
            key(window, cx, "p");
            model.update(cx, |this, cx| {
                let fixture = this.history_measured.as_mut().unwrap();
                fixture.requested.borrow_mut().clear();
                fixture.list.scroll_to(gpui::ListOffset { item_ix: 29, offset_in_item: px(0.) });
                cx.notify();
            });
        }
        116 => {
            let dialog_active = window.has_active_dialog(cx);
            let view = model.read(cx);
            let fixture = view.history_measured.as_ref().unwrap();
            let requested: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(requested.contains(&29) && requested.len() <= 8,
                "History measured list reaches the last preview without rendering all cards")?;
            check(fixture.active == Some((1, 0)) && dialog_active
                && view.query.read(cx).query() == "p",
                "Resume dialog keeps original source and draft when its card scrolls offscreen")?;
            key(window, cx, "enter");
        }
        117 => {
            check(window.has_active_dialog(cx), "History Resume Enter cannot implicitly submit or close")?;
            key(window, cx, "escape");
        }
        118 => {
            let dialog_active = window.has_active_dialog(cx);
            let fixture = model.read(cx).history_measured.as_ref().unwrap();
            check(!dialog_active && fixture.active.is_none(),
                "History Resume Escape disarms its source without submission")?;
            model.update(cx, |this, cx| {
                let fixture = this.history_measured.as_mut().unwrap();
                fixture.revision += 1;
                fixture.count = 2;
                fixture.list.reset(2);
                fixture.width = 220.;
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        119 => {
            let fixture = model.read(cx).history_measured.as_ref().unwrap();
            let requested: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(requested.contains(&0) && requested.iter().all(|index| *index < 2),
                "History replacement resets old scroll position and never requests stale indices")?;
        }
        120 => {
            model.update(cx, |this, cx| {
                this.history_measured = None;
                this.transcript_measured = Some(TranscriptMeasuredFixture::new());
                cx.notify();
            });
            let owner = model.downgrade();
            window.open_dialog(cx, move |dialog, _, cx| {
                let content = owner.upgrade().unwrap().update(cx, |this, cx| {
                    let Some(fixture) = this.transcript_measured.as_ref() else {
                        return div().into_any_element();
                    };
                    if !fixture.active {
                        return div().into_any_element();
                    }
                    let origin = fixture.origin;
                    let requested = fixture.requested.clone();
                    div().w_full().h(px(240.)).child(gpui::list(fixture.list.clone(),
                        cx.processor(move |_: &mut Harness, index: usize, _, _| {
                            let stable = origin + index as i64;
                            requested.borrow_mut().push(stable);
                            let repetitions = if stable == 150 { 150 } else { 2 + (stable.unsigned_abs() as usize % 4) };
                            div().id(format!("fixture-original:{stable}")).w_full().min_w_0().pb_2()
                                .child(div().w_full().min_w_0().p_2().flex().flex_col().gap_1()
                                    .child(div().text_xs().child(format!("Message {stable}")))
                                    .child(div().text_sm().child("Native original dialogue · 中文內容 ".repeat(repetitions))))
                                .into_any_element()
                        })
                    ).size_full()).into_any_element()
                });
                let close_owner = owner.clone();
                dialog.title("Fixture original conversation · read only").w(px(620.)).centered()
                    .on_ok(|_, _, _| false)
                    .on_cancel(move |_, _, cx| {
                        let _ = close_owner.update(cx, |this, cx| {
                            if let Some(fixture) = this.transcript_measured.as_mut() {
                                fixture.active = false;
                                fixture.count = 0;
                                fixture.list.reset(0);
                            }
                            cx.notify();
                        });
                        true
                    })
                    .child(content)
            });
        }
        121 => {
            let dialog_active = window.has_active_dialog(cx);
            let fixture = model.read(cx).transcript_measured.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(dialog_active && fixture.active && distinct.contains(&0) && distinct.len() <= 10,
                "Original conversation dialog lazily renders 300 variable-height messages")?;
            println!("TRANSCRIPT_MEASURED rows=300 viewport=240 distinct_requested={}", distinct.len());
            model.update(cx, |this, cx| {
                let fixture = this.transcript_measured.as_mut().unwrap();
                fixture.requested.borrow_mut().clear();
                fixture.list.scroll_to(gpui::ListOffset { item_ix: 150, offset_in_item: px(12.) });
                cx.notify();
            });
        }
        122 => {
            let fixture = model.read(cx).transcript_measured.as_ref().unwrap();
            let anchor = fixture.list.logical_scroll_top();
            let bounds = fixture.list.bounds_for_item(150).ok_or("Long native message not measured")?;
            check(anchor.item_ix == 150 && bounds.size.height > px(240.),
                "Original dialogue preserves a long wrapped message taller than the viewport")?;
            model.update(cx, |this, cx| {
                let fixture = this.transcript_measured.as_mut().unwrap();
                let old_anchor = fixture.list.logical_scroll_top();
                fixture.count += 60;
                fixture.origin -= 60;
                fixture.list.splice(0..0, 60);
                fixture.list.scroll_to(gpui::ListOffset {
                    item_ix: old_anchor.item_ix + 60,
                    offset_in_item: old_anchor.offset_in_item,
                });
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        123 => {
            let fixture = model.read(cx).transcript_measured.as_ref().unwrap();
            let anchor = fixture.list.logical_scroll_top();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(fixture.count == 360 && fixture.list.item_count() == 360
                && fixture.origin + anchor.item_ix as i64 == 150 && distinct.contains(&150)
                && anchor.offset_in_item == px(12.) && distinct.len() <= 10,
                "Prepending 60 older messages preserves the exact wrapped message and scroll offset")?;
            println!("TRANSCRIPT_PREPEND rows=360 viewport=240 distinct_requested={}", distinct.len());
            model.update(cx, |this, cx| {
                let fixture = this.transcript_measured.as_mut().unwrap();
                fixture.requested.borrow_mut().clear();
                fixture.list.scroll_to(gpui::ListOffset { item_ix: 359, offset_in_item: px(0.) });
                cx.notify();
            });
        }
        124 => {
            let fixture = model.read(cx).transcript_measured.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(distinct.contains(&299) && distinct.len() <= 10,
                "Original dialogue reaches retained final message without rendering all 360")?;
            key(window, cx, "escape");
        }
        125 => {
            let dialog_active = window.has_active_dialog(cx);
            let fixture = model.read(cx).transcript_measured.as_ref().unwrap();
            check(!dialog_active && !fixture.active && fixture.list.item_count() == 0,
                "Closing original conversation clears its measured plaintext list")?;
        }
        126 => {
            model.update(cx, |this, cx| {
                this.transcript_measured = None;
                this.dashboard_measured = Some(DashboardMeasuredFixture::new());
                cx.notify();
            });
        }
        127 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            let count: usize = fixture.lanes.iter().map(|lane| lane.rows.len()).sum();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(count == 128 && distinct.len() <= 48 && (0..6).all(|rank| distinct.iter().any(|row| row.0 == rank)),
                "Dashboard six measured lanes preserve all 128 logical cards with bounded viewport realization")?;
            println!("DASHBOARD_MEASURED rows={count} lanes=6 viewport=242 distinct_requested={}", distinct.len());
            model.update(cx, |this, cx| {
                let fixture = this.dashboard_measured.as_mut().unwrap();
                fixture.lanes[2].list.scroll_to(gpui::ListOffset { item_ix: 12, offset_in_item: px(8.) });
                fixture.anchor = fixture.lanes[2].rows[12].key;
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        128 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            let lane = &fixture.lanes[2];
            let anchor = lane.list.logical_scroll_top();
            check(lane.rows[anchor.item_ix].key == fixture.anchor,
                "Dashboard lane independently scrolls to exact Agent")?;
            model.update(cx, |this, cx| {
                let fixture = this.dashboard_measured.as_mut().unwrap();
                let mut rows = fixture.lanes[2].rows.as_ref().clone();
                // One card changes status, another is pinned ahead of the anchor.
                let moved = rows.remove(0);
                let pinned = rows.pop().unwrap();
                rows.insert(0, pinned);
                fixture.lanes[2].reconcile(rows, false);
                let mut destination = fixture.lanes[4].rows.as_ref().clone();
                destination.insert(0, moved);
                fixture.lanes[4].reconcile(destination, false);
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        129 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            let lane = &fixture.lanes[2];
            let anchor = lane.list.logical_scroll_top();
            check(lane.rows[anchor.item_ix].key == fixture.anchor && anchor.offset_in_item == px(8.)
                && fixture.lanes[4].rows[0].key == 2,
                "Dashboard reorder and cross-status move preserve the exact reading anchor")?;
            let old_height = lane.list.bounds_for_item(anchor.item_ix).ok_or("Missing anchored card bounds")?.size.height;
            model.update(cx, |this, cx| {
                let fixture = this.dashboard_measured.as_mut().unwrap();
                fixture.old_height = old_height;
                let lane = &mut fixture.lanes[2];
                let mut rows = lane.rows.as_ref().clone();
                let index = rows.iter().position(|row| row.key == fixture.anchor).unwrap();
                rows[index].layout = "Updated progress · 中文內容 ".repeat(24);
                lane.reconcile(rows, false);
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        130 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            let lane = &fixture.lanes[2];
            let anchor = lane.list.logical_scroll_top();
            let bounds = lane.list.bounds_for_item(anchor.item_ix).ok_or("Missing resized card")?;
            check(lane.rows[anchor.item_ix].key == fixture.anchor && anchor.offset_in_item == px(8.)
                && bounds.size.height > fixture.old_height + px(80.),
                "Streaming progress remeasures only changed card and preserves absolute scroll offset")?;
            model.update(cx, |this, cx| {
                let fixture = this.dashboard_measured.as_mut().unwrap();
                let lane = &fixture.lanes[2];
                let index = lane.rows.iter().position(|row| row.key == fixture.anchor).unwrap();
                lane.list.scroll_to(gpui::ListOffset { item_ix: index, offset_in_item: px(0.) });
                cx.notify();
            });
        }
        131 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            let lane = &fixture.lanes[2];
            let index = lane.rows.iter().position(|row| row.key == fixture.anchor).unwrap();
            let bounds = lane.list.bounds_for_item(index).ok_or("Missing visible exact Agent")?;
            click(window, cx, f32::from(bounds.origin.x + bounds.size.width / 2.), f32::from(bounds.origin.y + px(14.)));
        }
        132 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            check(fixture.clicked == Some(fixture.anchor), "Dashboard reordered card dispatches exact stable identity")?;
            model.update(cx, |this, cx| {
                let fixture = this.dashboard_measured.as_mut().unwrap();
                let rows = fixture.lanes[2].rows.iter().take(2).cloned().collect();
                fixture.lanes[2].reconcile(rows, true);
                fixture.collapsed[3] = true;
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        133 => {
            let fixture = model.read(cx).dashboard_measured.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(fixture.lanes[2].list.logical_scroll_top().item_ix == 0
                && distinct.contains(&(2, fixture.lanes[2].rows[0].key))
                && distinct.iter().all(|(rank, key)| *rank != 3 && fixture.lanes[*rank].rows.iter().any(|row| row.key == *key)),
                "Dashboard filter resets lane viewport and collapsed lane mounts no cards")?;
        }
        134 => {
            model.update(cx, |this, cx| {
                this.branch_picker = Some(BranchPickerFixture::new());
                this.query.update(cx, |input, cx| input.clear(cx));
                cx.notify();
            });
            let owner = model.downgrade();
            let first_focus = Cell::new(true);
            window.open_dialog(cx, move |dialog, window, cx| {
                let (content, viewport, cancel_input) = owner.upgrade().unwrap().update(cx, |this, cx| {
                    use native_branch_picker_ui::{FavoriteBranchRow, render_favorite_branch_picker_results};
                    let fixture = this.branch_picker.as_ref().unwrap();
                    let viewport = fixture.viewport.clone();
                    let input = this.query.clone();
                    if first_focus.replace(false) {
                        window.focus(&input.read(cx).focus_handle(cx), cx);
                    }
                    if !viewport.is_active() {
                        return (div().into_any_element(), viewport, input);
                    }
                    let raw = input.read(cx).query().to_owned();
                    viewport.sync_query(&raw);
                    let query = raw.trim().to_lowercase();
                    let rows = fixture.rows.iter().filter(|row| row.label.to_lowercase().contains(&query))
                        .map(|row| FavoriteBranchRow {
                            current: row.name == "topic-00" && !row.remote,
                            favorite: fixture.favorites.borrow().contains(&row.reference()),
                            branch: row.clone(),
                        }).collect::<Vec<_>>();
                    let rows = Rc::new(viewport.entries_for(rows));
                    let select_viewport = viewport.clone();
                    let select_input = input.clone();
                    let selected = fixture.selected.clone();
                    let favorites = fixture.favorites.clone();
                    let favorite_owner = owner.clone();
                    let tree_owner = owner.clone();
                    let body = div().w_full().h(px(280.)).flex().flex_col().gap_2()
                        .child(input.clone())
                        .child(render_favorite_branch_picker_results(
                            "fixture-branch-results", rows, &viewport, true, true,
                            move |row, window, cx| {
                                if select_input.update(cx, |input, cx| input.form_action_ready(window, cx))
                                    && select_viewport.can_select(&raw, select_input.read(cx).query())
                                {
                                    *selected.borrow_mut() = Some((row.name.clone(), row.remote));
                                }
                            },
                            move |row, _, cx| {
                                let mut favorites = favorites.borrow_mut();
                                let key = row.branch.reference();
                                if !favorites.remove(&key) { favorites.insert(key); }
                                let _ = favorite_owner.update(cx, |_, cx| cx.notify());
                            },
                            move |cx| { let _ = tree_owner.update(cx, |_, cx| cx.notify()); },
                            None,
                        )).into_any_element();
                    (body, viewport, input)
                });
                let close = viewport.clone();
                dialog.title("Fixture branch search").w(px(500.)).centered().on_ok(|_, _, _| false)
                    .on_cancel(move |_, window, cx| {
                        if !cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx)) { return false; }
                        viewport.close();
                        true
                    })
                    .on_close(move |_, _, _| close.close()).child(content)
            });
        }
        135 => {
            let dialog_active = window.has_active_dialog(cx);
            let view = model.read(cx);
            let fixture = view.branch_picker.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.viewport.take_rendered().into_iter().collect();
            check(dialog_active && view.query.read(cx).focus_handle(cx).is_focused(window)
                && distinct.contains(&0) && distinct.len() <= 12,
                "Favorite branch picker uses a focused Kit dialog and realizes only visible rows")?;
            println!("FAVORITE_BRANCH_PICKER_VIRTUAL rows=342 distinct_requested={}", distinct.len());
            let scroll = fixture.viewport.scroll_handle().0.borrow();
            let bounds = scroll.base_handle.bounds();
            // The first row is the Current heading and the second is HEAD.
            let x = bounds.origin.x + bounds.size.width - px(15.);
            let y = bounds.origin.y + px(45.);
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
        }
        136 => {
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            check(fixture.favorites.borrow().contains("topic-00") && fixture.selected.borrow().is_none(),
                "Clicking the star adds a favorite without selecting or switching the branch")?;
            fixture.viewport.scroll_handle().scroll_to_item_strict(346, gpui::ScrollStrategy::Bottom);
            fixture.viewport.take_rendered();
            model.update(cx, |_, cx| cx.notify());
        }
        137 => {
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            let scroll = fixture.viewport.scroll_handle().0.borrow();
            let bounds = scroll.base_handle.bounds();
            let h = scroll.last_item_size.unwrap().contents.height / 347.;
            let y = bounds.origin.y + scroll.base_handle.offset().y + h * 345. + h / 2.;
            let x = bounds.origin.x + px(25.);
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
        }
        138 => {
            use native_branch_picker_ui::{FavoriteBranchRow, BranchPickerEntry};
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            let entries = fixture.viewport.entries_for(fixture.rows.iter().map(|row| FavoriteBranchRow {
                branch: row.clone(), current: row.name == "topic-00" && !row.remote,
                favorite: fixture.favorites.borrow().contains(&row.reference()),
            }).collect());
            check(entries.len() == 346 && matches!(entries.last(),
                Some(BranchPickerEntry::Folder { key, collapsed: true, .. }) if key == "remote:origin")
                && fixture.selected.borrow().is_none(),
                "Clicking remote folder collapses only its descendant, not local refs or selection")?;
            fixture.viewport.scroll_handle().scroll_to_item_strict(345, gpui::ScrollStrategy::Bottom);
            model.update(cx, |_, cx| cx.notify());
        }
        139 => {
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            let scroll = fixture.viewport.scroll_handle().0.borrow();
            let bounds = scroll.base_handle.bounds();
            let h = scroll.last_item_size.unwrap().contents.height / 346.;
            let y = bounds.origin.y + scroll.base_handle.offset().y + h * 345. + h / 2.;
            let x = bounds.origin.x + px(25.);
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            fixture.viewport.scroll_handle().scroll_to_item_strict(346, gpui::ScrollStrategy::Bottom);
            fixture.viewport.take_rendered();
            model.update(cx, |_, cx| cx.notify());
        }
        140 => {
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.viewport.take_rendered().into_iter().collect();
            check(distinct.contains(&346) && distinct.len() <= 12,
                "Favorite branch picker reaches the last remote ref without realizing all 342")?;
            let scroll = fixture.viewport.scroll_handle().0.borrow();
            let bounds = scroll.base_handle.bounds();
            let height = scroll.last_item_size.unwrap().contents.height / 347.;
            let y = bounds.origin.y + scroll.base_handle.offset().y + height * 346. + height / 2.;
            let x = bounds.origin.x + bounds.size.width / 2.;
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
        }
        141 => {
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            check(fixture.selected.borrow().as_ref() == Some(&("origin/shared".to_owned(), true)),
                "Grouped picker selects exact remote identity despite same local short name")?;
            model.update(cx, |this, cx| {
                this.query.update(cx, |input, cx| input.set_query("topic-00", cx));
                cx.notify();
            });
        }
        142 => {
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.viewport.take_rendered().into_iter().collect();
            let scroll = fixture.viewport.scroll_handle().0.borrow();
            check(distinct.contains(&0) && scroll.base_handle.offset().y == px(0.),
                "Changing branch filter resets scrolled viewport to first matching ref")?;
            drop(scroll);
            key(window, cx, "enter");
        }
        143 => {
            check(window.has_active_dialog(cx), "Branch picker Enter cannot implicitly choose a ref or close")?;
            key(window, cx, "escape");
        }
        144 => {
            let dialog_active = window.has_active_dialog(cx);
            let fixture = model.read(cx).branch_picker.as_ref().unwrap();
            check(!dialog_active && !fixture.viewport.is_active(),
                "Branch picker Escape disarms deferred row callbacks")?;
            model.update(cx, |this, cx| {
                this.dashboard_measured = None;
                this.compared_files = Some(ComparedFilesFixture::new());
                cx.notify();
            });
        }
        145 => {
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            let center_count = distinct.iter().filter(|row| row.0).count();
            let sidebar_count = distinct.iter().filter(|row| !row.0).count();
            check(fixture.snapshot.files.len() == 128 && center_count <= 10 && sidebar_count <= 10
                && distinct.contains(&(true, 0)) && distinct.contains(&(false, 0)),
                "Both comparison surfaces use shared Kit rows and realize only viewport files")?;
            println!("COMPARE_FILES_VIRTUAL rows=128 viewport=240 center={center_count} sidebar={sidebar_count}");
            fixture.center_scroll.scroll_to_item_strict(127, gpui::ScrollStrategy::Bottom);
            fixture.requested.borrow_mut().clear();
            model.update(cx, |_, cx| cx.notify());
        }
        146 => {
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(distinct.contains(&(true, 127)) && !distinct.contains(&(false, 127)),
                "Central comparison can reach final file independently from sidebar viewport")?;
            let scroll = fixture.center_scroll.0.borrow();
            let bounds = scroll.base_handle.bounds();
            let row_h = scroll.last_item_size.unwrap().contents.height / 128.;
            let y = bounds.origin.y + scroll.base_handle.offset().y + row_h * 127. + row_h / 2.;
            let x = bounds.origin.x + px(100.);
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
        }
        147 => {
            use native_compared_file_ui::ComparedFileAction;
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            check(fixture.actions == vec![(true, 127, ComparedFileAction::Preview)],
                "Virtual compared file row dispatches exact final immutable index")?;
            let scroll = fixture.center_scroll.0.borrow();
            let bounds = scroll.base_handle.bounds();
            let row_h = scroll.last_item_size.unwrap().contents.height / 128.;
            let y = bounds.origin.y + scroll.base_handle.offset().y + row_h * 127. + row_h / 2.;
            let x = bounds.origin.x + bounds.size.width - px(22.);
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
        }
        148 => {
            use native_compared_file_ui::ComparedFileAction;
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            check(fixture.actions == vec![(true, 127, ComparedFileAction::Preview), (true, 127, ComparedFileAction::Original)],
                "Nested Original action never triggers the parent file preview")?;
            fixture.sidebar_scroll.scroll_to_item_strict(127, gpui::ScrollStrategy::Bottom);
            model.update(cx, |_, cx| cx.notify());
        }
        149 => {
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            let scroll = fixture.sidebar_scroll.0.borrow();
            let bounds = scroll.base_handle.bounds();
            let row_h = scroll.last_item_size.unwrap().contents.height / 128.;
            let y = bounds.origin.y + scroll.base_handle.offset().y + row_h * 127. + row_h / 2.;
            let x = bounds.origin.x + bounds.size.width - px(22.);
            drop(scroll);
            click(window, cx, f32::from(x), f32::from(y));
        }
        150 => {
            use native_compared_file_ui::ComparedFileAction;
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            check(fixture.actions.last() == Some(&(false, 127, ComparedFileAction::Original)) && fixture.actions.len() == 3,
                "Sidebar nested Original action shares exact comparison identity")?;
            let old = fixture.snapshot.clone();
            model.update(cx, |view, cx| {
                let fixture = view.compared_files.as_mut().unwrap();
                let mut replacement = (*fixture.snapshot).clone();
                replacement.files.truncate(2);
                fixture.snapshot = std::sync::Arc::new(replacement);
                check(!native_compared_file_ui::matches_comparison_snapshot(Some(&fixture.snapshot), &old),
                    "Replacing comparison rejects even a retained file index from old snapshot").unwrap();
                fixture.center_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                fixture.sidebar_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                fixture.requested.borrow_mut().clear();
                cx.notify();
            });
        }
        151 => {
            let fixture = model.read(cx).compared_files.as_ref().unwrap();
            let distinct: std::collections::HashSet<_> = fixture.requested.borrow().iter().copied().collect();
            check(distinct.contains(&(true, 0)) && distinct.contains(&(false, 0))
                && distinct.iter().all(|(_, index)| *index < 2),
                "Replacement comparison resets both independent viewports and rejects obsolete indices")?;
        }
        152 => {
            model.update(cx, |view, cx| {
                view.compared_files = None;
                view.graph_ref_menu_fixture = true;
                cx.notify();
            });
        }
        153 | 156 => {
            let position = point(px(if step == 153 { 50. } else { 250. }), px(23.));
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent {
                position, modifiers: Modifiers::default(), pressed_button: None,
            }), cx);
            window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent {
                position, button: MouseButton::Right, modifiers: Modifiers::default(), click_count: 1, first_mouse: false,
            }), cx);
            window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent {
                position, button: MouseButton::Right, modifiers: Modifiers::default(), click_count: 1,
            }), cx);
        }
        154 => {
            check(model.read(cx).graph_ref_menu_openings == vec!["tag"], "Nested Graph ref right click opens only ref menu")?;
            key(window, cx, "down");
            key(window, cx, "enter");
        }
        155 => {
            check(model.read(cx).graph_ref_menu_actions == vec!["tag"], "Graph ref menu keyboard action does not invoke commit menu")?;
        }
        157 => {
            check(model.read(cx).graph_ref_menu_openings == vec!["tag", "commit"], "Commit subject right click opens only commit menu")?;
            key(window, cx, "down");
            key(window, cx, "enter");
        }
        158 => {
            check(model.read(cx).graph_ref_menu_actions == vec!["tag", "commit"], "Graph ref and commit menus dispatch independent targets")?;
        }
        159 => {
            click(window, cx, 150., 23.);
        }
        160 => {
            let view = model.read(cx);
            check(view.graph_ref_menu_openings == vec!["tag","commit","overflow"] && view.graph_ref_menu_actions == vec!["tag","commit"],
                "Overflow button opens only its menu, never previews the parent commit")?;
            key(window,cx,"down");
            key(window,cx,"right");
        }
        161 => {
            key(window,cx,"down");
            key(window,cx,"enter");
        }
        162 => {
            check(model.read(cx).graph_ref_menu_actions == vec!["tag","commit","overflow-last"],
                "Overflow submenu dispatches the exact hidden ref action")?;
        }
        _ => return Err("unexpected fixture step".into()),
    }
    Ok(())
}

fn main() {
    let exit = Rc::new(Cell::new(1));
    let result = exit.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            native_ui_theme::install_alera_dark_theme(cx);
            let bounds = Bounds::centered(None, size(px(1000.), px(600.)), cx);
            let (handle, model) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                |_, cx| {
                    cx.new(|cx| Harness {
                        row_clicks: 0,
                        child_clicks: 0,
                        disabled_clicks: 0,
                        drag_clicks: 0,
                        dropped: Vec::new(),
                        popup_open: false,
                        popup_changes: Vec::new(),
                        dialog_confirmed: Rc::new(Cell::new(0)),
                        dialog_cancelled: Rc::new(Cell::new(0)),
                        dialog_closed: Rc::new(Cell::new(0)),
                        resize_width: 240.,
                        resize_start: None,
                        resize_finishes: 0,
                        panes: fixture_panes(),
                        pane_generation: 1,
                        pane_drops: 0,
                        rejected_drops: 0,
                        menu_openings: 0,
                        menu_actions: Vec::new(),
                        menu_disabled_actions: 0,
                        bench: None,
                        bench_renders: 0,
                        bench_times: Vec::new(),
                        virtual_list: false,
                        git_virtual: None,
                        project_virtual: None,
                        search_virtual: None,
                        history_measured: None,
                        transcript_measured: None,
                        dashboard_measured: None,
                        branch_picker: None,
                        compared_files: None,
                        graph_ref_menu_fixture: false,
                        graph_ref_menu_openings: Vec::new(),
                        graph_ref_menu_actions: Vec::new(),
                        project_virtual_scroll: gpui_kit::base::VirtualListScrollHandle::new(),
                        virtual_count: 1024,
                        virtual_row_height: 24.,
                        virtual_scroll: gpui::UniformListScrollHandle::new(),
                        virtual_ranges: Rc::new(RefCell::new(Vec::new())),
                        virtual_clicked: None,
                        query: cx.new(QuickOpenInput::new),
                        prompt: cx.new(QuickOpenInput::profile_multiline),
                    })
                },
            )
            .expect("create hidden smoke window");
            // Hidden Windows windows defer their requested placement.
            handle
                .update(cx, |_, window, _| window.resize(size(px(1000.), px(600.))))
                .expect("resize hidden smoke window");
            cx.spawn(async move |cx| {
                for index in 0..=162 {
                    // Separate event batches to allow GPUI subscriptions and
                    // focus / Popover changes to flush before the next check.
                    cx.background_executor()
                        .timer(Duration::from_millis(60))
                        .await;
                    match handle.update(cx, |_, window, cx| step(index, &model, window, cx)) {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            eprintln!("{error}");
                            let _ = cx.update(|cx| cx.quit());
                            return;
                        }
                        Err(error) => {
                            eprintln!("window update failed: {error}");
                            let _ = cx.update(|cx| cx.quit());
                            return;
                        }
                    }
                }
                println!("KIT_COMPONENT_SMOKE PASS");
                result.set(0);
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    std::process::exit(exit.get());
}
