//! Project the Ghostty render state into the existing GPUI physical grid.
//! This module does not own terminal sessions, input, or Host effects.
use crate::ghostty_vt::{CellWidth, GhosttyError, GhosttyFrame, GhosttyVt};
use crate::terminal_theme::TerminalTheme;
use crate::vt_screen::{
    blend_cursor_rgb, indexed_rgb, CellStyle, CursorMarker, CursorPresentation, GridCell,
    StyleSpan, StyledRow, TerminalCursorShape,
};

fn unpack(rgb: u32) -> [u8; 3] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}

fn pack(rgb: [u8; 3]) -> u32 {
    (u32::from(rgb[0]) << 16) | (u32::from(rgb[1]) << 8) | u32::from(rgb[2])
}

/// Use the same 16/256-color palette as the existing renderer. Setting
/// defaults on the engine also handles palette-backed background-only cells.
pub fn apply_theme(vt: &mut GhosttyVt, theme: &TerminalTheme) -> Result<(), GhosttyError> {
    let palette = std::array::from_fn(|i| {
        unpack(if i < 16 {
            theme.ansi[i]
        } else {
            indexed_rgb(i as u8)
        })
    });
    vt.set_palette(
        unpack(theme.foreground),
        unpack(theme.background),
        unpack(theme.cursor),
        &palette,
    )
}

