//! Terminal grid appearance, viewport geometry, and local resize coordination.

use super::TerminalTabContextTarget;
use crate::vt_screen::{CursorPresentation, TerminalCursorShape};
use serde_json::Value;
use std::time::{Duration, Instant};

const AUTO_RESIZE_DEBOUNCE: Duration = Duration::from_millis(300);

/// An auto-resize request is bound to one exact still-live Host tab, not to
/// whichever terminal happens to be selected when the background task runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalViewportProposal {
    pub target: TerminalTabContextTarget,
    pub cols: u16,
    pub rows: u16,
}

/// Translate the drawable terminal content region (not the whole window)
/// into bounded VT dimensions. JetBrains Mono is rendered at font_px, with
/// GPUI row line-height = 1.3 * font_px. Rounding down avoids overflow.
pub fn estimate_terminal_viewport(
    region_width_px: f32,
    region_height_px: f32,
    font_px: f32,
) -> Option<(u16, u16)> {
    estimate_terminal_viewport_with_line_height(region_width_px, region_height_px, font_px, 1.3)
}

/// Classic TerminalSettings defaults to AleraTokens.space12 for both axes.
/// Keep VT row estimation and Windows IME candidate anchoring in sync with UI.
pub const TERMINAL_PADDING_X: f32 = 12.0;
pub const TERMINAL_PADDING_Y: f32 = 12.0;

/// Resolve the same four portable overrides as Classic without modifying
/// the generated ANSI palette, PTY parser, or any already-open session.
pub fn terminal_theme_from_shared(values:&serde_json::Map<String,Value>)->crate::terminal_theme::TerminalTheme{
    let name=values.get("terminal.themeName").and_then(Value::as_str).unwrap_or("Alera Dark");
    let mut theme=*crate::terminal_theme::theme_for_name(name);
    if let Some(colors)=values.get("terminal.colorOverrides").and_then(alera_core::desktop_settings_contract::normalize_terminal_color_overrides){
        for (field,color) in [("foreground",&mut theme.foreground),("background",&mut theme.background),("cursor",&mut theme.cursor),("selection",&mut theme.selection)]{
            if let Some(value)=colors[field].as_str().and_then(|hex|u32::from_str_radix(&hex[1..],16).ok()){*color=value;}
        }
    }
    let opacity=values.get("terminal.backgroundOpacity").and_then(Value::as_f64).unwrap_or(1.0);
    theme.background=blend_background(theme.background,opacity);
    theme
}

/// The terminal sits on the opaque application background, as in Classic.
fn blend_background(color:u32,opacity:f64)->u32{
    if !(0.0..1.0).contains(&opacity){return color;}
    [16,8,0].into_iter().fold(0,|out,shift|{
        let channel=|value:u32|f64::from((value>>shift)&0xff);
        let mixed=channel(color)*opacity+channel(crate::visual_tokens::BG)*(1.0-opacity);
        out|((mixed.round() as u32)<<shift)
    })
}

#[cfg(test)]
mod background_opacity_tests {
    use super::*;
    #[test]
    fn background_opacity_mixes_with_the_application_background() {
        let background=|opacity:Value|terminal_theme_from_shared(serde_json::json!({
            "terminal.backgroundOpacity":opacity,
            "terminal.colorOverrides":{"background":"#ffffff"},
        }).as_object().unwrap()).background;
        assert_eq!(background(serde_json::json!(1)),0xffffff);
        assert_eq!(background(serde_json::json!(0)),crate::visual_tokens::BG);
        assert_eq!(background(serde_json::json!(0.5)),0x888888);
    }
}

