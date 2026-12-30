//! Hidden-window test of the chat transcript and composer.
use super::*;
use gpui::{size, Bounds, WindowBounds, WindowOptions};
use std::{cell::RefCell, rc::Rc};

pub(super) const CHAT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
pub(super) const GENERATION: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

struct Root {
    page: Entity<NativeManagementPanel>,
    /// Stands for the dialog of the main window.
    form: Option<Entity<bots::BotDialogBody>>,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.page.read(cx).bot_form_open() {
            self.form = None;
        } else if self.form.is_none() {
            let page = self.page.clone();
            self.form = Some(cx.new(|cx| bots::BotDialogBody::new(page, cx)));
        }
        let form = self.form.clone().map(|form| {
            let dialog = div().absolute().inset_0().p_4().bg(rgb(BG));
            dialog.occlude().child(form)
        });
        div()
            .size_full()
            .relative()
            // Like the Workbench, which leaves it to its own window.
            .children((!self.page.read(cx).floating).then(|| self.page.clone()))
            .children(form)
    }
}

pub(super) fn message(cursor: u64, kind: &'static str, text: &str) -> ManagementMessage {
    ManagementMessage {
        key: format!("{GENERATION}:{cursor}"),
        kind,
        text: text.into(),
        tool: None,
        elapsed_ms: (text == "Turn: end_turn").then_some(32_000),
        ..Default::default()
    }
}

pub(super) fn tool(cursor: u64, kind: &str, title: &str, status: &str) -> ManagementMessage {
    let mut row = message(cursor, "Tool", title);
    row.tool = Some(management_center::ManagementToolCall {
        key: row.key.clone(),
        id: Some(format!("call-{cursor}")),
        statuses: vec![status.into()],
        updates: 1,
        tool_kind: Some(kind.into()),
        result_summary: None,
        ..Default::default()
    });
    row
}

pub(super) fn transcript() -> Vec<ManagementMessage> {
    let long = "Please keep the public interface unchanged.\n".repeat(20);
    vec![
        message(1, "You", &long),
        message(2, "Agent", "I will look at the callers first."),
        tool(3, "read", "Read lib/main.dart", "completed"),
        tool(4, "execute", "flutter test", "failed"),
        message(
            5,
            "Agent",
            "The scroll position is now kept.\n\n- **Following** stops when you read upward\n- `Jump to latest` brings you back\n\n```rust\nfn main() {}\n```",
        ),
        message(6, "Status", "Turn: end_turn"),
        message(7, "You", "Now run the whole suite"),
        message(8, "Agent", "Running it."),
        tool(9, "read", "Read makefile", "completed"),
        tool(10, "read", "Read readme.md", "completed"),
        tool(11, "execute", "make rust-test", "in_progress"),
    ]
}

pub(super) fn view(phase: &str) -> Value {
    json!({
        "record":{"id":CHAT,"title":"Fix the scroll position","provider":"codex","archived":false,"mcpEnabled":true},
        "live":{"phase":phase,"generation":GENERATION,"managementSessionId":CHAT,
            "turnId":if phase == "running" { json!("turn-1") } else { Value::Null },
            "turnElapsedMs":if phase == "running" { json!(74_000) } else { Value::Null }},
        "canResume":true
    })
}

#[cfg(feature = "terminal-visual-smoke")]
pub(super) fn capture(window: &Window, name: &str) {
    if let Some(dir) = std::env::var_os("ALERA_CHAT_CAPTURE_DIR") {
        let image = window
            .render_to_image()
            .expect("read the hidden window back");
        image
            .save(PathBuf::from(dir).join(format!("{name}.png")))
            .expect("save the hidden window");
    }
}
#[cfg(not(feature = "terminal-visual-smoke"))]
pub(super) fn capture(_: &Window, _: &str) {}

