//! Native interaction smoke for the production comparison find toolbar.
extern crate gpui_kit as gpui;
#[path = "../src/native_git_compare_find_ui.rs"]
mod native_git_compare_find_ui;
#[path = "../src/native_git_compare_viewport.rs"]
mod native_git_compare_viewport;
#[path = "../src/native_ui_theme.rs"]
mod native_ui_theme;
#[path = "../src/quick_open_ui.rs"]
mod quick_open_ui;
#[path = "../src/win_ime.rs"]
mod win_ime;

use alera_gpui_desktop::git_compare_search::{CompareFindLane, CompareSearchDocument};
use alera_gpui_desktop::git_file_split_diff::*;
use alera_gpui_desktop::native_i18n::UiLocale;
use alera_gpui_desktop::visual_tokens::{BG, BORDER};
use gpui::Focusable;
use gpui::{
    div, point, prelude::*, px, rgb, size, App, Bounds, Context, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render, Window, WindowBounds,
    WindowOptions,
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
    fn new(document: CompareSearchDocument, full: bool, window: &mut Window, cx: &mut App) -> Self {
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
                owner: CompareViewportOwner::Pinned(1),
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
    modes: Vec<Mode>,
    active: usize,
    find: CompareFindUi,
    rendered: Rc<RefCell<Vec<usize>>>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = &self.modes[self.active];
        let viewport = mode.viewport.clone();
        self.find.refresh(&viewport, window, cx);
        let document = mode.document.clone();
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
        bind_compare_find_actions(root, &self.find, &viewport, cx)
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
    let position = point(bounds.left() + px(100.), bounds.top() + px(80.));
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

fn modes(window: &mut Window, cx: &mut App) -> Vec<Mode> {
    let mut old: Vec<_> = (0..200).map(|i| format!("line {i}")).collect();
    old[80] = format!("{} needle \u{4e2d}\u{1f600}", "x".repeat(500));
    old[150] = "let needle = 1;".into();
    let mut new = old.clone();
    new[5] = "modified line".into();
    new[150] = "let NEEDLE = 2;".into();
    let patch = format!(
        "@@ -6 +6 @@\n-{}\n+{}\n@@ -151 +151 @@\n-{}\n+{}\n",
        old[5], new[5], old[150], new[150]
    );
    let diff = align_git_file_patch(&patch);
    let full =
        expand_git_patch_to_full_file(&patch, &(old.join("\n") + "\n"), &(new.join("\n") + "\n"))
            .unwrap();
    [
        (
            CompareSearchDocument::Split(Arc::new(full.rows.clone())),
            true,
        ),
        (
            CompareSearchDocument::Split(Arc::new(diff.rows.clone())),
            false,
        ),
        (
            CompareSearchDocument::Patch(Arc::new(
                project_unified_patch(&patch, &diff.rows).unwrap(),
            )),
            false,
        ),
        (
            CompareSearchDocument::Unified(Arc::new(flatten_full_file_rows(&full))),
            true,
        ),
    ]
    .into_iter()
    .map(|(doc, full)| Mode::new(doc, full, window, cx))
    .collect()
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
                    let modes = modes(window, cx);
                    cx.new(|cx| Harness {
                        modes,
                        active: 0,
                        find: CompareFindUi::new(UiLocale::English, cx),
                        rendered: Default::default(),
                    })
                },
            )
            .expect("create hidden find comparison window");
            handle
                .update(cx, |_, window, _| window.resize(size(px(900.), px(460.))))
                .expect("resize find window");
            cx.spawn(async move |cx| {
                for frame in 0..14 {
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
                        } else if matches!(index, 2 | 3 | 4 | 7 | 9) {
                            let chord = match index {
                                4 => "shift-enter",
                                9 => "escape",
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
