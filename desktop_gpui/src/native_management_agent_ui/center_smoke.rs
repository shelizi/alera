//! Hidden-window test for a Bot chat page in the main work area.
use super::center_tabs::BotChatEvent;
use super::*;
use crate::native_project_sidebar_ui::SidebarPathDrag;
use gpui::{size, Bounds, WindowBounds, WindowOptions};
use std::{cell::RefCell, rc::Rc};

struct Root {
    dock: Entity<NativeManagementPanel>,
    page: Entity<NativeManagementPanel>,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(self.page.clone())
            .child(self.dock.clone())
    }
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_page_hidden_window() {
    const CHAT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const OTHER: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
    let runtime = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(
        runtime.path().join("intentionally-missing-cli.exe"),
        runtime.path().to_owned(),
    );
    let failures = Rc::new(RefCell::new(vec!["The window was not checked"]));
    let report = failures.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::native_ui_theme::install_alera_dark_theme(cx);
            // Narrow on purpose: the page has to fit beside both sidebars.
            let bounds = Bounds::centered(None, size(px(320.), px(420.)), cx);
            let view = |id: &str, archived: bool| {
                json!({
                    "record":{"id":id,"title":"Chat","provider":"codex","archived":archived,"mcpEnabled":false},
                    "live":{"phase":"stopped"}
                })
            };
            let (handle, root) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                |_, cx| {
                    let mut panel = |chat: &'static str, center: bool| {
                        let relay = bridge.management_relay();
                        let view = view(chat, false);
                        cx.new(|cx| {
                            let mut panel =
                                NativeManagementPanel::new_inner(relay, UiLocale::English, false, cx);
                            panel.center = center;
                            panel.select_with_policy(Some(chat.into()), center, cx);
                            panel.open = true;
                            panel.fresh = true;
                            panel.sessions = vec![view.clone()];
                            panel.set_view(view);
                            panel
                        })
                    };
                    let (dock, page) = (panel(OTHER, false), panel(CHAT, true));
                    cx.new(|_| Root { dock, page })
                },
            )
            .expect("create hidden Bot page window");
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let found = handle
                    .update(cx, |_, window, cx| {
                        let (dock, page) = (root.read(cx).dock.clone(), root.read(cx).page.clone());
                        window.draw(cx).clear(cx);
                        let mut failures = Vec::new();
                        let mut check = |ok: bool, name: &'static str| {
                            if !ok {
                                failures.push(name);
                            }
                        };
                        let draft = page.read(cx).local[CHAT].draft.clone();
                        draft.update(cx, |input, cx| input.set_query("Look at", cx));
                        window.draw(cx).clear(cx);
                        let drag = |generation| SidebarPathDrag {
                            path: PathBuf::from("C:\\工作 區\\repo"),
                            place: None,
                            generation,
                        };
                        let expected = "Look at `C:\\工作 區\\repo` ";
                        page.update(cx, |page, cx| page.drop_path(&drag(7), window, cx));
                        check(draft.read(cx).query() == "Look at", "stale drag was used");
                        page.update(cx, |page, cx| page.drop_path(&drag(0), window, cx));
                        check(draft.read(cx).query() == expected, "path was not inserted");
                        window.draw(cx).clear(cx);
                        check(
                            draft.read(cx).focus_handle(cx).is_focused(window),
                            "composer was not focused",
                        );
                        // With the keyboard here, the next path goes to the caret.
                        page.update(cx, |page, cx| page.drop_path(&drag(0), window, cx));
                        let twice = format!("{expected}`C:\\工作 區\\repo` ");
                        check(draft.read(cx).query() == twice, "caret was not used");
                        check(
                            page.read(cx).pending_send.is_none() && !page.read(cx).busy,
                            "something was sent",
                        );
                        page.update(cx, |page, cx| {
                            page.set_view(view(CHAT, true));
                            page.drop_path(&drag(0), window, cx);
                        });
                        check(draft.read(cx).query() == twice, "archived chat was edited");

                        // The dock hands an open chat over instead of showing it.
                        let asked = Rc::new(RefCell::new(None));
                        let sink = asked.clone();
                        cx.subscribe(&dock, move |_, event: &BotChatEvent, _| {
                            if let BotChatEvent::Open { chat, .. } = event {
                                *sink.borrow_mut() = Some(chat.clone());
                            }
                        })
                        .detach();
                        dock.update(cx, |dock, cx| {
                            dock.elsewhere.insert(CHAT.into());
                            dock.select(Some(CHAT.into()), cx);
                        });
                        check(
                            dock.read(cx).selected.as_deref() == Some(OTHER) && !dock.read(cx).open,
                            "dock shows a chat that is on screen in the work area",
                        );
                        window.draw(cx).clear(cx);

                        // The page of the group chat hands it over too, but stays.
                        *asked.borrow_mut() = None;
                        dock.update(cx, |hub, cx| {
                            hub.hub = true;
                            hub.open = true;
                            hub.select(Some(CHAT.into()), cx);
                        });
                        check(
                            dock.read(cx).open && dock.read(cx).selected.as_deref() == Some(OTHER),
                            "the page of the group chat changed itself",
                        );
                        dock.update(cx, |hub, cx| {
                            hub.open_room(Some(String::new()), cx);
                            hub.beside = Some((CHAT.into(), page.clone()));
                            cx.notify();
                        });
                        let hub = dock.read(cx);
                        check(
                            hub.is_current(Some(CHAT)) && !hub.is_current(None),
                            "the list does not mark the open conversation",
                        );
                        window.draw(cx).clear(cx);
                        dock.update(cx, |hub, cx| {
                            hub.beside = None;
                            cx.notify();
                        });
                        check(
                            dock.read(cx).is_current(None),
                            "the list does not mark the group chat",
                        );
                        window.draw(cx).clear(cx);
                        (failures, asked)
                    })
                    .expect("check hidden Bot page");
                let (mut result, asked) = found;
                if asked.borrow().as_deref() != Some(CHAT) {
                    result.push("dock did not ask for the tab");
                }
                *report.borrow_mut() = result;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert_eq!(*failures.borrow(), Vec::<&str>::new());
}
