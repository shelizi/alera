//! Hidden-window test of the group chat in the dock.
use super::{chat_smoke::*, rooms::RoomLook, rooms_lead_smoke::*, *};
use alera_gpui_desktop::{
    management_bots::BotProfile,
    management_rooms::{read_rooms, RoomPage, RoomState, RoomTarget},
};

const BOT: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

fn work(state: &str) -> Value {
    json!({"id":"a","title":"Fix the login","state":state,"projectId":"p","workspaceId":"w",
        "workspaceName":"main","profileName":"Codex","tabId":"t","canBeTold":true})
}

pub(super) fn sample_page(state: &str) -> RoomPage {
    let entry = |n: i64, more: Value| {
        let mut entry = json!({"sequence":n,"id":format!("m{n}"),"projectId":"p",
            "createdAt":"2026-12-25T10:00:00Z"});
        for (key, value) in more.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    };
    let worker = |n, event: &str, text: &str| {
        entry(
            n,
            json!({"author":"worker","authorId":"a","authorName":"Codex","text":text,
            "event":event,"assignmentId":"a"}),
        )
    };
    RoomPage::read(&json!({"hasMore":false,"chats":[],
        "assignments":[work(state)],
        "messages":[
            entry(1, json!({"author":"user","authorName":"You","text":"Please fix the login.",
                "target":{"kind":"bot","id":BOT,"name":"Scout"},"delivery":"answered"})),
            entry(2, json!({"author":"bot","authorId":BOT,"authorName":"Scout",
                "text":"Codex works on it.\n\n- `login.rs`","replyTo":"m1",
                "quote":{"authorName":"You","text":"Please fix the login."}})),
            worker(3, "running", "Fix the login"),
            worker(4, "reported", "**Fixed.** Tests pass.")]}))
    .unwrap()
}

pub(super) fn question_page(answers: Value) -> RoomPage {
    let item = |multiple: bool| {
        json!({"question":"Which database fits this project, and why does it?","multiple":multiple,
            "options":[{"label":"SQLite","description":"One file"},{"label":"Postgres"}]})
    };
    RoomPage::read(&json!({"hasMore":false,"assignments":[],"messages":[{"sequence":9,
        "id":"ask","projectId":"","author":"bot","authorId":BOT,"authorName":"Scout",
        "text":"Which database?","question":{"items":[item(false),item(true)],
        "open":answers.is_null(),"answers":answers}}]}))
    .unwrap()
}

/// What the Host says about the lead now.
fn state(lead: Value) -> Option<RoomState> {
    RoomState::read(&json!({"room":{"workers":[],"unread":4,"lead":lead}}))
}

/// An answer to the regular look, without a page.
pub(super) fn poll(
    panel: &mut NativeManagementPanel,
    lead: Value,
    cx: &mut Context<NativeManagementPanel>,
) {
    let look = RoomLook {
        rooms: panel.rooms.list.clone(),
        state: state(lead),
        page: None,
        board: None,
        ended: Vec::new(),
    };
    panel.take_rooms(Ok(look), cx);
}

pub(super) fn lead(name: &str) -> Value {
    json!({"id":BOT,"name":name,"instructions":"Plan first.","provider":"claude",
        "asksFirst":true,"archived":false,"chatId":CHAT,"models":{"claude":"opus"},
        "choosesModel":true,"modelName":"A Model With a Long Name","effortName":"High",
        "usage":{"used":90_000,"size":200_000}})
}

