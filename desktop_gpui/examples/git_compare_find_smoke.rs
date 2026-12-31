//! Native interaction smoke for the production comparison find toolbar.
extern crate gpui_kit as gpui;
#[path = "../src/native_git_compare_find_ui.rs"]
mod native_git_compare_find_ui;
#[path = "../src/native_compared_file_ui.rs"]
mod native_compared_file_ui;
#[path = "../src/native_components.rs"]
mod native_components;
#[path = "../src/native_ui_icons.rs"]
mod native_ui_icons;
#[path = "../src/native_file_icons.rs"]
mod native_file_icons;
#[path = "../src/native_git_compare_viewport.rs"]
mod native_git_compare_viewport;
#[path = "../src/native_ui_theme.rs"]
mod native_ui_theme;
#[path = "../src/native_ui_language.rs"]
mod native_ui_language;
#[path = "../src/quick_open_ui.rs"]
mod quick_open_ui;
#[path = "../src/win_ime.rs"]
mod win_ime;

use alera_gpui_desktop::git_branch_compare::{
    compare_commit_files, diff_compared_file, full_compared_file, BranchFileComparison,
    CommittedFileProjection,
};
use alera_gpui_desktop::git_compare_search::{CompareFindLane, CompareSearchDocument};
use native_compared_file_ui::{compared_file_row, ComparedFileAction, COMPARED_FILE_ROW_HEIGHT};
use alera_gpui_desktop::git_file_split_diff::*;
use alera_gpui_desktop::native_i18n::UiLocale;
use alera_gpui_desktop::visual_tokens::{BG, BORDER};
use gpui::Focusable;
use gpui::{
    div, point, prelude::*, px, rgb, size, App, Bounds, Context, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions,
};
use gpui_kit::base::ScrollbarHandle;
use native_git_compare_find_ui::{
    bind_compare_find_actions, render_compare_find_toolbar, CompareFindUi,
};
use native_git_compare_viewport::{
    install_compare_key_bindings, measure_compare_code_width, render_compare_body,
    render_compare_fold_row, render_searchable_compare_cell, CompareViewport, CompareViewportKey,
    CompareViewportOwner, COMPARE_DIVIDER, COMPARE_ROW_HEIGHT,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

struct Mode {
    document: CompareSearchDocument,
    viewport: CompareViewport,
}

impl Mode {
    fn new(document: CompareSearchDocument, full: bool, owner: CompareViewportOwner, window: &mut Window, cx: &mut App) -> Self {
        let split = matches!(&document, CompareSearchDocument::Split(_));
        let (count, changes, folds, kinds, width) = match &document {
            CompareSearchDocument::Split(rows) => (
                rows.len(),
                split_change_starts(rows),
                if full {
                    split_context_folds(rows)
                } else {
                    Vec::new()
                },
                split_overview_kinds(rows),
                measure_compare_code_width(
                    rows.iter()
                        .flat_map(|row| [&row.old, &row.new].into_iter().flatten()),
                    window,
                ),
            ),
            CompareSearchDocument::Unified(rows) => (
                rows.len(),
                unified_change_starts(rows),
                unified_context_folds(rows),
                unified_overview_kinds(rows),
                measure_compare_code_width(rows.iter(), window),
            ),
            CompareSearchDocument::Patch(rows) => (
                rows.len(),
                patch_change_starts(rows),
                Vec::new(),
                patch_overview_kinds(rows),
                measure_compare_code_width(rows.iter().map(|row| &row.cell), window),
            ),
        };
        let viewport = CompareViewport::new(
            CompareViewportKey {
                owner,
                full,
                split,
            },
            changes,
            width,
            count,
            folds,
            kinds,
            cx.focus_handle(),
        )
        .with_search_document(document.clone());
        Self { document, viewport }
    }
}

struct Harness {
    snapshot: Arc<BranchFileComparison>,
    modes: Vec<Mode>,
    active: usize,
    find: CompareFindUi,
    rendered: Rc<RefCell<Vec<usize>>>,
    files_scroll: UniformListScrollHandle,
    original_requests: usize,
    paged_index: Option<Arc<PagedFullFileIndex>>,
    paged_page: usize,
    paged_split: bool,
}

impl Harness {
    fn install_paged_mode(&mut self, page: usize, split: bool, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.paged_index.as_ref().expect("paged test index");
        let view = index.page(page, || Ok(())).unwrap().view;
        let doc = if split {
            CompareSearchDocument::Split(Arc::new(view.rows))
        } else {
            CompareSearchDocument::Unified(Arc::new(flatten_full_file_rows(&view)))
        };
        self.paged_page = page;
        self.paged_split = split;
        self.modes[self.active] = Mode::new(doc, true, CompareViewportOwner::Graph(1), window, cx);
        self.rendered.borrow_mut().clear();
        cx.notify();
    }

    fn select_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.snapshot.files.len() && index != self.active / 4 {
            self.active = index * 4 + self.active % 4;
            self.paged_index = None;
            self.find.retire();
            self.find = CompareFindUi::new(UiLocale::English, cx);
            self.rendered.borrow_mut().clear();
            cx.notify();
        }
    }
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = self.modes[self.active].viewport.clone();
        if let Some(index) = self.paged_index.clone() {
            if let Some(target) = self.find.refresh_paged(index, self.paged_page, &viewport, window, cx) {
                cx.defer_in(window, move |this, window, cx| {
                    if this.paged_page != target && this.find.wants_page(Some(target), cx) {
                        this.install_paged_mode(target, this.paged_split, window, cx);
                    }
                });
            }
        } else {
            self.find.refresh(&viewport, window, cx);
        }
        let document = self.modes[self.active].document.clone();
        let display = viewport.rows();
        let rendered = self.rendered.clone();
        let owner = cx.entity_id();
        let view = viewport.clone();
        let list = gpui::uniform_list(
            format!("find-smoke-{}", self.active),
            display.len(),
            move |range, _, _| {
                range
                    .filter_map(|index| {
                        let source = match *display.get(index)? {
                            CompareDisplayRow::Source(source) => source,
                            CompareDisplayRow::Fold {
                                start,
                                len,
                                expanded,
                            } => {
                                let view = view.clone();
                                return Some(render_compare_fold_row(
                                    format!("find-smoke-fold-{start}"),
                                    "Fold".into(),
                                    len,
                                    expanded,
                                    move |_, _, cx| {
                                        view.toggle_fold(start);
                                        cx.notify(owner);
                                    },
                                ));
                            }
                        };
                        rendered.borrow_mut().push(source);
                        let cell = |cell, lane, unified| {
                            render_searchable_compare_cell(
                                cell,
                                &view.horizontal,
                                unified,
                                &view.search_ranges(source, lane),
                            )
                        };
                        Some(match &document {
                            CompareSearchDocument::Split(rows) => {
                                let row = &rows[source];
                                if let Some(label) = &row.label {
                                    div()
                                        .h(px(COMPARE_ROW_HEIGHT))
                                        .child(label.clone())
                                        .into_any_element()
                                } else {
                                    div()
                                        .h(px(COMPARE_ROW_HEIGHT))
                                        .flex()
                                        .items_center()
                                        .child(cell(row.old.as_ref(), CompareFindLane::Left, false))
                                        .child(
                                            div()
                                                .w(px(COMPARE_DIVIDER))
                                                .h_full()
                                                .flex_shrink_0()
                                                .bg(rgb(BORDER)),
                                        )
                                        .child(cell(
                                            row.new.as_ref(),
                                            CompareFindLane::Right,
                                            false,
                                        ))
                                        .into_any_element()
                                }
                            }
                            CompareSearchDocument::Unified(rows) => {
                                cell(Some(&rows[source]), CompareFindLane::Unified, true)
                            }
                            CompareSearchDocument::Patch(rows) => {
                                cell(Some(&rows[source].cell), CompareFindLane::Unified, true)
                            }
                        })
                    })
                    .collect::<Vec<_>>()
            },
        );
        let root = div()
            .id("find-smoke-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(render_compare_find_toolbar(
                &self.find,
                &viewport,
                "smoke",
                UiLocale::English,
                window,
                cx,
            ))
            .child(render_compare_body(list, &viewport, "find-smoke", owner));
        let snapshot = self.snapshot.clone();
        let selected = self.active / 4;
        let weak = cx.entity().downgrade();
        let files = gpui::uniform_list("graph-smoke-files", snapshot.files.len(), move |range, _, _| {
            range.filter_map(|index| {
                let file = snapshot.files.get(index)?;
                let weak = weak.clone();
                Some(compared_file_row(UiLocale::default(), index, file, selected == index, true, true, move |action, _, cx| {
                    let _ = weak.update(cx, |this, cx| match action {
                        ComparedFileAction::Preview => this.select_file(index, cx),
                        ComparedFileAction::Original => this.original_requests += 1,
                    });
                }))
            }).collect::<Vec<_>>()
        }).track_scroll(&self.files_scroll).size_full();
        div().size_full().flex()
            .child(div().w(px(180.)).h_full().flex_shrink_0()
                .border_r_1().border_color(rgb(BORDER)).child(files))
            .child(div().flex_1().min_w_0().h_full()
                .child(bind_compare_find_actions(root, &self.find, &viewport, cx)))
    }
}

