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
                            panel.update(cx, |panel, cx| {
                                let initial = !panel.open
                                    && !panel.exact_bot_selection
                                    && panel.bots.ready
                                    && panel.bots.profiles.len() == 1
                                    && panel.bots.profiles[0].name == "Local fixture"
                                    && panel.bots.profiles[0].purpose == "A local-only note"
                                    && panel.bots.sessions.is_empty()
                                    && panel.selected.is_none();
                                if !initial {
                                    return;
                                }
                                panel.open_projects_sidebar_bot(None, cx);
                                if !panel.open || panel.mode != Mode::Bots || panel.bots.editor.is_none() {
                                    return;
                                }
                                panel.bots.editor = None;
                                panel.bots.sessions = vec![BotSession {
                                    id: neighbor.into(),
                                    title: "Same name".into(),
                                }];
                                panel.open_projects_sidebar_bot(Some(&bot_id), cx);
                                if panel.mode != Mode::Bots || panel.selected.is_some() {
                                    return;
                                }
                                panel.expanded = true;
                                cx.notify();
                            });
                            window.draw(cx).clear(cx);
                            let verified = panel.update(cx, |panel, cx| {
                                if panel.mode != Mode::Bots
                                    || panel.selected.is_some()
                                    || panel.bots.selected_bot.as_deref() != Some(bot_id.as_str())
                                {
                                    return false;
                                }
                                panel.bots.sessions.push(BotSession {
                                    id: home.into(),
                                    title: "Same name".into(),
                                });
                                panel.open = false;
                                panel.mode = Mode::Sessions;
                                panel.open_projects_sidebar_bot(Some(&bot_id), cx);
                                panel.mode == Mode::Chat
                                    && panel.open
                                    && panel.pending_send.is_none()
                                    && panel.bots.creation.is_none()
                                    && panel.exact_bot_selection
                                    && panel.selected.as_deref() == Some(home)
                            });
                            Some(verified)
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
        "The sidebar must leave the dock closed until clicked and open only the exact available Home Chat"
    );
}
