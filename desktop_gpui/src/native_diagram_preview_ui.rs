//! The rendered view of a Mermaid file: zoom with the wheel, drag to move.
use super::*;
use crate::native_markdown_preview_ui::MarkdownPreview;
use crate::native_markdown_view::copy_diagram;
use alera_gpui_desktop::markdown_graphics::{render_diagram, svg_size, DiagramTheme};
use alera_gpui_desktop::native_i18n::tr;
use gpui::{point, Bounds, CursorStyle, MouseButton, Pixels, Point, RenderImage};
use gpui_kit::component::Disableable as _;

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 8.;
/// Larger textures are refused by common graphics drivers.
const MAX_TEXTURE: f32 = 8192.;
const MARGIN: f32 = 48.;

pub(super) struct DiagramPreview {
    source: Option<String>,
    drawing: bool,
    drawn: Option<Drawn>,
    error: Option<Arc<str>>,
    /// Relative to the size that fits the pane.
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<Point<Pixels>>,
    pane: Bounds<Pixels>,
}

struct Drawn {
    svg: Arc<Vec<u8>>,
    image: Arc<RenderImage>,
    size: (f32, f32),
    scale: f32,
}

impl Default for DiagramPreview {
    fn default() -> Self {
        Self {
            source: None, drawing: false, drawn: None, error: None, zoom: 1., pan: Default::default(), drag: None,
            pane: Default::default(),
        }
    }
}

/// Pixels per diagram unit for a display size: whole steps, so that a zoom
/// gesture does not draw again for every notch.
fn raster_scale(size: (f32, f32), shown: f32, device: f32) -> f32 {
    let wanted = (shown * device).max(1.).log2().ceil().exp2();
    wanted.min(MAX_TEXTURE / size.0.max(size.1).max(1.))
}

impl DiagramPreview {
    /// The texture is not freed with the tab by itself.
    pub(super) fn release(&mut self, cx: &mut App) {
        if let Some(drawn) = self.drawn.take() {
            cx.drop_image(drawn.image, None);
        }
    }

    /// Screen pixels per diagram unit.
    fn shown_scale(&self, size: (f32, f32)) -> f32 {
        let fit = |pane: Pixels, length: f32| (f32::from(pane) - MARGIN).max(1.) / length.max(1.);
        let fit = if self.pane.size.width > px(MARGIN) {
            fit(self.pane.size.width, size.0).min(fit(self.pane.size.height, size.1)).min(1.5)
        } else { 1. };
        fit * self.zoom
    }

    /// Keep the point under the pointer where it is.
    fn zoom_at(&mut self, factor: f32, at: Option<Point<Pixels>>) {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let factor = zoom / self.zoom;
        let from_center = at.map_or(Point::default(), |at| at - self.pane.center());
        let distance = from_center - self.pan;
        self.pan = from_center - point(distance.x * factor, distance.y * factor);
        self.zoom = zoom;
    }
}

