//! Draw the physical VT grid, never the natural width of a whole text row.
use alera_gpui_desktop::vt_screen::{CellStyle, StyledRow, TerminalCursorShape};
use std::time::{Duration, Instant};
use alera_gpui_desktop::terminal::{
    estimate_terminal_viewport_with_appearance, TerminalGridAppearance, TerminalTabContextTarget, TerminalViewportProposal,
};
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use crate::workbench_idle_timers::IdleWakeSignal;
use std::{cell::{Cell, RefCell}, hash::{Hash as _, Hasher as _}, rc::Rc};
use gpui::prelude::*;
use gpui::{
    canvas, fill, point, px, rgb, size, App, Bounds, ContentMask, Context, FontStyle, FontWeight,
    HighlightStyle, IntoElement, Pixels, ShapedLine, Styled, TextAlign, TextStyle, Window,
};

/// One repaint timer per window, armed only for a focused blinking cursor.
/// A hidden/unfocused terminal is steady, and no PTY input or polling is
/// triggered by the visual blink.
#[derive(Default)]
pub(super) struct CursorBlinkClock {
    started: Option<Instant>,
    waiting: bool,
    redraw: Option<gpui::EntityId>,
}

impl CursorBlinkClock {
    /// Notifies this view at each step instead of the owner of the clock.
    pub(super) fn redraw_through(&mut self, view: gpui::EntityId) { self.redraw = Some(view); }

    pub(super) fn phase<T: 'static>(&mut self, enabled: bool, cx: &mut Context<T>, clock_for: fn(&mut T) -> &mut Self) -> bool {
        if !enabled { self.started = None; return true; }
        let elapsed = self.started.get_or_insert_with(Instant::now).elapsed().as_millis();
        if !self.waiting {
            self.waiting = true;
            let delay = Duration::from_millis((500 - elapsed % 500) as u64);
            cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(delay).await;
                let _ = owner.update(cx, |view, cx| {
                    let clock = clock_for(view);
                    clock.waiting = false;
                    if clock.started.is_none() { return; }
                    let redraw = clock.redraw.unwrap_or(cx.entity_id());
                    App::notify(cx, redraw);
                });
            }).detach();
        }
        elapsed / 500 % 2 == 0
    }
}

/// One bounded timer per window, armed only by an active edge drag.
#[derive(Default)]
pub(super) struct DragEdgeScrollClock { running:bool }
impl DragEdgeScrollClock {
    pub(super) fn arm<T:'static>(&mut self,cx:&mut Context<T>,clock_for:fn(&mut T)->&mut Self,tick:fn(&mut T,&mut Context<T>)->bool){
        if self.running{return;}
        self.running=true;
        cx.spawn(async move|owner,cx|loop{
            cx.background_executor().timer(Duration::from_millis(80)).await;
            if !owner.update(cx,|view,cx|{
                let keep=tick(view,cx);
                if !keep{clock_for(view).running=false;}
                keep
            }).unwrap_or(false){break;}
        }).detach();
    }
}

/// All terminal surfaces, PTY sizing and IME anchoring share this advance.
pub(super) fn cell_width(window: &mut Window, family: &str, font_size: f32, appearance: TerminalGridAppearance) -> f32 {
    let mut style = window.text_style();
    style.font_family = family.to_owned().into();
    style.font_weight = FontWeight(appearance.font_weight as f32);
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
    appearance: TerminalGridAppearance,
    publish: impl FnOnce(Option<(u16, u16)>, &mut App) + 'static,
) -> impl IntoElement {
    viewport_probe_with_top_inset(cell_width, row_height, appearance, 0.0, publish)
}

fn viewport_probe_with_top_inset(
    cell_width: f32,
    row_height: f32,
    appearance: TerminalGridAppearance,
    reserved_top: f32,
    publish: impl FnOnce(Option<(u16, u16)>, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |_, _, _| (),
        move |bounds, _, window, cx| {
            let clip = window.content_mask().bounds;
            let width = f32::from(bounds.size.width.min(clip.size.width));
            let height = f32::from(bounds.size.height.min(clip.size.height));
            publish(
                estimate_terminal_viewport_with_top_inset(
                    width,
                    height,
                    cell_width,
                    row_height,
                    appearance,
                    reserved_top,
                ),
                cx,
            );
        },
    ).absolute().inset_0().size_full()
}