/// Preserve physical columns and UTF-8 byte ranges. A wide leading cell
/// owns both columns. A wrap-head spacer or orphan tail is blank.
pub fn styled_rows(
    frame: &GhosttyFrame,
    theme: &TerminalTheme,
    presentation: CursorPresentation,
) -> Vec<StyledRow> {
    const BOLD: u16 = 1 << 0;
    const ITALIC: u16 = 1 << 1;
    const FAINT: u16 = 1 << 2;
    const INVERSE: u16 = 1 << 4;
    const INVISIBLE: u16 = 1 << 5;
    const UNDERLINE: u16 = 0x7 << 8;
    let fg_default = pack(frame.default_foreground);
    let bg_default = pack(frame.default_background);
    let cursor_color = frame.cursor_color.map(pack).unwrap_or(theme.cursor);
    let cursor = (frame.cursor_visible && presentation.phase_visible)
        .then_some(frame.cursor)
        .flatten();
    let opacity = if presentation.opacity.is_finite() {
        presentation.opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };

    frame
        .rows
        .iter()
        .enumerate()
        .map(|(y, row)| {
            let columns = row.cells.len() as u16;
            let mut text = String::with_capacity(row.cells.len());
            let mut spans: Vec<StyleSpan> = Vec::new();
            let mut cells = Vec::with_capacity(row.cells.len());
            let mut cursor_marker = None;
            let mut col = 0usize;
            while let Some(cell) = row.cells.get(col) {
                let width = if cell.width == CellWidth::Wide
                    && row
                        .cells
                        .get(col + 1)
                        .is_some_and(|next| next.width == CellWidth::SpacerTail)
                {
                    2
                } else {
                    1
                };
                let is_cursor = cursor.is_some_and(|(x, cy)| {
                    usize::from(cy) == y && usize::from(x) >= col && usize::from(x) < col + width
                });
                let mut fg = cell.foreground.map(pack).unwrap_or(fg_default);
                let mut bg = cell.background.map(pack).unwrap_or(bg_default);
                if cell.flags & INVERSE != 0 {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags & FAINT != 0 {
                    fg = blend_cursor_rgb(fg, bg, 0.5);
                }
                if row.selection.is_some_and(|(start, end)| {
                    col <= usize::from(end) && col + width > usize::from(start)
                }) {
                    bg = theme.selection;
                }
                if is_cursor {
                    if presentation.shape == TerminalCursorShape::Block {
                        fg = blend_cursor_rgb(fg, bg_default, opacity);
                        bg = blend_cursor_rgb(bg, cursor_color, opacity);
                    } else if opacity > 0.0 {
                        cursor_marker = Some(CursorMarker {
                            shape: presentation.shape,
                            column: col as u16,
                            width: width as u16,
                            color: blend_cursor_rgb(bg, cursor_color, opacity),
                        });
                    }
                }
                let style = CellStyle {
                    fg,
                    bg,
                    bold: cell.flags & BOLD != 0,
                    italic: cell.flags & ITALIC != 0,
                    underline: cell.flags & UNDERLINE != 0,
                    cursor: is_cursor,
                };
                let start = text.len();
                if cell.flags & INVISIBLE != 0
                    || cell.text.is_empty()
                    || matches!(cell.width, CellWidth::SpacerHead | CellWidth::SpacerTail)
                {
                    text.push(' ');
                } else {
                    text.push_str(&cell.text);
                }
                let end = text.len();
                cells.push(GridCell {
                    column: col as u16,
                    width: width as u16,
                    range: start..end,
                });
                if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
                    last.range.end = end;
                } else {
                    spans.push(StyleSpan {
                        range: start..end,
                        style,
                    });
                }
                col += width;
            }
            StyledRow {
                text,
                spans,
                columns,
                cells,
                code_copy: None,
                cursor_marker,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_theme::CLASSIC_TERMINAL_THEMES;
    use crate::vt_screen::VtScreen;

    fn theme() -> &'static TerminalTheme {
        &CLASSIC_TERMINAL_THEMES[0]
    }

    fn style_at(row: &StyledRow, col: u16) -> CellStyle {
        let cell = row
            .cells
            .iter()
            .find(|c| c.column <= col && col < c.column + c.width)
            .unwrap();
        row.spans
            .iter()
            .find(|s| s.range.contains(&cell.range.start))
            .unwrap()
            .style
    }

    #[test]
    fn ghostty_selection_projection_highlights_wide_cells() {
        use crate::ghostty_vt::GhosttySelectionPoint;
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        apply_theme(&mut vt, theme()).unwrap();
        vt.feed("A中B\x1b[?25l".as_bytes());
        vt.select_range(
            GhosttySelectionPoint { row: 0, column: 1 },
            GhosttySelectionPoint { row: 0, column: 2 },
            false,
        )
        .unwrap();
        let frame = vt.render_frame().unwrap();
        let rows = styled_rows(&frame, theme(), CursorPresentation::block(1.0));
        assert_eq!(style_at(&rows[0], 1).bg, theme().selection);
        assert_eq!(style_at(&rows[0], 2).bg, theme().selection);
        assert_eq!(style_at(&rows[0], 0).bg, theme().background);
        vt.clear_selection().unwrap();
        let rows = styled_rows(
            &vt.render_frame().unwrap(),
            theme(),
            CursorPresentation::block(1.0),
        );
        assert_eq!(style_at(&rows[0], 1).bg, theme().background);
    }

    #[test]
    fn ghostty_matches_alacritty_physical_grid_and_explicit_colors() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        apply_theme(&mut vt, theme()).unwrap();
        let mut old = VtScreen::new(5, 40);
        let input = "\x1b[38;2;255;0;255m│中文AB│\r\n│😀e\u{301}XYZ│\x1b[0m\x1b[?25l";
        vt.feed(input.as_bytes());
        old.feed(input);
        let rows = styled_rows(
            &vt.render_frame().unwrap(),
            theme(),
            CursorPresentation::block(1.0),
        );
        let original = old.styled_rows_themed(theme());
        for (a, b) in rows.iter().zip(original.iter()).take(2) {
            assert_eq!(a.text, b.text);
            assert_eq!(a.cells, b.cells);
            assert_eq!(a.spans, b.spans);
            assert_eq!(a.cells.iter().map(|c| c.width).sum::<u16>(), a.columns);
        }
    }

    #[test]
    fn ghostty_theme_palette_inverse_dim_and_hidden() {
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        apply_theme(&mut vt, theme()).unwrap();
        vt.feed(b"\x1b[31mR\x1b[0m\x1b[7mI\x1b[0m\x1b[2mD\x1b[0m\x1b[8mH\x1b[0m\x1b[1;3;4mS\x1b[0m\x1b[?25l");
        let rows = styled_rows(
            &vt.render_frame().unwrap(),
            theme(),
            CursorPresentation::block(1.0),
        );
        let row = &rows[0];
        assert_eq!(&row.text[..5], "RID S");
        assert_eq!(style_at(row, 0).fg, theme().ansi[1]);
        assert_eq!(
            (style_at(row, 1).fg, style_at(row, 1).bg),
            (theme().background, theme().foreground)
        );
        assert_eq!(
            style_at(row, 2).fg,
            blend_cursor_rgb(theme().foreground, theme().background, 0.5)
        );
        assert!(style_at(row, 4).bold && style_at(row, 4).italic && style_at(row, 4).underline);
        let next = &CLASSIC_TERMINAL_THEMES[2];
        apply_theme(&mut vt, next).unwrap();
        let rows = styled_rows(
            &vt.render_frame().unwrap(),
            next,
            CursorPresentation::block(1.0),
        );
        assert_eq!(style_at(&rows[0], 0).fg, next.ansi[1]);
        assert_eq!(style_at(&rows[0], 5).bg, next.background);
    }

    #[test]
    fn ghostty_cursor_wide_tail_and_blink_use_physical_columns() {
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        apply_theme(&mut vt, theme()).unwrap();
        vt.feed("中".as_bytes());
        vt.feed(b"\x1b[1;2H");
        let frame = vt.render_frame().unwrap();
        let cursor = CursorPresentation {
            shape: TerminalCursorShape::Bar,
            opacity: 0.5,
            phase_visible: true,
        };
        let rows = styled_rows(&frame, theme(), cursor);
        let marker = rows[0].cursor_marker.unwrap();
        assert_eq!((marker.column, marker.width), (0, 2));
        assert_eq!(
            marker.color,
            blend_cursor_rgb(theme().background, theme().cursor, 0.5)
        );
        let blink = styled_rows(
            &frame,
            theme(),
            CursorPresentation {
                phase_visible: false,
                ..cursor
            },
        );
        assert!(blink[0].cursor_marker.is_none());
        let block = styled_rows(&frame, theme(), CursorPresentation::block(1.0));
        assert!(style_at(&block[0], 0).cursor);
        assert_eq!(style_at(&block[0], 0).bg, theme().cursor);
    }

    #[test]
    fn ghostty_osc_colors_stay_separate_from_theme_defaults() {
        let mut vt = GhosttyVt::new(5, 20).unwrap();
        apply_theme(&mut vt, theme()).unwrap();
        vt.feed(b"\x1b]4;1;#123456\x07\x1b]11;#102030\x07\x1b[31mX\x1b[0m\x1b[?25l");
        let next = &CLASSIC_TERMINAL_THEMES[2];
        apply_theme(&mut vt, next).unwrap();
        let rows = styled_rows(
            &vt.render_frame().unwrap(),
            next,
            CursorPresentation::block(1.0),
        );
        assert_eq!(style_at(&rows[0], 0).fg, 0x123456);
        assert_eq!(style_at(&rows[0], 1).bg, 0x102030);
    }
}
