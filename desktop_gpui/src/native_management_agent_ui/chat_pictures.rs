//! The pictures of a sent message. Several take turns in one frame, whose size
//! never changes, so nothing in the chat moves when another one is shown.
use super::*;
use std::sync::Arc;

/// Of the frame around several pictures.
const FRAME_WIDTH: f32 = 426.;

impl NativeManagementPanel {
    /// The place of the pictures of the message [key], if it has any.
    pub(super) fn message_pictures(
        &self,
        key: &str,
        mut pictures: Vec<gpui::Stateful<gpui::Div>>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let last = pictures.len().checked_sub(1)?;
        if last == 0 {
            return pictures.pop().map(IntoElement::into_any_element);
        }
        // A message can lose files while it is on its way.
        let shown = self.shown_pictures.get(key).map_or(0, |shown| last.min(*shown));
        let arrow = |label: &'static str, kind: UiIcon, to: usize| {
            let key = key.to_owned();
            // The pictures are mostly light, so this brings its own ground.
            let ground = div().rounded_full().bg(rgb(TOOLBAR)).opacity(0.85);
            let button = icon_button(
                gpui::SharedString::from(format!("{key}-picture-{label}")),
                kind,
                chat_text(self.locale, label),
                false,
            );
            ground.child(button.on_click(cx.listener(move |panel, _, _, cx| {
                cx.stop_propagation();
                panel.shown_pictures.insert(key.clone(), to);
                cx.notify();
            })))
        };
        let side = || div().absolute().top_0().bottom_0().flex().items_center();
        let before = (shown > 0)
            .then(|| arrow("Previous Picture", UiIcon::ChevronLeft, shown - 1))
            .map(|arrow| side().left_1().child(arrow));
        let after = (shown < last)
            .then(|| arrow("Next Picture", UiIcon::ChevronRight, shown + 1))
            .map(|arrow| side().right_1().child(arrow));
        let count = div()
            .absolute()
            .right_1()
            .bottom_1()
            .px_2()
            .rounded_md()
            .bg(rgb(TOOLBAR))
            .opacity(0.85)
            .text_xs()
            .text_color(rgb(TEXT))
            .child(format!("{} / {}", shown + 1, last + 1));
        let frame = div()
            .relative()
            .w(px(FRAME_WIDTH))
            .max_w_full()
            .h(px(INLINE_HEIGHT))
            .overflow_hidden()
            .rounded_md()
            .bg(gpui::Hsla::from(rgb(TEXT)).opacity(0.05))
            .flex()
            .items_center()
            .justify_center()
            .child(pictures.swap_remove(shown));
        Some(frame.children(before).children(after).child(count).into_any_element())
    }
}

/// A picture in a message, as large as it is but never higher than this.
const INLINE_HEIGHT: f32 = 240.;

#[derive(IntoElement)]
pub(super) enum InlinePicture {
    Known(Arc<gpui::Image>),
    File(PathBuf),
}

impl gpui::RenderOnce for InlinePicture {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let note = || {
            div()
                .size(px(72.))
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(UiIcon::FileMedia, 16., MUTED))
                .into_any_element()
        };
        let decoded = match &self {
            Self::Known(picture) => picture.clone().use_render_image(window, cx),
            Self::File(path) => {
                let file = gpui::Resource::Path(path.clone().into());
                window
                    .use_asset::<gpui::ImgResourceLoader>(&file, cx)
                    .and_then(Result::ok)
            }
        };
        let Some(decoded) = decoded else {
            return note();
        };
        let size = decoded.size(0);
        let (width, height) = (size.width.0 as f32, size.height.0 as f32);
        if width < 1. || height < 1. {
            return note();
        }
        let scale = (INLINE_HEIGHT / height).min(1.);
        gpui::img(decoded)
            .w(px(width * scale))
            .h(px(height * scale))
            .max_w_full()
            .rounded_md()
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element()
    }
}
