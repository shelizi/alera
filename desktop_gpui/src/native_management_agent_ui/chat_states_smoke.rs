//! Hidden-window test of what replaces or surrounds the composer: the welcome,
//! the model menu, changes, the tray, and questions of the Agent.
use super::{
    chat_header::PageBot, chat_smoke::*, model_menu::ConfigMenu, prompt_queue::Prompt,
    tool_details::ToolDetail, *,
};

const FILE: &str = "lib/src/scroll_view.dart";

fn configured(phase: &str) -> Value {
    let mut view = view(phase);
    view["chatVersion"] = json!(1);
    let models = ["Default", "Fast", "Large"]
        .iter()
        .chain(["One", "Two", "Three", "Four", "Five", "Six"].iter())
        .map(|name| json!({"value":name.to_lowercase(),"name":name}))
        .collect::<Vec<_>>();
    let choices = |names: &[&str]| {
        names
            .iter()
            .map(|name| json!({"value":name,"name":name}))
            .collect::<Vec<_>>()
    };
    view["live"]["usage"] = json!({"used":90_000,"size":200_000});
    view["live"]["configOptions"] = json!([
        {"id":"mode","category":"mode","name":"Mode","currentValue":"Ask","options":choices(&["Ask","Edit"])},
        {"id":"model","category":"model","name":"Model","currentValue":"large","options":models},
        {"id":"effort","category":"thought_level","name":"Reasoning","currentValue":"High","options":choices(&["Low","Medium","High"])}
    ]);
    view
}

fn finished() -> Vec<ManagementMessage> {
    let mut rows = transcript();
    rows.truncate(5);
    for (cursor, path) in [
        (6, FILE),
        (7, "lib/src/a.dart"),
        (8, "test/b_test.dart"),
        (9, "docs/c.md"),
        (10, "d.txt"),
        (11, "lib/e.dart"),
    ] {
        let mut edit = tool(cursor, "edit", &format!("Edit {path}"), "completed");
        edit.tool.as_mut().unwrap().files = vec![management_center::ManagementFileChange {
            path: path.into(),
            added: cursor,
            removed: 1,
        }];
        rows.push(edit);
    }
    rows.push(message(12, "Status", "Turn: end_turn"));
    rows
}