fn estimate_terminal_viewport_with_top_inset(
    width: f32,
    height: f32,
    cell_width: f32,
    row_height: f32,
    appearance: TerminalGridAppearance,
    reserved_top: f32,
) -> Option<(u16, u16)> {
    if !reserved_top.is_finite() || reserved_top < 0.0 {
        return None;
    }
    estimate_terminal_viewport_with_appearance(
        width,
        (height - reserved_top).max(0.0),
        cell_width,
        row_height,
        appearance,
    )
}

pub(super) fn probe(
    target: Option<TerminalTabContextTarget>,
    observed: ViewportObservations,
    previous: Vec<TerminalViewportProposal>,
    wake: std::sync::Arc<IdleWakeSignal>,
    cell_width: f32,
    row_height: f32,
    appearance: TerminalGridAppearance,
) -> impl IntoElement {
    viewport_probe(cell_width, row_height, appearance, move |size, _| {
        if let (Some(target), Some((cols, rows))) = (target, size) {
            publish_viewport(
                &observed,
                &previous,
                &wake,
                TerminalViewportProposal { target, cols, rows },
            );
        }
    })
}

pub(super) fn probe_with_top_inset(
    target: Option<TerminalTabContextTarget>,
    observed: ViewportObservations,
    previous: Vec<TerminalViewportProposal>,
    wake: std::sync::Arc<IdleWakeSignal>,
    cell_width: f32,
    row_height: f32,
    appearance: TerminalGridAppearance,
    reserved_top: f32,
) -> impl IntoElement {
    viewport_probe_with_top_inset(
        cell_width,
        row_height,
        appearance,
        reserved_top,
        move |size, _| {
            if let (Some(target), Some((cols, rows))) = (target, size) {
                publish_viewport(
                    &observed,
                    &previous,
                    &wake,
                    TerminalViewportProposal { target, cols, rows },
                );
            }
        },
    )
}

fn publish_viewport(
    observed: &ViewportObservations,
    previous: &[TerminalViewportProposal],
    wake: &IdleWakeSignal,
    proposal: TerminalViewportProposal,
) {
    if !previous.iter().any(|current| current == &proposal) {
        wake.raise();
    }
    observed.borrow_mut().push(proposal);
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

fn plan(row: &StyledRow, window: &mut Window, font_size: f32, cell_width: f32, background: u32, selected: bool, appearance: TerminalGridAppearance) -> Vec<Draw> {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let _timer = crate::native_render_metrics::timer(crate::native_render_metrics::Cost::RowPlan);
    let mut text_style = window.text_style();
    text_style.font_weight = FontWeight(appearance.font_weight as f32);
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

/// Exact painted bounds, including scroll displacement and padding, are
/// recorded per visible row; do not infer column from the window origin.
#[derive(Clone,Default)]
pub(super) struct RowHit(Rc<RefCell<Option<Bounds<Pixels>>>>,UiLocale);

thread_local! {
    /// The block copied last, so exactly its button confirms the copy.
    static COPIED_CODE: Cell<Option<(u64,Instant)>> = const { Cell::new(None) };
}
const COPIED_FEEDBACK: Duration = Duration::from_secs(2);

fn code_key(code:&str)->u64{
    let mut hasher=std::hash::DefaultHasher::new();
    code.hash(&mut hasher);
    hasher.finish()
}

fn copied_recently(code:&str)->bool{
    COPIED_CODE.get().is_some_and(|(key,at)|at.elapsed()<COPIED_FEEDBACK&&key==code_key(code))
}

fn copy_code(code:&str,window:&mut Window,cx:&mut App){
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.to_owned()));
    COPIED_CODE.set(Some((code_key(code),Instant::now())));
    window.refresh();
    let window=window.window_handle();
    cx.spawn(async move |cx|{
        cx.background_executor().timer(COPIED_FEEDBACK).await;
        let _=window.update(cx,|_,window,_|window.refresh());
    }).detach();
}

