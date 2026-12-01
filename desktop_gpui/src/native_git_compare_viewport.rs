//! Shared GPUI comparison viewport. No Workbench or Git mutations here.
use alera_gpui_desktop::git_file_split_diff::{adjacent_change, GitDiffCell, GitDiffCellKind};
use alera_gpui_desktop::visual_tokens::{BG, MUTED, PANEL, TEXT};
use gpui::{div, prelude::*, px, rgb, UniformListScrollHandle, Window};
use gpui_kit::base::{ScrollableMask, Scrollbar, ScrollbarHandle, ScrollbarMode};
use std::{cell::Cell, rc::Rc};

fn render_git_compare_text(cell: &GitDiffCell) -> gpui::StyledText {
    let accent = match cell.kind {
        GitDiffCellKind::Removed => 0x733c46,
        GitDiffCellKind::Added => 0x285e45,
        GitDiffCellKind::Context => BG,
    };
    gpui::StyledText::new(cell.text.clone()).with_highlights(cell.highlights.iter().cloned().map(
        |range| {
            (
                range,
                gpui::HighlightStyle {
                    background_color: Some(rgb(accent).into()),
                    ..Default::default()
                },
            )
        },
    ))
}

pub(super) const COMPARE_ROW_HEIGHT: f32 = 24.;
const COMPARE_FONT_SIZE: f32 = 13.;
const COMPARE_GUTTER_WIDTH: f32 = 48.;
const COMPARE_GAP: f32 = 4.;
pub(super) const COMPARE_DIVIDER: f32 = 1.;
const UNIFIED_MARKER_WIDTH: f32 = 10.;
const UNIFIED_PADDING: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum CompareViewportOwner {
    Dialog(u64),
    Pinned(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct CompareViewportKey {
    pub(super) owner: CompareViewportOwner,
    pub(super) full: bool,
    pub(super) split: bool,
}

impl CompareViewportKey {
    pub(super) fn scope(self) -> String {
        format!("{:?}-{}-{}", self.owner, self.full, self.split)
    }
}

fn code_lane_width(viewport: gpui::Pixels, split: bool) -> gpui::Pixels {
    let width = if split {
        (viewport - px(COMPARE_DIVIDER)) / 2. - px(COMPARE_GUTTER_WIDTH + COMPARE_GAP)
    } else {
        viewport
            - px(COMPARE_GUTTER_WIDTH
                + UNIFIED_MARKER_WIDTH
                + COMPARE_GAP * 2.
                + UNIFIED_PADDING * 2.)
    };
    width.max(px(0.))
}

/// A single horizontal scroll position for both code lanes. The vertical list
/// owns the actual viewport geometry, so resizing cannot leave stale limits.
/// Gutters and the center divider never participate in horizontal scrolling.
#[derive(Clone)]
pub(super) struct CompareHorizontalScroll {
    pub(super) vertical: UniformListScrollHandle,
    position: Rc<Cell<gpui::Pixels>>,
    content_width: gpui::Pixels,
    pub(super) split: bool,
}

impl CompareHorizontalScroll {
    pub(super) fn maximum(&self) -> gpui::Pixels {
        let width = self.viewport_bounds().size.width;
        if width <= px(0.) {
            return px(0.);
        }
        (self.content_width - code_lane_width(width, self.split)).max(px(0.))
    }
}

impl ScrollbarHandle for CompareHorizontalScroll {
    fn viewport_bounds(&self) -> gpui::Bounds<gpui::Pixels> {
        self.vertical.0.borrow().base_handle.bounds()
    }

    fn offset(&self) -> gpui::Point<gpui::Pixels> {
        gpui::point(self.position.get().clamp(-self.maximum(), px(0.)), px(0.))
    }

    fn set_offset(&self, offset: gpui::Point<gpui::Pixels>) {
        self.position.set(offset.x.clamp(-self.maximum(), px(0.)));
    }

    fn content_size(&self) -> gpui::Size<gpui::Pixels> {
        let viewport = self.viewport_bounds().size;
        gpui::size(viewport.width + self.maximum(), viewport.height)
    }
}

#[derive(Clone)]
pub(super) struct CompareViewport {
    pub(super) vertical: UniformListScrollHandle,
    pub(super) horizontal: CompareHorizontalScroll,
    pub(super) changes: Rc<Vec<usize>>,
    pub(super) selected: Rc<Cell<Option<usize>>>,
}

impl CompareViewport {
    pub(super) fn new(
        key: CompareViewportKey,
        changes: Vec<usize>,
        content_width: gpui::Pixels,
    ) -> Self {
        let vertical = UniformListScrollHandle::new();
        let selected = changes.first().map(|&row| {
            vertical.scroll_to_item_strict(row, gpui::ScrollStrategy::Center);
            0
        });
        Self {
            horizontal: CompareHorizontalScroll {
                vertical: vertical.clone(),
                position: Rc::new(Cell::new(px(0.))),
                content_width,
                split: key.split,
            },
            vertical,
            changes: Rc::new(changes),
            selected: Rc::new(Cell::new(selected)),
        }
    }

    pub(super) fn target(&self, forward: bool) -> Option<usize> {
        adjacent_change(self.selected.get(), self.changes.len(), forward)
    }

    pub(super) fn navigate(&self, forward: bool) {
        if let Some(index) = self.target(forward) {
            self.selected.set(Some(index));
            self.vertical
                .scroll_to_item_strict(self.changes[index], gpui::ScrollStrategy::Center);
        }
    }
}

/// As in Kit's Diff renderer, shape a bounded set of the widest candidates
/// once per immutable snapshot/mode rather than during each scroll frame.
pub(super) fn measure_compare_code_width<'a>(
    cells: impl Iterator<Item = &'a GitDiffCell>,
    window: &mut Window,
) -> gpui::Pixels {
    const CANDIDATES: usize = 12;
    let mut widest: Vec<(usize, &str)> = Vec::with_capacity(CANDIDATES + 1);
    for cell in cells {
        let columns = cell
            .text
            .chars()
            .map(|c| match c {
                '\t' => 4,
                c if c.is_ascii() => 1,
                _ => 2,
            })
            .sum();
        if widest.len() == CANDIDATES && widest.last().is_some_and(|(width, _)| *width >= columns) {
            continue;
        }
        let position = widest.partition_point(|(width, _)| *width >= columns);
        widest.insert(position, (columns, &cell.text));
        widest.truncate(CANDIDATES);
    }
    let font = gpui::Font {
        family: "Consolas".into(),
        ..Default::default()
    };
    widest
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(_, text)| {
            window
                .text_system()
                .shape_line(
                    text.to_owned().into(),
                    px(COMPARE_FONT_SIZE),
                    &[gpui::TextRun {
                        len: text.len(),
                        font: font.clone(),
                        color: rgb(TEXT).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }],
                    None,
                )
                .width
        })
        .fold(px(0.), gpui::Pixels::max)
        + px(8.)
}

