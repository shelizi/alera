//! Hidden-window acceptance of a Bot chat against a real Host and Agent. It
//! needs an isolated Host that already has a Bot whose chat has a worktree.
use super::{center_tabs::BotChatEvent, *};
use alera_gpui_desktop::management_bots::BotDocument;
use gpui::{size, Bounds, WindowBounds, WindowOptions};
use std::{cell::RefCell, rc::Rc};

struct Root {
    page: Entity<NativeManagementPanel>,
    branched: Option<(String, String)>,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.page.clone())
    }
}

fn last<'a>(page: &'a NativeManagementPanel, kind: &str) -> Option<&'a ManagementMessage> {
    page.messages.iter().rev().find(|row| row.kind == kind)
}

/// Whether the step is over. An error ends the test.
fn advance(
    step: usize,
    chat: &str,
    root: &Entity<Root>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    let page = root.read(cx).page.clone();
    let panel = page.read(cx);
    if let Some(error) = &panel.error {
        return Err(format!("{error:?}"));
    }
    let draft = panel.local[chat].draft.clone();
    let idle = panel.fresh && !panel.busy && panel.phase() == "ready";
    let write = |text: &str, cx: &mut gpui::App| {
        draft.update(cx, |input, cx| {
            input.set_query(text, cx);
        });
    };
    match step {
        0 => {
            let known = panel.fresh && panel.chat_features();
            window.focus(&draft.read(cx).focus_handle(cx), cx);
            if known {
                write("@calc", cx);
                return Ok(true);
            }
        }
        1 => {
            page.update(cx, |page, cx| page.look_up_files(cx));
            if page.read(cx).completion(cx).is_some() {
                page.update(cx, |page, cx| page.accept_completion(None, window, cx));
                let text = draft.read(cx).query().to_owned();
                println!("@ file: {text}");
                if !text.contains("calc.dart") {
                    return Err("the file was not inserted".into());
                }
                let mut bytes = std::io::Cursor::new(Vec::new());
                image::RgbImage::from_pixel(300, 200, image::Rgb([20, 60, 220]))
                    .write_to(&mut bytes, image::ImageFormat::Bmp)
                    .unwrap();
                let picture = gpui::Image::from_bytes(gpui::ImageFormat::Bmp, bytes.into_inner());
                page.update(cx, |page, cx| page.upload_picture(picture, cx));
                return Ok(true);
            }
        }
        2 => {
            let files = &panel.local[chat].chat.files;
            if !files.uploading() && files.ready.len() == 1 {
                write(
                    "Reply with only the main color of the attached picture.",
                    cx,
                );
                window.draw(cx).clear(cx);
                page.update(cx, |page, cx| page.submit_draft(window, cx));
                return Ok(true);
            }
        }
        3 | 5 => {
            if let Some(answer) = last(panel, "Agent").filter(|_| idle) {
                let answer = answer.text.to_lowercase();
                println!("answer {step}: {answer}");
                let wanted = if step == 3 { "blue" } else { "green" };
                if !answer.contains(wanted) {
                    return Err(format!("unexpected answer {answer}"));
                }
                if panel.branching() != Some(true) {
                    return Ok(false);
                }
                let key = last(panel, if step == 3 { "You" } else { "Agent" })
                    .unwrap()
                    .key
                    .clone();
                page.update(cx, |page, cx| {
                    if step == 3 {
                        page.rewind(&key, cx)
                    } else {
                        page.fork(&key, cx)
                    }
                });
                return Ok(true);
            }
        }
        4 => {
            let restored = &panel.local[chat];
            if !panel.busy && last(panel, "You").is_none() && !restored.draft_is_empty(cx) {
                if restored.chat.files.ready.len() != 1 {
                    return Err("the picture did not come back".into());
                }
                write("Ignore the picture. Reply with only the word green.", cx);
                window.draw(cx).clear(cx);
                page.update(cx, |page, cx| page.submit_draft(window, cx));
                return Ok(true);
            }
        }
        6 => {
            if let Some((fork, _)) = root.read(cx).branched.clone() {
                let source = page.read(cx).files.source.clone();
                page.update(cx, |page, cx| {
                    page.files.source = source;
                    page.select_with_policy(Some(fork), true, cx);
                });
                return Ok(true);
            }
        }
        7 => {
            let forked = panel.selected.as_deref() != Some(chat);
            let settled = forked && panel.fresh && !panel.busy;
            if let Some(answer) = last(panel, "Agent").filter(|_| settled) {
                if !answer.text.to_lowercase().contains("green") {
                    return Err("the fork lost the answer".into());
                }
                if panel.view["record"]["title"] != "GPUI (Fork)" {
                    return Err("the fork is not named as one".into());
                }
                page.update(cx, |page, cx| page.change_chat_agent("grok", cx));
                return Ok(true);
            }
        }
        _ => {
            if panel.fresh && !panel.busy && panel.view["record"]["provider"] == "grok" {
                return match last(panel, "Agent") {
                    Some(_) => Ok(true),
                    None => Err("the new Agent lost the messages".into()),
                };
            }
        }
    }
    Ok(false)
}

