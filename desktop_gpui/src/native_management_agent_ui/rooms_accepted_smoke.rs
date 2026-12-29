//! Hidden-window test: an acceptance right below its report shows only in the
//! card, and one further down leads back to it.
use super::{chat_smoke::*, rooms_tools_smoke::*, *};
use alera_gpui_desktop::{management_bot_work::AssignmentState, management_rooms::RoomPage};

const CHECKED: &str = "Ran all tests and looked at the new button.";

/// Notes with the report as message 21. `gap` more notes come before the
/// acceptance, and `after` below it.
fn page(first: i64, gap: i64, after: i64) -> RoomPage {
    let accepted = 22 + gap;
    let messages = (first..=accepted + after).map(|n| {
        let mut message = json!({"sequence":n,"id":format!("m{n}"),"projectId":"p",
            "author":"bot","authorId":BOT,"authorName":"Scout",
            "createdAt":"2026-12-25T10:00:00Z",
            "text":format!("Note {n}\n\n{}", "It has a few lines.\n\n".repeat(2))});
        if n == 21 {
            message["author"] = json!("worker");
            message["authorName"] = json!("Codex");
            message["text"] = json!("**Fixed.** The button works again.");
            message["event"] = json!("reported");
            message["assignmentId"] = json!("a");
        } else if n == accepted {
            message["text"] = json!(CHECKED);
            message["event"] = json!("accepted");
            message["assignmentId"] = json!("a");
        }
        message
    });
    RoomPage::read(
        &json!({"hasMore":first > 1,"messages":messages.collect::<Vec<_>>(),
        "assignments":[{"id":"a","title":"Fix the button","state":"accepted","projectId":"p",
            "workspaceId":"w","workspaceName":"main","profileName":"Codex","tabId":"t",
            "botId":BOT,"acceptedBy":"bot","acceptedEvidence":CHECKED,"reportMessageId":"m21"}]}),
    )
    .unwrap()
}

/// Before it was accepted.
fn reported() -> RoomPage {
    let mut page = page(1, 0, 0);
    page.messages.pop();
    let work = page.workers.get_mut("a").unwrap();
    work.state = AssignmentState::Reported;
    work.accepted_by_bot = false;
    page
}

/// The card is what was seen last, with only the line about news below it.
fn starts_at_card(panel: &NativeManagementPanel) -> bool {
    let rows = &panel.rooms.rows;
    let mut messages = panel.rooms.page.messages.iter();
    let card = messages.position(|message| message.id == "m21").unwrap();
    let below = rows
        .bounds_for_item(card)
        .map(|row| f32::from(rows.viewport_bounds().bottom() - row.bottom()).round());
    let line = panel.rooms.reading.unread_from.as_deref();
    let fine = below == Some(rooms_reading::NEWS_IN_VIEW) && line == Some("m23");
    if !fine {
        eprintln!("{below:?} px below the card, line above {line:?}");
    }
    fine
}

fn read(sequence: i64, unread: u64) -> Value {
    json!({"workers":[],"readSequence":sequence,"unread":unread,"showsRelations":true})
}

fn fresh(panel: &mut NativeManagementPanel, cx: &mut Context<NativeManagementPanel>) {
    panel.open_room(None, cx);
    panel.rooms.source = Default::default();
    panel.rooms.page = RoomPage::default();
    panel.rooms.shown.clear();
    // Nothing was read before.
    panel.rooms.reading = Default::default();
    panel.open_room(Some(String::new()), cx);
}

