//! Hidden-window tests of files, of undoing a message, and of the scene that the
//! Classic app has a picture of.
use super::{center_tabs::BotChatEvent, chat_smoke::*, rooms_smoke::lead, rooms_tools_smoke::*, *};
use alera_gpui_desktop::management_rooms::{RoomAuthor, RoomPage};

/// A picture and another file of a message, with a click on each.
fn files_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let click = |x: f32, y: f32, window: &mut Window, cx: &mut gpui::App| {
        let position = gpui::point(px(x), px(y));
        let (button, modifiers, click_count) = (gpui::MouseButton::Left, Default::default(), 1);
        for event in [
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            }),
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            }),
        ] {
            window.dispatch_event(event, cx);
        }
    };
    match step {
        0 => {
            cx.subscribe(page, |_, event: &BotChatEvent, _| {
                if let BotChatEvent::OpenFile(link) = event {
                    OPENED.with_borrow_mut(|opened| opened.push(link.name.clone()));
                }
            })
            .detach();
            let picture = std::env::temp_dir().join("alera-room-files.png");
            let drawn = image::RgbImage::from_fn(600, 480, |x, y| {
                image::Rgb([(x * 255 / 600) as u8, (y * 255 / 480) as u8, 140])
            });
            drawn.save(&picture).expect("write the picture");
            let high = std::env::temp_dir().join("alera-room-files-high.png");
            let drawn = image::RgbImage::from_pixel(300, 600, image::Rgb([240, 240, 240]));
            drawn.save(&high).expect("write the picture");
            page.update(cx, |panel, cx| {
                show_room(panel, json!({"workers":[]}), cx);
                panel.center = true;
                panel.rooms.page = RoomPage::default();
                let files = json!([{"name":"shot.png","path":picture,"image":true},
                    {"name":"notes.txt","path":"C:/work/notes.txt"},
                    {"name":"high.png","path":high,"image":true}]);
                panel.show_page(
                    RoomPage::read(&json!({"hasMore":false,"assignments":[],"messages":[
                        {"sequence":1,"id":"files","projectId":"p","author":"user","authorName":"You",
                         "createdAt":"2026-12-27T10:00:00Z","text":"See this.","attachments":files},
                        {"sequence":2,"id":"answer","projectId":"p","author":"bot","authorId":BOT,
                         "createdAt":"2026-12-27T10:00:00Z","authorName":"Scout","text":"I see it."}]}))
                    .unwrap(),
                );
            });
        }
        1..=3 => {}
        // On the picture.
        4 | 6 => click(724., 420., window, cx),
        // On the arrow at its right.
        5 => click(917., 421., window, cx),
        _ => {}
    }
    window.draw(cx).clear(cx);
    let opened = OPENED.with_borrow(Clone::clone);
    let shown = page.read(cx).shown_pictures.get("room-files").copied();
    match step {
        // What a click opens is told after its step.
        5 if opened != ["shot.png"] => vec!["a click on a picture does not open it"],
        5 if shown != Some(1) => vec!["the arrow does not switch the picture"],
        7 if opened != ["shot.png", "high.png"] => vec!["the second picture does not open"],
        _ => Vec::new(),
    }
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_files_hidden_window() {
    run_steps("room-files", 8, view("ready"), transcript(), files_step);
}