/// Safe defaults match Classic and older Runtime Hosts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalGridAppearance {
    pub font_weight: u16,
    pub cursor_opacity: f32,
    pub cursor_shape: TerminalCursorShape,
    pub cursor_blink: bool,
    pub padding_x: f32,
    pub padding_y: f32,
}
impl Default for TerminalGridAppearance {
    fn default() -> Self {
        Self { font_weight: 400, cursor_opacity: 1.0, cursor_shape: TerminalCursorShape::Block, cursor_blink: false, padding_x: TERMINAL_PADDING_X, padding_y: TERMINAL_PADDING_Y }
    }
}
impl TerminalGridAppearance {
    pub fn from_shared(values: &serde_json::Map<String, serde_json::Value>) -> Self {
        let valid = |path: &str| values.get(path).filter(|value| alera_core::desktop_settings_contract::valid_extended_portable(path,value));
        Self {
            font_weight: valid("terminal.fontWeight").and_then(serde_json::Value::as_u64).unwrap_or(400) as u16,
            cursor_opacity: valid("terminal.cursorOpacity").and_then(serde_json::Value::as_f64).unwrap_or(1.0) as f32,
            cursor_shape: TerminalCursorShape::from_setting(valid("terminal.cursorShape").and_then(serde_json::Value::as_str)),
            cursor_blink: valid("terminal.cursorBlink").and_then(serde_json::Value::as_bool).unwrap_or(false),
            padding_x: valid("terminal.paddingX").and_then(serde_json::Value::as_f64).unwrap_or(TERMINAL_PADDING_X as f64) as f32,
            padding_y: valid("terminal.paddingY").and_then(serde_json::Value::as_f64).unwrap_or(TERMINAL_PADDING_Y as f64) as f32,
        }
    }
    pub fn cursor(self, phase_visible: bool) -> CursorPresentation {
        CursorPresentation { shape: self.cursor_shape, opacity: self.cursor_opacity, phase_visible }
    }
    fn valid_padding(self) -> bool {
        (0.0..=64.0).contains(&self.padding_x) && (0.0..=64.0).contains(&self.padding_y)
    }
}

pub fn estimate_terminal_viewport_with_line_height(
    region_width_px: f32,
    region_height_px: f32,
    font_px: f32,
    line_height_factor: f32,
) -> Option<(u16, u16)> {
    if !font_px.is_finite()
        || !line_height_factor.is_finite()
        || !(0.8..=2.4).contains(&line_height_factor)
        || !(8.0..=48.0).contains(&font_px)
    {
        return None;
    }
    // Retain the historical API for non-GPUI callers; the native frontend
    // uses the actual shaped font advance through the metrics API below.
    estimate_terminal_viewport_with_cell_metrics(
        region_width_px,
        region_height_px,
        font_px * 0.62,
        font_px * line_height_factor,
    )
}

/// Translate a drawable GPUI Terminal pane into PTY cells using the measured
/// monospace glyph advance. The same metrics must be used for the IME cursor.
/// Avoid assuming all user-selectable monospace families are 0.62em wide.
pub fn estimate_terminal_viewport_with_cell_metrics(
    region_width_px: f32,
    region_height_px: f32,
    cell_width_px: f32,
    row_height_px: f32,
) -> Option<(u16, u16)> {
    estimate_terminal_viewport_with_appearance(region_width_px, region_height_px, cell_width_px, row_height_px, TerminalGridAppearance::default())
}

pub fn estimate_terminal_viewport_with_appearance(
    region_width_px: f32, region_height_px: f32, cell_width_px: f32, row_height_px: f32,
    appearance: TerminalGridAppearance,
) -> Option<(u16, u16)> {
    if !appearance.valid_padding() || !region_width_px.is_finite()
        || !region_height_px.is_finite()
        || !cell_width_px.is_finite()
        || !row_height_px.is_finite()
        || !(3.0..=64.0).contains(&cell_width_px)
        || !(6.0..=128.0).contains(&row_height_px)
    {
        return None;
    }
    let columns = ((region_width_px - 2.0 * appearance.padding_x) / cell_width_px).floor();
    let lines = ((region_height_px - 2.0 * appearance.padding_y) / row_height_px).floor();
    if columns < 20.0 || lines < 5.0 {
        return None;
    }
    Some((columns.min(512.0) as u16, lines.min(200.0) as u16))
}

/// Position the tiny Windows IME input capture near the actual VT cursor,
/// not at the top-left of its Terminal pane. Reuse the same JetBrains Mono
/// metrics as Native's existing viewport estimator and clamp to the visible
/// panel so a narrow/scrolling split cannot strand the candidate popup offscreen.
/// The Host PTY dimensions and cursor are never changed by this calculation.
pub fn terminal_ime_anchor_px(
    cursor: (u16, u16),
    panel_width_px: f32,
    panel_height_px: f32,
    font_px: f32,
) -> Option<(f32, f32)> {
    terminal_ime_anchor_with_line_height(cursor, panel_width_px, panel_height_px, font_px, 1.3)
}

