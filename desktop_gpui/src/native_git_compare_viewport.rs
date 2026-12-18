//! Shared GPUI comparison viewport. No Workbench or Git mutations here.
use alera_gpui_desktop::git_compare_search::{
    compare_highlights, CompareFindLane, CompareHighlight, CompareSearch, CompareSearchDocument,
};
use alera_gpui_desktop::git_file_split_diff::{
    adjacent_change, compare_overview_buckets, nearest_change_index, overview_target,
    overview_viewport, CompareContextProjection, CompareDisplayRow, CompareOverviewBucket,
    CompareOverviewKind, GitDiffCell, GitDiffCellKind, MAX_OVERVIEW_BUCKETS,
};
use alera_gpui_desktop::visual_tokens::{BG, BORDER, MUTED, PANEL, TEXT};
use gpui::{div, prelude::*, px, rgb, UniformListScrollHandle, Window};
use gpui_kit::base::{ScrollableMask, Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    Sizable as _,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

fn render_git_compare_text(
    cell: &GitDiffCell,
    search: &[(std::ops::Range<usize>, bool)],
) -> gpui::StyledText {
    let accent = match cell.kind {
        GitDiffCellKind::Removed => 0x733c46,
        GitDiffCellKind::Added => 0x285e45,
        GitDiffCellKind::Context => BG,
    };
    gpui::StyledText::new(cell.text.clone()).with_highlights(
        compare_highlights(&cell.highlights, search)
            .into_iter()
            .map(|(range, kind)| {
                let (background, foreground) = match kind {
                    CompareHighlight::Diff => (accent, None),
                    CompareHighlight::Search => (0x796427, Some(0xfff2bc)),
                    CompareHighlight::Current => (0xe9af42, Some(0x171717)),
                };
                (
                    range,
                    gpui::HighlightStyle {
                        background_color: Some(rgb(background).into()),
                        color: foreground.map(|color| rgb(color).into()),
                        ..Default::default()
                    },
                )
            }),
    )
}

gpui::actions!(
    alera_git_compare,
    [
        CompareNextDifference,
        ComparePreviousDifference,
        CompareShowFind,
        CompareHideFind,
        CompareFindNext,
        CompareFindPrevious
    ]
);

pub(super) fn install_compare_key_bindings(cx: &mut gpui::App) {
    cx.bind_keys([
        gpui::KeyBinding::new("ctrl-f", CompareShowFind, Some("AleraGpuiFileCompare")),
        gpui::KeyBinding::new("cmd-f", CompareShowFind, Some("AleraGpuiFileCompare")),
        gpui::KeyBinding::new("enter", CompareFindNext, Some("AleraGpuiCompareFind")),
        gpui::KeyBinding::new(
            "shift-enter",
            CompareFindPrevious,
            Some("AleraGpuiCompareFind"),
        ),
        gpui::KeyBinding::new("escape", CompareHideFind, Some("AleraGpuiCompareFind")),
        gpui::KeyBinding::new("f7", CompareNextDifference, Some("AleraGpuiFileCompare")),
        gpui::KeyBinding::new(
            "shift-f7",
            ComparePreviousDifference,
            Some("AleraGpuiFileCompare"),
        ),
    ]);
}

/// Record the actual child bounds of comparison toolbars in the opt-in
/// native acceptance build. The callback observes layout only: it adds no
/// wrapper, hitbox, event handler or size constraint to any real control.
pub(super) fn compare_toolbar_row(scope: &str, controls: &[&str]) -> gpui::Div {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref() == Ok("1") {
        let scope = scope.to_owned();
        let controls: Vec<String> = controls.iter().map(|name| (*name).to_owned()).collect();
        return gpui::div().on_children_prepainted(move |bounds, _, _| {
            SMOKE_TOOLBAR_BOUNDS.with(|recorded| {
                let mut recorded = recorded.borrow_mut();
                for (name, bounds) in controls.iter().zip(bounds) {
                    recorded.insert(format!("{scope}/{name}"), bounds);
                }
            });
        });
    }
    let _ = (scope, controls);
    gpui::div()
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
thread_local! {
    static SMOKE_TOOLBAR_BOUNDS: std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) fn smoke_toolbar_bounds(scope: &str, control: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    SMOKE_TOOLBAR_BOUNDS.with(|recorded| recorded.borrow().get(&format!("{scope}/{control}")).copied())
}

pub(super) const COMPARE_ROW_HEIGHT: f32 = 24.;
pub(super) const COMPARE_OVERVIEW_WIDTH: f32 = 20.;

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
    Graph(u64),
    BranchRange(u64, u64),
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

fn code_lane_width(viewport: gpui::Pixels, split: bool, compact: bool) -> gpui::Pixels {
    let gutter = if compact { 36. } else { COMPARE_GUTTER_WIDTH };
    let padding = if compact { 4. } else { UNIFIED_PADDING };
    let width = if split {
        (viewport - px(COMPARE_DIVIDER)) / 2. - px(gutter + COMPARE_GAP)
    } else {
        viewport
            - px(gutter + UNIFIED_MARKER_WIDTH + COMPARE_GAP * 2. + padding * 2.)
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
    compact: Rc<Cell<bool>>,
}

impl CompareHorizontalScroll {
    pub(super) fn set_compact(&self, compact: bool) {
        self.compact.set(compact);
    }

    pub(super) fn visible_code_width(&self) -> gpui::Pixels {
        code_lane_width(self.viewport_bounds().size.width, self.split, self.compact.get())
    }

    pub(super) fn maximum(&self) -> gpui::Pixels {
        let width = self.viewport_bounds().size.width;
        if width <= px(0.) {
            return px(0.);
        }
        (self.content_width - self.visible_code_width()).max(px(0.))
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
    review_source: Rc<Cell<Option<usize>>>,
    last_scroll_top: Rc<Cell<Option<gpui::Pixels>>>,
    programmatic_scroll: Rc<Cell<bool>>,
    projection: Rc<RefCell<CompareContextProjection>>,
    overview_kinds: Rc<Vec<CompareOverviewKind>>,
    overview_cache: Rc<RefCell<Option<OverviewCache>>>,
    pub(super) focus: gpui::FocusHandle,
    search_document: Option<CompareSearchDocument>,
    search: Rc<RefCell<CompareSearch>>,
    pending_search_x: Rc<Cell<Option<(gpui::Pixels, gpui::Pixels)>>>,
    search_reveal_suspended: Rc<Cell<bool>>,
}

struct OverviewCache {
    rows: Arc<Vec<CompareDisplayRow>>,
    buckets: Rc<Vec<CompareOverviewBucket>>,
}

impl CompareViewport {
    pub(super) fn new(
        key: CompareViewportKey,
        changes: Vec<usize>,
        content_width: gpui::Pixels,
        source_len: usize,
        folds: Vec<std::ops::Range<usize>>,
        overview_kinds: Vec<CompareOverviewKind>,
        focus: gpui::FocusHandle,
    ) -> Self {
        let projection = CompareContextProjection::new(source_len, folds);
        let vertical = UniformListScrollHandle::new();
        let selected = changes.first().map(|&row| {
            if let Some(display) = projection.display_for_source(row) {
                vertical.scroll_to_item_strict(display, gpui::ScrollStrategy::Center);
            }
            0
        });
        Self {
            horizontal: CompareHorizontalScroll {
                vertical: vertical.clone(),
                position: Rc::new(Cell::new(px(0.))),
                content_width,
                split: key.split,
                compact: Rc::new(Cell::new(false)),
            },
            vertical,
            changes: Rc::new(changes),
            selected: Rc::new(Cell::new(selected)),
            review_source: Rc::new(Cell::new(None)),
            last_scroll_top: Rc::new(Cell::new(None)),
            programmatic_scroll: Rc::new(Cell::new(true)),
            projection: Rc::new(RefCell::new(projection)),
            overview_kinds: Rc::new(overview_kinds),
            overview_cache: Rc::new(RefCell::new(None)),
            focus,
            search_document: None,
            search: Rc::new(RefCell::new(CompareSearch::default())),
            pending_search_x: Rc::new(Cell::new(None)),
            search_reveal_suspended: Rc::new(Cell::new(false)),
        }
    }

    pub(super) fn with_search_document(mut self, doc: CompareSearchDocument) -> Self {
        self.search_document = Some(doc);
        self
    }

    pub(super) fn refresh_search(&self, query: &str, case_sensitive: bool, window: &mut Window) {
        let Some(doc) = &self.search_document else {
            return;
        };
        let changed = self.search.borrow_mut().update(doc, query, case_sensitive);
        if changed {
            self.pending_search_x.set(None);
            self.reveal_search_hit(window);
        }
    }

    pub(super) fn refresh_paged_search(
        &self, query: &str, case_sensitive: bool, selected: Option<usize>, reveal: bool, window: &mut Window,
    ) {
        let Some(doc) = &self.search_document else { return; };
        let mut search = self.search.borrow_mut();
        let updated = search.update(doc, query, case_sensitive);
        let changed = search.select(selected);
        drop(search);
        let resumed = self.search_reveal_suspended.replace(!reveal) && reveal;
        if updated || changed || resumed {
            self.pending_search_x.set(None);
            if reveal && selected.is_some() {
                self.reveal_search_hit(window);
            }
        }
    }

    pub(super) fn search_count(&self) -> (usize, usize) {
        let search = self.search.borrow();
        (search.current().map_or(0, |i| i + 1), search.count())
    }

    pub(super) fn search_ranges(
        &self,
        source: usize,
        lane: CompareFindLane,
    ) -> Vec<(std::ops::Range<usize>, bool)> {
        self.search.borrow().ranges(source, lane)
    }

    pub(super) fn step_search(&self, previous: bool, window: &mut Window) {
        let changed = self.search.borrow_mut().step(previous);
        if changed {
            self.reveal_search_hit(window);
        }
    }

    fn reveal_search_hit(&self, window: &mut Window) {
        let Some(doc) = &self.search_document else {
            return;
        };
        let search = self.search.borrow();
        let Some(hit) = search.hit() else {
            return;
        };
        let mut projection = self.projection.borrow_mut();
        projection.reveal_source(hit.source);
        if let Some(display) = projection.display_for_source(hit.source) {
            self.review_source.set(None);
            self.programmatic_scroll.set(true);
            self.vertical
                .scroll_to_item_strict(display, gpui::ScrollStrategy::Center);
            self.selected
                .set(nearest_change_index(&self.changes, display, |source| {
                    projection.display_for_source(source)
                }));
        }
        if let Some(text) = doc.text_for(hit) {
            let font = gpui::Font {
                family: "Consolas".into(),
                ..Default::default()
            };
            let line = window.text_system().shape_line(
                text.to_owned().into(),
                px(COMPARE_FONT_SIZE),
                &[gpui::TextRun {
                    len: text.len(),
                    font,
                    color: rgb(TEXT).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            );
            self.pending_search_x.set(Some((
                line.x_for_index(hit.bytes.start),
                line.x_for_index(hit.bytes.end),
            )));
            self.sync_search_horizontal();
        }
    }

    fn sync_search_horizontal(&self) -> bool {
        let Some((start, end)) = self.pending_search_x.get() else {
            return false;
        };
        let width = self.horizontal.visible_code_width();
        if width <= px(0.) {
            return false;
        }
        self.pending_search_x.set(None);
        let previous = self.horizontal.offset().x;
        let left = -previous;
        let target = if start < left || end > left + width {
            // Keep the active match on screen even if it is far right.
            // A match wider than the entire lane is aligned at its start.
            -(start - px(12.)).max(px(0.))
        } else {
            previous
        };
        self.horizontal.set_offset(gpui::point(target, px(0.)));
        self.horizontal.offset().x != previous
    }

    pub(super) fn target(&self, forward: bool) -> Option<usize> {
        adjacent_change(self.selected.get(), self.changes.len(), forward)
    }

    pub(super) fn navigate(&self, forward: bool) {
        if let Some(index) = self.target(forward) {
            self.select_change(index);
        }
    }

    pub(super) fn reveal_review_source(&self, source: usize) -> bool {
        let Some(display) = self.display_for_source(source) else {
            return false;
        };
        self.review_source.set(Some(source));
        self.selected.set(nearest_change_index(&self.changes, display, |row| {
            self.display_for_source(row)
        }));
        self.programmatic_scroll.set(true);
        self.vertical.scroll_to_item_strict(display, gpui::ScrollStrategy::Center);
        true
    }

    pub(super) fn select_change(&self, index: usize) {
        if let Some(&source) = self.changes.get(index) {
            self.review_source.set(None);
            self.selected.set(Some(index));
            if let Some(display) = self.display_for_source(source) {
                self.programmatic_scroll.set(true);
                self.vertical.scroll_to_item_strict(display, gpui::ScrollStrategy::Center);
            }
        }
    }

    /// Cache only the projected pixel buckets; scrolling does not scan source rows.
    pub(super) fn overview_buckets(&self, count: usize) -> Rc<Vec<CompareOverviewBucket>> {
        let count = count.min(MAX_OVERVIEW_BUCKETS);
        let rows = self.rows();
        let mut cache = self.overview_cache.borrow_mut();
        if let Some(cached) = cache.as_ref() {
            if Arc::ptr_eq(&rows, &cached.rows) && cached.buckets.len() == count {
                return cached.buckets.clone();
            }
        }
        let buckets = Rc::new(compare_overview_buckets(&rows, &self.overview_kinds, count));
        *cache = Some(OverviewCache {
            rows,
            buckets: buckets.clone(),
        });
        buckets
    }

    pub(super) fn jump_overview(&self, fraction: f32, count: usize) {
        let rows = self.rows();
        let buckets = self.overview_buckets(count);
        let Some(display) = overview_target(&buckets, rows.len(), fraction) else {
            return;
        };
        let Some(row) = rows.get(display) else { return };
        let source = row.source_anchor();
        let previous = self
            .changes
            .partition_point(|&start| start <= source)
            .checked_sub(1);
        self.review_source.set(None);
        self.selected.set(previous);
        self.programmatic_scroll.set(true);
        self.vertical
            .scroll_to_item_strict(display, gpui::ScrollStrategy::Center);
    }

    /// After the virtual list is laid out, distinguish a manual scroll from
    /// a jump or fold operation. Only actual offset changes select a new
    /// block, so a horizontal scroll or a redraw cannot override F7.
    pub(super) fn sync_scroll_selection(&self) -> bool {
        let scroll = self.vertical.0.borrow();
        let offset = scroll.base_handle.offset().y;
        let height = scroll.base_handle.bounds().size.height;
        if height <= px(0.) {
            return false;
        }
        let last = self.last_scroll_top.replace(Some(offset));
        if self.programmatic_scroll.replace(false) || last.is_none() || last == Some(offset) {
            return false;
        }
        let center =
            ((-f32::from(offset) + f32::from(height) / 2.) / COMPARE_ROW_HEIGHT).max(0.) as usize;
        drop(scroll);
        let projection = self.projection.borrow();
        let selected = nearest_change_index(&self.changes, center, |source| {
            projection.display_for_source(source)
        });
        let cleared_review = self.review_source.replace(None).is_some();
        self.selected.replace(selected) != selected || cleared_review
    }

    pub(super) fn source_is_selected(&self, source: usize) -> bool {
        if let Some(review_source) = self.review_source.get() {
            return source == review_source;
        }
        let Some(kind) = self.overview_kinds.get(source) else {
            return false;
        };
        if !(kind.removed || kind.added) {
            return false;
        }
        self.changes
            .partition_point(|&start| start <= source)
            .checked_sub(1)
            .is_some_and(|index| self.selected.get() == Some(index))
    }

    pub(super) fn overview_visible_range(&self) -> (f32, f32) {
        let scroll = self.vertical.0.borrow();
        let top = -f32::from(scroll.base_handle.offset().y) / COMPARE_ROW_HEIGHT;
        let visible = f32::from(scroll.base_handle.bounds().size.height) / COMPARE_ROW_HEIGHT;
        overview_viewport(self.rows().len(), top, visible)
    }

    pub(super) fn rows(&self) -> Arc<Vec<CompareDisplayRow>> {
        self.projection.borrow().rows()
    }

    pub(super) fn has_folds(&self) -> bool {
        self.projection.borrow().has_folds()
    }

    pub(super) fn all_expanded(&self) -> bool {
        self.projection.borrow().all_expanded()
    }

    pub(super) fn display_for_source(&self, source: usize) -> Option<usize> {
        self.projection.borrow().display_for_source(source)
    }

    pub(super) fn toggle_fold(&self, source: usize) {
        self.update_projection(|projection| projection.toggle(source));
    }

    pub(super) fn toggle_all_folds(&self) {
        self.update_projection(CompareContextProjection::toggle_all);
    }

    fn update_projection(&self, update: impl FnOnce(&mut CompareContextProjection) -> bool) {
        let mut projection = self.projection.borrow_mut();
        let old_rows = projection.rows();
        // Keep the first visible source row anchored on screen, not the old
        // display index, which changes whenever an earlier fold opens/closes.
        let offset = self.vertical.0.borrow().base_handle.offset().y;
        let top = ((-f32::from(offset)) / COMPARE_ROW_HEIGHT).max(0.) as usize;
        let anchor = old_rows
            .get(top.min(old_rows.len().saturating_sub(1)))
            .copied();
        if !update(&mut projection) {
            return;
        }
        self.programmatic_scroll.set(true);
        if let Some(anchor) = anchor {
            if let Some(mut target) = projection.display_for_source(anchor.source_anchor()) {
                // The marker remains present even while its contents are open.
                // A topmost marker should stay topmost in either state.
                if let CompareDisplayRow::Fold { start, .. } = anchor {
                    let rows = projection.rows();
                    if target > 0
                        && matches!(rows[target - 1], CompareDisplayRow::Fold { start: other, .. } if start == other)
                    {
                        target -= 1;
                    }
                }
                self.vertical
                    .scroll_to_item_strict(target, gpui::ScrollStrategy::Top);
            }
        }
    }
}

/// Shared native fold control. Its height matches ordinary comparison rows.
pub(super) fn render_compare_fold_row(
    id: String,
    label: String,
    len: usize,
    expanded: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::AnyElement {
    div()
        .h(px(COMPARE_ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .bg(rgb(PANEL))
        .child(
            Button::new(id)
                .small()
                .ghost()
                .w_full()
                .label(format!(
                    "{} {} ({len})",
                    if expanded { "\u{25b4}" } else { "\u{25be}" },
                    label
                ))
                .on_click(on_click),
        )
        .into_any_element()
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

/// A gutter-side accent identifies the current change without obscuring
/// the red/green row backgrounds or character-level highlights.
pub(super) fn render_active_compare_row(
    content: gpui::AnyElement,
    selected: bool,
) -> gpui::AnyElement {
    div()
        .relative()
        .w_full()
        .h(px(COMPARE_ROW_HEIGHT))
        .flex()
        .child(content)
        .when(selected, |row| {
            row.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .bottom_0()
                    .w(px(2.))
                    .bg(rgb(0x78a9dc)),
            )
        })
        .into_any_element()
}

pub(super) fn render_git_compare_cell(
    cell: Option<&GitDiffCell>,
    horizontal: &CompareHorizontalScroll,
    unified: bool,
) -> gpui::AnyElement {
    render_searchable_compare_cell(cell, horizontal, unified, &[])
}

pub(super) fn render_searchable_compare_cell(
    cell: Option<&GitDiffCell>,
    horizontal: &CompareHorizontalScroll,
    unified: bool,
    search: &[(std::ops::Range<usize>, bool)],
) -> gpui::AnyElement {
    let (line, background, marker) = match cell {
        Some(cell) => {
            let (background, marker) = match cell.kind {
                GitDiffCellKind::Context => (BG, " "),
                GitDiffCellKind::Removed => (0x3a282d, "-"),
                GitDiffCellKind::Added => (0x183b30, "+"),
            };
            if cell.line == 0 {
                (String::new(), PANEL, " ")
            } else {
                (cell.line.to_string(), background, marker)
            }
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
        .when(unified, |row| row.px(px(if horizontal.compact.get() { 4. } else { UNIFIED_PADDING })))
        .bg(rgb(background))
        .child(
            div()
                .w(px(if horizontal.compact.get() { 36. } else { COMPARE_GUTTER_WIDTH }))
                .flex_shrink_0()
                .text_xs()
                .when(horizontal.compact.get(), |gutter| gutter.text_size(px(10.)))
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
                            .child(render_git_compare_text(cell, search)),
                    )
                }),
        )
        .into_any_element()
}

/// A narrow overview rail is separate from Kit's real scrollbars. Its cached
/// buckets include both edit kinds, and the live visible band is read during
/// paint, after the virtual list has laid out its current viewport.
fn render_compare_overview(
    viewport: &CompareViewport,
    scope: &str,
    owner: gpui::EntityId,
) -> gpui::AnyElement {
    let bounds = Rc::new(Cell::new(None::<gpui::Bounds<gpui::Pixels>>));
    let geometry = bounds.clone();
    let painted = viewport.clone();
    let clicked = viewport.clone();
    div()
        .id(format!("compare-overview-{scope}"))
        .relative()
        .w(px(COMPARE_OVERVIEW_WIDTH))
        .h_full()
        .flex_shrink_0()
        .bg(rgb(PANEL))
        .border_l_1()
        .border_color(rgb(BORDER))
        .cursor_pointer()
        .on_mouse_down(gpui::MouseButton::Left, move |event, window, cx| {
            let Some(bounds) = bounds.get() else { return };
            let height = f32::from(bounds.size.height);
            if height <= 0. {
                return;
            }
            let fraction = f32::from(event.position.y - bounds.origin.y) / height;
            clicked.jump_overview(fraction, height.ceil() as usize);
            window.focus(&clicked.focus, cx);
            cx.notify(owner);
            cx.stop_propagation();
        })
        .child(
            gpui::canvas(
                move |bounds, _, _| {
                    geometry.set(Some(bounds));
                    bounds
                },
                move |_, bounds, window, _| {
                    let height = f32::from(bounds.size.height);
                    let width = f32::from(bounds.size.width);
                    if height <= 0. || width < 4. {
                        return;
                    }
                    let buckets = painted.overview_buckets(height.ceil() as usize);
                    let step = height / buckets.len().max(1) as f32;
                    let (top, bottom) = painted.overview_visible_range();
                    let top = top * height;
                    let bottom = bottom * height;
                    let band = gpui::Bounds::new(
                        gpui::point(bounds.left(), bounds.top() + px(top)),
                        gpui::size(bounds.size.width, px((bottom - top).max(0.))),
                    );
                    window.paint_quad(gpui::fill(band, rgb(0x353535)));
                    // Group neighboring buckets of the same edit kind, avoiding
                    // a paint quad per pixel on a dense overview.
                    for (added, color, x) in [(false, 0xd96b78, 2.), (true, 0x53b984, width / 2.)] {
                        let lane_width = (width / 2. - 2.).max(1.);
                        let mut start = None;
                        for index in 0..=buckets.len() {
                            let marked = buckets.get(index).is_some_and(|bucket| {
                                if added {
                                    bucket.kind.added
                                } else {
                                    bucket.kind.removed
                                }
                            });
                            if marked {
                                start.get_or_insert(index);
                            } else if let Some(first) = start.take() {
                                let y = first as f32 * step;
                                let end = index as f32 * step;
                                window.paint_quad(gpui::fill(
                                    gpui::Bounds::new(
                                        gpui::point(bounds.left() + px(x), bounds.top() + px(y)),
                                        gpui::size(
                                            px(lane_width),
                                            px((end - y).max(1.).min(height - y)),
                                        ),
                                    ),
                                    rgb(color),
                                ));
                            }
                        }
                    }
                    for y in [top, (bottom - 1.).max(top)] {
                        if y < height {
                            window.paint_quad(gpui::fill(
                                gpui::Bounds::new(
                                    gpui::point(bounds.left(), bounds.top() + px(y)),
                                    gpui::size(bounds.size.width, px(1.)),
                                ),
                                rgb(MUTED),
                            ));
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

pub(super) fn render_compare_body(
    list: gpui::UniformList,
    viewport: &CompareViewport,
    scope: &str,
    owner: gpui::EntityId,
) -> gpui::AnyElement {
    let navigator = viewport.clone();
    render_compare_body_with_navigation(list, viewport, scope, owner, move |forward, _, cx| {
        navigator.navigate(forward);
        cx.notify(owner);
    })
}

pub(super) fn render_compare_body_with_navigation(
    list: gpui::UniformList,
    viewport: &CompareViewport,
    scope: &str,
    owner: gpui::EntityId,
    navigate: impl Fn(bool, &mut Window, &mut gpui::App) + Clone + 'static,
) -> gpui::AnyElement {
    let focus = viewport.focus.clone();
    let next = navigate.clone();
    let previous = navigate;
    let scroll_sync = viewport.clone();
    div()
        .id(format!("compare-body-{scope}"))
        .track_focus(&viewport.focus)
        .key_context("AleraGpuiFileCompare")
        .on_action(move |_: &CompareNextDifference, window, cx| {
            next(true, window, cx);
        })
        .on_action(move |_: &ComparePreviousDifference, window, cx| {
            previous(false, window, cx);
        })
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            window.focus(&focus, cx);
        })
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(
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
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let selection_changed = scroll_sync.sync_scroll_selection();
                            let horizontal_changed = scroll_sync.sync_search_horizontal();
                            if selection_changed || horizontal_changed {
                                window.on_next_frame(move |_, cx| cx.notify(owner));
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                ),
        )
        .when(!viewport.changes.is_empty() && !viewport.horizontal.compact.get(), |body| {
            body.child(render_compare_overview(viewport, scope, owner))
        })
        .into_any_element()
}
