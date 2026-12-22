//! Virtualized editor rows and their native paint metrics.
use super::*;

/// Transparent overlay occupying exactly the painted row. Unlike heuristic
/// character-width hit testing, its native ShapedLine uses the same GPUI
/// styled font runs as the visible syntax-highlighted Editor text.
struct EditorLineMetrics {
    editor: Entity<NativeEditor>,
    index: usize,
    start: usize,
    end: usize,
    text: String,
    caret: usize,
    /// The same StyledText runs must shape pointer/IME geometry, even when
    /// Classic themes use bold or italic glyphs with different advances.
    highlights: Vec<(Range<usize>, gpui::HighlightStyle)>,
}

impl IntoElement for EditorLineMetrics {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for EditorLineMetrics {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Option<ShapedLine> {
        let style = window.text_style();
        let runs: Vec<TextRun> = editor_shaped_segments(&self.text, &self.highlights)
            .into_iter()
            .map(|(range, highlight)| {
                let len = range.end - range.start;
                if let Some(highlight) = highlight {
                    style.clone().highlight(highlight).to_run(len)
                } else {
                    style.to_run(len)
                }
            })
            .collect();
        let font_size = style.font_size.to_pixels(window.rem_size());
        Some(
            window
                .text_system()
                .shape_line(self.text.clone().into(), font_size, &runs, None),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        shaped: &mut Option<ShapedLine>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(line) = shaped.take() else { return };
        let clip = window.content_mask().bounds;
        // Paint a 1px native caret without inserting a fake glyph into
        // the visible text, which previously shifted all later glyphs.
        if self.caret >= self.start
            && self.caret <= self.end
            && self.editor.read(cx).document().selection().is_empty()
            && self.editor.read(cx).focus_handle(cx).is_focused(window)
        {
            let local = self.caret - self.start;
            let cursor_x = bounds.left() + line.x_for_index(local);
            if bounds.bottom() > clip.top() && bounds.top() < clip.bottom() {
                let caret_color =
                    palette_for_name(self.editor.read(cx).syntax.theme_name()).foreground;
                window.paint_quad(fill(
                    Bounds::new(
                        point(cursor_x, bounds.top()),
                        size(px(1.5), bounds.size.height),
                    ),
                    rgb(caret_color),
                ));
            }
        }
        self.editor.update(cx, |editor, _| {
            editor.line_geometry.insert(
                self.index,
                EditorLineGeometry {
                    start: self.start,
                    end: self.end,
                    bounds,
                    clip,
                    shaped: line,
                },
            );
        });
    }
}

impl NativeEditor {
    /// Construct exactly one source row requested by GPUI's uniform list.
    /// The list never calls this for offscreen rows; selection and IME
    /// highlighting continue to use document-global byte ranges.
    pub(super) fn render_row(
        &self,
        index: usize,
        span: Range<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (raw, text_len, marked, selection, caret) = {
            let document = self.doc();
            (
                document.content()[span.clone()].to_owned(),
                document.content().len(),
                document.marked(),
                document.selection(),
                document.cursor(),
            )
        };
        let start = span.start;
        let end = span.end;
        let mut display = raw.clone();
        let is_composing = marked.is_some();
        let local_marked = marked.and_then(|range| {
            let from = range.start.max(start);
            let to = range.end.min(end);
            (from < to).then_some(from - start..to - start)
        });
        let local_selection = if !is_composing && !selection.is_empty() {
            let from = selection.start.max(start);
            let to = selection.end.min(end);
            (from < to).then_some(from - start..to - start)
        } else {
            None
        };
        let mut highlights: Vec<_> = compose_line_styles(
            &raw,
            self.syntax.snapshot().line(index),
            local_selection,
            local_marked,
        )
        .into_iter()
        .map(|span| {
            (
                span.range,
                gpui::HighlightStyle {
                    color: span.rgb.map(|color| rgb(color).into()),
                    font_weight: span.bold.then_some(gpui::FontWeight::BOLD),
                    font_style: span.italic.then_some(gpui::FontStyle::Italic),
                    // Classic token backgrounds (diff additions/deletions) are
                    // visible unless the user selection takes precedence.
                    background_color: span
                        .selected
                        .then(|| rgb(SELECTED_BG).into())
                        .or_else(|| span.bg.map(|background| rgb(background).into())),
                    underline: span.composing.then(|| gpui::UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(rgb(COMPOSITION_COLOR).into()),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            )
        })
        .collect();
        if !is_composing && !selection.is_empty() {
            if end < text_len && selection.start <= end && selection.end > end {
                let from = display.len();
                display.push('↵');
                highlights.push((
                    from..display.len(),
                    gpui::HighlightStyle {
                        background_color: Some(rgb(SELECTED_BG).into()),
                        ..Default::default()
                    },
                ));
            }
        }
        let metrics_highlights = highlights.clone();
        let styled = gpui::StyledText::new(display).with_highlights(highlights);
        div()
            .id(("editable-line", index))
            .relative()
            .h(px(EDITOR_LINE_HEIGHT))
            .line_height(px(EDITOR_LINE_HEIGHT))
            .whitespace_nowrap()
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.pointer_down(event, cx);
                }),
            )
            .child(styled)
            .child(div().absolute().inset_0().child(EditorLineMetrics {
                editor: cx.entity(),
                index,
                start,
                end,
                text: raw,
                caret,
                highlights: metrics_highlights,
            }))
    }
}