/// The scene that the Classic app has a picture of.
fn scene() -> (Value, RoomPage) {
    let now = chrono::Utc::now();
    let at = |minutes: i64| (now + chrono::Duration::minutes(minutes)).to_rfc3339();
    let agent = |kind: &str, name: &str, minutes: Value, known: bool| {
        json!({"agentType":kind,"name":name,"enabled":!minutes.is_null(),"minutes":minutes,
            "known":known})
    };
    let work = json!({"id":"a","title":"整理聊天室畫面","state":"reported","projectId":"p",
        "workspaceId":"w","workspaceName":"group-chat-ux","profileName":"Claude Code","tabId":"a",
        "canBeTold":true,"canClose":true,"activity":{"state":"working","since":at(-12)},
        "cache":{"expiresAt":at(8),"contextTokens":92_000,"keeping":true}});
    let mut lead = lead("組長");
    lead["usage"] = json!({"used":186_000,"size":1_000_000});
    lead["cache"] = json!({"expiresAt":at(43),"contextTokens":186_000,"keeping":true});
    let room = json!({"workers":[work],"lead":lead,"liveReplies":true,"undoSeconds":3,
        "wakesADay":200,"workerLimit":4,
        "remindMinutes":10,
        "features":["workerLimit","undo","recall","board","search","close","wakesADay","reminder","keepWarm"],
        "keepWarm":{"enabled":true,"idleHours":5,"silentMinutes":20,"checksToday":4,"agents":[
            agent("claude", "Claude Code", json!(50), true), agent("codex", "Codex", json!(25), true),
            agent("copilot", "Copilot", json!(25), true), agent("grok", "Grok", Value::Null, false),
            agent("agy", "Antigravity", Value::Null, false),
            agent("devin", "Devin", json!(40), false)]}});
    let bot = json!({"kind":"bot","id":BOT,"name":"組長"});
    let mut messages = [
        json!({"author":"user","authorName":"You","text":"進度跟回報分不出來，幫我調整一下。",
            "target":bot,"delivery":"delivered","recall":"delivered"}),
        json!({"author":"bot","authorId":BOT,"authorName":"組長",
            "text":"請讓途中的進度和正式回報一眼就能分辨，內容維持完整顯示。","delivery":"delivered",
            "target":{"kind":"assignment","id":"a","name":"Claude Code"}}),
        json!({"author":"worker","authorId":"a","authorName":"Claude Code","assignmentId":"a",
            "text":"套件測試通過了，接著提交釘選分頁，再合併手機版的部分。"}),
        json!({"author":"worker","authorId":"a","authorName":"Claude Code","assignmentId":"a",
            "event":"reported","text":"已完成：進度有自己的顏色和標籤，回報維持原來的樣子。"}),
        json!({"author":"bot","authorId":BOT,"authorName":"組長",
            "text":"做好了。進度是灰藍色卡片，回報是青綠色卡片。"}),
        json!({"author":"bot","authorId":BOT,"authorName":"組長","text":"Wakes.","event":"wakes",
            "wakes":{"used":180,"limit":200}}),
        json!({"author":"user","authorName":"You","text":"這一則傳錯了","target":bot,
            "delivery":"queued","heldUntil":at(1)}),
    ];
    for (index, message) in messages.iter_mut().enumerate() {
        message["sequence"] = json!(index + 1);
        message["id"] = json!(format!("scene-{index}"));
        message["projectId"] = json!("p");
        message["createdAt"] = json!(at(0));
    }
    let page = json!({"hasMore":false,"assignments":[work],"messages":messages});
    (room, RoomPage::read(&page).unwrap())
}

fn scene_step(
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
            panel.set_locale(UiLocale::TraditionalChinese, cx);
            let (room, page) = scene();
            show_room(panel, room, cx);
            panel.rooms.page = RoomPage::default();
            panel.show_page(page);
            panel.center = true;
            window.resize(gpui::size(px(1100.), px(860.)));
        }
        1 => panel.rooms.working_open = true,
        2 => {
            check(!panel.rooms.narrow.get(), "a wide chat counts as narrow");
            check(panel.has_checks(), "the checks are not offered");
            let places = panel.room_busy();
            let places = places.iter().map(|one| panel.work_place(one.item.as_ref()));
            let places = places.collect::<Vec<_>>();
            check(places == [Some("App / group-chat-ux".to_owned())], "a row does not say where");
            check(panel.work_place(None).is_none(), "a Bot has a place");
            panel.rooms.working_open = true;
            panel.center = false;
            panel.expanded = false;
            window.resize(gpui::size(px(360.), px(1000.)));
        }
        3 => {
            let (item_ix, offset_in_item) = (1, px(0.));
            panel.rooms.rows.scroll_to(gpui::ListOffset { item_ix, offset_in_item });
            // An answer has one button more beside the one that sends it.
            let messages = panel.rooms.page.messages.iter();
            let own = messages.filter(|message| message.author == RoomAuthor::User);
            let id = own.map(|message| message.id.clone()).last().unwrap();
            panel.reply_to(&id, cx);
            check(panel.rooms.reply.is_some(), "the message cannot be answered");
            cx.notify();
        }
        4 => panel.clear_recipient(),
        5 => {
            check(panel.rooms.narrow.get(), "a narrow chat counts as wide");
            window.resize(gpui::size(px(640.), px(860.)));
            panel.open_checks(cx);
        }
        6 => {
            let form = panel.rooms.checks.as_ref().unwrap();
            let field = form.fields[0].1.clone();
            field.update(cx, |field, cx| {
                field.focus_native_form(window, cx);
                field.set_query("5000", cx);
            });
        }
        7 => {
            let form = panel.rooms.checks.as_ref().unwrap();
            check(form.fields[0].1.read(cx).query() == "5000", "a number changes while it is written");
            let other = form.fields[1].1.clone();
            other.update(cx, |field, cx| field.focus_native_form(window, cx));
        }
        8 => {
            let form = panel.rooms.checks.as_ref().unwrap();
            let saved = form.fields[0].1.read(cx).query() == "1000";
            check(saved, "leaving a number does not save it");
            check(panel.rooms.error.is_some(), "a change that failed is not told");
            check(panel.bot_form_open(), "the settings of the checks are gone");
            panel.dismiss_bot_form(cx);
            check(!panel.bot_form_open(), "the settings of the checks stay");
            // Beside the status of a chat, not in its live part.
            let end = chrono::Utc::now() + chrono::Duration::minutes(9);
            panel.view["cache"] = json!({"keeping":false,"expiresAt":end.to_rfc3339()});
            check(panel.chat_cache_time(cx).is_some(), "a chat does not show its cache");
            panel.toggle_lead_form(cx);
            check(panel.limit_request().is_none(), "an unchanged limit is saved");
            let form = panel.rooms.lead_form.as_mut().unwrap();
            check(form.worker_limit == Some(4), "the lead does not show its limit");
            form.worker_limit = Some(0);
        }
        _ => {
            let none = json!({"limit":null});
            check(panel.limit_request() == Some(none), "no limit is not sent as null");
            panel.save_lead(cx);
            check(!panel.bot_form_open(), "the lead settings stay after the limit was saved");
        }
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_scene_hidden_window() {
    run_steps("room-scene", 10, view("ready"), transcript(), scene_step);
}