pub fn terminal_ime_anchor_with_line_height(
    cursor: (u16, u16),
    panel_width_px: f32,
    panel_height_px: f32,
    font_px: f32,
    line_height_factor: f32,
) -> Option<(f32, f32)> {
    if !font_px.is_finite()
        || !line_height_factor.is_finite()
        || !(0.8..=2.4).contains(&line_height_factor)
        || !(8.0..=48.0).contains(&font_px)
    {
        return None;
    }
    terminal_ime_anchor_with_cell_metrics(
        cursor,
        panel_width_px,
        panel_height_px,
        font_px * 0.62,
        font_px * line_height_factor,
    )
}

/// Match the IME capture position to the actual GPUI-shaped VT cell advance
/// (rather than the default-family estimate), including resized split panes.
pub fn terminal_ime_anchor_with_cell_metrics(
    cursor: (u16, u16),
    panel_width_px: f32,
    panel_height_px: f32,
    cell_width_px: f32,
    row_height_px: f32,
) -> Option<(f32, f32)> {
    terminal_ime_anchor_with_appearance(cursor, panel_width_px, panel_height_px, cell_width_px, row_height_px, TerminalGridAppearance::default())
}

pub fn terminal_ime_anchor_with_appearance(
    cursor: (u16, u16), panel_width_px: f32, panel_height_px: f32,
    cell_width_px: f32, row_height_px: f32, appearance: TerminalGridAppearance,
) -> Option<(f32, f32)> {
    if !appearance.valid_padding() || !panel_width_px.is_finite()
        || !panel_height_px.is_finite()
        || !cell_width_px.is_finite()
        || !row_height_px.is_finite()
        || !(3.0..=64.0).contains(&cell_width_px)
        || !(6.0..=128.0).contains(&row_height_px)
        || panel_width_px < 32.0
        || panel_height_px < 24.0
    {
        return None;
    }
    let visible_cols = ((panel_width_px - 2.0 * appearance.padding_x) / cell_width_px)
        .floor()
        .max(1.0);
    let visible_rows = ((panel_height_px - 2.0 * appearance.padding_y) / row_height_px)
        .floor()
        .max(1.0);
    let col = (cursor.1 as f32).min(visible_cols - 1.0);
    let row = (cursor.0 as f32).min(visible_rows - 1.0);
    Some((
        (appearance.padding_x + col * cell_width_px).min(panel_width_px - 2.0),
        (appearance.padding_y + row * row_height_px).min(panel_height_px - 2.0),
    ))
}

/// Position the IME anchor inside a terminal whose rendered content starts
/// below reserved toolbar space. The same inset is removed from the usable
/// height before clamping, then restored in the resulting pane-local y value.
pub fn terminal_ime_anchor_with_top_inset(
    cursor: (u16, u16),
    panel_width_px: f32,
    panel_height_px: f32,
    cell_width_px: f32,
    row_height_px: f32,
    appearance: TerminalGridAppearance,
    reserved_top_px: f32,
) -> Option<(f32, f32)> {
    if !reserved_top_px.is_finite() || reserved_top_px < 0.0 {
        return None;
    }
    let available_height = panel_height_px - reserved_top_px;
    let (x, y) = terminal_ime_anchor_with_appearance(
        cursor,
        panel_width_px,
        available_height,
        cell_width_px,
        row_height_px,
        appearance,
    )?;
    Some((x, reserved_top_px + y))
}

/// A single, bounded per-Workbench debounce/coalescing gate.  Only visible
/// Host tab identities are observed; each unique viewport is sent at most
/// once until its dimensions change. A failed Host request is not spammed
/// repeatedly while the user is idle.
#[derive(Debug, Default)]
pub struct TerminalAutoResizeGate {
    pending: Vec<(TerminalViewportProposal, std::time::Instant)>,
    attempted: Vec<TerminalViewportProposal>,
    manually_suspended: Vec<TerminalTabContextTarget>,
}