/// One check of the running window; an empty answer is a pass.
fn check_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let mut check = |ok: bool, name: &'static str| {
        if !ok {
            failures.push(name);
        }
    };
    let draft = page.read(cx).local[CHAT].draft.clone();
    let row = |page: &NativeManagementPanel, key: &str| {
        page.local[CHAT]
            .history_rows
            .iter()
            .position(|row| row.key.ends_with(key))
    };
    match step {
        0 => {
            let panel = page.read(cx);
            check(
                row(panel, "turn:bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb:6").is_some(),
                "finished turn did not fold",
            );
            check(row(panel, ":3").is_none(), "folded work is visible");
            check(row(panel, ":9").is_some(), "running work is hidden");
            check(
                panel
                    .activity()
                    .is_some_and(|activity| activity.label == "make rust-test"),
                "activity does not name the running tool",
            );
            check(
                row(panel, "live:bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb:7").is_some()
                    && panel.turn_elapsed_ms().is_some(),
                "the running turn has no clock",
            );
            draft.update(cx, |input, cx| {
                input.set_query("Also update the notes", cx);
            });
        }
        1 => {
            page.update(cx, |page, cx| {
                page.submit_draft(window, cx);
                page.submit_draft(window, cx);
            });
            check(
                draft.read(cx).query().is_empty(),
                "queued text stayed in the composer",
            );
            check(
                page.read(cx).local[CHAT].chat.queue.items().len() == 1,
                "message was not queued once",
            );
            check(!page.read(cx).busy, "queued message was sent");
        }
        2 => {
            // The arrow goes through the real key path of the focused field.
            window.focus(&draft.read(cx).focus_handle(cx), cx);
        }
        3 => {
            window.dispatch_keystroke(gpui::Keystroke::parse("up").unwrap(), cx);
            check(
                draft.read(cx).query() == "Now run the whole suite",
                "Up did not recall the last prompt",
            );
        }
        4 => {
            window.dispatch_keystroke(gpui::Keystroke::parse("down").unwrap(), cx);
            check(
                draft.read(cx).query().is_empty(),
                "Down did not leave recall",
            );
            page.update(cx, |page, cx| {
                let mut messages = transcript();
                messages.push(message(12, "Agent", &"New text arrives here. ".repeat(12)));
                page.messages = std::sync::Arc::new(messages);
                page.sync_markdown(cx);
                check(page.partial_answer.is_some(), "new text appeared at once");
                page.local[CHAT].history_list.scroll_to(gpui::ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                });
                cx.notify();
            });
        }
        5 => {
            page.update(cx, |page, cx| {
                check(
                    page.partial_answer.is_none() && !page.revealing,
                    "text did not catch up",
                );
                check(
                    page.jump_button(CHAT, cx).is_some(),
                    "no way back to the newest message",
                );
                page.local
                    .get_mut(CHAT)
                    .unwrap()
                    .chat
                    .open_turns
                    .insert(format!("turn:{GENERATION}:6"));
                page.local.get_mut(CHAT).unwrap().history_revision = None;
                cx.notify();
            });
        }
        6 => {
            check(
                row(page.read(cx), ":3").is_some(),
                "opened turn hides its work",
            );
            page.update(cx, |page, cx| {
                // The turn was stopped, so the queued message waits.
                let mut messages = transcript();
                messages.push(message(12, "Status", "Turn: cancelled"));
                page.messages = std::sync::Arc::new(messages);
                page.sync_markdown(cx);
                page.set_view(view("ready"));
                page.advance_sending(true, cx);
                check(
                    page.local[CHAT].chat.queue.paused && !page.busy,
                    "a stopped turn sent the queue",
                );
                page.follow = true;
                cx.notify();
            });
        }
        7 => {
            check(
                row(
                    page.read(cx),
                    "turn:bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb:12",
                )
                .is_some()
                    && row(page.read(cx), ":9").is_none(),
                "the stopped turn did not fold",
            );
            page.update(cx, |page, cx| {
                check(
                    page.jump_button(CHAT, cx).is_none(),
                    "following still offers to jump",
                );
                page.resume_queue(cx);
                let local = &page.local[CHAT];
                check(
                    local.chat.queue.is_empty() && local.chat.outgoing.is_some(),
                    "resume did not send",
                );
                check(page.busy, "resume did not ask the Host");
                cx.notify();
            });
        }
        _ => {
            // This Host does not exist, so nobody knows whether it arrived.
            let panel = page.read(cx);
            let local = &panel.local[CHAT];
            check(local.unknown_prompt, "unknown outcome is not reported");
            check(
                local.chat.outgoing.is_none(),
                "unknown outcome still looks like sending",
            );
            check(
                draft.read(cx).query() == "Also update the notes",
                "the text was lost",
            );
            check(!panel.busy, "the message was sent again");
        }
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_chat_hidden_window() {
    run_steps("chat", 9, view("running"), transcript(), check_step);
}

