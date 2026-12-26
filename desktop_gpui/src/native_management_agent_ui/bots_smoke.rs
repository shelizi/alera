//! Hidden-window test for the real Dock Bots mode using Bots that no Host provides.
use super::*;
use gpui::{size, Bounds, WindowBounds, WindowOptions};
use std::{cell::RefCell, rc::Rc};

struct Root {
    panel: Entity<NativeManagementPanel>,
    form: Entity<BotDialogBody>,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(rgb(BG))
            .child(self.panel.clone())
            .when(self.panel.read(cx).bot_form_open(), |root| {
                root.child(self.form.clone())
            })
    }
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bots_mode_hidden_dock() {
    let runtime = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(
        runtime.path().join("intentionally-missing-cli.exe"),
        runtime.path().to_owned(),
    );
    let bot_id = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_owned();
    let neighbor = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let home = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
    let document = alera_gpui_desktop::management_bots::BotDocument::read(json!({
        "revision":1,
        "bots":[{"id":bot_id,"name":"Local fixture","purpose":"A test","archived":false,
            "sessionIds":[neighbor,home],"homeSessionId":home,"sharesPurpose":true}],
        "schedules":[{"id":"dddddddd-dddd-4ddd-8ddd-dddddddddddd","botId":bot_id,
            "name":"Morning check","prompt":"Check CI","enabled":true,"sessionId":neighbor,
            "schedule":{"recurring":{"cron":"0 9 * * 1-5","timezone":"UTC"}},
            "nextRunAt":"2026-12-25T09:00:00Z","lastRunAt":"2026-12-24T09:00:00Z",
            "lastResult":"failed","lastError":"The Agent stopped."}]
    }))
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
                    let form = cx.new(|cx| BotDialogBody::new(panel.clone(), cx));
                    cx.new(|_| Root { panel, form })
                },
            )
            .expect("create hidden Bots dock window");
            handle
                .update(cx, |_, window, _| window.resize(size(px(720.), px(680.))))
                .expect("resize hidden Bots dock window");
            cx.spawn(async move |cx| {
                let mut document = Some(document);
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
                                            == Some("Could not load Bots. Refresh to try again.")
                                            && panel.selected.is_none()
                                            && !panel.open
                                            && !panel.bot_form_open()
                                            && panel.pending_send.is_none(),
                                    );
                                }
                                if let Some(document) = document.take() {
                                    // Without a Host nothing is shown as saved.
                                    let refused = !panel.open
                                        && !panel.bots.ready
                                        && panel.bots.profiles.is_empty()
                                        && panel.bots.error
                                            == Some("Could not load Bots. Refresh to try again.");
                                    panel.bots.ready = true;
                                    panel.use_bots(document, cx);
                                    panel
                                        .run_bot_command(BotCommand::Schedules(bot_id.clone()), cx);
                                    // A dialog, so the dock stays closed.
                                    let listed = !panel.open
                                        && panel.bot_form_open()
                                        && panel.bots.schedules_of.as_ref() == Some(&bot_id);
                                    return (!refused || !listed).then_some(false);
                                }
                                if panel.bots.schedule_editor.is_none() {
                                    let item = panel.bots.schedules[0].clone();
                                    panel.begin_schedule_edit(bot_id.clone(), Some(item), cx);
                                    return None;
                                }
                                // Escape goes back to the list, then closes it.
                                panel.dismiss_bot_form(cx);
                                let back = panel.bots.schedule_editor.is_none()
                                    && panel.bots.schedules_of.is_some();
                                panel.dismiss_bot_form(cx);
                                if !back || panel.bot_form_open() {
                                    return Some(false);
                                }
                                panel.run_bot_command(BotCommand::Create(None), cx);
                                if panel.bots.editor.is_none() || !panel.bots.busy {
                                    return Some(false);
                                }
                                // The search for Agents may be abandoned.
                                panel.dismiss_bot_form(cx);
                                if panel.bot_form_open() {
                                    return Some(false);
                                }
                                panel.bots.busy = false;
                                panel.run_bot_command(BotCommand::Details(bot_id.clone()), cx);
                                if !panel.bot_form_open()
                                    || panel.open
                                    || panel.bots.schedule_editor.is_some()
                                    || panel.bots.schedules_of.is_some()
                                    || panel.selected.is_some()
                                {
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
