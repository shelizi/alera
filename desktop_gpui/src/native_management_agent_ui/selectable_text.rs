//! Styled text that is selected and copied with the mouse and Ctrl+C, also
//! across several paragraphs. The library only has it for plain text.
use super::*;
use gpui::{
    App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, LayoutId, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PaintQuad, Pixels, Point,
};
use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use std::rc::Rc;

#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
thread_local! {
    /// Where each text was drawn last.
    pub(super) static DRAWN: std::cell::RefCell<HashMap<String, Bounds<Pixels>>> =
        Default::default();
    /// What was marked in it then.
    pub(super) static MARKED: std::cell::RefCell<HashMap<String, std::ops::Range<usize>>> =
        Default::default();
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
thread_local! {
    /// Where each link was drawn last, by its words.
    pub(super) static LINKS: std::cell::RefCell<HashMap<String, Bounds<Pixels>>> =
        Default::default();
}

/// Gets which of the links it is, and where it was clicked.
type OpenLink = Rc<dyn Fn(usize, Point<Pixels>, gpui::Modifiers, &mut Window, &mut App)>;

/// Words that can be clicked.
pub(super) struct TextLink {
    pub words: std::ops::Range<usize>,
    /// Where they lead, when the words do not say it all.
    pub tooltip: Option<gpui::SharedString>,
}

pub(super) struct SelectableStyledText {
    id: ElementId,
    text: gpui::SharedString,
    styled: gpui::StyledText,
    links: Rc<Vec<TextLink>>,
    open: Option<OpenLink>,
    pressable: bool,
}

/// Whether the mouse moved while it was down, which marks words and is no click.
pub(super) fn dragged(event: &gpui::ClickEvent) -> bool {
    let gpui::ClickEvent::Mouse(click) = event else {
        return false;
    };
    let moved = click.up.position - click.down.position;
    moved.x.abs() >= px(4.) || moved.y.abs() >= px(4.)
}

impl SelectableStyledText {
    /// For words on something that is pressed, which keeps its pointer.
    pub(super) fn pressable(mut self, pressable: bool) -> Self {
        self.pressable = pressable;
        self
    }

    pub(super) fn with_links(
        mut self,
        links: Vec<TextLink>,
        open: impl Fn(usize, Point<Pixels>, gpui::Modifiers, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.links = Rc::new(links);
        self.open = Some(Rc::new(open));
        self
    }

    fn listen_for_links(&self, pressed: Pressed, hitbox: &Hitbox, window: &mut Window) {
        let Some(open) = self.open.clone() else {
            return;
        };
        let (layout, links) = (self.styled.layout().clone(), self.links.clone());
        let link_at = Rc::new(move |position: Point<Pixels>| {
            let at = layout.index_for_position(position).ok()?;
            links.iter().position(|link| link.words.contains(&at))
        });
        let over = link_at(window.mouse_position());
        if over.is_some() {
            window.set_cursor_style(gpui::CursorStyle::PointingHand, hitbox);
        }
        window.on_mouse_event({
            let (link_at, hitbox) = (link_at.clone(), hitbox.clone());
            move |event: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() && hitbox.is_hovered(window) && link_at(event.position) != over {
                    window.refresh();
                }
            }
        });
        window.on_mouse_event({
            let (link_at, hitbox, pressed) = (link_at.clone(), hitbox.clone(), pressed.clone());
            move |event: &MouseDownEvent, phase, window, _| {
                if phase.capture() {
                    let hit = event.button == gpui::MouseButton::Left && hitbox.is_hovered(window);
                    let link = hit.then(|| link_at(event.position)).flatten();
                    pressed.set(link.map(|link| (link, event.position)));
                }
            }
        });
        let hitbox = hitbox.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            let Some((link, from)) = pressed.take() else {
                return;
            };
            // Whoever marks the words does not want to go anywhere.
            let moved = event.position - from;
            let still = moved.x.abs() < px(4.) && moved.y.abs() < px(4.);
            if still && hitbox.is_hovered(window) && link_at(event.position) == Some(link) {
                open(link, event.position, event.modifiers, window, cx);
            }
        });
    }
}

/// Shows where links lead. The words themselves stay a part of the text, so
/// nothing covers them.
fn link_tooltips(
    text: &SelectableStyledText,
    window: &mut Window,
    cx: &mut App,
) -> Vec<gpui::AnyElement> {
    let layout = text.styled.layout();
    let mut shown = Vec::new();
    for (at, link) in text.links.iter().enumerate() {
        let ends = (
            layout.position_for_index(link.words.start),
            layout.position_for_index(link.words.end),
        );
        let (Some(start), Some(end)) = ends else {
            continue;
        };
        let parts = marked(start, end, layout.bounds(), layout.line_height());
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        LINKS.with_borrow_mut(|links| {
            links.insert(text.text[link.words.clone()].to_owned(), parts[0])
        });
        let Some(tooltip) = &link.tooltip else {
            continue;
        };
        for (part, bounds) in parts.into_iter().enumerate() {
            let tooltip = tooltip.clone();
            let id = gpui::SharedString::from(format!("{}-link-{at}-{part}", text.id));
            let mut area = div()
                .id(id)
                .w(bounds.size.width)
                .h(bounds.size.height)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .into_any_element();
            area.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            shown.push(area);
        }
    }
    shown
}

/// The link that the mouse went down on, and where.
type Pressed = Rc<std::cell::Cell<Option<(usize, Point<Pixels>)>>>;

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
        links: Rc::default(),
        open: None,
        pressable: false,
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
        return vec![Bounds::from_corners(start, Point::new(end.x, end.y + line))];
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
    type RequestLayoutState = (TextSelectionHandle, Pressed);
    type PrepaintState = (Hitbox, Vec<gpui::AnyElement>);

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
    ) -> (LayoutId, (TextSelectionHandle, Pressed)) {
        let state = window.with_element_state(
            id.expect("selectable text has an ID"),
            |known: Option<(TextSelectionHandle, Pressed, gpui::Subscription)>, window| {
                let kept = known.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new(self.text.clone(), cx);
                    // Messages are only drawn again when something changed.
                    let marked = handle.refresh_window_on_change(window, cx);
                    (handle, Pressed::default(), marked)
                });
                ((kept.0.clone(), kept.1.clone()), kept)
            },
        );
        let (layout, ()) = self.styled.request_layout(id, inspector, window, cx);
        (layout, state)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (handle, _): &mut (TextSelectionHandle, Pressed),
        window: &mut Window,
        cx: &mut App,
    ) -> (Hitbox, Vec<gpui::AnyElement>) {
        self.styled
            .prepaint(id, inspector, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registration, window, cx);
        (hitbox, link_tooltips(self, window, cx))
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (handle, pressed): &mut (TextSelectionHandle, Pressed),
        (hitbox, tooltips): &mut (Hitbox, Vec<gpui::AnyElement>),
        window: &mut Window,
        cx: &mut App,
    ) {
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        DRAWN.with_borrow_mut(|drawn| drawn.insert(self.text.to_string(), bounds));
        if !self.pressable {
            window.set_cursor_style(gpui::CursorStyle::IBeam, hitbox);
        }
        self.listen_for_links(pressed.clone(), hitbox, window);
        let layout = self.styled.layout().clone();
        let run = TextSelectionRun::new(self.text.clone(), layout.clone(), bounds);
        let shown = handle.update_runs(&[run], cx);
        let color = rgb(alera_gpui_desktop::visual_tokens::CHAT_SELECTION);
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
        for tooltip in tooltips {
            tooltip.paint(window, cx);
        }
    }
}
