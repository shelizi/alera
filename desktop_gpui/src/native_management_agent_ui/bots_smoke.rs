//! Hidden-window test for the real Dock Bots mode using only temporary profiles.
use super::*;
use gpui::{size, Bounds, WindowBounds, WindowOptions};
use std::{cell::RefCell, rc::Rc};

struct Root {
    panel: Entity<NativeManagementPanel>,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(rgb(BG))
            .child(self.panel.clone())
    }
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bots_mode_hidden_dock() {
    use alera_gpui_desktop::management_bots::BotStore;

    let runtime = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(
        runtime.path().join("intentionally-missing-cli.exe"),
        runtime.path().to_owned(),
    );
    let store = BotStore::new(runtime.path().to_owned());
    let saved = store
        .apply(BotEdit::Upsert {
            id: None,
            name: "Local fixture".into(),
            purpose: "A local-only note".into(),
            avatar: None,
            provider: None,
        })
        .unwrap();
    let bot_id = saved[0].id.clone();
    let neighbor = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let home = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
    for session in [neighbor, home] {
        store
            .apply(BotEdit::Link {
                bot: bot_id.clone(),
                session: session.into(),
            })
            .unwrap();
    }
    store
        .apply(BotEdit::SetHome {
            bot: bot_id.clone(),
            session: Some(home.into()),
        })
        .unwrap();

    let result = Rc::new(RefCell::new(None));
    let done = result.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::native_ui_theme::install_alera_dark_theme(cx);
            let bounds = Bounds::centered(None, size(px(720.), px(680.)), cx);
            let (handle, root) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                |_, cx| {
                    let panel = cx.new(|cx| {
                        let mut panel = NativeManagementPanel::new_inner(
                            bridge.management_relay(),
                            UiLocale::English,
                            false,
                            cx,
                        );
                        panel.bots.bridge = Some(bridge);
                        panel.prime_projects_bots(cx);
                        panel
                    });
                    cx.new(|_| Root { panel })
                },
            )
            .expect("create hidden Bots dock window");
            handle
                .update(cx, |_, window, _| window.resize(size(px(720.), px(680.))))
                .expect("resize hidden Bots dock window");
            cx.spawn(async move |cx| {
                let mut asked = false;
                let deadline = Instant::now() + Duration::from_secs(15);
                while Instant::now() < deadline {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let ready = handle
                        .update(cx, |_, window, cx| {
                            let panel = root.read(cx).panel.clone();
                            window.draw(cx).clear(cx);
                            if panel.read(cx).bots.busy {
                                return None;
                            }
                            let verified = panel.update(cx, |panel, cx| {
                                if asked {
                                    // The missing Host is explained; no other chat opens.
                                    return Some(
                                        panel.bots.error
                                            == Some("Could not open the chat. Select the Bot to try again.")
                                            && panel.selected.is_none()
                                            && panel.mode == Mode::Bots
                                            && panel.pending_send.is_none(),
                                    );
                                }
                                let initial = !panel.open
                                    && panel.bots.ready
                                    && panel.bots.profiles.len() == 1
                                    && panel.bots.profiles[0].home() == Some(home)
                                    && panel.selected.is_none();
                                panel.run_bot_command(BotCommand::Details(bot_id.clone()), cx);
                                if !initial || !panel.open || panel.mode != Mode::Bots {
                                    return Some(false);
                                }
                                asked = true;
                                panel.run_bot_command(BotCommand::Open(bot_id.clone()), cx);
                                None
                            });
                            window.draw(cx).clear(cx);
                            verified
                        })
                        .expect("render hidden Bots mode");
                    if let Some(ready) = ready {
                        *done.borrow_mut() = Some(ready);
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                }
                *done.borrow_mut() = Some(false);
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert_eq!(
        *result.borrow(),
        Some(true),
        "The sidebar must leave the dock closed until clicked and never open another chat instead of Home"
    );
}