fn find_focus_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let mut check = |ok: bool, name| {
        if !ok {
            failures.push(name);
        }
    };
    match step {
        0 => {
            page.update(cx, |panel, cx| panel.show_find(window, cx));
            check(
                page.read(cx)
                    .find
                    .as_ref()
                    .is_some_and(|find| find.input.read(cx).focus_handle(cx).is_focused(window)),
                "Ctrl+F did not focus chat search",
            );
        }
        1 => {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            check(page.read(cx).find.is_none(), "Escape did not close chat search");
        }
        2 => {
            check(
                page.read(cx).local[CHAT]
                    .draft
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window),
                "Escape did not return focus to the composer",
            );
            window.dispatch_keystroke(gpui::Keystroke::parse("x").unwrap(), cx);
        }
        _ => {
            check(
                page.read(cx).local[CHAT].draft.read(cx).query() == "x",
                "Typing after Escape did not reach the composer",
            );
            window.dispatch_keystroke(gpui::Keystroke::parse("ctrl-f").unwrap(), cx);
            check(
                page.read(cx)
                    .find
                    .as_ref()
                    .is_some_and(|find| find.input.read(cx).focus_handle(cx).is_focused(window)),
                "Ctrl+F did not reopen chat search from the composer",
            );
        }
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_chat_find_returns_focus_to_composer() {
    run_steps("chat-find-focus", 4, view("ready"), transcript(), find_focus_step);
}

fn picker_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page.update(cx, |page, cx| {
        match step {
            0 => {
                page.config_menu = Some(model_menu::ConfigMenu::Model);
                page.quick_agent_choices = Some(vec!["codex".into(), "devin".into()]);
                page.remember_missing(
                    alera_gpui_desktop::management_bot_chats::missing_adapters(&json!({"items":[{
                        "provider":"claude","available":false,"discovery":{"status":"cliOnly",
                        "cliAvailable":true,"adapterPackage":"@agentclientprotocol/claude-agent-acp"}}]})),
                    cx,
                );
            }
            1 => {
                if page.missing_agents(cx).is_none() {
                    failures.push("an Agent without its adapter is not offered");
                }
                page.quick_agent_choices = None;
                page.remember_missing(Vec::new(), cx);
            }
            _ => {
                if page.config_menu.is_none() {
                    failures.push("the model menu closed by itself");
                }
            }
        }
        cx.notify();
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_menus_hidden_window() {
    let mut view = view("ready");
    view["live"]["configOptions"] = json!([{"id":"model","category":"model","name":"Model",
        "currentValue":"m2","options":[{"value":"m1","name":"Small"},{"value":"m2","name":"Medium"},
        {"value":"m3","name":"Large"}]}]);
    run_steps("menus", 3, view, transcript(), picker_step);
}

pub(super) type Check =
    fn(usize, &Entity<NativeManagementPanel>, &mut Window, &mut gpui::App) -> Vec<&'static str>;

/// Shows one chat in a hidden window and looks at it step by step.
pub(super) fn run_steps(
    name: &'static str,
    steps: usize,
    view: Value,
    messages: Vec<ManagementMessage>,
    check: Check,
) {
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
            bind_chat_keys(cx);
            let bounds = Bounds::centered(None, size(px(960.), px(760.)), cx);
            let (handle, root) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |_, cx| {
                    let relay = bridge.management_relay();
                    let page = cx.new(|cx| {
                        let mut page =
                            NativeManagementPanel::new_inner(relay, UiLocale::English, false, cx);
                        page.center = true;
                        page.select_with_policy(Some(CHAT.into()), true, cx);
                        page.open = true;
                        page.fresh = true;
                        page.messages = std::sync::Arc::new(messages);
                        page.set_view(view);
                        page.sync_markdown(cx);
                        page
                    });
                    cx.new(|_| Root { page, form: None })
                },
            )
            .expect("create hidden Bot chat window");
            handle
                .update(cx, |_, window, _| window.resize(size(px(960.), px(760.))))
                .expect("resize hidden Bot chat window");
            cx.spawn(async move |cx| {
                let mut result = Vec::new();
                for step in 0..steps {
                    // Long enough for a whole reveal between two steps.
                    cx.background_executor()
                        .timer(Duration::from_millis(700))
                        .await;
                    let found = handle.update(cx, |_, window, cx| {
                        let page = root.read(cx).page.clone();
                        window.draw(cx).clear(cx);
                        capture(window, &format!("{name}-{step}"));
                        check(step, &page, window, cx)
                    });
                    result.extend(found.expect("check hidden Bot chat"));
                }
                *report.borrow_mut() = result;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert_eq!(*failures.borrow(), Vec::<&str>::new());
}
