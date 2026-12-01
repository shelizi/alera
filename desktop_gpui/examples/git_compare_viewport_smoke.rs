//! Opt-in Windows native smoke using the production Diff viewport renderer.
extern crate gpui_kit as gpui;
use gpui_kit::component::Disableable as _;

#[path = "../src/native_git_compare_viewport.rs"]
mod native_git_compare_viewport;
#[path = "../src/native_ui_theme.rs"]
mod native_ui_theme;

use alera_gpui_desktop::git_file_split_diff::{
    align_git_file_patch, expand_git_patch_to_full_file, patch_change_starts, patch_overview_kinds,
    project_unified_patch, split_change_starts, split_context_folds, split_overview_kinds,
    CompareDisplayRow, GitSplitDiffRow, GitUnifiedPatchRow,
};
use alera_gpui_desktop::visual_tokens::{BG, BORDER};
use gpui::{
    div, point, prelude::*, px, rgb, size, App, Bounds, Context, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render, Window, WindowBounds,
    WindowOptions,
};
use gpui_kit::{base::ScrollbarHandle, component::button::Button};
use native_git_compare_viewport::{
    install_compare_key_bindings, measure_compare_code_width, render_active_compare_row,
    render_compare_body, render_compare_fold_row, render_git_compare_cell, CompareViewport,
    CompareViewportKey, CompareViewportOwner, COMPARE_DIVIDER, COMPARE_ROW_HEIGHT,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

fn fixture_rows() -> Vec<GitSplitDiffRow> {
    let mut old: Vec<String> = (0..200)
        .map(|i| format!("let value_{i:03} = {i};"))
        .collect();
    old[80] = format!(
        "let long_line = \"{}{}\u{1f600}\";",
        "x".repeat(240),
        "\u{4e2d}".repeat(60)
    );
    let mut new = old.clone();
    new[5] = "let value_005 = 500;".into();
    new[150] = "let value_150 = 15000;".into();
    let patch = format!(
        "@@ -6 +6 @@\n-{}\n+{}\n@@ -151 +151 @@\n-{}\n+{}\n",
        old[5], new[5], old[150], new[150],
    );
    expand_git_patch_to_full_file(&patch, &(old.join("\n") + "\n"), &(new.join("\n") + "\n"))
        .expect("valid full-file fixture")
        .rows
}

fn key(instance: u64, split: bool) -> CompareViewportKey {
    CompareViewportKey {
        owner: CompareViewportOwner::Pinned(instance),
        full: true,
        split,
    }
}

struct Harness {
    rows: Arc<Vec<GitSplitDiffRow>>,
    patch_rows: Arc<Vec<GitUnifiedPatchRow>>,
    patch_viewport: CompareViewport,
    patch_mode: bool,
    viewport: CompareViewport,
    other: CompareViewport,
    rendered: Rc<RefCell<Vec<usize>>>,
    fold_bounds: Rc<RefCell<std::collections::HashMap<usize, Bounds<gpui::Pixels>>>>,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.patch_mode {
            let rows = self.patch_rows.clone();
            let view = self.patch_viewport.clone();
            let rendered = self.rendered.clone();
            let list = gpui::uniform_list("smoke-unified-patch", rows.len(), move |range, _, _| {
                range
                    .filter_map(|index| {
                        let row = rows.get(index)?;
                        rendered.borrow_mut().push(index);
                        Some(render_active_compare_row(
                            render_git_compare_cell(Some(&row.cell), &view.horizontal, true),
                            view.source_is_selected(index),
                        ))
                    })
                    .collect::<Vec<_>>()
            });
            return div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(BG))
                .child(render_compare_body(
                    list,
                    &self.patch_viewport,
                    "patch-smoke",
                    cx.entity_id(),
                ))
                .into_any_element();
        }
        let rows = self.rows.clone();
        let horizontal = self.viewport.horizontal.clone();
        let rendered = self.rendered.clone();
        let display_rows = self.viewport.rows();
        let viewport = self.viewport.clone();
        let fold_bounds = self.fold_bounds.clone();
        let owner = cx.entity_id();
        let list = gpui::uniform_list("smoke-diff-rows", display_rows.len(), move |range, _, _| {
            range
                .filter_map(|index| display_rows.get(index))
                .map(|display| {
                    let row = match *display {
                        CompareDisplayRow::Source(index) => {
                            rendered.borrow_mut().push(index);
                            &rows[index]
                        }
                        CompareDisplayRow::Fold {
                            start,
                            len,
                            expanded,
                        } => {
                            let viewport = viewport.clone();
                            let geometry = fold_bounds.clone();
                            let control = render_compare_fold_row(
                                format!("smoke-fold-{start}"),
                                if expanded {
                                    "Hide unchanged lines".into()
                                } else {
                                    "Show unchanged lines".into()
                                },
                                len,
                                expanded,
                                move |_, _, cx| {
                                    viewport.toggle_fold(start);
                                    cx.notify(owner);
                                },
                            );
                            return div()
                                .relative()
                                .w_full()
                                .h(px(COMPARE_ROW_HEIGHT))
                                .child(control)
                                .child(
                                    gpui::canvas(
                                        move |bounds, _, _| {
                                            geometry.borrow_mut().insert(start, bounds);
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                )
                                .into_any_element();
                        }
                    };
                    div()
                        .h(px(COMPARE_ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .child(render_git_compare_cell(
                            row.old.as_ref(),
                            &horizontal,
                            false,
                        ))
                        .child(
                            div()
                                .w(px(COMPARE_DIVIDER))
                                .h_full()
                                .flex_shrink_0()
                                .bg(rgb(BORDER)),
                        )
                        .child(render_git_compare_cell(
                            row.new.as_ref(),
                            &horizontal,
                            false,
                        ))
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(
                div()
                    .h(px(32.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(
                        Button::new("previous")
                            .label("Previous")
                            .disabled(self.viewport.target(false).is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.viewport.navigate(false);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("next")
                            .label("Next")
                            .disabled(self.viewport.target(true).is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.viewport.navigate(true);
                                cx.notify();
                            })),
                    ),
            )
            .child(render_compare_body(
                list,
                &self.viewport,
                "smoke",
                cx.entity_id(),
            ))
            .into_any_element()
    }
}

fn click(window: &mut Window, cx: &mut App, x: gpui::Pixels, y: gpui::Pixels) {
    let position = point(x, y);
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

fn require(ok: bool, message: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn step(
    index: usize,
    this: &mut Harness,
    window: &mut Window,
    cx: &mut Context<Harness>,
) -> Result<(), String> {
    match index {
        0 => {
            let bounds = this.viewport.horizontal.viewport_bounds();
            require(bounds.size.width > px(200.), "native viewport has no width")?;
            require(
                this.viewport.horizontal.maximum() > px(500.),
                "long line did not create horizontal overflow",
            )?;
            require(
                this.viewport.changes.as_slice() == [5, 150],
                "incorrect difference targets",
            )?;
            require(
                this.viewport.selected.get() == Some(0),
                "first difference not selected",
            )?;
            require(
                this.rendered.borrow().contains(&5),
                "first difference not rendered",
            )?;
            require(
                !this.rendered.borrow().contains(&150),
                "virtual list rendered offscreen target",
            )?;
            let max = this.viewport.horizontal.maximum();
            this.viewport
                .horizontal
                .set_offset(point(-max / 2., px(0.)));
            require(
                this.viewport.horizontal.offset().x < px(0.),
                "horizontal offset was not applied",
            )?;
            require(
                this.other.horizontal.offset().x == px(0.),
                "scroll state leaked into other tab",
            )?;
            this.rendered.borrow_mut().clear();
            cx.notify();
            println!("PASS actual native viewport geometry and horizontal state");
        }
        1 => {
            require(
                this.rendered.borrow().contains(&5),
                "horizontal update lost visible rows",
            )?;
            let bounds = this.viewport.horizontal.viewport_bounds();
            let before = this.viewport.horizontal.offset().x;
            // The real Kit horizontal scrollbar is painted along the bottom.
            // Click the track ahead of its current thumb, preserving Y.
            let y_before = this.viewport.vertical.0.borrow().base_handle.offset().y;
            click(
                window,
                cx,
                bounds.origin.x + bounds.size.width - px(25.),
                bounds.origin.y + bounds.size.height - px(5.),
            );
            require(
                this.viewport.horizontal.offset().x < before,
                "horizontal scrollbar track click did not move",
            )?;
            require(
                this.viewport.vertical.0.borrow().base_handle.offset().y == y_before,
                "horizontal scrollbar changed vertical position",
            )?;
            this.rendered.borrow_mut().clear();
            this.viewport.navigate(true);
            cx.notify();
            println!("PASS native scrollbar interaction");
        }
        2 => {
            require(
                this.viewport.selected.get() == Some(1),
                "next difference not selected",
            )?;
            require(
                this.rendered.borrow().contains(&150),
                "next difference not rendered",
            )?;
            require(
                this.viewport.target(true).is_none(),
                "next should be disabled at final difference",
            )?;
            require(
                this.other.selected.get() == Some(0),
                "navigation leaked into other tab",
            )?;
            this.rendered.borrow_mut().clear();
            this.viewport.navigate(false);
            cx.notify();
            println!("PASS virtualized next-difference navigation");
        }
        3 => {
            require(
                this.viewport.selected.get() == Some(0),
                "previous difference not selected",
            )?;
            require(
                this.rendered.borrow().contains(&5),
                "previous difference not rendered",
            )?;
            require(
                this.viewport.target(false).is_none(),
                "previous should be disabled at first difference",
            )?;
            let before = this.viewport.horizontal.maximum();
            window.resize(size(px(900.), px(460.)));
            this.viewport.horizontal.set_offset(point(-before, px(0.)));
            cx.notify();
        }
        4 => {
            let max = this.viewport.horizontal.maximum();
            require(
                this.viewport.horizontal.viewport_bounds().size.width > px(800.),
                "resize did not reach viewport",
            )?;
            require(
                this.viewport.horizontal.offset().x >= -max,
                "resize did not clamp offset",
            )?;
            require(
                this.viewport.horizontal.offset().y == px(0.),
                "horizontal state included Y",
            )?;
            println!("PASS previous navigation and resize clamping");
            this.viewport.toggle_all_folds();
            cx.notify();
        }
        5 => {
            require(
                this.viewport.rows().len() == 21,
                "collapsed list must have 21 display rows",
            )?;
            require(
                this.viewport.display_for_source(150) == Some(13),
                "folded change index incorrect",
            )?;
            require(
                !this.viewport.all_expanded(),
                "collapse all did not close folds",
            )?;
            // The actual click is dispatched by the outer window update,
            // outside the mutable Harness entity borrow.
            let bounds = this.viewport.horizontal.viewport_bounds();
            let marker = this
                .fold_bounds
                .borrow()
                .get(&9)
                .copied()
                .ok_or_else(|| "fold marker was not laid out".to_owned())?;
            require(
                marker.size.width > px(200.)
                    && marker.origin.y >= bounds.origin.y
                    && marker.origin.y + marker.size.height <= bounds.origin.y + bounds.size.height,
                "fold marker not fully visible",
            )?;
        }
        6 => {
            require(
                this.viewport.rows().len() == 159,
                "actual fold button did not expand its 138 rows",
            )?;
            require(
                this.viewport.display_for_source(150) == Some(151),
                "expanded change mapping incorrect",
            )?;
            require(
                this.other.rows().len() == 21,
                "fold state leaked to other tab",
            )?;
            this.rendered.borrow_mut().clear();
            this.viewport.navigate(true);
            cx.notify();
            println!("PASS actual context-fold control and tab isolation");
        }
        7 => {
            require(
                this.viewport.selected.get() == Some(1),
                "folded navigation selected wrong change",
            )?;
            require(
                this.rendered.borrow().contains(&150),
                "expanded navigation missed source change",
            )?;
            this.viewport.toggle_all_folds();
            require(this.viewport.all_expanded(), "expand all failed")?;
            require(
                this.viewport.rows().len() == 202,
                "expanded all lost source lines",
            )?;
            this.viewport.toggle_all_folds();
            require(this.viewport.rows().len() == 21, "collapse all failed")?;
            this.rendered.borrow_mut().clear();
            this.viewport.navigate(false);
            cx.notify();
        }
        8 => {
            require(
                this.viewport.selected.get() == Some(0),
                "collapsed navigation selected wrong change",
            )?;
            require(
                this.rendered.borrow().contains(&5),
                "collapsed navigation missed source change",
            )?;
            println!("PASS context-fold navigation after expand/collapse all");
            let buckets = this.viewport.overview_buckets(100);
            require(
                Rc::ptr_eq(&buckets, &this.viewport.overview_buckets(100)),
                "overview cache not reused",
            )?;
            require(
                buckets
                    .iter()
                    .any(|bucket| bucket.kind.removed && bucket.kind.added),
                "replacement not represented in both lanes",
            )?;
            this.rendered.borrow_mut().clear();
        }
        9 => {
            require(
                this.viewport.selected.get() == Some(1),
                "overview click did not select second change",
            )?;
            require(
                this.rendered.borrow().contains(&150),
                "overview click did not render second change",
            )?;
            require(
                this.other.selected.get() == Some(0),
                "overview click leaked into another tab",
            )?;
            require(
                this.viewport.focus.is_focused(window),
                "overview click did not focus compare body",
            )?;
            this.rendered.borrow_mut().clear();
            println!("PASS native overview click and scoped focus");
        }
        10 => {
            require(
                this.viewport.selected.get() == Some(0),
                "Shift+F7 did not navigate to first difference",
            )?;
            require(
                this.rendered.borrow().contains(&5),
                "keyboard previous did not render first change",
            )?;
            this.rendered.borrow_mut().clear();
        }
        11 => {
            require(
                this.viewport.selected.get() == Some(1),
                "F7 did not navigate to next difference",
            )?;
            require(
                this.rendered.borrow().contains(&150),
                "keyboard next did not render second change",
            )?;
            println!("PASS native F7 / Shift+F7 keyboard navigation");
            this.viewport.toggle_all_folds();
            cx.notify();
        }
        12 => {
            require(this.viewport.all_expanded(), "scroll fixture not expanded")?;
            require(
                this.viewport.selected.get() == Some(1),
                "fold moved explicit selection",
            )?;
            this.rendered.borrow_mut().clear();
        }
        13 => {
            require(
                this.viewport.selected.get() == Some(0),
                "manual vertical scroll did not update change number",
            )?;
            require(
                this.viewport.source_is_selected(5) && !this.viewport.source_is_selected(150),
                "manual scroll did not update active row markers",
            )?;
            require(
                this.rendered.borrow().contains(&5),
                "manual scroll missed first change",
            )?;
            println!("PASS manual scroll updates current difference and row accent");
            this.patch_mode = true;
            this.rendered.borrow_mut().clear();
            cx.notify();
        }
        14 => {
            let first = this.patch_viewport.changes[0];
            require(
                this.patch_viewport.selected.get() == Some(0),
                "patch initial change not selected",
            )?;
            require(
                this.rendered.borrow().contains(&first),
                "first patch change not rendered",
            )?;
            require(this.patch_rows[0].metadata, "patch headers disappeared")?;
            this.rendered.borrow_mut().clear();
        }
        15 => {
            let second = this.patch_viewport.changes[1];
            require(
                this.patch_viewport.selected.get() == Some(1),
                "patch shortcut did not select next change",
            )?;
            require(
                this.rendered.borrow().contains(&second),
                "patch shortcut missed second change",
            )?;
            require(
                this.patch_viewport.source_is_selected(second),
                "patch active change marker missing",
            )?;
            require(
                this.viewport.selected.get() == Some(0),
                "patch navigation leaked into split viewport",
            )?;
            println!("PASS native unified patch navigation and mode isolation");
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
            let bounds = Bounds::centered(None, size(px(700.), px(400.)), cx);
            let (handle, model) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let rows = Arc::new(fixture_rows());
                    let width = measure_compare_code_width(
                        rows.iter()
                            .flat_map(|row| [&row.old, &row.new].into_iter().flatten()),
                        window,
                    );
                    let changes = split_change_starts(&rows);
                    let folds = split_context_folds(&rows);
                    let viewport = CompareViewport::new(
                        key(1, true),
                        changes.clone(),
                        width,
                        rows.len(),
                        folds.clone(),
                        split_overview_kinds(&rows),
                        cx.focus_handle(),
                    );
                    let other = CompareViewport::new(
                        key(2, false),
                        changes,
                        width,
                        rows.len(),
                        folds,
                        split_overview_kinds(&rows),
                        cx.focus_handle(),
                    );
                    // Start the scrolling regression with all context visible,
                    // then exercise the folded projection and native controls.
                    viewport.toggle_all_folds();
                    let mut patch = String::from(
                        "diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -1,200 +1,200 @@\n",
                    );
                    for index in 0..200 {
                        if index == 5 || index == 150 {
                            patch.push_str(&format!(
                                "-value {index} = old;\n+value {index} = new;\n"
                            ));
                        } else {
                            patch.push_str(&format!(" line {index}\n"));
                        }
                    }
                    let aligned = align_git_file_patch(&patch);
                    let patch_rows =
                        Arc::new(project_unified_patch(&patch, &aligned.rows).unwrap());
                    let patch_viewport = CompareViewport::new(
                        CompareViewportKey {
                            owner: CompareViewportOwner::Pinned(1),
                            full: false,
                            split: false,
                        },
                        patch_change_starts(&patch_rows),
                        measure_compare_code_width(patch_rows.iter().map(|row| &row.cell), window),
                        patch_rows.len(),
                        Vec::new(),
                        patch_overview_kinds(&patch_rows),
                        cx.focus_handle(),
                    );
                    cx.new(|_| Harness {
                        rows,
                        patch_rows,
                        patch_viewport,
                        patch_mode: false,
                        viewport,
                        other,
                        rendered: Rc::new(RefCell::new(Vec::new())),
                        fold_bounds: Rc::new(RefCell::new(Default::default())),
                    })
                },
            )
            .expect("create hidden native comparison window");
            handle
                .update(cx, |_, window, _| window.resize(size(px(700.), px(400.))))
                .expect("resize initial window");
            cx.spawn(async move |cx| {
                for index in 0..16 {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    match handle.update(cx, |_, window, cx| {
                        window.draw(cx).clear(cx);
                        model.update(cx, |this, cx| step(index, this, window, cx))?;
                        if index == 5 {
                            let bounds = model
                                .read(cx)
                                .fold_bounds
                                .borrow()
                                .get(&9)
                                .copied()
                                .ok_or_else(|| "missing fold geometry".to_owned())?;
                            println!("fold click bounds={bounds:?}");
                            click(
                                window,
                                cx,
                                bounds.origin.x + bounds.size.width / 2.,
                                bounds.origin.y + bounds.size.height / 2.,
                            );
                        }
                        if index == 8 {
                            let this = model.read(cx);
                            let bounds = this.viewport.horizontal.viewport_bounds();
                            let fraction = (this.viewport.display_for_source(150).unwrap() as f32
                                + 0.5)
                                / this.viewport.rows().len() as f32;
                            click(
                                window,
                                cx,
                                bounds.right() + px(10.),
                                bounds.top() + bounds.size.height * fraction,
                            );
                        } else if index == 9 || index == 10 {
                            window.dispatch_keystroke(
                                gpui::Keystroke::parse(if index == 9 { "shift-f7" } else { "f7" })
                                    .expect("valid navigation shortcut"),
                                cx,
                            );
                        }
                        if index == 12 {
                            let bounds = model.read(cx).viewport.horizontal.viewport_bounds();
                            window.dispatch_event(
                                PlatformInput::Scroll(gpui::ScrollEvent {
                                    position: point(
                                        bounds.left() + px(100.),
                                        bounds.top() + px(100.),
                                    ),
                                    delta: gpui::ScrollDelta::Pixels(point(px(0.), px(20000.))),
                                    modifiers: Modifiers::default(),
                                    touch_phase: gpui::TouchPhase::Moved,
                                    source: gpui::ScrollSource::default(),
                                }),
                                cx,
                            );
                        } else if index == 14 {
                            let bounds = model.read(cx).patch_viewport.horizontal.viewport_bounds();
                            click(
                                window,
                                cx,
                                bounds.left() + px(100.),
                                bounds.top() + px(100.),
                            );
                            window.dispatch_keystroke(gpui::Keystroke::parse("f7").unwrap(), cx);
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
                println!("GIT_COMPARE_VIEWPORT_SMOKE PASS");
                result.set(0);
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    std::process::exit(exit.get());
}