impl RowHit{
    /// The copy button inside the row speaks the selected language.
    pub(super) fn localized(locale:UiLocale)->Self{Self(Default::default(),locale)}

    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub(super) fn smoke_bounds(&self)->Option<Bounds<Pixels>>{*self.0.borrow()}

    pub(super) fn pointer_sample(&self,position:gpui::Point<Pixels>,row:usize,cell_width:f32,row_height:f32,columns:u16,scale:f32)->Option<alera_gpui_desktop::terminal::TerminalPointerSample>{
        // Row bounds move with the inset, keeping click, drag, and link samples row-local.
        let column=self.column(position,cell_width,columns)?;
        let bounds=self.0.borrow();
        let bounds=bounds.as_ref()?;
        if !(0.1..=16.0).contains(&scale) || !row_height.is_finite() || row_height<=0.0 {return None;}
        let x=(f32::from(position.x-bounds.left())/cell_width-f32::from(column)).clamp(0.0,0.9999);
        let y=(f32::from(position.y-bounds.top())/row_height).clamp(0.0,0.9999);
        Some(alera_gpui_desktop::terminal::TerminalPointerSample{
            row:u16::try_from(row).ok()?,column,x_fraction:x,y_fraction:y,
            cell_width:(cell_width*scale).round().max(1.0) as u32,
            cell_height:(row_height*scale).round().max(1.0) as u32,
        })
    }
    pub(super) fn column(&self,position:gpui::Point<Pixels>,cell_width:f32,columns:u16)->Option<u16>{
        let bounds=self.0.borrow();
        let bounds=bounds.as_ref()?;
        if columns == 0 || position.y<bounds.top() || position.y>=bounds.bottom() || cell_width<=0.0 {return None;}
        if position.x < bounds.left() {
            return Some(0);
        }
        let col=(f32::from(position.x-bounds.left())/cell_width).floor() as u16;
        Some(col.min(columns.saturating_sub(1)))
    }
}

/// GPUI scroll delta is positive towards earlier content. Bound one event
/// so a high-resolution wheel cannot scan the whole history at once.
pub(super) fn wheel_lines(event:&gpui::ScrollWheelEvent,row_height:f32)->i32{
    if !row_height.is_finite()||row_height<=0.0{return 0;}
    let lines=match event.delta{
        gpui::ScrollDelta::Lines(p)=>p.y,
        gpui::ScrollDelta::Pixels(p)=>f32::from(p.y)/row_height,
    };
    if !lines.is_finite()||lines==0.0{return 0;}
    lines.signum() as i32*(lines.abs().ceil() as i32).clamp(1,12)
}

pub(super) fn row(
    row: StyledRow,
    cell_width: f32,
    row_height: f32,
    font_size: f32,
    background: u32,
    selected: bool,
    appearance: TerminalGridAppearance,
) -> impl IntoElement {
    row_with_hit(row,cell_width,row_height,font_size,background,selected,appearance,None,Vec::new())
}

/// Physical columns of a byte range, for painting a search match.
pub(super) fn columns_of(row:&StyledRow,bytes:&std::ops::Range<usize>)->Option<std::ops::Range<u16>>{
    let mut cells=row.cells.iter().filter(|cell|cell.range.start<bytes.end&&cell.range.end>bytes.start);
    let first=cells.next()?;
    let last=cells.last().unwrap_or(first);
    Some(first.column..last.column+last.width)
}

