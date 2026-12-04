//! Draw the physical VT grid, never the natural width of a whole text row.
use alera_gpui_desktop::vt_screen::{CellStyle, StyledRow};
use alera_gpui_desktop::terminal::{
    estimate_terminal_viewport_with_cell_metrics, TerminalTabContextTarget, TerminalViewportProposal,
};
use std::{cell::RefCell, rc::Rc};
use gpui::{
    canvas, fill, point, px, rgb, size, App, Bounds, ContentMask, FontStyle, FontWeight,
    HighlightStyle, IntoElement, Pixels, ShapedLine, Styled, TextAlign, TextStyle, Window,
};

/// All terminal surfaces, PTY sizing and IME anchoring share this advance.
pub(super) fn cell_width(window: &mut Window, family: &str, font_size: f32) -> f32 {
    let mut style = window.text_style();
    style.font_family = family.to_owned().into();
    let line = window.text_system().shape_line(
        "0".into(), px(font_size), &[style.to_run(1)], None,
    );
    let width = f32::from(line.width());
    if (3.0..=64.0).contains(&width) { width } else { font_size * 0.62 }
}

pub(super) type ViewportObservations = Rc<RefCell<Vec<TerminalViewportProposal>>>;

/// Measure the scroll viewport after flex layout. The parent content mask
/// excludes borders; the shared estimator removes padding exactly once.
pub(super) fn viewport_probe(
    cell_width: f32,
    row_height: f32,
    publish: impl FnOnce(Option<(u16, u16)>, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |_, _, _| (),
        move |bounds, _, window, cx| {
            let clip = window.content_mask().bounds;
            let width = f32::from(bounds.size.width.min(clip.size.width));
            let height = f32::from(bounds.size.height.min(clip.size.height));
            publish(estimate_terminal_viewport_with_cell_metrics(width, height, cell_width, row_height), cx);
        },
    ).absolute().inset_0().size_full()
}

pub(super) fn probe(
    target: Option<TerminalTabContextTarget>,
    observed: ViewportObservations,
    cell_width: f32,
    row_height: f32,
) -> impl IntoElement {
    viewport_probe(cell_width, row_height, move |size, _| {
        if let (Some(target), Some((cols, rows))) = (target, size) {
            observed.borrow_mut().push(TerminalViewportProposal { target, cols, rows });
        }
    })
}

enum Draw {
    Background { start: u16, end: u16, color: u32 },
    Glyph { start: u16, width: u16, line: ShapedLine, center: bool },
    Box { column: u16, edges: u8, color: u32 },
    Underline { start: u16, end: u16, color: u32 },
}

// The common TUI border characters need strokes to reach the cell edge,
// regardless of fallback font or user-configured line height.
const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;
fn box_edges(text: &str) -> Option<u8> {
    Some(match text {
        "─" => LEFT | RIGHT,
        "│" => UP | DOWN,
        "┌" => RIGHT | DOWN,
        "┐" => LEFT | DOWN,
        "└" => RIGHT | UP,
        "┘" => LEFT | UP,
        "├" => UP | RIGHT | DOWN,
        "┤" => UP | LEFT | DOWN,
        "┬" => LEFT | RIGHT | DOWN,
        "┴" => LEFT | RIGHT | UP,
        "┼" => LEFT | RIGHT | UP | DOWN,
        _ => return None,
    })
}

fn shape(window: &mut Window, style: &TextStyle, cell_style: CellStyle, font_size: f32, text: &str) -> ShapedLine {
    let run = style.clone().highlight(HighlightStyle {
        color: Some(rgb(cell_style.fg).into()),
        font_weight: cell_style.bold.then_some(FontWeight::BOLD),
        font_style: cell_style.italic.then_some(FontStyle::Italic),
        ..Default::default()
    }).to_run(text.len());
    window.text_system().shape_line(text.to_owned().into(), px(font_size), &[run], None)
}