impl MarkdownPreview {
    fn change_diagram(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut DiagramPreview)) {
        if let Some(preview) = self.diagram.as_mut() {
            change(preview);
            cx.notify();
        }
    }

    /// Draw a changed source, or the same one sharper after zooming in.
    fn draw_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(content) = self.source.clone() else { return };
        let Some(preview) = self.diagram.as_mut().filter(|preview| !preview.drawing) else { return };
        let device = window.scale_factor();
        let changed = preview.source.as_deref() != Some(content.as_str());
        let known = preview.drawn.as_ref().filter(|_| !changed)
            .map(|drawn| (drawn.svg.clone(), raster_scale(drawn.size, preview.shown_scale(drawn.size), device), drawn.scale));
        let sharper = match known {
            Some((svg, wanted, current)) if wanted > current => Some((svg, wanted)),
            _ if changed => None,
            _ => return,
        };
        preview.drawing = true;
        preview.source = Some(content.clone());
        let renderer = cx.svg_renderer();
        cx.spawn_in(window, async move |this, cx| {
            let drawn = cx.background_spawn(async move {
                let svg = match &sharper {
                    Some((svg, _)) => svg.clone(),
                    None => render_diagram(&content, DiagramTheme::Dark)?,
                };
                let size = svg_size(&svg).ok_or("Diagram has no size")?;
                let scale = sharper.map_or_else(|| raster_scale(size, 1., device.max(2.)), |(_, scale)| scale);
                let image = renderer.render_single_frame(&svg, scale).map_err(|error| Arc::from(error.to_string()))?;
                Ok::<_, Arc<str>>(Drawn { svg, image, size, scale })
            }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(preview) = this.diagram.as_mut() else {
                    if let Ok(drawn) = drawn {
                        cx.drop_image(drawn.image, Some(window));
                    }
                    return;
                };
                preview.drawing = false;
                let (drawn, error) = match drawn { Ok(drawn) => (Some(drawn), None), Err(error) => (None, Some(error)) };
                preview.error = error;
                if let Some(old) = std::mem::replace(&mut preview.drawn, drawn) {
                    cx.drop_image(old.image, Some(window));
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        self.draw_diagram(window, cx);
        let locale = self.locale;
        let owner = cx.entity().downgrade();
        let preview = self.diagram.as_ref()?;
        let (pan, dragging, percent) = (preview.pan, preview.drag.is_some(), (preview.zoom * 100.).round());
        let body = if let Some(drawn) = &preview.drawn {
            let scale = preview.shown_scale(drawn.size);
            div().size_full().flex().items_center().justify_center()
                .child(gpui::img(gpui::ImageSource::Render(drawn.image.clone())).flex_none().relative().left(pan.x).top(pan.y)
                    .w(px(drawn.size.0 * scale)).h(px(drawn.size.1 * scale)))
        } else {
            let label = if preview.error.is_some() { "Diagram cannot be rendered" } else { "Loading preview..." };
            div().size_full().flex().flex_col().items_center().justify_center().gap_2().p_4().text_sm().text_color(rgb(MUTED))
                .child(tr(locale, label))
                .children(preview.error.as_ref().map(|error| div().text_xs().child(tr_message(locale, &error.to_string()))))
        };
        let drawn = preview.drawn.is_some();
        let button = |id: &'static str, label: String, enabled| crate::native_components::compact_action(id, label, enabled);
        let toolbar = div().absolute().right_2().bottom_2().flex().items_center().gap_1().px_1().rounded_md().bg(rgb(PANEL))
            .child(button("diagram-zoom-out", "−".into(), drawn).tooltip(tr(locale, "Zoom Out"))
                .on_click(cx.listener(|this, _, _, cx| this.change_diagram(cx, |preview| preview.zoom_at(0.8, None)))))
            .child(button("diagram-zoom-reset", format!("{percent}%"), drawn).tooltip(tr(locale, "Reset Zoom"))
                .on_click(cx.listener(|this, _, _, cx| this.change_diagram(cx, |preview| {
                    preview.zoom = 1.;
                    preview.pan = Default::default();
                }))))
            .child(button("diagram-zoom-in", "+".into(), drawn).tooltip(tr(locale, "Zoom In"))
                .on_click(cx.listener(|this, _, _, cx| this.change_diagram(cx, |preview| preview.zoom_at(1.25, None)))))
            .child(icon_button("diagram-copy", UiIcon::Copy, tr(locale, "Copy Diagram as Image"), false).disabled(!drawn)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(source) = this.source.clone() {
                        copy_diagram(&this.context(cx), source, cx);
                    }
                })));
        let measure = gpui::canvas(move |bounds, window, cx| {
            // The pane is known only now; fit the diagram on the next frame.
            let changed = owner.read_with(cx, |this, _| {
                this.diagram.as_ref().is_some_and(|preview| preview.pane != bounds)
            }).unwrap_or(false);
            if changed {
                window.defer(cx, move |_, cx| {
                    let _ = owner.update(cx, |this, cx| this.change_diagram(cx, |preview| preview.pane = bounds));
                });
            }
        }, |_, _, _, _| {}).absolute().size_full();
        Some(
            div().id("markdown-diagram-preview")
                .relative().size_full().min_h_0().min_w_0().overflow_hidden().font_family("Inter")
                .cursor(if dragging { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
                .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, cx| {
                    let distance = f32::from(event.delta.pixel_delta(px(20.)).y);
                    let at = event.position;
                    this.change_diagram(cx, |preview| preview.zoom_at((distance / 200.).exp(), Some(at)));
                    cx.stop_propagation();
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    let at = event.position;
                    this.change_diagram(cx, |preview| preview.drag = Some(at));
                }))
                .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                    let at = event.position;
                    let pressed = event.pressed_button == Some(MouseButton::Left);
                    if this.diagram.as_ref().is_some_and(|preview| preview.drag.is_some()) {
                        this.change_diagram(cx, |preview| match preview.drag.filter(|_| pressed) {
                            Some(from) => {
                                preview.pan = preview.pan + (at - from);
                                preview.drag = Some(at);
                            }
                            None => preview.drag = None,
                        });
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.change_diagram(cx, |preview| preview.drag = None)))
                .child(measure).child(body).child(toolbar).into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_pointed_place_and_its_limits() {
        let mut preview = DiagramPreview {
            pane: Bounds::new(point(px(0.), px(0.)), size(px(400.), px(200.))), ..Default::default()
        };
        // 100 px right of the centre stays there while the diagram doubles.
        preview.zoom_at(2., Some(point(px(300.), px(100.))));
        assert_eq!((preview.zoom, preview.pan), (2., point(px(-100.), px(0.))));
        preview.zoom_at(100., None);
        assert_eq!(preview.zoom, MAX_ZOOM);
        preview.zoom_at(0.0001, None);
        assert_eq!(preview.zoom, MIN_ZOOM);
    }

    #[test]
    fn raster_steps_are_whole_and_fit_a_texture() {
        assert_eq!(raster_scale((100., 50.), 1.1, 1.), 2.);
        assert_eq!(raster_scale((100., 50.), 0.1, 1.), 1.);
        assert_eq!(raster_scale((16384., 50.), 4., 2.), 0.5);
    }
}
