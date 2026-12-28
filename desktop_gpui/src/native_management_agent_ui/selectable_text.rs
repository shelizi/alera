//! Styled text that is selected and copied with the mouse and Ctrl+C, also
//! across several paragraphs. The library only has it for plain text.
use super::*;
use gpui::{
    App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, LayoutId, PaintQuad, Pixels, Point,
};
use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};

#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
thread_local! {
    /// Where each text was drawn last.
    pub(super) static DRAWN: std::cell::RefCell<HashMap<String, Bounds<Pixels>>> =
        Default::default();
    /// What was marked in it then.
    pub(super) static MARKED: std::cell::RefCell<HashMap<String, std::ops::Range<usize>>> =
        Default::default();
}

pub(super) struct SelectableStyledText {
    id: ElementId,
    text: gpui::SharedString,
    styled: gpui::StyledText,
}

/// `id` has to stay the same while the text is shown.
pub(super) fn selectable(
    id: impl Into<gpui::SharedString>,
    text: impl Into<gpui::SharedString>,
    highlights: impl IntoIterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)>,
) -> SelectableStyledText {
    let text = text.into();
    SelectableStyledText {
        id: ElementId::Name(id.into()),
        styled: gpui::StyledText::new(text.clone()).with_highlights(highlights),
        text,
    }
}

/// The first line, everything between, and the last line.
fn marked(
    start: Point<Pixels>,
    end: Point<Pixels>,
    bounds: Bounds<Pixels>,
    line: Pixels,
) -> Vec<Bounds<Pixels>> {
    if start.y == end.y {
        return vec![Bounds::from_corners(
            start,
            Point::new(end.x, end.y + line),
        )];
    }
    let mut parts = vec![Bounds::from_corners(
        start,
        Point::new(bounds.right(), start.y + line),
    )];
    if end.y > start.y + line {
        parts.push(Bounds::from_corners(
            Point::new(bounds.left(), start.y + line),
            Point::new(bounds.right(), end.y),
        ));
    }
    parts.push(Bounds::from_corners(
        Point::new(bounds.left(), end.y),
        Point::new(end.x, end.y + line),
    ));
    parts
}

impl IntoElement for SelectableStyledText {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for SelectableStyledText {
    type RequestLayoutState = TextSelectionHandle;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, TextSelectionHandle) {
        let handle = window.with_element_state(
            id.expect("selectable text has an ID"),
            |known: Option<(TextSelectionHandle, gpui::Subscription)>, window| {
                let kept = known.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new(self.text.clone(), cx);
                    // Messages are only drawn again when something changed.
                    let marked = handle.refresh_window_on_change(window, cx);
                    (handle, marked)
                });
                (kept.0.clone(), kept)
            },
        );
        let (layout, ()) = self.styled.request_layout(id, inspector, window, cx);
        (layout, handle)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut TextSelectionHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled
            .prepaint(id, inspector, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registration, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut TextSelectionHandle,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        DRAWN.with_borrow_mut(|drawn| drawn.insert(self.text.to_string(), bounds));
        window.set_cursor_style(gpui::CursorStyle::IBeam, hitbox);
        let layout = self.styled.layout().clone();
        let run = TextSelectionRun::new(self.text.clone(), layout.clone(), bounds);
        let shown = handle.update_runs(&[run], cx);
        let color = gpui_kit::base::Theme::global(cx).tokens.colors.selection;
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        MARKED.with_borrow_mut(|marked| {
            let range = shown.ranges().iter().flatten().next().cloned();
            marked.insert(self.text.to_string(), range.unwrap_or_default());
        });
        for range in shown.ranges().iter().flatten() {
            let ends = (
                layout.position_for_index(range.start),
                layout.position_for_index(range.end),
            );
            let (Some(start), Some(end)) = ends else {
                continue;
            };
            for bounds in marked(start, end, layout.bounds(), layout.line_height()) {
                window.paint_quad(PaintQuad {
                    bounds,
                    background: color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: gpui::transparent_black(),
                    border_style: BorderStyle::default(),
                });
            }
        }
        self.styled
            .paint(id, inspector, bounds, &mut (), &mut (), window, cx);
    }
}
