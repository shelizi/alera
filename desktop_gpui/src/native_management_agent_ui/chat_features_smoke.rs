//! Hidden-window test of what surrounds the messages of a chat: thoughts, tool
//! details, tasks, commands, files, Send Now, Find, and going back.
use super::{chat_smoke::*, tool_details::ToolDetail, *};

fn messages() -> Vec<ManagementMessage> {
    let mut edit = tool(11, "edit", "Edit scroll_view.dart", "completed");
    edit.tool.as_mut().unwrap().files = vec![management_center::ManagementFileChange {
        path: "lib/src/scroll_view.dart".into(),
        added: 2,
        removed: 1,
    }];
    let mut messages = transcript();
    messages.truncate(8);
    messages.extend([
        ManagementMessage {
            attachments: vec![management_center::ManagementAttachment {
                name: "notes.txt".into(),
                path: Some("C:/work/notes.txt".into()),
                ..Default::default()
            }],
            ..message(9, "You", "And the third thing")
        },
        message(
            10,
            "Thought",
            "The **offset** is lost when a page is added.",
        ),
        edit,
        message(12, "Agent", "The offset is kept now."),
        message(13, "Thought", "Next, the tests."),
    ]);
    messages
}

fn features(phase: &str) -> Value {
    let mut view = view(phase);
    view["chatVersion"] = json!(1);
    view["record"]["revision"] = json!(4);
    let live = &mut view["live"];
    live["imagesSupported"] = json!(false);
    live["usage"] = json!({"used":90_000,"size":200_000,"cost":{"amount":0.42,"currency":"USD"}});
    live["commands"] = json!([
        {"name":"clear","description":"Start over","hint":""},
        {"name":"review","description":"Review the current change","hint":"branch"},
        {"name":"release-notes","description":"Write release notes","hint":""}
    ]);
    live["plan"] = json!([
        {"content":"Find the callers","status":"completed"},
        {"content":"Keep the offset","status":"in_progress"},
        {"content":"Run the tests","status":"pending"}
    ]);
    view
}

