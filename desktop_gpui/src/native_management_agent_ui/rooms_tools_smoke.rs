//! Hidden-window test of what the group chat offers around its messages.
use super::{
    center_tabs::BotChatEvent,
    chat_smoke::*,
    rooms::RoomLook,
    rooms_smoke::sample_page,
    rooms_working::{RoomBusy, RoomPlace},
    *,
};
use crate::native_project_sidebar_ui::SidebarRoomDrag;
use alera_gpui_desktop::{
    management_bot_work,
    management_bots::BotProfile,
    management_room_search::SearchTime,
    management_rooms::{read_rooms, RoomChanges, RoomPage, RoomState, RoomTarget},
};
use std::cell::RefCell;

pub(super) const BOT: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

thread_local! {
    pub(super) static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Shows the group chat of all projects with these workers.
pub(super) fn show_room(
    panel: &mut NativeManagementPanel,
    room: Value,
    cx: &mut Context<NativeManagementPanel>,
) {
    panel.center = false;
    panel.expanded = true;
    panel.bots.profiles = vec![BotProfile {
        id: BOT.into(),
        name: "Scout".into(),
        ..Default::default()
    }];
    panel.open_room(Some(String::new()), cx);
    take(panel, room, sample_page("running"), cx);
}

/// The answer of the Host to one look.
pub(super) fn take(
    panel: &mut NativeManagementPanel,
    room: Value,
    page: RoomPage,
    cx: &mut Context<NativeManagementPanel>,
) {
    let rooms = read_rooms(&json!({"rooms":[
        {"projectId":"p","name":"App","lastMessage":{"sequence":4}},
        {"projectId":"q","name":"Site"}]}));
    let look = RoomLook {
        rooms: rooms.unwrap(),
        state: RoomState::read(&json!({"room":room})),
        page: Some(Ok((Some(page), None))),
        board: None,
        ended: Vec::new(),
    };
    panel.take_rooms(Ok(look), cx);
    cx.notify();
}

fn worker(id: &str, activity: &str) -> Value {
    json!({"id":id,"title":format!("Job {activity}"),"state":"running","projectId":"p",
        "workspaceId":"w","workspaceName":"main","profileName":"Codex","tabId":id,"canBeTold":true,
        "activity":{"state":activity,"since":"2026-12-25T10:00:00Z"}})
}

thread_local! {
    static MESSAGES_DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn working_step(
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
    let summary = |panel: &NativeManagementPanel| {
        let parts = panel.working_summary(&panel.room_busy());
        let parts = parts.into_iter().map(|(text, _)| text);
        parts.collect::<Vec<_>>().join(" · ")
    };
    match step {
        0 => {
            cx.subscribe(page, |_, event: &BotChatEvent, _| {
                if let BotChatEvent::OpenWorker { tab, .. } = event {
                    OPENED.with_borrow_mut(|opened| opened.push(tab.clone()));
                }
            })
            .detach();
            page.update(cx, |panel, cx| {
                let room = json!({"workers":[worker("a", "working"), worker("b", "waiting")]});
                show_room(panel, room, cx);
                check(
                    summary(panel) == "1 Waiting for You · Codex · Job working · Working",
                    "the line does not count who works",
                );
                let busy = panel.room_busy();
                check(
                    busy.len() == 1 && busy[0].title == "Job working",
                    "whoever waits seems to work",
                );
                panel.rooms.working_open = true;
            });
        }
        1 => page.update(cx, |panel, cx| {
            check(
                OPENED.with_borrow(Vec::is_empty),
                "opening the list left the chat",
            );
            let waits = panel.rooms.state.as_ref().unwrap().waiting_workers()[0].clone();
            let place = panel.busy_worker(&waits).place.unwrap();
            check(
                matches!(&place, RoomPlace::Terminal { tab, .. } if tab == "b"),
                "a row leads to another Terminal",
            );
            panel.open_room_place(place, cx);
            // The steps of the line leave the messages alone.
            MESSAGES_DRAWN.set(panel.motion.lists.get());
            let sign = panel.motion.sign(busy_motion::Motion::Spinner);
            gpui::App::notify(cx, sign.entity_id());
        }),
        _ => page.update(cx, |panel, cx| {
            check(
                panel.motion.lists.get() <= MESSAGES_DRAWN.get() + 1,
                "a moving sign draws the messages again",
            );
            check(
                OPENED.with_borrow(|opened| *opened == ["b"]),
                "the Terminal did not open",
            );
            let room = json!({"workers":[worker("a", "working")]});
            take(panel, room, sample_page("running"), cx);
            check(
                summary(panel) == "Codex · Job working · Working",
                "one alone does not say what it does",
            );
            take(panel, json!({"workers":[]}), sample_page("accepted"), cx);
            check(
                panel.room_working(cx).is_none(),
                "the line stays without work",
            );
            let todo =
                json!({"id":"todo-1","order":0,"content":"Review the result","status":"pending"});
            take(
                panel,
                json!({"workers":[],"features":["todos"],"todos":[todo.clone()]}),
                sample_page("accepted"),
                cx,
            );
            check(
                panel.room_working(cx).is_some(),
                "todos alone keep the room row",
            );
            panel.rooms.working_open = true;
            check(
                panel.room_todo_section(cx).is_some(),
                "opening the row includes the todo actions",
            );
            take(
                panel,
                json!({"workers":[worker("a", "working")],"features":["todos"],"todos":[todo]}),
                sample_page("running"),
                cx,
            );
            check(
                panel.room_working(cx).is_some(),
                "working and todos share the room row",
            );
        }),
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_working_hidden_window() {
    run_steps("room-working", 3, view("ready"), transcript(), working_step);
}

/// One entry of each kind.
fn every_kind() -> RoomPage {
    let entry = |sequence: i64, id: &str, more: Value| {
        let mut entry = json!({"sequence":sequence,"id":id,"projectId":"p",
            "createdAt":"2026-12-27T10:00:00Z"});
        for (key, value) in more.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    };
    let worker = |sequence, event: &str, text: &str| {
        let more = json!({"author":"worker","authorId":event,"authorName":"Codex","text":text,
            "event":event,"assignmentId":event});
        entry(sequence, event, more)
    };
    let work = ["running", "reported", "needsInput", "failed"].map(|state| {
        json!({"id":state,"title":"Fix the login","state":state,"projectId":"p","workspaceId":"w",
            "workspaceName":"main","profileName":"Codex","tabId":state,"canBeTold":true})
    });
    RoomPage::read(&json!({"hasMore":false,"assignments":work,"messages":[
        entry(1, "asked", json!({"author":"user","authorName":"You","text":"Please fix the login.",
            "target":{"kind":"bot","id":BOT,"name":"Scout"},"delivery":"answered"})),
        entry(2, "told", json!({"author":"bot","authorId":BOT,"authorName":"Scout",
            "text":"Fix the login and run the tests.","delivery":"delivered",
            "target":{"kind":"assignment","id":"running","name":"Codex"}})),
        worker(3, "running", "Fix the login"),
        worker(4, "reported", "**Fixed.** All 42 tests pass."),
        entry(5, "answered", json!({"author":"bot","authorId":BOT,"authorName":"Scout",
            "text":"The login works again. Codex changed `login.rs`.","replyTo":"asked",
            "quote":{"authorName":"You","text":"Please fix the login."}})),
        worker(6, "needsInput", "May I delete the old session table?"),
        worker(7, "failed", "The Agent could not start."),
        entry(8, "lost", json!({"author":"bot","authorId":BOT,"authorName":"Scout",
            "text":"Keep the old table.","delivery":"failed","problem":"The Agent is not running.",
            "target":{"kind":"assignment","id":"needsInput","name":"Codex"}}))]}))
    .unwrap()
}

fn kinds_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page.update(cx, |panel, cx| match step {
        0 => {
            show_room(panel, json!({"workers":[]}), cx);
            panel.rooms.page = RoomPage::default();
            panel.show_page(every_kind());
            // As a page of the main work area, where all of them fit.
            panel.center = true;
            window.resize(gpui::size(px(860.), px(900.)));
        }
        1 => {
            let folded = |id| panel.is_folded(panel.rooms.page.message(id).unwrap());
            if !folded("told") || !folded("lost") || folded("answered") || folded("asked") {
                failures.push("not exactly what a Bot tells Agents is folded");
            }
            panel.go_to_message("reported".into(), cx);
        }
        2 => {
            if panel.rooms.marked.as_deref() != Some("reported") {
                failures.push("the message that was looked for is not marked");
            }
            panel.go_to_message("told".into(), cx);
            // New messages come in.
            panel.show_page(every_kind());
        }
        _ => {
            if panel.is_folded(panel.rooms.page.message("told").unwrap()) {
                failures.push("the message that was looked for is still folded");
            }
        }
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_kinds_hidden_window() {
    run_steps("room-kinds", 4, view("ready"), transcript(), kinds_step);
}

fn drop_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let folder = std::env::temp_dir().join("alera-room-drop");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("shot.png");
    std::fs::write(&file, b"x").unwrap();
    page.update(cx, |panel, cx| {
        let mut check = |ok: bool, name| {
            if !ok {
                failures.push(name);
            }
        };
        let start = json!({"agents":[{"id":"codex","name":"Codex"}],"workspaces":[
            {"id":"w","name":"main","projectId":"p"},{"id":"v","name":"site","projectId":"q"}]});
        let generation = panel.drag_generation;
        let agent = |tab: &str| SidebarRoomDrag {
            project: "p".into(),
            agent: Some(("w".into(), tab.into())),
            generation,
        };
        let text = |panel: &NativeManagementPanel, cx: &gpui::App| {
            panel.room_draft().unwrap().read(cx).query().to_owned()
        };
        match step {
            0 => {
                let room = json!({"workers":[worker("a", "working")],"start":start});
                show_room(panel, room, cx);
                let project = SidebarRoomDrag {
                    project: "q".into(),
                    agent: None,
                    generation: panel.drag_generation,
                };
                let old = SidebarRoomDrag {
                    generation: panel.drag_generation + 1,
                    ..project.clone()
                };
                panel.drop_from_sidebar(&old, cx);
                check(panel.rooms.about.is_none(), "an old drag was taken");
                panel.drop_from_sidebar(&project, cx);
                check(
                    panel.rooms.about.as_deref() == Some("q"),
                    "the project is not chosen",
                );
                panel.drop_from_sidebar(&agent("a"), cx);
                let target = panel.rooms.target.clone();
                check(
                    target.is_some_and(|target| target.id == "a") && panel.rooms.about.is_none(),
                    "the Agent does not get the message",
                );
                panel.clear_recipient();
                panel.drop_from_sidebar(&agent("unknown"), cx);
                check(
                    panel.rooms.target.is_none() && panel.rooms.about.as_deref() == Some("p"),
                    "an Agent without messages does not lead to its project",
                );
                panel.rooms.starts = true;
                panel.drop_worktree("q", "v");
                check(
                    panel.rooms.start_in.as_deref() == Some("v"),
                    "the new Agent does not start there",
                );
                panel.clear_recipient();
                panel.drop_worktree("q", "v");
                check(
                    panel.rooms.about.as_deref() == Some("q") && panel.rooms.start_in.is_none(),
                    "a worktree does not choose its project",
                );
                // This Host takes no files, so they are only named.
                panel.drop_paths(std::slice::from_ref(&file), window, cx);
                check(
                    text(panel, cx).contains("shot.png") && panel.rooms.files.is_empty(),
                    "a file is not named for an older Host",
                );
                check(panel.room_attach_button(cx).is_none(), "files are offered");
                let draft = panel.room_draft().unwrap().clone();
                draft.update(cx, |input, cx| input.set_query("", cx));
            }
            1 => {
                let room = json!({"workers":[],"features":["attachments"]});
                take(panel, room, sample_page("running"), cx);
                panel.drop_paths(&[file.clone(), folder.clone()], window, cx);
                check(
                    panel.rooms.files.ready.len() == 1,
                    "the file is not attached",
                );
                check(
                    text(panel, cx).contains("alera-room-drop"),
                    "the folder is not named",
                );
            }
            // The picture of this step shows the file above the text.
            2 => {
                panel.send_room_message(cx);
                let sent = panel.rooms.page.messages.last().unwrap();
                check(
                    sent.attachments.len() == 1 && panel.rooms.files.is_empty(),
                    "the file does not go with the message",
                );
            }
            _ => {}
        }
        cx.notify();
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_drop_hidden_window() {
    run_steps("room-drop", 4, view("ready"), transcript(), drop_step);
}

fn command_step(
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
    let offered = |panel: &NativeManagementPanel, cx: &gpui::App| {
        let found = panel.room_completion(cx);
        let items = found.map(|(_, items, _)| items).unwrap_or_default();
        items
            .into_iter()
            .map(|offer| offer.target.name)
            .collect::<Vec<_>>()
    };
    if step == 1 {
        let draft = page.read(cx).room_draft().unwrap().clone();
        window.focus(&draft.read(cx).focus_handle(cx), cx);
    }
    if step == 2 {
        for key in ["/", "r", "e"] {
            window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
        }
    }
    page.update(cx, |panel, cx| match step {
        0 => {
            let lead = json!({"id":BOT,"name":"Scout","chatId":"room-chat"});
            let room = json!({"workers":[worker("a", "working")],"lead":lead,
                "features":["commands"]});
            show_room(panel, room, cx);
        }
        3 => {
            check(
                panel.rooms.commands.0.as_deref() == Some(BOT),
                "the commands of the lead are not asked for",
            );
            let answer = json!({"commands":[
                {"name":"compact","description":"Shorten the conversation","hint":""},
                {"name":"review","description":"Look at a change","hint":"branch"}]});
            panel.take_room_commands("other", &answer, cx);
            check(
                offered(panel, cx).is_empty(),
                "commands of another Bot show",
            );
            panel.take_room_commands(BOT, &answer, cx);
            check(
                offered(panel, cx) == ["/review branch"],
                "the command is not offered",
            );
        }
        // The picture of this step shows the list.
        4 => {
            panel.rooms.target = Some(RoomTarget {
                bot: false,
                id: "a".into(),
                name: "Codex".into(),
            });
            check(
                offered(panel, cx).is_empty(),
                "a worker is offered commands of the lead",
            );
            panel.clear_recipient();
            panel.accept_room_completion(None, window, cx);
        }
        5 => {
            let text = panel.room_draft().unwrap().read(cx).query().to_owned();
            check(text == "/review ", "the command is not written");
            check(offered(panel, cx).is_empty(), "the list stays open");
        }
        _ => {}
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_commands_hidden_window() {
    run_steps(
        "room-commands",
        6,
        view("ready"),
        transcript(),
        command_step,
    );
}

fn board_step(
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
    page.update(cx, |panel, cx| match step {
        0 => {
            let mut one = worker("a", "working");
            one["canClose"] = json!(true);
            let lead = json!({"id":BOT,"name":"Scout","phase":"running"});
            let old = json!({"workers":[one],"lead":lead});
            show_room(panel, old.clone(), cx);
            panel.rooms.working_open = true;
            let buttons = |panel: &mut NativeManagementPanel, cx: &mut Context<_>| {
                let busy = panel.room_busy();
                let of = busy
                    .iter()
                    .map(|one| panel.work_buttons("t", one, cx).len());
                of.collect::<Vec<_>>()
            };
            // An older Host only leads to the Terminal.
            check(buttons(panel, cx) == [0, 1], "an older Host offers more");
            check(panel.stoppable_lead(cx).is_none(), "an older Host stops");
            let mut new = old;
            new["features"] = json!(["close", "reopen", "board", "stopAnswer"]);
            take(panel, new, sample_page("running"), cx);
            check(buttons(panel, cx) == [1, 2], "Stop or Close is missing");
            check(
                panel.stoppable_lead(cx).as_deref() == Some(BOT),
                "the empty composer does not stop the lead",
            );
        }
        // The picture of this step shows the buttons and the question.
        1 => {
            panel.rooms.closing = Some(rooms_work::RoomClosing {
                id: "a".into(),
                name: "Codex".into(),
                working: true,
                changes: 3,
            });
        }
        2 => {
            panel.rooms.closing = None;
            // The picture of this step shows what a closed one left behind.
            panel.rooms.left_behind = Some(("Codex".into(), Some(3)));
            panel.show_room_panel(rooms_board::RoomPanel::Board, cx);
            let card = |id: &str, state: &str, more: Value| {
                let mut card = worker(id, "");
                card["state"] = json!(state);
                card["activity"] = Value::Null;
                card["updatedAt"] = json!("2026-12-27T10:00:00Z");
                for (key, value) in more.as_object().unwrap() {
                    card[key] = value.clone();
                }
                card
            };
            let board = json!({"assignments":[
                card("1", "preparing", json!({"title":"Write the tests"})),
                card("2", "running", json!({"title":"Fix the login","canClose":true,
                    "activity":{"state":"working","since":"2026-12-27T10:00:00Z"}})),
                card("3", "reported", json!({"title":"Update the readme",
                    "report":"All links work again."})),
                card("4", "stopped", json!({"title":"Old work","canReopen":true})),
                card("5", "failed", json!({"title":"Look at the log",
                    "lastError":"The Agent did not start."}))]});
            let items = management_bot_work::read_board(&board).unwrap();
            check(
                panel.take_board(Ok(items.clone())),
                "the board is not taken",
            );
            check(
                !panel.take_board(Ok(items)),
                "the same board is drawn again",
            );
            let old = RoomBusy::worker(&panel.rooms.board.items.as_ref().unwrap()[3]);
            check(
                old.place.is_none() && panel.work_buttons("t", &old, cx).len() == 1,
                "a closed Agent cannot be opened again",
            );
        }
        // The picture of step 3 shows the columns or the sections.
        3 => {
            let lost = Err(std::io::ErrorKind::TimedOut.into());
            check(panel.take_board(lost), "a failure is not noticed");
            check(
                panel.rooms.board.items.is_some(),
                "a failure empties the board",
            );
            panel.rooms.state.as_mut().unwrap().features.clear();
            check(
                panel.room_panel() == rooms_board::RoomPanel::Messages,
                "the board stays without its Host",
            );
        }
        _ => {}
    });
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_board_hidden_window() {
    run_steps("room-board", 4, view("ready"), transcript(), board_step);
}

fn changes_step(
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
    let id = || turn_changes::change_id("m4", "lib/login.rs");
    page.update(cx, |panel, cx| match step {
        0 => {
            let mut page = sample_page("reported");
            check(
                panel.room_changes(&page.messages[3], cx).is_none(),
                "a report without changes has a card",
            );
            let change = |path: &str, added, removed| management_center::ManagementFileChange {
                path: path.into(),
                added,
                removed,
            };
            page.messages[3].changes = Some(RoomChanges {
                files: vec![change("lib/login.rs", 2, 1), change("test/login.rs", 9, 0)],
                more: 3,
                shared: true,
            });
            show_room(panel, json!({"workers":[],"features":["changes"]}), cx);
            take(panel, json!({"workers":[],"features":["changes"]}), page, cx);
        }
        1 => panel.toggle_room_change("m4", "lib/login.rs", cx),
        2 => {
            let answer = json!({"diff":"--- a\n+++ b\n@@ -1,2 +1,3 @@\n use std;\n-old();\n+new();\n+check();",
                "truncated":true});
            let change = panel.rooms.page.messages[3].changes.as_ref().unwrap().files[0].clone();
            let detail = tool_details::ToolDetail::from_diff(change, &answer);
            panel.take_room_diff("m4", id(), Ok(detail));
        }
        // The picture of step 3 shows the difference.
        3 => {
            panel.toggle_room_change("m4", "lib/login.rs", cx);
            check(panel.rooms.error.is_none(), "an error shows");
        }
        _ => {}
    });
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_changes_hidden_window() {
    run_steps("room-changes", 5, view("ready"), transcript(), changes_step);
}

fn search_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    use rooms_board::RoomPanel;
    let mut failures = Vec::new();
    let mut check = |ok: bool, name: &'static str| {
        if !ok {
            failures.push(name);
        }
    };
    if step == 1 || step == 2 {
        if step == 2 {
            for key in ["l", "o", "g"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
            }
        }
        window.dispatch_keystroke(gpui::Keystroke::parse("ctrl-f").unwrap(), cx);
    }
    if step == 9 {
        // Escape synchronously re-enters the panel, so dispatch outside its update borrow.
        window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
    }
    page.update(cx, |panel, cx| match step {
        0 => {
            let pin = |id: &str, text: &str| {
                json!({"sequence":1,"id":id,"author":"bot","authorName":"Scout","text":text,
                    "createdAt":"2026-12-25T10:00:00Z"})
            };
            let mut one = worker("a", "working");
            one["agentType"] = json!("codex");
            let room = json!({"workers":[one],"showsRelations":true,"features":["search","pins"],
                "pins":[pin("m2", "Release on Friday"),pin("m9", "Ask before the release")]});
            show_room(panel, room, cx);
            panel.rooms.focus = true;
            panel.focus_room(window, cx);
            let message = |panel: &NativeManagementPanel, at: usize| {
                panel.pinned(&panel.rooms.page.messages[at])
            };
            check(message(panel, 1) == Some(true), "a pin is not known");
            check(
                message(panel, 0) == Some(false),
                "a message is pinned by itself",
            );
            check(panel.room_pins(cx).is_some(), "the pins are not shown");
            panel.rooms.pins_open = true;
        }
        // The picture of this step shows the pins.
        1 => {
            panel.rooms.pins_open = false;
            let names = panel.search_authors().into_iter().map(|(name, _)| name);
            check(
                names.collect::<Vec<_>>() == ["Anyone", "You", "Scout", "All Workers", "Codex"],
                "someone is missing in the filter",
            );
        }
        2 => {}
        3 => {
            check(
                panel.rooms.search.query.text == "log",
                "the words are not taken",
            );
            let selected = panel
                .room_search_input()
                .and_then(|text| text.read(cx).smoke_single_state())
                .map(|input| input.read(cx).selected_range());
            check(
                selected == Some(0..3),
                "the room search query is not selected",
            );
            panel.take_found(Some(sample_page("running")), false);
            panel.rooms.search.more = true;
            check(
                panel.rooms.search.found.as_ref().map(Vec::len) == Some(4),
                "the messages are not found",
            );
            panel.rooms.search.query.time = SearchTime::Dates;
        }
        // The picture of this step shows the results.
        4 => {
            panel.take_found(None, true);
            check(
                panel.rooms.search.found.is_some(),
                "a failure drops what was found",
            );
            // The last message, so that others come in right below it.
            let last = panel.rooms.page.messages.last().unwrap().clone();
            panel.open_message(&last, cx);
            check(
                panel.room_panel() == RoomPanel::Messages,
                "the message stays covered",
            );
            check(
                panel.rooms.relations.is_none(),
                "a result opens what belongs to it",
            );
            check(
                panel.rooms.marked.as_ref() == Some(&last.id),
                "the message is not marked",
            );
            check(!panel.rooms.rows.is_following_tail(), "the end is followed");
        }
        5 => {
            let last = panel.rooms.stays.borrow().clone();
            let last = last.expect("nothing keeps the message in view");
            let mut page = panel.rooms.page.clone();
            let mut newer = page.message(&last).unwrap().clone();
            newer.text = "A new line\n\n".repeat(60);
            newer.id = "newer".into();
            newer.sequence += 1;
            page.messages.push(newer);
            panel.show_page(page);
        }
        6 => {
            let rows = &panel.rooms.rows;
            let last = panel.rooms.stays.borrow().clone().unwrap_or_default();
            let at = panel
                .rooms
                .page
                .messages
                .iter()
                .position(|message| message.id == last);
            let there = at.and_then(|at| rows.bounds_for_item(at));
            check(
                there.is_some_and(|row| {
                    row.top() >= rows.viewport_bounds().top()
                        && row.top() < rows.viewport_bounds().bottom()
                }),
                "new messages push the message away",
            );
            panel.open_room_search(window, cx);
            check(
                panel.rooms.search.found.is_some() && panel.rooms.search.query.text == "log",
                "the search starts anew",
            );
            // It is hidden by the project that is shown, and older than what is loaded.
            let mut far = panel.rooms.page.messages[0].clone();
            far.id = "far".into();
            far.sequence = -1;
            far.project_id = "q".into();
            panel.open_room(Some("p".into()), cx);
            panel.open_message(&far, cx);
            check(
                panel.shows_all_projects(),
                "the project still hides the message",
            );
            panel.rooms.loaded = true;
            panel.seek_message(cx);
            check(
                panel.seek_note(cx).is_none(),
                "a missing message is looked for forever",
            );
            check(
                panel.rooms.error.is_some(),
                "nothing says that it is missing",
            );
            // A link in an answer, to a message that is shown and to another.
            let shown = panel
                .rooms
                .page
                .messages
                .first()
                .map(|message| message.id.clone());
            if let Some(id) = shown {
                panel.open_message_link(&id, cx);
                check(
                    panel.rooms.marked.as_ref() == Some(&id),
                    "a link leads nowhere",
                );
            }
            panel.open_message_link("elsewhere", cx);
            check(
                panel.seek_note(cx).is_some(),
                "a link to an old message does nothing",
            );
        }
        7 => {
            let old = panel.rooms.page.messages.first().unwrap().clone();
            panel.open_room_search(window, cx);
            panel.open_room_search_result(&old, window, cx);
            check(
                panel.room_panel() == rooms_board::RoomPanel::Messages,
                "a search result stays covered",
            );
        }
        8 => {
            let focused = panel
                .room_draft()
                .is_some_and(|draft| draft.read(cx).focus_handle(cx).is_focused(window));
            check(focused, "a search result does not return focus to the composer");
            panel.open_room_search(window, cx);
        }
        9 => {}
        10 => {
            let focused = panel
                .room_draft()
                .is_some_and(|draft| draft.read(cx).focus_handle(cx).is_focused(window));
            check(focused, "Escape does not return focus to the composer");
        }
        _ => {}
    });
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_search_hidden_window() {
    run_steps("room-search", 11, view("ready"), transcript(), search_step);
}

fn projects_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    use rooms_projects::ProjectList;
    let mut failures = Vec::new();
    let mut check = |ok: bool, name: &'static str| {
        if !ok {
            failures.push(name);
        }
    };
    let press = |window: &mut Window, keys: &[&'static str], cx: &mut gpui::App| {
        for key in keys {
            window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
        }
    };
    let shown = |cx: &gpui::App| page.read(cx).rooms.open.clone().unwrap_or_default();
    let listed = |cx: &gpui::App| page.read(cx).rooms.projects.open;
    match step {
        0 => page.update(cx, |panel, cx| {
            show_room(panel, json!({"workers":[],"features":["search"]}), cx);
            panel.open_projects(ProjectList::Room, true, window, cx);
        }),
        // Typing reaches the field without a click.
        1 => press(window, &["s", "i"], cx),
        2 => {
            let query = |cx: &gpui::App| {
                let input = page.read(cx).rooms.projects.input.clone();
                input.map(|input| input.read(cx).query().to_owned())
            };
            check(
                query(cx).as_deref() == Some("si"),
                "the field is not ready for typing",
            );
            press(window, &["enter"], cx);
            check(shown(cx) == "q", "Enter does not take what was found");
            check(listed(cx).is_none(), "the list stays open");
        }
        3 => page.update(cx, |panel, cx| {
            panel.open_projects(ProjectList::Room, true, window, cx);
        }),
        // From the chosen one, the second project, up to the first.
        4 => {
            press(window, &["up", "enter"], cx);
            check(shown(cx) == "p", "the arrow keys do not move");
            page.update(cx, |panel, cx| panel.open_room_search(window, cx));
        }
        5 => page.update(cx, |panel, cx| {
            panel.open_projects(ProjectList::Search, true, window, cx);
        }),
        6 => {
            press(window, &["escape"], cx);
            check(listed(cx).is_none(), "Escape leaves the list open");
            let panel = page.read(cx);
            check(
                panel.room_panel() == rooms_board::RoomPanel::Search,
                "Escape closes more than the list",
            );
        }
        _ => {}
    }
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_projects_hidden_window() {
    run_steps(
        "room-projects",
        7,
        view("ready"),
        transcript(),
        projects_step,
    );
}

fn approval_step(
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
    let room = |asks: &str| {
        let approval = json!({"id":asks,"title":"Run the tests","detail":"cargo test --workspace",
            "managementSessionId":"chat","generation":"g","turnId":"t","permission":{
                "params":{"options":[{"optionId":"once","name":"Allow","kind":"allow_once"},
                    {"optionId":"no","name":"Deny","kind":"reject_once"}]},
                "review":{"reason":"ready","selectableOptionIds":["once","no"]}}});
        let approval = if !asks.is_empty() {
            approval
        } else {
            Value::Null
        };
        json!({"workers":[],"lead":{"id":BOT,"name":"Scout","phase":"running","approval":approval}})
    };
    page.update(cx, |panel, cx| match step {
        0 => {
            show_room(panel, room("key"), cx);
            let ask = panel.room_ask().expect("the request is missing");
            check(panel.room_busy().is_empty(), "the lead seems to work");
            check(panel.waiting_count() == 1, "nobody seems to wait");
            panel.answer_ask(&ask.key, 1, cx);
            check(!panel.rooms.busy, "a click right away allows");
        }
        // The picture of this step shows the request.
        1 => {
            check(panel.ask_settled(), "it can never be allowed");
            // Another look with the same request does not start the wait again.
            take(panel, room("key"), sample_page("running"), cx);
            check(panel.ask_settled(), "every look starts the wait again");
            take(panel, room("next"), sample_page("running"), cx);
            check(
                !panel.ask_settled(),
                "the next one can be allowed right away",
            );
        }
        2 => {
            let key = panel.room_ask().expect("the next one does not follow").key;
            panel.answer_ask("gone", 1, cx);
            check(!panel.rooms.busy, "a request that is gone was answered");
            panel.answer_ask(&key, 1, cx);
            check(panel.rooms.busy, "the answer is not sent");
        }
        _ => {}
    });
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_approval_hidden_window() {
    run_steps(
        "room-approval",
        4,
        view("ready"),
        transcript(),
        approval_step,
    );
}

/// What drawing costs, for the notes of a change. It checks nothing.
fn cost_step(
    _: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    const DRAWS: u32 = 300;
    page.update(cx, |panel, cx| {
        let room = json!({"workers":[worker("a", "working")]});
        show_room(panel, room, cx);
    });
    window.draw(cx).clear(cx);
    let (sign, messages) = {
        let motion = &page.read(cx).motion;
        let sign = motion.sign(busy_motion::Motion::Spinner);
        (sign.entity_id(), motion.messages.entity_id())
    };
    for (name, views) in [
        ("one step of the line", vec![sign]),
        ("one step beside a message", vec![sign, messages]),
        ("everything", vec![page.entity_id(), messages]),
    ] {
        let (lists, start) = (page.read(cx).motion.lists.get(), Instant::now());
        for _ in 0..DRAWS {
            views.iter().for_each(|view| cx.notify(*view));
            window.draw(cx).clear(cx);
        }
        let time = start.elapsed() / DRAWS;
        let lists = page.read(cx).motion.lists.get() - lists;
        println!("COST {name}: {time:?} a frame, messages drawn {lists} times in {DRAWS}");
    }
    // While nobody works, a look that finds nothing new only reads.
    let messages = (1..=50).map(|n| {
        json!({"sequence":n,"id":format!("m{n}"),"projectId":"p","author":"bot","authorId":BOT,
            "authorName":"Scout","text":"The **login** works again. ".repeat(20)})
    });
    let answer = json!({"hasMore":false,"assignments":[],"messages":messages.collect::<Vec<_>>()});
    let answer = answer.to_string();
    page.update(cx, |panel, cx| {
        let start = Instant::now();
        for _ in 0..DRAWS {
            let answer = serde_json::from_str::<Value>(&answer).unwrap();
            take(
                panel,
                json!({"workers":[]}),
                RoomPage::read(&answer).unwrap(),
                cx,
            );
        }
        println!("COST a look at 50 messages: {:?}", start.elapsed() / DRAWS);
    });
    Vec::new()
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_motion_cost_hidden_window() {
    run_steps("room-cost", 1, view("ready"), transcript(), cost_step);
}