pub(super) fn render_git_compare_cell(
    cell: Option<&GitDiffCell>,
    horizontal: &CompareHorizontalScroll,
    unified: bool,
) -> gpui::AnyElement {
    let (line, background, marker) = match cell {
        Some(cell) => {
            let (background, marker) = match cell.kind {
                GitDiffCellKind::Context => (BG, " "),
                GitDiffCellKind::Removed => (0x3a282d, "-"),
                GitDiffCellKind::Added => (0x183b30, "+"),
            };
            (cell.line.to_string(), background, marker)
        }
        None => (String::new(), PANEL, " "),
    };
    div()
        .flex_1()
        .min_w_0()
        .h(px(COMPARE_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(px(COMPARE_GAP))
        .when(unified, |row| row.px(px(UNIFIED_PADDING)))
        .bg(rgb(background))
        .child(
            div()
                .w(px(COMPARE_GUTTER_WIDTH))
                .flex_shrink_0()
                .text_xs()
                .text_color(rgb(MUTED))
                .flex()
                .justify_end()
                .child(line),
        )
        .when(unified, |row| {
            row.child(
                div()
                    .w(px(UNIFIED_MARKER_WIDTH))
                    .flex_shrink_0()
                    .font_family("Consolas")
                    .text_color(rgb(MUTED))
                    .child(marker),
            )
        })
        .child(
            div()
                .relative()
                .overflow_hidden()
                .flex_1()
                .min_w_0()
                .h_full()
                .when_some(cell, |node, cell| {
                    node.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(horizontal.offset().x)
                            .h_full()
                            .w(horizontal.content_width.max(px(1.)))
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .font_family("Consolas")
                            .text_size(px(COMPARE_FONT_SIZE))
                            .text_color(rgb(TEXT))
                            .child(render_git_compare_text(cell)),
                    )
                }),
        )
        .into_any_element()
}

pub(super) fn render_compare_body(
    list: gpui::UniformList,
    viewport: &CompareViewport,
) -> gpui::AnyElement {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(
            list.flex_1()
                .min_w_0()
                .min_h_0()
                .size_full()
                .track_scroll(&viewport.vertical),
        )
        .child(
            ScrollableMask::new(gpui::Axis::Horizontal, &viewport.horizontal)
                .id("compare-horizontal-wheel"),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .child(Scrollbar::vertical(&viewport.vertical).viewport_from_layout()),
        )
        .child(Scrollbar::horizontal(&viewport.horizontal).mode(ScrollbarMode::Always))
        .into_any_element()
}