fn detail() -> ToolDetail {
    ToolDetail::from_reply(&json!({"detail":{
        "input":{"path":"lib/src/scroll_view.dart"},
        "output":"1 file changed",
        "truncated":false,
        "diffs":[{"path":"lib/src/scroll_view.dart","added":2,"removed":1,
            "patch":"@@ -10,3 +10,4 @@\n final list = controller;\n-list.jumpTo(0);\n+final offset = list.offset;\n+list.jumpTo(offset);\n return list;"}]
    }}))
}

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
    let key = |cursor: u64| format!("{GENERATION}:{cursor}");
    match step {
        0 => page.update(cx, |page, cx| {
            check(page.message_rail(CHAT, cx).is_some(), "no message rail");
            check(page.context_ring().is_some(), "no context ring");
            check(
                page.tasks_tray(&page.local[CHAT], cx).is_some(),
                "no task list",
            );
            check(
                page.branching() == Some(false),
                "a running turn can be edited",
            );
            let local = page.local.get_mut(CHAT).unwrap();
            check(
                local
                    .history_rows
                    .iter()
                    .any(|row| row.key.ends_with(":10")),
                "no line for the thought",
            );
            local
                .chat
                .details
                .store(key(11), Some(detail()), false, &|_| true);
            local.expanded_tools.insert(key(11));
            local.dirty_tool(&key(11));
            local.chat.open_thoughts.insert(key(10));
            local.chat.tasks_open = true;
            page.sync_markdown(cx);
            page.follow = true;
            cx.notify();
        }),
        1 => {
            // A list knows only rows below its top, and none while it follows.
            let list = page.read(cx).local[CHAT].history_list.clone();
            let row = page.read(cx).local[CHAT].history_tool_rows[&key(11)];
            page.update(cx, |page, _| page.follow = false);
            list.pause_following_tail();
            list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
            window.draw(cx).clear(cx);
            let panel = page.read(cx);
            let height = list.bounds_for_item(row).map(|b| b.size.height);
            check(
                height.is_some_and(|height| height > px(200.)),
                "opened tool shows no diff",
            );
            check(
                panel
                    .markdown
                    .contains_key("The **offset** is lost when a page is added."),
                "opened thought has no text",
            );
            page.update(cx, |page, cx| {
                page.local.get_mut(CHAT).unwrap().chat.tasks_open = false;
                page.follow = true;
                cx.notify();
            });
            draft.update(cx, |input, cx| {
                input.set_query("/re", cx);
            });
            window.focus(&draft.read(cx).focus_handle(cx), cx);
        }
        2 => {
            let shown = page.read(cx).completion(cx).is_some();
            check(shown, "no list of commands");
            window.dispatch_keystroke(gpui::Keystroke::parse("down").unwrap(), cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("tab").unwrap(), cx);
            check(
                draft.read(cx).query() == "/release-notes ",
                "Down and Tab did not choose the second command",
            );
        }
        3 => {
            draft.update(cx, |input, cx| {
                input.set_query("/", cx);
            });
            window.draw(cx).clear(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            check(
                page.read(cx).completion(cx).is_none() && draft.read(cx).query() == "/",
                "Escape did not close the list",
            );
            let dir = tempfile::tempdir().unwrap().keep();
            let (picture, notes) = (dir.join("shot.png"), dir.join("notes.txt"));
            image::RgbImage::from_pixel(80, 60, image::Rgb([90, 140, 220]))
                .save(&picture)
                .unwrap();
            std::fs::write(&notes, "hi").unwrap();
            page.update(cx, |page, cx| {
                page.drop_paths(&[picture, notes, dir.clone()], window, cx);
                check(
                    page.local[CHAT].chat.files.ready.len() == 2,
                    "dropped files are not attached",
                );
            });
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            check(
                draft.read(cx).query().contains(&name),
                "a dropped folder is not named",
            );
            draft.update(cx, |input, cx| {
                input.set_query("", cx);
            });
        }
        4 => {
            // Files alone are a message.
            page.update(cx, |page, cx| page.submit_draft(window, cx));
            let queue = |page: &NativeManagementPanel| {
                let queue = &page.local[CHAT].chat.queue;
                queue
                    .items()
                    .map(|item| item.files.len())
                    .collect::<Vec<_>>()
            };
            check(queue(page.read(cx)) == [2], "files were not queued");
            check(
                page.read(cx).local[CHAT].chat.files.is_empty(),
                "files stayed in the composer",
            );
            draft.update(cx, |input, cx| {
                input.set_query("Later", cx);
            });
            // The native field takes the new value while it is drawn.
            window.draw(cx).clear(cx);
            page.update(cx, |page, cx| {
                page.submit_draft(window, cx);
                // Without a Host the turn cannot be stopped here.
                page.busy = true;
                page.send_now(1, cx);
                page.busy = false;
                check(queue(page) == [0, 2], "Send Now did not go first");
                check(
                    page.local[CHAT].chat.queue.steering() == Some("turn-1"),
                    "Send Now does not wait for this turn",
                );
                cx.notify();
            });
        }
        5 => {
            page.update(cx, |page, cx| {
                let local = page.local.get_mut(CHAT).unwrap();
                while local.chat.queue.remove(0).is_some() {}
                cx.notify();
            });
            window.dispatch_keystroke(gpui::Keystroke::parse("ctrl-f").unwrap(), cx);
            let input = page.read(cx).find.as_ref().map(|find| find.input.clone());
            check(input.is_some(), "Ctrl+F did not open Find");
            if let Some(input) = input {
                input.update(cx, |input, cx| {
                    input.set_query("MAIN.dart", cx);
                });
            }
        }
        6 => {
            let panel = page.read(cx);
            let results = &panel.find.as_ref().unwrap().results;
            check(results.keys == [key(3)], "the folded tool was not found");
            let local = &panel.local[CHAT];
            check(
                local.history_tool_rows.contains_key(&key(3)),
                "the turn with the match stayed folded",
            );
            check(
                !local.history_list.is_following_tail(),
                "the match is not scrolled to",
            );
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            check(page.read(cx).find.is_none(), "Escape did not close Find");
        }
        7 => page.update(cx, |page, cx| {
            let mut messages = messages();
            messages.push(message(14, "Status", "Turn: end_turn"));
            page.messages = std::sync::Arc::new(messages);
            page.sync_markdown(cx);
            page.set_view(features("ready"));
            check(
                page.branching() == Some(true),
                "an idle chat cannot go back",
            );
            page.quote("The offset is kept now.", cx);
            page.confirm_edit = Some(key(9));
            page.follow = true;
            cx.notify();
        }),
        8 => page.update(cx, |page, cx| {
            check(
                draft.read(cx).query() == "> The offset is kept now.\n\n",
                "quote is not in the composer",
            );
            page.rewind(&key(9), cx);
            check(
                page.busy && page.confirm_edit.is_none(),
                "going back did not ask the Host",
            );
        }),
        _ => {
            // The Host refused, so nothing may look as if it was taken back.
            let panel = page.read(cx);
            check(!panel.busy && panel.error.is_some(), "a refusal is silent");
            check(panel.messages.len() == 14, "messages vanished");
            check(
                draft.read(cx).query().starts_with("> The offset"),
                "the draft was replaced",
            );
        }
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_chat_features_hidden_window() {
    run_steps("features", 10, features("running"), messages(), check_step);
}

fn suggestion_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    const NEXT: &str = "Run the tests";
    let mut failures = Vec::new();
    let mut check = |ok: bool, name| {
        if !ok {
            failures.push(name);
        }
    };
    let press = |key: &'static str, window: &mut Window, cx: &mut gpui::App| {
        window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
    };
    let text = page.read(cx).local[CHAT].draft.read(cx).query().to_owned();
    match step {
        0 => page.update(cx, |panel, cx| {
            let mut view = panel.view.clone();
            view["live"]["suggestion"] = json!(NEXT);
            panel.set_view(view);
            panel.type_next();
            cx.notify();
        }),
        1 => {
            page.update(cx, |panel, cx| {
                check(panel.chat_suggestion(cx).as_deref() == Some(NEXT), "nothing is offered");
                let mut busy = panel.view.clone();
                busy["live"]["phase"] = json!("running");
                let ready = std::mem::replace(&mut panel.view, busy);
                check(panel.chat_suggestion(cx).is_none(), "offered while it works");
                panel.view = ready;
            });
            press("tab", window, cx);
        }
        2 => {
            check(text == NEXT, "Tab does not write it");
            page.update(cx, |panel, cx| {
                check(panel.local[CHAT].chat.outgoing.is_none(), "it was sent");
                check(panel.chat_suggestion(cx).is_none(), "offered beside a message");
            });
            // The caret is at the end, where typing goes on.
            press("right", window, cx);
            press("x", window, cx);
        }
        3 => {
            check(text == "Run the testsx", "the caret is not at the end");
            // The rest happens in the small window.
            page.update(cx, |panel, cx| {
                let draft = panel.local[CHAT].draft.clone();
                draft.update(cx, |input, cx| input.set_query("", cx));
                panel.center = false;
                panel.type_next();
                cx.notify();
            });
        }
        4 => press("right", window, cx),
        _ => check(text == NEXT, "Right does not write it in the small window"),
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_chat_suggestion_hidden_window() {
    run_steps("suggestion", 6, view("ready"), transcript(), suggestion_step);
}