fn check_step(
    step: usize,
    page_view: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let mut check = |ok: bool, name: &'static str| {
        if !ok {
            failures.push(name);
        }
    };
    let draft = page_view.read(cx).room_draft().cloned();
    match step {
        0 => page_view.update(cx, |panel, cx| {
            panel.center = false;
            panel.expanded = true;
            panel.bots.profiles = vec![BotProfile {
                id: BOT.into(),
                name: "Scout".into(),
                ..Default::default()
            }];
            panel.rooms.list = read_rooms(&json!({"rooms":[
                {"projectId":"q","name":"Site","unread":3},
                {"projectId":"p","name":"App","lastMessage":{"sequence":4}}]}))
            .unwrap();
            check(
                panel.rooms.list[0].name == "App",
                "the busiest is not first",
            );
            panel.rooms.state = RoomState::read(&json!({"room":{"leadBotId":BOT,"unread":4,
                "workers":[work("reported")],
                "start":{"agents":[{"id":"c","name":"Claude"}],"workspaces":[
                    {"id":"w","name":"main","projectId":"p","busy":true},
                    {"id":"x","name":"fix","projectId":"p","busy":false},
                    {"id":"y","name":"docs","projectId":"q","busy":false}]}}}));
            check(panel.room_unread() == 4, "the unread count is wrong");
            panel.open_room(Some(String::new()), cx);
            panel.rooms.loaded = true;
            panel.show_page(sample_page("reported"));
            check(panel.rooms.rows.item_count() == 4, "entries are missing");
            let links = panel.rooms.page.messages.iter();
            let links: Vec<_> = links.map(|message| panel.worker_link(message)).collect();
            let tab = Some(("w".to_owned(), "t".to_owned()));
            check(
                links == [None, None, tab.clone(), tab],
                "a worker does not lead to its Terminal",
            );
            cx.notify();
        }),
        1 => window.focus(&draft.unwrap().read(cx).focus_handle(cx), cx),
        2 => {
            for key in ["g", "o", "space", "@", "s", "c"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
            }
        }
        3 => {
            check(
                draft.as_ref().unwrap().read(cx).query() == "go @sc",
                "the text was not written",
            );
            check(
                page_view.read(cx).room_completion(cx).is_some(),
                "nobody is offered",
            );
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
            let panel = page_view.read(cx);
            check(
                panel.rooms.target.as_ref().is_some_and(|to| to.id == BOT),
                "the Bot was not chosen",
            );
            check(!panel.rooms.busy, "choosing sent the message");
        }
        4 => {
            check(
                draft.unwrap().read(cx).query().trim() == "go",
                "the mention stayed in the text",
            );
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
            let sent = |cx: &gpui::App| {
                let messages = page_view.read(cx).rooms.page.messages.iter();
                let sent = messages.filter(|message| !message.confirmed());
                sent.map(|message| (message.text.clone(), message.delivery_label()))
                    .collect::<Vec<_>>()
            };
            let on_its_way = |text: &str| (text.to_owned(), Some("Sending…"));
            check(sent(cx) == [on_its_way("go")], "the message does not show at once");
            // The next one does not wait for the first.
            page_view.update(cx, |panel, cx| {
                let draft = panel.room_draft().cloned().unwrap();
                check(draft.read(cx).query().is_empty(), "the text stayed");
                draft.update(cx, |input, cx| input.set_query("on", cx));
                panel.send_room_message(cx);
            });
            check(
                sent(cx) == [on_its_way("go"), on_its_way("on")],
                "a second message had to wait",
            );
        }
        5 => page_view.update(cx, |panel, cx| {
            // This Host does not exist, so the text has to stay.
            let unsent: Vec<_> = panel.rooms.page.messages.iter().rev().take(2).cloned().collect();
            check(
                unsent.iter().all(|message| {
                    message.delivery_label() == Some("Not Sent") && message.problem.is_some()
                }),
                "the failure is not shown",
            );
            check(
                unsent[1].text == "go" && unsent[1].target.as_ref().is_some_and(|to| to.id == BOT),
                "the text or the recipient was lost",
            );
            check(panel.rooms.target.is_none(), "the recipient stayed chosen");
            panel.retry_outgoing(&unsent[1].id, cx);
            let again = panel.rooms.page.message(&unsent[1].id);
            check(
                again.is_some_and(|message| message.delivery_label() == Some("Sending…")),
                "it is not sent again",
            );
            for message in &unsent {
                panel.discard_outgoing(&message.id, cx);
            }
            check(panel.rooms.rows.item_count() == 4, "a dropped message stayed");
            panel.show_page(sample_page("accepted"));
            panel.expanded = false;
            panel.rooms.error = None;
            draft
                .unwrap()
                .update(cx, |input, cx| input.set_query("", cx));
            cx.notify();
        }),
        6 => {
            for key in ["g", "o", "space", "@", "c", "l", "a"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
            }
        }
        7 => {
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
            let panel = page_view.read(cx);
            check(panel.rooms.starts, "the new Agent was not chosen");
            check(panel.needs_worktree(), "a worktree was picked silently");
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
            check(
                !page_view.read(cx).rooms.busy,
                "an Agent started without a worktree",
            );
        }
        8 => page_view.update(cx, |panel, cx| {
            panel.rooms.start_in = Some("w".into());
            check(panel.needs_worktree(), "a busy worktree was taken");
            panel.rooms.start_in = Some("y".into());
            check(
                panel.project_of_message("p") == "q",
                "the Agent starts in the wrong project",
            );
            panel.send_room_message(cx);
            check(!panel.rooms.starts, "the Agent was not asked to start");
        }),
        9 => page_view.update(cx, |panel, cx| {
            let failed = panel.rooms.page.messages.last().cloned().unwrap();
            check(
                !failed.confirmed() && failed.problem.is_some() && failed.project_id == "q",
                "the failed start is not shown",
            );
            panel.discard_outgoing(&failed.id, cx);
            panel.rooms.starts = true;
            // A filter only changes what is shown.
            draft
                .as_ref()
                .unwrap()
                .update(cx, |input, cx| input.set_query("half", cx));
            panel.open_room(Some("q".into()), cx);
            check(panel.rooms.starts, "the filter dropped the recipient");
            check(
                panel.room_draft().unwrap().read(cx).query() == "half",
                "the filter dropped the text",
            );
            panel.open_room(Some(String::new()), cx);
            panel.rooms.loaded = true;
            panel.show_page(sample_page("accepted"));
            panel.clear_recipient();
            draft
                .unwrap()
                .update(cx, |input, cx| input.set_query("", cx));
            cx.notify();
        }),
        10 => {
            for key in ["g", "o", "space", "#", "s", "i"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
            }
        }
        11 => {
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
            page_view.update(cx, |panel, cx| {
                check(!panel.rooms.busy, "choosing a project sent the message");
                check(
                    draft.unwrap().read(cx).query().trim() == "go",
                    "the project stayed in the text",
                );
                check(
                    panel.project_of_message("p") == "q",
                    "the project was not chosen",
                );
                // Everyone but a worker takes the chosen project.
                panel.rooms.target = Some(RoomTarget {
                    bot: false,
                    id: "a".into(),
                    name: "Codex".into(),
                });
                check(
                    panel.project_of_message("") == "p",
                    "a worker left its project",
                );
                panel.clear_recipient();
                cx.notify();
            });
        }
        12 => page_view.update(cx, |panel, cx| {
            check(panel.in_room(), "the room closed by itself");
            // The same room as a page of the main work area.
            panel.center = true;
            panel.rooms.focus = true;
            panel.rooms.error = None;
            cx.notify();
        }),
        13 => page_view.update(cx, |panel, cx| {
            let focus = panel.room_draft().unwrap().read(cx).focus_handle(cx);
            check(
                focus.is_focused(window),
                "the page is not ready to write in",
            );
            check(panel.room_lead() == Some("Scout"), "an older lead is gone");
            panel.toggle_lead_form(cx);
            check(
                panel.rooms.lead_form.is_none(),
                "an older Host offers settings",
            );
            panel.rooms.state = state(Value::Null);
            check(
                panel.room_lead().is_none(),
                "nobody leads, but one is named",
            );
            check(!panel.lead_answers(), "a message goes to a missing lead");
            panel.toggle_lead_form(cx);
            check(
                panel.rooms.lead_form.is_none(),
                "a missing lead offers settings",
            );
            panel.rooms.state = state(lead("Boss"));
            check(panel.room_lead() == Some("Boss"), "the lead is not named");
            let mut known = lead("Boss");
            known["suggestion"] = json!("Run the tests");
            panel.rooms.state = state(known);
            let draft = draft.as_ref().unwrap();
            draft.update(cx, |input, cx| input.set_query("", cx));
            cx.notify();
        }),
        14 => {
            let text = |cx: &gpui::App| draft.as_ref().unwrap().read(cx).query().to_owned();
            for key in ["tab", "right"] {
                check(text(cx).is_empty(), "a suggestion was written by itself");
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                check(text(cx) == "Run the tests", "the suggestion was not taken");
                check(!page_view.read(cx).rooms.busy, "the suggestion was sent");
                let draft = draft.as_ref().unwrap();
                draft.update(cx, |input, cx| input.set_query("", cx));
            }
            page_view.update(cx, |panel, cx| {
                let draft = draft.clone().unwrap();
                draft.update(cx, |input, cx| input.set_query("x", cx));
                check(
                    panel.room_suggestion(cx).is_none(),
                    "the suggestion stayed beside the text",
                );
                draft.update(cx, |input, cx| input.set_query("", cx));
                check(panel.room_suggestion(cx).is_some(), "it did not come back");
                panel.rooms.old_suggestion = Some("Run the tests".into());
                check(panel.room_suggestion(cx).is_none(), "an old one is shown");
                panel.toggle_lead_form(cx);
            });
        }
        15 => {
            let form = page_view.read(cx).rooms.lead_form.as_ref();
            let text = form.unwrap().instructions.clone();
            window.focus(&text.read(cx).focus_handle(cx), cx);
        }
        16 => {
            for key in ["end", "x"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
            }
        }
        17 => {
            page_view.update(cx, |panel, cx| {
                let text = panel.rooms.lead_form.as_ref().unwrap().instructions.clone();
                check(
                    text.read(cx).query() == "Plan first.x",
                    "the instructions were not written",
                );
                poll(panel, lead("Chief"), cx);
                panel.open_room(Some("q".into()), cx);
                panel.open_room(Some(String::new()), cx);
                check(panel.room_lead() == Some("Chief"), "the poll was not used");
                let form = panel.rooms.lead_form.as_ref();
                check(
                    form.is_some_and(|form| form.instructions == text && form.asks_first),
                    "a poll or a filter replaced the form",
                );
                check(
                    text.read(cx).query() == "Plan first.x",
                    "a poll replaced the text",
                );
                let request = panel.lead_request(cx).unwrap();
                check(
                    request["name"] == "Chief" && request["provider"] == "claude",
                    "the instructions changed more than themselves",
                );
                panel.save_lead(cx);
                check(panel.rooms.busy, "the lead was not saved");
            });
        }
        18 => page_view.update(cx, |panel, cx| {
            // This Host does not exist either.
            check(
                panel
                    .rooms
                    .error
                    .is_some_and(|error| error.starts_with("The lead could not")),
                "the refused change is not shown",
            );
            let form = panel.rooms.lead_form.as_ref();
            check(
                form.is_some_and(|form| form.instructions.read(cx).query() == "Plan first.x"),
                "the refused change lost the text",
            );
            panel.toggle_lead_form(cx);
            check(
                panel.rooms.lead_form.is_none() && panel.rooms.error.is_none(),
                "the settings did not close",
            );
            panel.toggle_lead_form(cx);
            panel.open_room(None, cx);
            panel.open_room(Some(String::new()), cx);
            check(panel.rooms.lead_form.is_none(), "an old form came back");
            panel.rooms.loaded = true;
            panel.show_page(sample_page("accepted"));
            check(panel.lead_answers(), "the lead gets no message");
            panel.rooms.target = Some(RoomTarget {
                bot: true,
                id: "another-bot".into(),
                name: "Scout".into(),
            });
            check(!panel.lead_answers(), "the lead gets the message of a Bot");
            panel.clear_recipient();
            let draft = draft.unwrap();
            draft.update(cx, |input, cx| input.set_query("", cx));
            let mine = panel.rooms.page.messages.iter().rev();
            let mine = mine.filter(|message| message.mine()).map(|m| m.text.clone());
            let mine = mine.collect::<Vec<_>>();
            check(
                !mine.is_empty() && panel.recall_room_message(true, cx),
                "Up does not bring the last message back",
            );
            check(draft.read(cx).query() == mine[0], "Up brings another message");
            check(
                panel.recall_room_message(false, cx) && draft.read(cx).query().is_empty(),
                "Down does not leave the earlier messages",
            );
            draft.update(cx, |input, cx| input.set_query("remember this", cx));
            panel.send_room_message(cx);
        }),
        19 => page_view.update(cx, |panel, cx| {
            let failed = panel.rooms.page.messages.last().cloned().unwrap();
            check(failed.text == "remember this", "the message was not sent");
            panel.discard_outgoing(&failed.id, cx);
            panel.show_page(question_page(json!(null)));
            panel.send_room_choices("ask", cx);
            check(!panel.rooms.busy, "an empty answer was sent");
            for option in [0, 1] {
                panel.choose_in_room("ask", 0, option, cx);
                panel.choose_in_room("ask", 1, option, cx);
            }
            panel.choose_in_room("ask", 1, 0, cx);
            let chosen: Vec<Vec<usize>> = panel.rooms.choices["ask"]
                .iter()
                .map(|marked| marked.iter().copied().collect())
                .collect();
            check(chosen == [vec![1], vec![1]], "the choices are wrong");
            // Any tab at any time, and what was chosen stays.
            for page in [2, 0, 1, 2] {
                panel.show_question("ask", page, cx);
            }
            panel.show_page(question_page(json!(null)));
            check(panel.rooms.question_pages["ask"] == 2, "the tab is lost");
            panel.send_room_choices("ask", cx);
            check(panel.rooms.busy, "the answer was not sent");
        }),
        20 => page_view.update(cx, |panel, cx| {
            check(panel.rooms.error.is_some(), "the unsent answer is not shown");
            check(panel.rooms.choices.contains_key("ask"), "the choices are lost");
            panel.show_page(question_page(json!([[0], [0, 1]])));
            panel.choose_in_room("ask", 0, 1, cx);
            let asked = panel.rooms.page.messages[0].question.clone().unwrap();
            check(!asked.open && asked.answers.is_some(), "the answer is not shown");
            // A worker that has a message, a Bot that speaks, and a busy lead.
            let mut busy = lead("Boss");
            busy["phase"] = json!("running");
            let mut worker = work("running");
            worker["activity"] = json!({"state":"working","since":"2026-12-25T10:00:00Z"});
            let room = json!({"room":{"workers":[worker],"lead":busy,"showsRelations":true,
                "liveReplies":true,"live":[{"botId":BOT,"name":"Boss","text":"I look at it.","tool":"Read"}]}});
            let told = |state: Value| {
                RoomPage::read(&json!({"hasMore":false,"assignments":[{"id":"a","state":"running",
                    "profileName":"Codex","workspaceId":"w","tabId":"t","activity":state}],
                    "messages":[{"sequence":1,"id":"told","author":"user","text":"Go on",
                        "target":{"kind":"assignment","id":"a","name":"Codex"},"delivery":"delivered"},
                        {"sequence":2,"id":"answer","author":"bot","authorId":BOT,"authorName":"Boss",
                        "text":"Told.","replyTo":"told","quote":{"authorName":"You","text":"Go on"}}]}))
                .unwrap()
            };
            let look = RoomLook {
                rooms: panel.rooms.list.clone(),
                state: RoomState::read(&room),
                page: Some(Ok((Some(told(json!({"state":"working"}))), None))),
                board: None,
                ended: Vec::new(),
            };
            panel.show_page(RoomPage::default());
            panel.take_rooms(Ok(look), cx);
            check(
                panel.room_busy().iter().map(|one| one.name.as_str()).eq(["Boss", "Codex"]),
                "those who work are not shown",
            );
            check(panel.rooms.rows.item_count() == 3, "the live words have no entry");
            let progress = |panel: &NativeManagementPanel| {
                panel.room_progress(panel.rooms.page.message("told").unwrap())
            };
            check(
                progress(panel).0.is_some_and(|busy| !busy.waits),
                "a worker with a message seems idle",
            );
            panel.show_page(told(json!({"state":"blocked"})));
            check(
                progress(panel).0.is_some_and(|busy| busy.waits),
                "a worker that asks seems to work",
            );
            panel.show_page(told(Value::Null));
            check(
                progress(panel) == (None, Some("Delivered, This Agent Reports No Progress")),
                "a silent Agent is not explained",
            );
            panel.show_page(told(json!({"state":"done"})));
            check(progress(panel) == (None, Some("Delivered")), "a finished worker works");
            panel.go_to_message("told".into(), cx);
            check(
                panel.rooms.marked.as_deref() == Some("told") && panel.rooms.relations.is_none(),
                "the quoted message was not found",
            );
            panel.go_to_message("elsewhere".into(), cx);
            check(
                panel.rooms.relations.as_ref().is_some_and(|story| story.about == "elsewhere"),
                "a message out of reach shows nothing",
            );
            cx.notify();
        }),
        21 => page_view.update(cx, |panel, cx| {
            check(
                panel.rooms.relations.as_ref().is_some_and(|story| {
                    matches!(story.messages, Some(Err(())))
                }),
                "the failed relations are not explained",
            );
            panel.rooms.relations.as_mut().unwrap().messages =
                Some(Ok(sample_page("accepted").messages));
            cx.notify();
        }),
        22 => page_view.update(cx, |panel, cx| {
            panel.center = false;
            panel.open_room(None, cx);
            check(!panel.in_room(), "no way back to the chat");
        }),
        _ => return lead_step(step - 23, page_view, window, cx),
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_chat_hidden_window() {
    run_steps(
        "rooms",
        23 + LEAD_STEPS,
        view("ready"),
        transcript(),
        check_step,
    );
}
