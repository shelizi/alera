//! The picture of a Mermaid block in a message. A child of the bundled `alera`
//! draws it, the same as the Host draws it for the other apps.
use super::{center_tabs::BotChatEvent, chat_strings::chat_text, *};
use crate::native_chat_file_ui::ChatFileLink;
use alera_core::chat_diagram::{self, Failure};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

/// Pending and drawn blocks are this high, so nothing moves when one arrives.
const HEIGHT: f32 = 240.;
const MAX_KNOWN: usize = 64;

#[derive(Clone)]
enum Drawn {
    Pending,
    Ready {
        image: Arc<gpui::Image>,
        width: f32,
        height: f32,
    },
    Failed(Failure),
}

fn known() -> MutexGuard<'static, HashMap<String, Drawn>> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Drawn>>> = LazyLock::new(Default::default);
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What stands where the source of a block would be.
pub(super) struct DiagramPart {
    pub(super) element: gpui::AnyElement,
    pub(super) replaces_source: bool,
}

pub(super) fn diagram_part(
    locale: UiLocale,
    source: &str,
    key: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> DiagramPart {
    let frame = || {
        div()
            .h(px(HEIGHT))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .justify_center()
            .px_2()
    };
    match drawing(source, cx) {
        Drawn::Pending => DiagramPart {
            element: frame()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(chat_text(locale, "Drawing diagram..."))
                .into_any_element(),
            replaces_source: true,
        },
        Drawn::Ready {
            image,
            width,
            height,
        } => {
            let scale = (HEIGHT / height).min(1.);
            let link = ChatFileLink {
                name: chat_text(locale, "Diagram"),
                path: None,
                picture: Some(image.clone()),
                spot: None,
            };
            let hint = chat_text(locale, "Open Diagram");
            DiagramPart {
                element: frame()
                    .id(gpui::SharedString::from(format!("{key}-diagram")))
                    .cursor_pointer()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(BotChatEvent::OpenFile(link.clone()));
                    }))
                    .child(
                        gpui::img(gpui::ImageSource::Image(image))
                            .w(px(width * scale))
                            .h(px(height * scale))
                            .max_w_full()
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .into_any_element(),
                replaces_source: true,
            }
        }
        Drawn::Failed(reason) => {
            let words = match reason {
                Failure::TooLarge => "This diagram is too large to draw.",
                Failure::Invalid | Failure::Timeout | Failure::Failed => {
                    "This diagram could not be drawn."
                }
            };
            DiagramPart {
                element: div()
                    .px_2()
                    .pb_1()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(chat_text(locale, words))
                    .into_any_element(),
                replaces_source: false,
            }
        }
    }
}

/// What is known about the diagram, beginning to draw it the first time.
fn drawing(source: &str, cx: &mut Context<NativeManagementPanel>) -> Drawn {
    {
        let mut known = known();
        if let Some(drawn) = known.get(source) {
            return drawn.clone();
        }
        if known.len() >= MAX_KNOWN {
            known.clear();
        }
        known.insert(source.to_owned(), Drawn::Pending);
    }
    let source = source.to_owned();
    let asked = source.clone();
    let (send, receive) = async_channel::bounded(1);
    // Waiting for the child would hold one of the threads of the app.
    std::thread::spawn(move || {
        let _ = send.send_blocking(draw(&asked));
    });
    cx.spawn(async move |owner, cx| {
        let drawn = receive
            .recv()
            .await
            .unwrap_or(Drawn::Failed(Failure::Failed));
        known().insert(source, drawn);
        let _ = owner.update(cx, |_, cx| cx.notify());
    })
    .detach();
    Drawn::Pending
}

fn draw(source: &str) -> Drawn {
    let drawn = alera_gpui_desktop::runtime_bridge::cli_executable()
        .map_err(|_| Failure::Failed)
        .and_then(|alera| chat_diagram::draw(&alera, source, "dark"));
    match drawn {
        Ok(drawing) => Drawn::Ready {
            image: Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Svg,
                drawing.svg.clone().into_bytes(),
            )),
            width: drawing.width.max(1.),
            height: drawing.height.max(1.),
        },
        Err(reason) => Drawn::Failed(reason),
    }
}
