//! Hidden-window test of the workers of a Bot in its chat.
use super::{chat_smoke::*, *};

fn work(state: &str, report: &str, paused: bool) -> BotWork {
    BotWork::read(
        &json!({"botId":"bot","dispatch":{"pausedReason":paused.then_some("user")},
        "assignments":[{"id":"a1","title":"Fix the login","state":state,"chatId":CHAT,
            "workspaceId":"w","workspaceName":"App","profileName":"Codex","tabId":"t",
            "report":report,"reportTruncated":true}],
        "waitingNotices":[]}),
    )
    .unwrap()
}

fn started() -> Vec<ManagementMessage> {
    let mut action = message(2, "Status", "Management action: executed");
    action.action_id = Some("a1".into());
    vec![
        message(1, "You", "Ask an Agent to fix it"),
        action,
        message(3, "Agent", "I asked Codex."),
        message(4, "Status", "Turn: end_turn"),
    ]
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
    let card = |page: &NativeManagementPanel| {
        let rows = &page.local[CHAT].history_rows;
        let row = rows.iter().find(|row| row.key.starts_with("workers:"))?;
        Some(row.layout)
    };
    page.update(cx, |page, cx| {
        match step {
            0 => {
                page.sync_history_rows();
                check(card(page).is_none(), "a card without a known worker");
                let mut view = view("ready");
                view["recentActionReceipts"] =
                    json!([{"actionId":"a1","status":"executed","actionKind":"startWorker"}]);
                page.set_view(view);
                check(
                    !page.has_worker_card(&json!({"actionId":"a1"})),
                    "the receipt of an unknown worker is hidden",
                );
                let work = std::sync::Arc::new(work("running", "", false));
                page.follow_work(Some(work), cx);
            }
            1 => {
                let before = card(page);
                check(before.is_some(), "the worker has no card");
                check(
                    page.has_worker_card(&json!({"actionId":"a1"})),
                    "the worker is shown twice",
                );
                check(page.paused_work_line(cx).is_none(), "paused by nobody");
                let report = "One line of the report.\n".repeat(12);
                let work = std::sync::Arc::new(work("reported", &report, true));
                page.follow_work(Some(work), cx);
                page.sync_history_rows();
                check(card(page) != before, "a report keeps the old card");
                check(
                    page.paused_work_line(cx).is_some(),
                    "the pause is not shown",
                );
            }
            2 => {
                let before = card(page);
                let row = page.local[CHAT]
                    .history_rows
                    .iter()
                    .find(|row| row.key.starts_with("workers:"));
                let key = row.unwrap().key.clone();
                page.toggle_report("a1", &key, cx);
                page.sync_history_rows();
                check(card(page) != before, "an opened report keeps its height");
                page.reply_about("Fix the login", cx);
            }
            _ => {
                let draft = page.local[CHAT].draft.read(cx).query().to_owned();
                check(
                    draft == "About \"Fix the login\": ",
                    "the reply does not name its worker",
                );
                let mut messages = started();
                messages.push(message(5, "Notice", "[Alera] a1 reported"));
                messages.push(message(6, "Agent", "I will check it."));
                page.messages = std::sync::Arc::new(messages);
                page.sync_markdown(cx);
                page.sync_history_rows();
                let rows = &page.local[CHAT].chat.prompt_rows;
                check(
                    rows.len() == 1,
                    "a notice counts as a message of the person",
                );
            }
        }
        cx.notify();
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_bot_chat_workers_hidden_window() {
    run_steps("workers", 4, view("ready"), started(), check_step);
}