pub(super) fn row_with_hit(
    mut row: StyledRow,
    cell_width: f32,
    row_height: f32,
    font_size: f32,
    background: u32,
    selected: bool,
    appearance: TerminalGridAppearance,
    hit: Option<RowHit>,
    highlights: Vec<(std::ops::Range<u16>,u32)>,
) -> impl IntoElement {
    let width = row.columns as f32 * cell_width;
    // A native pointer may hit the trailing half of a double-width cell.
    // Paint both halves just as native copy includes the complete grapheme.
    let highlights=highlights.into_iter().map(|(mut range,color)|{
        for cell in &row.cells {
            let end=cell.column+cell.width;
            if cell.column<range.end && end>range.start {
                range.start=range.start.min(cell.column);
                range.end=range.end.max(end);
            }
        }
        (range,color)
    }).collect::<Vec<_>>();
    let code_copy=row.code_copy.take();
    let locale=hit.as_ref().map(|hit|hit.1).unwrap_or_default();
    let cursor_marker=row.cursor_marker;
    // Opt-in test marker, also available in the local default-preview
    // Release candidate. Report only the physical-cell paint position,
    // never terminal contents, and only for an owned test string.
    // Normal Release builds do not include this diagnostic.
    #[cfg(all(feature="ghostty-vt-experiment",any(debug_assertions,feature="ghostty-vt-default-preview")))]
    let input_probe_column=std::env::var("ALERA_GPUI_ISOLATED_INPUT_MARKER").ok()
        .filter(|_|std::env::var_os("ALERA_GPUI_TSF_TRACE").is_some())
        .filter(|s|s.starts_with("GHOSTTY_INPUT_READY_")&&s.len()<=64&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'))
        .and_then(|marker|{
            let byte=row.text.find(&marker)?;
            row.cells.iter().find(|cell|cell.range.contains(&byte)).map(|cell|cell.column)
        });
    // Debug-only, explicitly isolated fixture: inspect the row model and
    // the clipped paint operation without logging any PTY text.
    #[cfg(all(feature="ghostty-vt-experiment",debug_assertions))]
    let dual_input_probe=if std::env::var_os("ALERA_GPUI_ISOLATED_DUAL_INPUT_PAINT").as_deref()==Some(std::ffi::OsStr::new("1"))
        && std::env::var_os("ALERA_GPUI_ISOLATED_DUAL_GHOSTTY").is_some()
        && std::env::var_os("ALERA_GPUI_ISOLATED_STREAM_DIAGNOSTICS").is_some()
    {
        row.text.find("MMMMMMMMMMMMMMMM").and_then(|byte|{
            let cell=row.cells.iter().find(|cell|cell.range.contains(&byte))?;
            let span=row.spans.iter().find(|span|span.range.contains(&byte))?;
            let color=span.style.bg;
            let expected=[0x11e789,0xe54fad,0x2fa6ef].contains(&color);
            eprintln!("GPUI_GHOSTTY_DUAL_INPUT_ROW column={} bg={color:06x} expected={} selected={}",cell.column,u8::from(expected),u8::from(selected));
            Some((cell.column,color,selected))
        })
    }else{None};
    let grid=canvas(
        move |bounds, window, _| {
            if let Some(hit)=&hit { *hit.0.borrow_mut()=Some(bounds); }
            let clip = window.content_mask().bounds;
            if bounds.bottom() <= clip.top() || bounds.top() >= clip.bottom() {
                Vec::new()
            } else {
                plan(&row, window, font_size, cell_width, background, selected, appearance)
            }
        },
        move |bounds, draws, window, cx: &mut App| {
            let y = bounds.top();
            let h = px(row_height);
            let x = |column: u16| bounds.left() + px(column as f32 * cell_width);
            #[cfg(all(feature="ghostty-vt-experiment",any(debug_assertions,feature="ghostty-vt-default-preview")))]
            if let Some(column)=input_probe_column.filter(|_|!draws.is_empty()){
                let probe=point(x(column)+px(cell_width/2.0),y+h/2.0);
                let clip=window.content_mask().bounds;
                if probe.x>=clip.left()&&probe.x<clip.right()&&probe.y>=clip.top()&&probe.y<clip.bottom(){
                    let scale=window.scale_factor();
                    eprintln!("GPUI_GHOSTTY_INPUT_HIT x={} y={} scale={}",f32::from(probe.x),f32::from(probe.y),scale);
                }
            }
            #[cfg(all(feature="ghostty-vt-experiment",debug_assertions))]
            if let Some((column,color,selected))=dual_input_probe{
                let probe=point(x(column)+px(cell_width/2.0),y+h/2.0);
                let clip=window.content_mask().bounds;
                let visible=probe.x>=clip.left()&&probe.x<clip.right()&&probe.y>=clip.top()&&probe.y<clip.bottom();
                let covered=draws.iter().any(|draw|matches!(draw,Draw::Background{start,end,color:bg} if *start<=column&&column<*end&&*bg==color));
                eprintln!("GPUI_GHOSTTY_DUAL_INPUT_PAINT bg={color:06x} selected={} visible={} background_draw={} x={} y={} scale={}",u8::from(selected),u8::from(visible),u8::from(covered),f32::from(probe.x),f32::from(probe.y),window.scale_factor());
            }
            for draw in &draws {
                if let Draw::Background { start, end, color } = *draw {
                    rect(window, Bounds::new(point(x(start), y), size(x(end)-x(start), h)), color);
                }
            }
            for (range,color) in &highlights {
                rect(window,Bounds::new(point(x(range.start),y),size(x(range.end)-x(range.start),h)),*color);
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
            if let Some(marker) = cursor_marker {
                let thickness = px(2.0).min(h);
                let cursor_bounds = match marker.shape {
                    TerminalCursorShape::Bar => Some(Bounds::new(point(x(marker.column), y), size(thickness.min(px(cell_width)), h))),
                    TerminalCursorShape::Underline => Some(Bounds::new(point(x(marker.column), y+h-thickness), size(px(cell_width * f32::from(marker.width)), thickness))),
                    TerminalCursorShape::Block => None,
                };
                if let Some(bounds) = cursor_bounds {
                    rect(window,bounds,marker.color);
                }
            }
        },
    ).w(px(width)).h(px(row_height)).flex_shrink_0();
    // Keep the button within the closing fence row, without adding a PTY
    // row or changing grid/IME geometry. Clipboard writes require a click.
    gpui::div().relative().w(px(width)).h(px(row_height)).flex_shrink_0().child(grid)
        .children(code_copy.map(|code|{
            gpui::div().id("copy-fenced-terminal-code").absolute().right_0().top_0()
                .h(px(row_height)).px(px(6.0)).flex().items_center().rounded_sm()
                .bg(rgb(crate::PANEL)).text_color(rgb(crate::TEXT)).text_size(px(10.0))
                .border_1().border_color(rgb(crate::BORDER)).cursor_pointer().child(tr(locale,if copied_recently(&code){"Copied"}else{"Copy code"}))
                .on_mouse_down(gpui::MouseButton::Left,|_,_,cx|cx.stop_propagation())
                .on_mouse_up(gpui::MouseButton::Left,|_,_,cx|cx.stop_propagation())
                .on_click(move |_,window,cx|{
                    copy_code(&code,window,cx);
                    cx.stop_propagation();
                })
        }))
}

#[cfg(test)]
#[test]
fn terminal_viewport_reserves_space_above_agent_output() {
    let appearance = TerminalGridAppearance::default();
    assert_eq!(
        estimate_terminal_viewport_with_top_inset(400.0, 200.0, 10.0, 20.0, appearance, 0.0),
        Some((37, 8)),
    );
    assert_eq!(
        estimate_terminal_viewport_with_top_inset(400.0, 200.0, 10.0, 20.0, appearance, 30.0),
        Some((37, 7)),
    );
    assert_eq!(
        estimate_terminal_viewport_with_top_inset(400.0, 200.0, 10.0, 20.0, appearance, -1.0),
        None,
    );
}

#[cfg(test)]
#[test]
fn terminal_pointer_samples_stay_row_local_after_a_reserved_top_inset() {
    let hit = RowHit::localized(UiLocale::default());
    *hit.0.borrow_mut() = Some(Bounds::new(
        point(px(12.0), px(44.0)),
        size(px(100.0), px(20.0)),
    ));

    let sample = hit
        .pointer_sample(point(px(17.0), px(49.0)), 3, 10.0, 20.0, 10, 1.0)
        .unwrap();

    assert_eq!(sample.row, 3);
    assert_eq!(sample.column, 0);
    assert!((sample.x_fraction - 0.5).abs() < 0.001);
    assert!((sample.y_fraction - 0.25).abs() < 0.001);
}