/// Undoing brings a message back in front of what was written since.
fn undo_step(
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
    let written = |held: Value| {
        RoomPage::read(&json!({"hasMore":false,"assignments":[],"messages":[
            {"sequence":1,"id":"read","projectId":"p","author":"user","authorName":"You",
             "createdAt":"2026-12-27T10:00:00Z","text":"Look at this.","delivery":"delivered",
             "target":{"kind":"bot","id":BOT,"name":"Scout"}},
            {"sequence":2,"id":"asked","projectId":"p","author":"user","authorName":"You",
             "createdAt":"2026-12-27T10:00:00Z","text":"And this.","delivery":"answered",
             "recall":"delivered","target":{"kind":"bot","id":BOT,"name":"Scout"}},
            {"sequence":3,"id":"held","projectId":"p","author":"user","authorName":"You",
             "createdAt":"2026-12-27T10:00:00Z","text":"Wrong one.","delivery":"queued",
             "heldUntil":held,"replyTo":"read",
             "attachments":[{"name":"a.txt","path":"C:/a.txt"}],
             "target":{"kind":"bot","id":BOT,"name":"Scout"}}]}))
        .unwrap()
    };
    page.update(cx, |panel, cx| match step {
        0 => {
            let room = json!({"workers":[],"features":["undo","recall"],"undoSeconds":3,
                "liveReplies":false});
            show_room(panel, room, cx);
            panel.rooms.page = RoomPage::default();
            panel.show_page(written(json!("2026-12-27T10:00:03Z")));
            check(panel.undo_setting() == Some(true), "the wait is not on");
            let labels = |id: &str, cx: &mut Context<NativeManagementPanel>| {
                let message = panel.rooms.page.message(id).unwrap();
                panel.room_actions(message, false, cx).len()
            };
            check(labels("held", cx) == 1, "a waiting message offers not only its undo");
            check(labels("read", cx) == 1, "a delivered message cannot be taken back");
            check(labels("asked", cx) == 0, "a message is taken back twice");
        }
        1 => {
            let message = panel.rooms.page.message("held").unwrap().clone();
            panel.write_again(message, cx);
            let text = panel.room_draft().unwrap().read(cx).query().to_owned();
            check(text == "Wrong one.", "the words are not back");
            let rooms = &panel.rooms;
            check(rooms.page.message("held").is_none(), "it still shows in the chat");
            check(
                rooms.target.as_ref().is_some_and(|target| target.id == BOT)
                    && rooms.about.as_deref() == Some("p")
                    && rooms.reply.as_ref().is_some_and(|(id, ..)| id == "read"),
                "recipient, project or quote are not back",
            );
            check(rooms.files.ready.len() == 1, "the file is not back");
            panel.show_page(written(Value::Null));
            check(panel.rooms.page.message("held").is_none(), "an undone message came back");
        }
        _ => {
            let message = panel.rooms.page.message("read").unwrap().clone();
            panel.write_again(message, cx);
            let text = panel.room_draft().unwrap().read(cx).query().to_owned();
            check(text == "Look at this.\nWrong one.", "what was written since is lost");
            check(panel.rooms.files.ready.len() == 1, "a file of the composer is lost");
            let room = json!({"workers":[]});
            take(panel, room, RoomPage::default(), cx);
            check(panel.undo_setting().is_none(), "an older Host has the setting");
        }
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_undo_hidden_window() {
    run_steps("room-undo", 3, view("ready"), transcript(), undo_step);
}