fn permission(reason: &str) -> Value {
    json!([{"key":"p1","submitted":false,
        "params":{"options":[
            {"optionId":"no","name":"Reject","kind":"reject_once"},
            {"optionId":"yes","name":"Allow Once","kind":"allow_once"},
            {"optionId":"ever","name":"Always Allow","kind":"allow_always"}]},
        "review":{"reason":reason,"selectableOptionIds":["no","yes"],
            "toolCall":{"title":"Run the whole suite","rawInput":{"command":"make rust-test"}}}}])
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
            page.history_due = false;
            page.page_bot = Some(PageBot {
                name: "Release Helper".into(),
                avatar: Some("rocket".into()),
                purpose: "Summarize what changed since the last release.\n\nAnd more.".into(),
                home: true,
            });
            cx.notify();
        }),
        1 => page.update(cx, |page, cx| {
            let record = page.chat_record(CHAT);
            check(
                page.empty_chat(CHAT, &record).is_some(),
                "an empty chat says nothing",
            );
            page.config_menu = Some(ConfigMenu::Model);
            page.quick_agent_choices = Some(vec!["claude".into(), "codex".into(), "pi".into()]);
            cx.notify();
        }),
        2 => page.update(cx, |page, cx| {
            check(page.mode_button(cx).is_some(), "no permission mode");
            page.config_menu = None;
            page.messages = std::sync::Arc::new(finished());
            page.sync_markdown(cx);
            page.sync_history_rows();
            let local = page.local.get_mut(CHAT).unwrap();
            let row = format!("changes:{}", key(12));
            check(
                local.history_rows.iter().any(|item| item.key == row),
                "the changes of the turn are missing",
            );
            check(
                !local.history_tool_rows.contains_key(&key(11)),
                "work after the answer did not fold",
            );
            let detail = ToolDetail::from_reply(&json!({"detail":{"diffs":[
                {"path":FILE,"added":6,"removed":1,"patch":"@@ -1 +1 @@\n-old\n+new"}]}}));
            local
                .chat
                .details
                .store(key(6), Some(detail), false, &|_| true);
            let before = local.changes_layout(&row, &finished());
            local
                .chat
                .open_changes
                .insert(turn_changes::change_id(&row, FILE), vec![key(6)]);
            check(
                local.shows_details(&key(6)) && local.change_rows(&key(6)).len() == 1,
                "an opened file is not connected to its call",
            );
            check(
                before != local.changes_layout(&row, &finished()),
                "an opened file keeps the old height",
            );
            local.history_revision = None;
            for text in ["Then update the notes", "And tag it"] {
                local.chat.queue.push(Prompt {
                    text: text.into(),
                    ..Default::default()
                });
            }
            local.chat.queue.paused = true;
            let mut view = configured("ready");
            view["live"]["plan"] = json!([
                {"content":"Find the callers","status":"completed"},
                {"content":"Keep the offset","status":"in_progress"}]);
            page.set_view(view);
            page.follow = true;
            cx.notify();
        }),
        3 => page.update(cx, |page, cx| {
            check(
                page.composer_tray(&page.local[CHAT], cx).is_some(),
                "no tray above the composer",
            );
            page.clear_queue(cx);
            let mut messages = finished();
            messages.push(message(13, "You", "Run it"));
            messages.push(tool(14, "execute", "make rust-test", "in_progress"));
            page.messages = std::sync::Arc::new(messages);
            page.sync_markdown(cx);
            let mut view = configured("running");
            view["live"]["permissions"] = permission("ready");
            page.set_view(view);
            draft.update(cx, |input, cx| {
                input.set_query("Kept while asked", cx);
            });
            page.follow = true;
            cx.notify();
        }),
        4 => page.update(cx, |page, cx| {
            check(
                page.permission_card(&page.local[CHAT], cx).is_some(),
                "the permission is not asked",
            );
            check(
                draft.read(cx).query() == "Kept while asked",
                "the draft was lost",
            );
            let mut view = configured("running");
            view["live"]["permissions"] = permission("changed");
            page.set_view(view);
            cx.notify();
        }),
        5 => {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            page.update(cx, |page, cx| {
                check(!page.busy, "Escape answered a permission");
                let mut view = configured("running");
                view["live"]["actions"] = json!([{"actionId":"a1","turnId":"turn-1",
                    "status":"pendingApproval","action":{"kind":"startWorker","text":"Fix CI",
                    "target":{"workspace":{"name":"App","path":"C:/app"},"provider":"codex",
                    "profileId":"p","profileName":"Default"}}}]);
                page.set_view(view);
                check(
                    page.pending_actions(cx).is_some() && page.action_cards(&|item| item["status"] != "pendingApproval", cx).is_empty(),
                    "a proposal is not above the composer",
                );
                cx.notify();
            });
        }
        6 => {
            // A finished action has its place in the conversation.
            page.update(cx, |page, cx| {
                let mut view = configured("running");
                let done = |id: &str| json!({"actionId":id,"turnId":"turn-1","status":"delivered",
                    "action":{"kind":"agentMessage","text":"Go on"}});
                view["live"]["actions"] = json!([done("told"), done("untold")]);
                page.set_view(view);
                let before = page.messages.clone();
                let mut messages = before.as_ref().clone();
                messages.push(ManagementMessage {
                    key: "action:9".into(),
                    kind: "Status",
                    text: "Management action: delivered".into(),
                    tool: None,
                    elapsed_ms: None,
                    attachments: Vec::new(),
                    action_id: Some("told".into()),
                    project: None,
                    reminder: None,
                    at: None,
                    room: None,
                });
                page.messages = std::sync::Arc::new(messages);
                let untold = |id: &str| page.untold(&json!({"actionId":id,"turnId":"turn-1"}));
                check(!untold("told"), "a finished action is also at the end");
                check(untold("untold"), "an action without a line is lost");
                let message = page.messages.last().unwrap().clone();
                page.local.get_mut(CHAT).unwrap().chat.open_actions.insert("told".into());
                let _ = page.action_line("told", &message, &page.local[CHAT], cx);
                page.messages = before;
            });
            page.update(cx, |page, cx| {
                page.set_view(configured("running"));
                cx.notify();
            });
            window.draw(cx).clear(cx);
            window.focus(&draft.read(cx).focus_handle(cx), cx);
            window.draw(cx).clear(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("alt-enter").unwrap(), cx);
            check(
                draft.read(cx).query().contains('\n'),
                "Alt+Enter did not begin a line",
            );
            window.draw(cx).clear(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("ctrl-enter").unwrap(), cx);
            let panel = page.read(cx);
            let queue = &panel.local[CHAT].chat.queue;
            check(
                queue.items().len() == 1 && queue.steering() == Some("turn-1"),
                "Ctrl+Enter does not replace the turn",
            );
            check(panel.busy, "Ctrl+Enter did not stop the turn");
        }
        _ => {
            // Nobody stops the turn here, so Escape has something to stop.
            page.update(cx, |page, _| {
                page.busy = false;
                page.fresh = true;
                page.set_view(configured("running"));
            });
            window.draw(cx).clear(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            check(page.read(cx).busy, "Escape did not stop the turn");
        }
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_chat_states_hidden_window() {
    run_steps("states", 8, configured("ready"), Vec::new(), check_step);
}
