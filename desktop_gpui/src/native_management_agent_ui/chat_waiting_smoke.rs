//! What waits for the user in the group chat, clicked with the mouse on the
//! real Workbench: the list above the composer and the cards in the chat.
use super::{
    center_tabs::capture_window,
    file_links_smoke::{click, drawn},
    rooms::RoomLook,
    selectable_text::LINKS,
    *,
};
use alera_gpui_desktop::{
    management_bot_tabs::ROOM_TAB,
    management_rooms::{read_rooms, RoomPage, RoomState},
};

pub(crate) const STEPS: usize = 21;
const LEAD: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const CHAT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const OWN: &str = "先合併，明天再推送";

thread_local! {
    static SENT: std::cell::RefCell<Vec<(&'static str, Value)>> = Default::default();
    static ANSWERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keeps what the chat asks the Host for, and takes the place of the Host
/// while this suite runs.
pub(super) enum HostOfTest {
    Real(ManagementRelay),
    Agrees,
}

impl HostOfTest {
    pub(super) fn of(relay: ManagementRelay, method: &'static str, payload: &Value) -> Self {
        if !ANSWERS.get() {
            return Self::Real(relay);
        }
        SENT.with_borrow_mut(|sent| sent.push((method, payload.clone())));
        Self::Agrees
    }

    pub(super) fn request(&self, method: &str, payload: Value) -> std::io::Result<Value> {
        match self {
            Self::Real(relay) => relay.request(method, payload),
            Self::Agrees => Ok(json!({"closed":true})),
        }
    }
}

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

fn sent() -> Option<(&'static str, Value)> {
    SENT.with_borrow_mut(Vec::pop)
}

fn confirm(id: &str, action: &str, state: Value) -> Value {
    let mut question = json!({"open":true,"confirm":{"affects":"GitHub 上的 main，其他人會看到"},
        "items":[{"question":action,"options":[{"label":"Agree"},{"label":"Don't"}]}]});
    for (key, value) in state.as_object().unwrap() {
        question[key] = value.clone();
    }
    json!({"id":id,"author":"bot","authorId":LEAD,"authorName":"組長","text":action,
        "projectId":"p","workspaceId":"w","question":question})
}

/// An Agent shows this one in its Terminal.
fn of_agent() -> Value {
    json!({"id":"term","author":"worker","authorId":"a","authorName":"Claude Code","projectId":"q",
        "workspaceId":"v","assignmentId":"a","text":"要用哪一個資料庫？","question":{"open":true,
        "items":[{"question":"要用哪一個資料庫？","options":[
            {"label":"SQLite","description":"只有一個檔案"},{"label":"Postgres"}]}]}})
}

fn worker(id: &str, name: &str, title: &str, state: &str, activity: &str) -> Value {
    let since = chrono::Utc::now() - chrono::Duration::seconds(95);
    json!({"id":id,"title":title,"state":state,"projectId":"q","workspaceId":"v",
        "workspaceInstanceId":"i","workspaceName":"feat-login","profileName":name,"tabId":id,
        "canBeTold":true,"activity":{"state":activity,"since":since.to_rfc3339()}})
}

fn placed(mut messages: Vec<Value>) -> Vec<Value> {
    for (index, message) in messages.iter_mut().enumerate() {
        message["sequence"] = json!(index + 1);
        message["createdAt"] = json!("2026-12-30T10:00:00Z");
        if message["id"].is_null() {
            message["id"] = json!(format!("m{index}"));
        }
    }
    messages
}

/// One look at the Host. Its questions are those of the chat that are open.
fn look(
    room: &Entity<NativeManagementPanel>,
    state: Value,
    messages: Vec<Value>,
    cx: &mut gpui::App,
) {
    let messages = placed(messages);
    let open = messages
        .iter()
        .filter(|message| message["question"]["open"] == true);
    let open = open.cloned().collect::<Vec<_>>();
    let mut state = state;
    if state["features"]
        .as_array()
        .is_some_and(|all| all.contains(&json!("waiting")))
    {
        state["questions"] = json!(open);
    }
    let page =
        json!({"hasMore":false,"chats":[],"assignments":state["workers"],"messages":messages});
    let rooms = json!({"rooms":[{"projectId":"p","name":"Alera"},{"projectId":"q","name":"網站"}]});
    let look = RoomLook {
        rooms: read_rooms(&rooms).expect("the projects"),
        state: RoomState::read(&json!({"room":state})),
        page: Some(Ok((Some(RoomPage::read(&page).expect("a page")), None))),
        board: None,
        ended: Vec::new(),
    };
    room.update(cx, |panel, cx| panel.take_rooms(Ok(look), cx));
}

fn talk(count: usize) -> Vec<Value> {
    let one =
        |_| json!({"author":"user","authorName":"You","projectId":"p","text":"請繼續。\n\n謝謝。"});
    (0..count).map(one).collect()
}

fn state(workers: Vec<Value>, waiting: Value) -> Value {
    json!({"features":["waiting","ownAnswers","stopAnswer","board"],"workers":workers,
        "waiting":waiting,"start":{"agents":[],"workspaces":[{"id":"w","name":"main","projectId":"p"}]},
        "lead":{"id":LEAD,"name":"組長","chatId":CHAT}})
}

fn everything() -> Value {
    let mut waits = worker("d", "Codex", "修正登入逾時", "needsInput", "waiting");
    waits["approval"] = json!({"id":"k","title":"執行 cargo test","detail":""});
    state(
        vec![
            worker("a", "Claude Code", "選擇資料庫", "needsInput", "waiting"),
            waits,
            worker("e", "Codex", "整理測試", "running", "working"),
            worker("f", "Grok", "更新說明文件", "running", "working"),
        ],
        json!([{"id":"c:1","kind":"approval","botId":"b2","botName":"審查員","chatId":CHAT,
            "title":"執行 git push origin main"}]),
    )
}

/// The first question is far above what is on screen.
fn long_chat() -> Vec<Value> {
    let mut messages = vec![confirm("push", "把 main 推送到 GitHub？", json!({}))];
    messages.extend(talk(14));
    messages.push(of_agent());
    messages
}

fn cards() -> Vec<Value> {
    let ended =
        |how: &str| json!({"open":false,"ended":{"how":how,"reason":"已經推送了","by":"組長"}});
    vec![
        confirm(
            "done",
            "刪除舊的分支？",
            json!({"open":false,"answers":[[0]]}),
        ),
        confirm("late", "發佈 1.4.0？", ended("notNeeded")),
        confirm("gone", "推送 feat/login？", ended("withdrawn")),
        confirm("ship", "把 main 推送到 GitHub？", json!({})),
    ]
}

/// Every other way in which a card is settled.
fn answered() -> Vec<Value> {
    let many = json!({"id":"many","author":"bot","authorId":LEAD,"authorName":"組長","text":"?",
        "projectId":"p","workspaceId":"w","question":{"open":false,"answers":[[0],[0,1]],
        "own":[null,"手動檢查"],"items":[
            {"question":"要用哪一個資料庫？","options":[{"label":"SQLite"},{"label":"Postgres"}]},
            {"question":"要跑哪些測試？","multiple":true,"options":[{"label":"單元"},{"label":"視窗"}]}]}});
    let mut pick = of_agent();
    pick["id"] = json!("pick");
    pick["question"]["open"] = json!(false);
    pick["question"]["answers"] = json!([[1]]);
    vec![
        confirm(
            "no",
            "刪除舊的分支？",
            json!({"open":false,"answers":[[1]]}),
        ),
        confirm(
            "words",
            "發佈 1.4.0？",
            json!({"open":false,"answers":[[]],"own":[OWN]}),
        ),
        confirm(
            "told",
            "合併 feat/login？",
            json!({"open":false,"answeredBy":{"id":"m0","text":"可以，但等測試跑完"}}),
        ),
        many,
        pick,
        confirm(
            "again",
            "推送 feat/login？",
            json!({"open":false,"ended":{"how":"replaced"}}),
        ),
    ]
}

pub(crate) fn advance(
    step: usize,
    root: &Path,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    if step == 0 {
        ANSWERS.set(true);
        entity.update(cx, |view, cx| {
            view.settings_menu_locale = UiLocale::TraditionalChinese;
            view.project_tree_loading = true;
            let missing = root.join("no-such-cli.exe");
            view.runtime_bridge = Some(RuntimeCliBridge::new(missing, root.join("no-runtime")));
            view.bot_tabs.state.open(ROOM_TAB);
            cx.notify();
        });
        return Ok(true);
    }
    let room = entity.read(cx).bot_tabs.panels.get(ROOM_TAB).cloned();
    let Some(room) = room else {
        entity.update(cx, |view, cx| {
            view.bot_tabs.state.open(ROOM_TAB);
            cx.notify();
        });
        return Ok(false);
    };
    let done = run(step, entity, &room, window, cx)?;
    if done {
        // Only what the next frames draw counts.
        LINKS.with_borrow_mut(HashMap::clear);
    }
    cx.refresh_windows();
    Ok(done)
}

fn run(
    step: usize,
    entity: &Entity<Workbench>,
    room: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    let shows = |key: &str| drawn(key).is_some();
    let line = |cx: &gpui::App| {
        let panel = room.read(cx);
        let parts = panel.working_summary(&panel.room_busy()).into_iter();
        parts.map(|(text, _)| text).collect::<Vec<_>>().join(" · ")
    };
    match step {
        1 => {
            let mut messages = talk(6);
            messages.push(confirm("push", "把 main 推送到 GitHub？", json!({})));
            look(room, state(Vec::new(), json!([])), messages, cx);
        }
        2 => {
            // Nothing else is in progress.
            if !shows("list:line") {
                return Ok(false);
            }
            require(
                line(cx) == "1 件待你確認 · 組長 · 把 main 推送到 GitHub？",
                &format!("the line says {}", line(cx)),
            )?;
            require(room.read(cx).room_count() == 1, "the tab does not count it")?;
            capture_window(window, "waiting-gpui-line");
            look(room, everything(), long_chat(), cx);
        }
        3 => {
            if !click("list:line", window, cx) {
                return Ok(false);
            }
            require(
                line(cx).starts_with("4 件待你確認 · 2 "),
                &format!("the line says {}", line(cx)),
            )?;
        }
        4 => {
            if !shows("list:row:push") || !shows("list:row:term") || !shows("list:row:c:1") {
                return Ok(false);
            }
            let panel = room.read(cx);
            let names = panel
                .room_busy()
                .into_iter()
                .map(|one| one.title)
                .collect::<Vec<_>>();
            require(names == ["整理測試", "更新說明文件"], "others seem to work")?;
            require(!shows("chat:agree:push"), "the card is on screen already")?;
            capture_window(window, "waiting-gpui-list");
            require(click("list:row:push", window, cx), "no row")?;
        }
        5 => {
            // The row leads to the card in the chat.
            if !shows("chat:agree:push") {
                return Ok(false);
            }
            require(click("list:open:push", window, cx), "no way to answer")?;
        }
        6 => {
            if !shows("list:agree:push") || !shows("list:dismiss:push") {
                return Ok(false);
            }
            capture_window(window, "waiting-gpui-card");
            require(click("list:write:push", window, cx), "no own answer")?;
        }
        7 => {
            if !shows("list:back:push") {
                return Ok(false);
            }
            require(!shows("list:agree:push"), "the buttons did not go")?;
            let field = room.read(cx).rooms.own_answers[&("push".to_owned(), 0)]
                .field
                .clone();
            require(
                field.read(cx).focus_handle(cx).is_focused(window),
                "one cannot write at once",
            )?;
            field.update(cx, |field, cx| field.set_query(OWN, cx));
            capture_window(window, "waiting-gpui-field");
            window.resize(gpui::size(px(1200.), px(520.)));
        }
        8 => {
            let list = room.read(cx).rooms.waiting_scroll.bounds();
            if window.viewport_size().height > px(530.) || list.bottom() > px(340.) {
                return Ok(false);
            }
            capture_window(window, "waiting-gpui-low");
            window.resize(gpui::size(px(1200.), px(800.)));
        }
        9 => {
            if !shows("list:back:push") {
                return Ok(false);
            }
            capture_window(window, "waiting-gpui-write");
            require(click("list:back:push", window, cx), "no way back")?;
        }
        10 => {
            if !shows("list:agree:push") {
                return Ok(false);
            }
            require(sent().is_none(), "something was sent too early")?;
            require(click("list:agree:push", window, cx), "no Agree")?;
            let (method, request) = sent().ok_or("Agree sends nothing")?;
            require(
                method == "answerRoomQuestion"
                    && request["questionId"] == "push"
                    && request["choices"] == json!([[0]])
                    && request["own"].is_null(),
                &format!("Agree sends {request}"),
            )?;
        }
        11 => {
            if room.read(cx).rooms.busy || room.read(cx).rooms.waiting_open.is_some() {
                return Ok(false);
            }
            let mut left = talk(14);
            left.push(of_agent());
            look(room, everything(), left, cx);
        }
        12 => {
            if shows("list:row:push") || !click("list:open:term", window, cx) {
                return Ok(false);
            }
        }
        13 => {
            if !shows("list:other:term:0") {
                return Ok(false);
            }
            require(
                !shows("list:dismiss:term"),
                "a question in a Terminal can be dismissed",
            )?;
            click("list:other:term:0", window, cx);
            let key = ("term".to_owned(), 0);
            let field = room
                .read(cx)
                .rooms
                .own_answers
                .get(&key)
                .ok_or("no field")?
                .field
                .clone();
            field.update(cx, |field, cx| field.set_query("DuckDB", cx));
        }
        14 => {
            // The list is scrolled to its end, as the user would.
            room.read(cx).rooms.waiting_scroll.scroll_to_item(2);
            if !click("list:answer:term", window, cx) {
                return Ok(false);
            }
            let (_, request) = sent().ok_or("the own answer was not sent")?;
            require(
                request["own"] == json!(["DuckDB"]) && request["choices"] == json!([[]]),
                &format!("the own answer sends {request}"),
            )?;
        }
        15 => {
            if room.read(cx).rooms.busy {
                return Ok(false);
            }
            // Another device answers while its card is open here.
            room.update(cx, |panel, _| {
                panel.rooms.waiting_open = Some("term".into());
                panel.rooms.reader.follow(&panel.rooms.rows);
            });
            window.resize(gpui::size(px(1400.), px(1000.)));
            look(room, state(Vec::new(), json!([])), cards(), cx);
            let rooms = &room.read(cx).rooms;
            require(
                rooms.waiting_open.is_none() && rooms.error.is_none(),
                "the card stays",
            )?;
        }
        16 => {
            if !shows("chat:dismiss:ship") || !shows("chat:choice:gone:0:0") {
                return Ok(false);
            }
            capture_window(window, "waiting-gpui-chat");
            for key in ["gone", "late", "done"] {
                for part in ["agree", "dismiss", "write", "answer"] {
                    require(
                        !shows(&format!("chat:{part}:{key}")),
                        "a closed card has buttons",
                    )?;
                }
            }
            click("chat:choice:gone:0:0", window, cx);
            require(
                sent().is_none() && room.read(cx).rooms.choices.is_empty(),
                "a withdrawn card can be pressed",
            )?;
            require(click("chat:dismiss:ship", window, cx), "no Not Needed")?;
            let (method, request) = sent().ok_or("Not Needed sends nothing")?;
            require(
                method == "dismissRoomQuestion"
                    && request["questionId"] == "ship"
                    && request["text"] == "不用處理。請不必等這個決定，繼續做或結束工作。",
                &format!("Not Needed sends {request}"),
            )?;
        }
        17 => {
            if room.read(cx).rooms.busy {
                return Ok(false);
            }
            look(room, state(Vec::new(), json!([])), answered(), cx);
        }
        18 => {
            if !shows("chat:choice:pick:0:1") || !shows("chat:choice:again:0:0") {
                return Ok(false);
            }
            capture_window(window, "waiting-gpui-answered");
            // An older Host knows neither the questions nor who waits.
            let workers = vec![worker(
                "d",
                "Codex",
                "修正登入逾時",
                "needsInput",
                "waiting",
            )];
            let mut old = state(workers, Value::Null);
            old["features"] = json!([]);
            old["lead"]["approval"] = json!({"id":"k","title":"執行 cargo test"});
            look(room, old, cards(), cx);
        }
        19 => {
            let lead = format!("list:row:lead:{LEAD}");
            if !shows(&lead) || !shows("chat:agree:ship") {
                return Ok(false);
            }
            require(
                !shows("chat:dismiss:ship") && !shows("chat:write:ship"),
                "an older Host is asked for more than it knows",
            )?;
            require(
                line(cx) == "2 件待你確認",
                "an older Host lists something else",
            )?;
            capture_window(window, "waiting-gpui-older-host");
            require(click(&lead, window, cx), "no row of the lead")?;
        }
        _ => {
            if entity.read(cx).bot_tabs.state.active != CHAT {
                return Ok(false);
            }
            ANSWERS.set(false);
            println!("CHAT_WAITING_PASS");
        }
    }
    Ok(true)
}