fn require(value: bool, message: &str) -> Result<(), String> {
    if value {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn click_body(view: &CompareViewport, window: &mut Window, cx: &mut App) {
    let bounds = view.horizontal.viewport_bounds();
    click_at(point(bounds.left() + px(100.), bounds.top() + px(80.)), window, cx);
}

fn click_at(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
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

fn modes(window: &mut Window, cx: &mut App) -> (Arc<BranchFileComparison>, Vec<Mode>) {
    use git2::{Repository, Signature};
    use std::path::Path;
    let fixture = tempfile::tempdir().expect("isolated Git smoke fixture");
    let root = fixture.path();
    let repo = Repository::init(root).expect("init Git fixture");
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    let mut old: Vec<_> = (0..200).map(|i| format!("line {i}")).collect();
    old[80] = format!("{} needle \u{4e2d}\u{1f600}", "x".repeat(500));
    old[150] = "let needle = 1;".into();
    let mut new = old.clone();
    new[5] = "modified line".into();
    new[150] = "let NEEDLE = 2;".into();
    let commit = |first: &[String], second: &str, subject: &str| {
        std::fs::write(root.join("a.txt"), first.join("\n") + "\n").unwrap();
        std::fs::write(root.join("b.txt"), second).unwrap();
        let mut index = repo.index().unwrap();
        for path in ["a.txt", "b.txt"] {
            index.add_path(Path::new(path)).unwrap();
        }
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = Signature::now("Smoke", "smoke@example.invalid").unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        let parents = parent.iter().collect::<Vec<_>>();
        let oid = repo.commit(Some("HEAD"), &sig, &sig, subject, &tree, &parents).unwrap();
        index.write().unwrap();
        oid
    };
    commit(&old, "secondary old\n", "base");
    let target = commit(&new, "second_unique\n", "change two files");
    let index_before = std::fs::read(repo.path().join("index")).unwrap();
    std::fs::write(root.join("a.txt"), "live worktree needle\n").unwrap();
    std::fs::write(root.join("b.txt"), "live worktree needle\n").unwrap();
    let snapshot = Arc::new(compare_commit_files(root, &target.to_string()).unwrap());
    assert_eq!(snapshot.files.len(), 2);
    assert_eq!(snapshot.files[0].display_path(), "a.txt");
    assert_eq!(snapshot.files[1].display_path(), "b.txt");
    let mut modes = Vec::new();
    for index in 0..snapshot.files.len() {
        let patch = diff_compared_file(root, &snapshot, index).unwrap();
        let full = full_compared_file(root, &snapshot, index, &patch);
        assert!(!patch.contains("live worktree"));
        assert!(!patch.contains(if index == 0 { "second_unique" } else { "let NEEDLE" }));
        let projection = CommittedFileProjection::new(&patch, full);
        assert!(projection.full_error.is_none(), "{:?}", projection.full_error);
        let owner = CompareViewportOwner::Graph(index as u64 + 1);
        for (doc, full) in [
            (CompareSearchDocument::Split(projection.full_rows.unwrap()), true),
            (CompareSearchDocument::Split(projection.split_rows.unwrap()), false),
            (CompareSearchDocument::Patch(projection.structured.unwrap()), false),
            (CompareSearchDocument::Unified(projection.full_unified_rows.unwrap()), true),
        ] {
            modes.push(Mode::new(doc, full, owner, window, cx));
        }
    }
    assert_eq!(std::fs::read(repo.path().join("index")).unwrap(), index_before);
    assert_eq!(repo.head().unwrap().target(), Some(target));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "live worktree needle\n");
    println!("PASS real committed Git fixture, two files and immutable source projections");
    (snapshot, modes)
}


fn step(
    index: usize,
    this: &mut Harness,
    window: &mut Window,
    cx: &mut Context<Harness>,
) -> Result<(), String> {
    let view = this.modes[this.active].viewport.clone();
    let hidden = match &this.modes[this.active].document {
        CompareSearchDocument::Split(rows) => rows.iter().position(|row| {
            row.old
                .as_ref()
                .is_some_and(|cell| cell.line == 81 && cell.text.contains("needle"))
        }),
        CompareSearchDocument::Unified(rows) => rows
            .iter()
            .position(|cell| cell.line == 81 && cell.text.contains("needle")),
        CompareSearchDocument::Patch(_) => None,
    };
    match index {
        0 => {
            require(!this.find.is_visible(), "find unexpectedly visible")?;
            require(view.rows().len() < 40, "full file did not fold context")?;
        }
        1 => {
            require(
                this.find.is_visible(),
                "Ctrl+F did not open production find toolbar",
            )?;
            require(
                this.find.input.focus_handle(cx).is_focused(window),
                "native find field not focused",
            )?;
        }
        2 => {
            require(
                view.search_count() == (1, 3),
                "full split query did not find hidden and changed rows",
            )?;
            require(
                this.rendered.borrow().contains(&hidden.unwrap()),
                "hidden search result not rendered",
            )?;
            require(
                view.rows()[view.display_for_source(hidden.unwrap()).unwrap()]
                    == CompareDisplayRow::Source(hidden.unwrap()),
                "match fold not opened",
            )?;
            require(
                view.horizontal.offset().x < px(-100.),
                "long line match did not scroll into view",
            )?;
            require(
                view.search_ranges(hidden.unwrap(), CompareFindLane::Left)
                    == vec![(501..507, true)],
                "left UTF-8 search range wrong",
            )?;
            require(
                view.search_ranges(hidden.unwrap(), CompareFindLane::Right)
                    == vec![(501..507, true)],
                "shared context not highlighted in both panes",
            )?;
            println!("PASS production Ctrl+F, input focus, folded result reveal, long-line horizontal reveal");
        }
        3 => require(
            view.search_count() == (2, 3),
            "Enter did not select second result",
        )?,
        4 => require(
            view.search_count() == (3, 3),
            "Enter did not select right-side result",
        )?,
        5 => {
            require(
                view.search_count() == (2, 3),
                "Shift+Enter did not select previous result",
            )?;
            this.active = 1;
            cx.notify();
        }
        6 => {
            require(
                view.search_count() == (1, 2),
                "split diff-only query not retained or scoped correctly",
            )?;
            require(
                this.find.input.read(cx).query() == "needle",
                "query not preserved after layout toggle",
            )?;
            this.active = 2;
            cx.notify();
        }
        7 => require(
            view.search_count() == (1, 2),
            "unified patch query not retained",
        )?,
        8 => {
            require(
                view.search_count() == (2, 2),
                "unified patch Enter navigation failed",
            )?;
            this.active = 3;
            cx.notify();
        }
        9 => {
            require(
                view.search_count() == (1, 3),
                "unified full query did not include unchanged rows",
            )?;
            println!("PASS search counts and retained query across all four comparison modes");
        }
        10 => {
            require(
                !this.find.is_visible(),
                "Escape did not close production search",
            )?;
            require(
                view.search_count() == (0, 0),
                "closing search left active highlights",
            )?;
            require(
                this.find.input.read(cx).query() == "needle",
                "close discarded query",
            )?;
        }
        11 => {
            require(
                this.find.is_visible() && view.search_count() == (1, 3),
                "reopen did not restore find query",
            )?;
            this.find.input.update(cx, |input, cx| {
                input.set_query("\u{4e2d}\u{1f600}", cx);
            });
        }
        12 => {
            require(view.search_count() == (1, 1), "Unicode query not found")?;
            require(
                view.search_ranges(hidden.unwrap(), CompareFindLane::Unified)
                    == vec![(508..515, true)],
                "Unicode match did not use original UTF-8 coordinates",
            )?;
            println!("PASS Esc / reopen and Unicode query");
        }
        13 => {
            require(this.active == 7, "file row did not select second committed file and retain mode")?;
            require(this.original_requests == 0, "file selection unexpectedly invoked original action")?;
            require(!this.find.is_visible() && this.find.input.read(cx).query().is_empty(),
                "file switch retained previous file's search state")?;
            require(view.search_count() == (0, 0), "previous file's hits leaked into second file")?;
            this.find.show(window, cx);
            this.find.input.update(cx, |input, cx| input.set_query("needle", cx));
        }
        14 => {
            require(view.search_count() == (0, 0), "first file's matches leaked into second file")?;
            this.find.input.update(cx, |input, cx| input.set_query("second_unique", cx));
        }
        15 => {
            require(view.search_count() == (1, 1), "second file's unique search result missing")?;
            require(view.horizontal.viewport_bounds().size.width > px(200.),
                "narrow comparison viewport collapsed")?;
            println!("PASS native file-list click, retained mode, isolated search, narrow viewport");
        }
        16 => {
            require(this.active == 3, "return to first file did not retain full unified layout")?;
            require(!this.find.is_visible() && this.find.input.read(cx).query().is_empty(),
                "return to first file restored stale query")?;
            require(view.search_count() == (0, 0), "stale first-file highlights survived switching")?;
            require(this.original_requests == 0, "row click invoked wrong action")?;
            println!("PASS return to first file with clean search state");
        }
        17 => {
            let mut before: Vec<_> = (1..=1600).map(|line| format!("context {line}")).collect();
            before[11] = "unique marker".into();
            before[519] = "prefix needle".into();
            before[1029] = "let needle = 1;".into();
            let mut after = before.clone();
            after[1029] = "let NEEDLE = 2;".into();
            let old = before.join("\n") + "\n";
            let new = after.join("\n") + "\n";
            let patch = "@@ -1030 +1030 @@\n-let needle = 1;\n+let NEEDLE = 2;\n";
            this.paged_index = Some(Arc::new(build_paged_full_file_index(patch, &old, new, || Ok(())).unwrap()));
            this.install_paged_mode(0, true, window, cx);
            this.find.show(window, cx);
        }
        18 => {
            this.find.input.update(cx, |input, cx| input.set_query("needle", cx));
        }
        21 => {
            require(this.paged_page == 1, "global search did not jump from an empty first page")?;
            require(view.search_count() == (1, 1), "first global hit not active")?;
            require(view.search_ranges(7, CompareFindLane::Left) == vec![(7..13, true)], "first page left match is wrong")?;
            require(view.search_ranges(7, CompareFindLane::Right) == vec![(7..13, true)], "shared context not highlighted")?;
            require(this.find.input.focus_handle(cx).is_focused(window), "page jump lost search focus")?;
            println!("PASS native paged global find automatic jump and both-lane highlight");
        }
        24 => {
            require(this.paged_page == 2, "Enter failed to jump to next matching page")?;
            require(view.search_count() == (1, 2), "first changed-lane hit not active")?;
            let CompareSearchDocument::Split(rows) = &this.modes[this.active].document else { return Err("expected split rows".into()); };
            let source = rows.iter().position(|row| row.old.as_ref().is_some_and(|cell| cell.line == 1030 && cell.kind == GitDiffCellKind::Removed))
                .ok_or("missing committed old line")?;
            require(view.search_ranges(source, CompareFindLane::Left) == vec![(4..10, true)], "left changed-lane highlight wrong")?;
            require(this.find.search_summary(&view, UiLocale::English) == ("2/3".into(), true), "global count wrong on second page")?;
        }
        26 => {
            require(this.paged_page == 2 && view.search_count() == (2, 2), "second changed-lane hit not active")?;
            let CompareSearchDocument::Split(rows) = &this.modes[this.active].document else { return Err("expected split rows".into()); };
            let source = rows.iter().position(|row| row.new.as_ref().is_some_and(|cell| cell.line == 1030 && cell.kind == GitDiffCellKind::Added))
                .ok_or("missing committed new line")?;
            require(view.search_ranges(source, CompareFindLane::Right) == vec![(4..10, true)], "right changed-lane highlight wrong")?;
            require(this.find.search_summary(&view, UiLocale::English) == ("3/3".into(), true), "global count wrong on third hit")?;
            this.install_paged_mode(2, false, window, cx);
        }
        28 => {
            require(view.search_count() == (2, 2), "global ordinal lost on unified layout")?;
            let CompareSearchDocument::Unified(rows) = &this.modes[this.active].document else { return Err("expected unified rows".into()); };
            let source = rows.iter().position(|cell| cell.line == 1030 && cell.kind == GitDiffCellKind::Added)
                .ok_or("missing unified committed new line")?;
            require(view.search_ranges(source, CompareFindLane::Unified) == vec![(4..10, true)], "unified replacement hit wrong")?;
            require(this.find.search_summary(&view, UiLocale::English) == ("3/3".into(), true), "global ordinal changed on layout switch")?;
            require(this.find.input.read(cx).query() == "needle", "paged layout lost search term")?;
        }
        30 => {
            require(view.search_count() == (1, 2), "Shift+Enter did not select previous lane")?;
        }
        32 => {
            require(this.paged_page == 1 && view.search_count() == (1, 1), "Shift+Enter did not jump across pages")?;
            println!("PASS native paged Enter / Shift+Enter, layout ordinal, precise lane ranges");
        }
        33 => {
            require(!this.find.is_visible(), "paged Escape did not close search")?;
            require(view.search_count() == (0, 0), "paged Escape left highlights")?;
            println!("PASS native paged find closes cleanly");
        }
        34 => {
            // Force repeated renders of distinct terms while the initial
            // worker still owns its slot. Only the final term may navigate.
            this.find.show(window, cx);
            let index = this.paged_index.as_ref().unwrap().clone();
            for i in 0..128 {
                this.find.input.update(cx, |input, cx| input.set_query(&format!("obsolete-{i}"), cx));
                require(this.find.refresh_paged(index.clone(), this.paged_page, &view, window, cx).is_none(),
                    "obsolete query initiated a page jump")?;
            }
            this.find.input.update(cx, |input, cx| input.set_query("unique marker", cx));
            this.find.refresh_paged(index, this.paged_page, &view, window, cx);
            cx.notify();
        }
        38 => {
            require(this.paged_page == 0, "rapid query burst did not jump to final target")?;
            require(this.find.search_summary(&view, UiLocale::English) == ("1/1".into(), true),
                "stale query count survived burst")?;
            require(view.search_ranges(11, CompareFindLane::Unified) == vec![(0..13, true)],
                "latest query highlight incorrect")?;
            let previous = this.find.clone();
            let index = this.paged_index.as_ref().unwrap().clone();
            previous.input.update(cx, |input, cx| input.set_query("needle", cx));
            previous.refresh_paged(index, this.paged_page, &view, window, cx);
            this.select_file(1, cx);
            previous.show(window, cx);
            require(!previous.is_visible(), "retired listener reopened old find")?;
            require(!previous.wants_page(Some(1), cx), "retired find requested a stale page")?;
            println!("PASS 128-query burst, final highlight and retired owner protection");
        }
        41 => {
            require(this.active == 7 && this.paged_index.is_none(), "old search switched the new file")?;
            require(!this.find.is_visible() && this.find.input.read(cx).query().is_empty(),
                "retired search leaked into new file")?;
            require(view.search_count() == (0, 0), "retired highlights leaked into new file")?;
            println!("PASS native file switch during active full-file scan");
        }
        _ => {}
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
            install_compare_key_bindings(cx);
            native_ui_theme::install_alera_dark_theme(cx);
            let bounds = Bounds::centered(None, size(px(900.), px(460.)), cx);
            let (handle, model) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let (snapshot, modes) = modes(window, cx);
                    cx.new(|cx| Harness {
                        snapshot,
                        modes,
                        active: 0,
                        find: CompareFindUi::new(UiLocale::English, cx),
                        rendered: Default::default(),
                        files_scroll: UniformListScrollHandle::new(),
                        original_requests: 0,
                        paged_index: None,
                        paged_page: 0,
                        paged_split: true,
                    })
                },
            )
            .expect("create hidden find comparison window");
            handle
                .update(cx, |_, window, _| window.resize(size(px(900.), px(460.))))
                .expect("resize find window");
            cx.spawn(async move |cx| {
                for frame in 0..43 {
                    let index = if frame >= 2 { frame - 1 } else { frame };
                    cx.background_executor()
                        .timer(Duration::from_millis(180))
                        .await;
                    match handle.update(cx, |_, window, cx| {
                        window.draw(cx).clear(cx);
                        // Hidden window mounts the Input during this draw. Its deferred
                        // focus handoff runs after this update returns.
                        if frame == 1 {
                            return Ok::<(), String>(());
                        }
                        model.update(cx, |this, cx| step(index, this, window, cx))?;
                        if index == 0 || index == 10 {
                            let model = model.read(cx);
                            let view = model.modes[model.active].viewport.clone();
                            click_body(&view, window, cx);
                            require(
                                view.focus.is_focused(window),
                                "click did not focus comparison viewport",
                            )?;
                            window.draw(cx).clear(cx);
                            // Hidden window mounts the Input during this draw. Its deferred
                            // focus handoff runs after this update returns.
                            if frame == 1 {
                                return Ok::<(), String>(());
                            }
                            window
                                .dispatch_keystroke(gpui::Keystroke::parse("ctrl-f").unwrap(), cx);
                        } else if index == 1 {
                            for key in ["n", "e", "e", "d", "l", "e"] {
                                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                            }
                        } else if index == 12 || index == 15 {
                            let position = {
                                let this = model.read(cx);
                                let bounds = this.files_scroll.0.borrow().base_handle.bounds();
                                let row = if index == 12 { 1. } else { 0. };
                                point(bounds.left() + px(50.),
                                    bounds.top() + px(COMPARED_FILE_ROW_HEIGHT * (row + 0.5)))
                            };
                            click_at(position, window, cx);
                            if index == 12 {
                                window.resize(size(px(700.), px(420.)));
                            }
                        } else if matches!(index, 2 | 3 | 4 | 7 | 9 | 21 | 24 | 28 | 30 | 32) {
                            let chord = match index {
                                4 | 28 | 30 => "shift-enter",
                                9 | 32 => "escape",
                                _ => "enter",
                            };
                            window.dispatch_keystroke(gpui::Keystroke::parse(chord).unwrap(), cx);
                        }
                        Ok::<(), String>(())
                    }) {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            eprintln!("step {index}: {error}");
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
                println!("GIT_COMPARE_FIND_SMOKE PASS");
                result.set(0);
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    std::process::exit(exit.get());
}