fn plan(row: &StyledRow, window: &mut Window, font_size: f32, cell_width: f32, background: u32, selected: bool) -> Vec<Draw> {
    let text_style = window.text_style();
    let mut draws = Vec::new();
    let mut cell_index = 0;
    for span in &row.spans {
        let first = cell_index;
        while cell_index < row.cells.len() && row.cells[cell_index].range.start < span.range.end {
            cell_index += 1;
        }
        let cells = &row.cells[first..cell_index];
        let (Some(start), Some(end)) = (cells.first(), cells.last()) else { continue };
        let end_col = end.column + end.width;
        let style = span.style;
        if !selected && style.bg != background {
            draws.push(Draw::Background { start: start.column, end: end_col, color: style.bg });
        }
        if style.underline {
            draws.push(Draw::Underline { start: start.column, end: end_col, color: style.fg });
        }
        let mut i = 0;
        while i < cells.len() {
            let cell = &cells[i];
            let text = &row.text[cell.range.clone()];
            if text == " " {
                i += 1;
                continue;
            }
            if cell.width == 1 {
                if let Some(edges) = box_edges(text) {
                    draws.push(Draw::Box { column: cell.column, edges, color: style.fg });
                    i += 1;
                    continue;
                }
            }
            // Fast path for contiguous ASCII: validate EVERY column boundary
            // so proportional fallback, kerning and ligatures cannot drift.
            if cell.width == 1 && text.len() == 1 && text.is_ascii() {
                let mut j = i + 1;
                while j < cells.len() {
                    let next = &cells[j];
                    let prev = &cells[j - 1];
                    if next.width != 1 || next.column != prev.column + 1
                        || next.range.len() != 1 || !row.text[next.range.clone()].is_ascii() {
                        break;
                    }
                    j += 1;
                }
                // The remaining blank VT cells already have their exact
                // background and don't need text shaping.
                while j > i + 1 && &row.text[cells[j - 1].range.clone()] == " " {
                    j -= 1;
                }
                if j > i + 1 {
                    let text = &row.text[cell.range.start..cells[j - 1].range.end];
                    let line = shape(window, &text_style, style, font_size, text);
                    let count = j - i;
                    let aligned = (0..=count).all(|offset| {
                        (f32::from(line.x_for_index(offset)) - offset as f32 * cell_width).abs() <= 0.05
                    });
                    if aligned {
                        draws.push(Draw::Glyph { start: cell.column, width: count as u16, line, center: false });
                        i = j;
                        continue;
                    }
                    // Do not reshape all progressively shorter substrings
                    // if a fallback/ligature made the ASCII run non-uniform.
                    for cell in &cells[i..j] {
                        let text = &row.text[cell.range.clone()];
                        if text != " " {
                            let line = shape(window, &text_style, style, font_size, text);
                            draws.push(Draw::Glyph { start: cell.column, width: 1, line, center: true });
                        }
                    }
                    i = j;
                    continue;
                }
            }
            let line = shape(window, &text_style, style, font_size, text);
            draws.push(Draw::Glyph { start: cell.column, width: cell.width, line, center: true });
            i += 1;
        }
    }
    draws
}

fn rect(window: &mut Window, bounds: Bounds<Pixels>, color: u32) {
    window.paint_quad(fill(bounds, rgb(color)));
}

pub(super) fn row(
    row: StyledRow,
    cell_width: f32,
    row_height: f32,
    font_size: f32,
    background: u32,
    selected: bool,
) -> impl IntoElement {
    let width = row.columns as f32 * cell_width;
    canvas(
        move |bounds, window, _| {
            let clip = window.content_mask().bounds;
            if bounds.bottom() <= clip.top() || bounds.top() >= clip.bottom() {
                Vec::new()
            } else {
                plan(&row, window, font_size, cell_width, background, selected)
            }
        },
        move |bounds, draws, window, cx: &mut App| {
            let y = bounds.top();
            let h = px(row_height);
            let x = |column: u16| bounds.left() + px(column as f32 * cell_width);
            for draw in &draws {
                if let Draw::Background { start, end, color } = *draw {
                    rect(window, Bounds::new(point(x(start), y), size(x(end)-x(start), h)), color);
                }
            }
            for draw in draws {
                match draw {
                    Draw::Background { .. } => {}
                    Draw::Underline { start, end, color } => {
                        rect(window, Bounds::new(point(x(start), y + h - px(1.0)), size(x(end)-x(start), px(1.0))), color);
                    }
                    Draw::Glyph { start, width, line, center } => {
                        let left = x(start);
                        let w = px(width as f32 * cell_width);
                        let offset = if center { ((w - line.width()) / 2.0).max(px(0.0)) } else { px(0.0) };
                        let clip = Bounds::new(point(left, y), size(w, h));
                        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                            let _ = line.paint(point(left + offset, y), h, TextAlign::Left, None, window, cx);
                        });
                    }
                    Draw::Box { column, edges, color } => {
                        let left = x(column);
                        let w = px(cell_width);
                        let half_w = w / 2.0;
                        let half_h = h / 2.0;
                        let t = px(1.0 / window.scale_factor().max(1.0));
                        let half_t = t / 2.0;
                        let cx = left + half_w;
                        let cy = y + half_h;
                        if edges & LEFT != 0 {
                            rect(window, Bounds::new(point(left, cy - half_t), size(half_w + half_t, t)), color);
                        }
                        if edges & RIGHT != 0 {
                            rect(window, Bounds::new(point(cx - half_t, cy - half_t), size(half_w + half_t, t)), color);
                        }
                        if edges & UP != 0 {
                            rect(window, Bounds::new(point(cx - half_t, y), size(t, half_h + half_t)), color);
                        }
                        if edges & DOWN != 0 {
                            rect(window, Bounds::new(point(cx - half_t, cy - half_t), size(t, half_h + half_t)), color);
                        }
                    }
                }
            }
        },
    ).w(px(width)).h(px(row_height)).flex_shrink_0()
}
