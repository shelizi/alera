//! The picture of a Mermaid block in a message. A child of the bundled `alera`
//! draws it, the same as the Host draws it for the other apps.
use super::{center_tabs::BotChatEvent, *};
use crate::native_chat_file_ui::ChatFileLink;
use alera_core::chat_diagram::{self, Failure, RETRY_AFTER};
use alera_gpui_desktop::chat_diagram_cache::Diagrams;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;

/// Pending and drawn blocks are this high, so nothing moves when one arrives.
const HEIGHT: f32 = 240.;

#[derive(Clone)]
struct Picture {
    image: Arc<gpui::Image>,
    width: f32,
    height: f32,
}

thread_local! {
    /// Of the thread that draws the windows, which all panels share.
    static KNOWN: RefCell<Diagrams<Picture, gpui::WeakEntity<NativeManagementPanel>>> =
        RefCell::default();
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
        None => DiagramPart {
            element: frame()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(management_tr(locale, "Drawing diagram..."))
                .into_any_element(),
            replaces_source: true,
        },
        Some(Ok(Picture {
            image,
            width,
            height,
        })) => {
            let scale = (HEIGHT / height).min(1.);
            let link = ChatFileLink {
                name: management_tr(locale, "Diagram"),
                path: None,
                picture: Some(image.clone()),
                spot: None,
            };
            let hint = management_tr(locale, "Open Diagram");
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
        Some(Err(reason)) => {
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
                    .child(management_tr(locale, words))
                    .into_any_element(),
                replaces_source: false,
            }
        }
    }
}

/// What is known about the diagram, beginning to draw it when that is due.
fn drawing(
    source: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> Option<Result<Picture, Failure>> {
    let panel = cx.entity().downgrade();
    let look = KNOWN.with_borrow_mut(|known| known.look(source, panel, Instant::now()));
    if look.draw {
        begin(source.to_owned(), cx);
    }
    look.result
}

fn begin(source: String, cx: &mut Context<NativeManagementPanel>) {
    let asked = source.clone();
    let (send, receive) = async_channel::bounded(1);
    // Waiting for the child would hold one of the threads of the app.
    std::thread::spawn(move || {
        let _ = send.send_blocking(draw(&asked));
    });
    cx.spawn(async move |_, cx| {
        let result = receive.recv().await.unwrap_or(Err(Failure::Failed));
        let (waiting, again) =
            KNOWN.with_borrow_mut(|known| known.finish(&source, result, Instant::now()));
        for panel in &waiting {
            let _ = panel.update(cx, |_, cx| cx.notify());
        }
        if again {
            // A panel that still shows it looks again, which starts the try.
            cx.background_executor().timer(RETRY_AFTER).await;
            for panel in &waiting {
                let _ = panel.update(cx, |_, cx| cx.notify());
            }
        }
    })
    .detach();
}

fn draw(source: &str) -> Result<Picture, Failure> {
    let alera =
        alera_gpui_desktop::runtime_bridge::cli_executable().map_err(|_| Failure::Failed)?;
    let drawing = chat_diagram::draw(&alera, source, "dark")?;
    Ok(Picture {
        image: Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Svg,
            drawing.svg.clone().into_bytes(),
        )),
        width: drawing.width.max(1.),
        height: drawing.height.max(1.),
    })
}