#[test]
#[ignore = "requires an isolated Host with a Bot and a signed-in Agent"]
fn native_bot_chat_real_host() {
    let path = |name| PathBuf::from(std::env::var_os(name).expect(name));
    let bridge = RuntimeCliBridge::new(
        path("ALERA_MANAGEMENT_TEST_CLI"),
        path("ALERA_MANAGEMENT_TEST_RUNTIME"),
    );
    let relay = bridge.management_relay();
    let document = relay.request("bots", json!({})).expect("read the Bots");
    let bot = BotDocument::read(document).unwrap().bots.remove(0);
    let worktree = bot.worktrees_by_session.values().next().unwrap().clone();
    let chat = uuid::Uuid::new_v4().to_string();
    relay
        .request(
            "createBotSession",
            json!({"botId":bot.id,"managementSessionId":chat,"title":"GPUI"}),
        )
        .expect("create the chat");
    let outcome = Rc::new(RefCell::new(Err("the window closed early".to_owned())));
    let report = outcome.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::native_ui_theme::install_alera_dark_theme(cx);
            bind_chat_keys(cx);
            let bounds = Bounds::centered(None, size(px(960.), px(760.)), cx);
            let opened = chat.clone();
            let (handle, root) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |_, cx| {
                    let page = cx.new(|cx| {
                        let mut page =
                            NativeManagementPanel::new_inner(relay, UiLocale::English, true, cx);
                        page.center = true;
                        page.open = true;
                        page.files.source = Some((bridge, worktree));
                        page.select_with_policy(Some(opened), true, cx);
                        page
                    });
                    cx.new(|cx| {
                        cx.subscribe(&page, |root: &mut Root, _, event, _| {
                            if let BotChatEvent::Branched { chat, prompt } = event {
                                root.branched = Some((chat.clone(), prompt.text.clone()));
                            }
                        })
                        .detach();
                        Root {
                            page,
                            branched: None,
                        }
                    })
                },
            )
            .expect("create the hidden Bot chat window");
            cx.spawn(async move |cx| {
                let deadline = Instant::now() + Duration::from_secs(100);
                let mut step = 0;
                let result = loop {
                    if step == 9 {
                        break Ok(());
                    }
                    if Instant::now() > deadline {
                        break Err(format!("step {step} took too long"));
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    let done = handle.update(cx, |_, window, cx| {
                        window.draw(cx).clear(cx);
                        advance(step, &chat, &root, window, cx)
                    });
                    match done.expect("update the hidden window") {
                        Ok(true) => step += 1,
                        Ok(false) => {}
                        Err(error) => break Err(format!("step {step}: {error}")),
                    }
                };
                *report.borrow_mut() = result;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    outcome.borrow().clone().expect("real Host Bot chat");
}