impl TerminalAutoResizeGate {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.attempted.clear();
        self.manually_suspended.clear();
    }

    /// Explicit manual viewport presets win over a pending auto-resize until
    /// the displayed pane size or font changes again.
    pub fn suspend_until_changed(&mut self, target: &TerminalTabContextTarget) {
        if let Some((current, _)) = self
            .pending
            .iter()
            .find(|(current, _)| &current.target == target)
        {
            let current = current.clone();
            self.attempted.retain(|old| &old.target != target);
            self.attempted.push(current);
        }
        self.pending
            .retain(|(current, _)| &current.target != target);
        // Invalidate any in-flight automatic response even when debounce
        // already dispatched it before the user chose a manual size.
        if self.attempted.iter().any(|current| &current.target == target) {
            self.manually_suspended.retain(|old| old != target);
            self.manually_suspended.push(target.clone());
        }
    }

    pub fn observe(&mut self, visible: Vec<TerminalViewportProposal>, now: std::time::Instant) {
        // A Host tab can be mirrored in multiple visible panes while owning
        // only one PTY geometry. Avoid constantly resetting debounce when
        // those panes propose different sizes for the same session.
        let mut unique: Vec<TerminalViewportProposal> = Vec::new();
        for proposal in visible {
            if let Some(previous) = unique
                .iter_mut()
                .find(|previous| previous.target == proposal.target)
            {
                previous.cols = previous.cols.min(proposal.cols);
                previous.rows = previous.rows.min(proposal.rows);
            } else {
                unique.push(proposal);
            }
        }
        // A manual preset stays authoritative until the observable pane
        // geometry changes or its Host tab disappears.
        self.manually_suspended.retain(|target| {
            unique.iter().any(|visible| {
                &visible.target == target
                    && self.attempted.iter().any(|previous| previous == visible)
            })
        });
        self.pending
            .retain(|(pending, _)| unique.iter().any(|new| new.target == pending.target));
        self.attempted
            .retain(|attempted| unique.iter().any(|new| new.target == attempted.target));
        // The mixed Workbench split and the inner Terminal split can expose
        // three sessions; never starve the third behind the old take(2) limit.
        for new in unique.into_iter().take(8) {
            if self.attempted.iter().any(|attempted| attempted == &new) {
                self.pending
                    .retain(|(pending, _)| pending.target != new.target);
                continue;
            }
            if let Some((current, since)) = self
                .pending
                .iter_mut()
                .find(|(current, _)| current.target == new.target)
            {
                if *current != new {
                    *current = new;
                    *since = now;
                }
            } else {
                self.pending.push((new, now));
            }
        }
    }

    pub fn take_ready(&mut self, now: std::time::Instant) -> Vec<TerminalViewportProposal> {
        self.take_ready_excluding(now, &[])
    }

    /// Serialize automatic resize RPCs for each PTY; retain the newest
    /// pending dimensions while the previous request is in flight.
    pub fn take_ready_excluding(
        &mut self,
        now: std::time::Instant,
        inflight: &[String],
    ) -> Vec<TerminalViewportProposal> {
        let mut ready = Vec::new();
        self.pending.retain(|(change, since)| {
            if now.saturating_duration_since(*since) >= AUTO_RESIZE_DEBOUNCE
                && !inflight.contains(&change.target.handle)
            {
                ready.push(change.clone());
                false
            } else {
                true
            }
        });
        for change in &ready {
            self.attempted
                .retain(|previous| previous.target != change.target);
            self.attempted.push(change.clone());
        }
        ready
    }

    pub fn next_wake_deadline(&self, inflight: &[String]) -> Option<Instant> {
        self.pending
            .iter()
            .filter(|(change, _)| !inflight.contains(&change.target.handle))
            .filter_map(|(_, since)| since.checked_add(AUTO_RESIZE_DEBOUNCE))
            .min()
    }

    /// A resize request may return after the window has been resized again.
    /// Only the latest still-visible proposal can change the local VT grid.
    pub fn can_apply_response(&self, request: &TerminalViewportProposal) -> bool {
        !self.manually_suspended.contains(&request.target)
            && self.attempted.iter().any(|attempted| attempted == request)
            && !self
                .pending
                .iter()
                .any(|(pending, _)| pending.target == request.target && pending != request)
    }
}