fn accepted_step(
    step: usize,
    page_entity: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page_entity.update(cx, |panel, cx| {
        let mut check = |ok: bool, name: &'static str| {
            if !ok {
                failures.push(name);
            }
        };
        let row = |panel: &NativeManagementPanel, id: &str| {
            let mut messages = panel.rooms.page.messages.iter();
            messages.position(|message| message.id == id).unwrap()
        };
        // The list knows no places while it is at its end.
        let height = |panel: &NativeManagementPanel, id: &str| {
            let rows = &panel.rooms.rows;
            let top = rows.logical_scroll_top();
            let follows = rows.is_following_tail();
            rows.set_follow_mode(gpui::FollowMode::Normal);
            rows.scroll_to(gpui::ListOffset::default());
            let bounds = rows.bounds_for_item(row(panel, id));
            rows.scroll_to(top);
            if follows {
                rows.set_follow_mode(gpui::FollowMode::Tail);
            }
            bounds.map(|row| f32::from(row.size.height))
        };
        let actions = |panel: &NativeManagementPanel, id: &str, cx: &mut Context<_>| {
            let message = panel.rooms.page.message(id).unwrap().clone();
            panel.room_actions(&message, false, cx).len()
        };
        match step {
            0 => {
                show_room(panel, read(0, 0), cx);
                window.resize(gpui::size(px(900.), px(700.)));
                fresh(panel, cx);
                take(panel, read(22, 0), page(1, 0, 0), cx);
            }
            1 => {
                check(height(panel, "m22") == Some(0.), "it shows below its card");
                check(
                    height(panel, "m21").is_some_and(|h| h > 60.),
                    "the card is gone",
                );
                check(
                    panel.accepted_words("m21").map(|said| said.text.trim()) == Some(CHECKED),
                    "the card does not say it",
                );
                check(
                    actions(panel, "m21", cx) == 1,
                    "the card does not open its Agent",
                );
                // Whoever looks for it, as from the search.
                let hidden = panel.rooms.page.message("m22").unwrap().clone();
                panel.open_message(&hidden, cx);
                check(
                    panel.rooms.marked.as_deref() == Some("m21"),
                    "a jump does not find the card",
                );
                check(panel.rooms.error.is_none(), "a jump fails");
                take(panel, read(23, 0), page(1, 0, 30), cx);
            }
            2 => {
                check(
                    panel.rooms.accepted.len() == 1,
                    "later messages bring it back",
                );
                // Only the acceptance and what follows are new.
                fresh(panel, cx);
                take(panel, read(21, 31), page(1, 0, 30), cx);
            }
            3 => {
                check(starts_at_card(panel), "reading does not go on at the card");
                // Later messages do not move it, and neither does coming back.
                take(panel, read(21, 32), page(1, 0, 31), cx);
                check(panel.rooms.reading.seen("") == 22, "the hidden one stays unread");
            }
            4 => {
                check(starts_at_card(panel), "a new message moves the card");
                // Nobody looks at the end while it is accepted.
                fresh(panel, cx);
                take(panel, read(21, 0), reported(), cx);
            }
            5 => {
                check(panel.rooms.rows.is_following_tail(), "the end is not followed");
                panel.open = false;
                panel.watch_room();
                panel.open = true;
                panel.watch_room();
                take(panel, read(21, 31), page(1, 0, 30), cx);
            }
            6 => {
                check(starts_at_card(panel), "coming back does not go on at the card");
                // The place was at the acceptance while it still showed.
                fresh(panel, cx);
                panel.rooms.reading.places.insert(
                    (String::new(), None),
                    ("m22".into(), px(20.)),
                );
                take(panel, read(100, 0), page(1, 0, 30), cx);
            }
            7 => {
                let top = panel.rooms.rows.logical_scroll_top();
                check(
                    top.item_ix == row(panel, "m21") && top.offset_in_item == px(0.),
                    "a place at a hidden one is not on its card",
                );
                fresh(panel, cx);
                take(panel, read(100, 0), page(1, 3, 0), cx);
            }
            8 => {
                check(
                    height(panel, "m25").is_some_and(|h| h > 40.),
                    "a far one does not show",
                );
                check(
                    actions(panel, "m25", cx) == 2,
                    "nothing leads to the report",
                );
                panel.show_report("m21", cx);
                check(
                    panel.rooms.marked.as_deref() == Some("m21"),
                    "it does not lead there",
                );
                // Its card is older than what is loaded.
                fresh(panel, cx);
                take(panel, read(100, 0), page(22, 0, 30), cx);
                panel.rooms.rows.set_follow_mode(gpui::FollowMode::Normal);
                panel.rooms.rows.scroll_to(gpui::ListOffset::default());
            }
            9 => {
                check(
                    height(panel, "m22").is_some_and(|h| h > 40.),
                    "it is hidden without a card",
                );
                panel.show_page(page(1, 0, 30));
                check(
                    panel.rooms.accepted.is_empty(),
                    "it is taken away while someone reads",
                );
                let top = panel.rooms.rows.logical_scroll_top().item_ix;
                check(top == row(panel, "m22"), "older messages move it");
                panel.rooms.rows.set_follow_mode(gpui::FollowMode::Tail);
            }
            _ => {
                panel.show_page(page(1, 0, 30));
                check(panel.rooms.accepted.len() == 1, "it stays for good");
            }
        }
        cx.notify();
    });
    // The place is found within a few frames. The list is a view of its own,
    // which hears about a change of the panel only after this step.
    for _ in 0..6 {
        page_entity.update(cx, |panel, cx| {
            panel.motion.messages.update(cx, |_, cx| cx.notify());
        });
        window.draw(cx).clear(cx);
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_accepted_hidden_window() {
    run_steps(
        "room-accepted",
        11,
        view("ready"),
        transcript(),
        accepted_step,
    );
}
