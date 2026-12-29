//! File names in the words of the group chat, clicked with the mouse on the
//! real Workbench. Two of the places are not the open worktree.
use super::{center_tabs::capture_window, rooms::RoomLook, selectable_text::LINKS, *};
use crate::native_chat_file_ui::{ChatFileView, Shown};
use alera_gpui_desktop::{
    management_bot_tabs::ROOM_TAB,
    management_rooms::{read_rooms, RoomPage, RoomState},
    runtime_catalog::{RuntimeCatalog, RuntimeProject, RuntimeWorkspace},
};
use std::sync::Arc;

pub(crate) const STEPS: usize = 14;

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

/// The open worktree, another one of the project, and another project.
struct Places {
    open: PathBuf,
    other: PathBuf,
    site: PathBuf,
}

thread_local! {
    static PLACES: std::cell::RefCell<Option<Places>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    static HOVERED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

fn prepare(root: &Path) -> std::io::Result<Places> {
    let open = dunce::canonicalize(root)?;
    let beside = open.parent().unwrap_or(&open).join("file-links");
    let places = Places {
        other: beside.join("review"),
        site: beside.join("site"),
        open,
    };
    std::fs::create_dir_all(places.open.join(".git/info"))?;
    std::fs::write(places.open.join(".git/info/exclude"), "file-links/\n")?;
    let long = |name: &str| {
        let lines = (1..=300).map(|line| format!("  print('{name} {line}');\n"));
        lines.collect::<String>()
    };
    for (path, text) in [
        (places.open.join("file-links/inside.rs"), long("inside")),
        (places.other.join("lib/main.dart"), long("main")),
        (places.other.join("lib/util.rs"), long("util")),
        (places.other.join("test/util.rs"), long("test")),
        (
            places.site.join("public/index.html"),
            "<p>hello</p>\n".into(),
        ),
    ] {
        std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
        std::fs::write(path, text)?;
    }
    Ok(places)
}

fn catalog(places: &Places) -> RuntimeCatalog {
    let mut catalog = RuntimeCatalog::default();
    for (id, name, root) in [("p", "Alera", &places.open), ("q", "網站", &places.site)] {
        catalog.projects.push(RuntimeProject {
            id: id.into(),
            name: name.into(),
            root: root.clone(),
        });
    }
    for (id, project, name, path) in [
        ("w", "p", "main", &places.open),
        ("v", "p", "review-smoke", &places.other),
        ("s", "q", "main", &places.site),
    ] {
        catalog.workspaces.push(RuntimeWorkspace {
            id: id.into(),
            project_id: project.into(),
            name: name.into(),
            path: path.clone(),
            branch: Some("main".into()),
            is_pinned: false,
            tag_names: Vec::new(),
            tag_ids: Vec::new(),
            section_id: None,
            parent_workspace_id: None,
            is_archived: false,
        });
    }
    catalog
}

fn page(places: &Places, later: bool) -> RoomPage {
    let file = |root: &Path, shown: &str, project: &str, worktree: &str| {
        json!({"name":shown.rsplit('/').next(),"path":root.join(shown),"shown":shown,
            "image":false,"ref":null,"remote":true,"project":project,"worktree":worktree,
            "projectId":"p","workspaceId":"v"})
    };
    let review = |shown: &str| file(&places.other, shown, "Alera", "review-smoke");
    let link = |text: &str, line: Option<u64>, near: bool, more: bool, files: Vec<Value>| json!({"text":text,"line":line,"near":near,"more":more,"files":files});
    let site = file(&places.site, "public/index.html", "網站", "main");
    let inside = file(&places.open, "file-links/inside.rs", "Alera", "main");
    let mut links = vec![
        link(
            "main.dart:120",
            Some(120),
            true,
            false,
            vec![review("lib/main.dart")],
        ),
        link(
            "util.rs",
            None,
            true,
            true,
            vec![review("lib/util.rs"), review("test/util.rs")],
        ),
        link("index.html", None, false, false, vec![site]),
        link("inside.rs:250", Some(250), true, false, vec![inside]),
        link("gone.txt", None, true, false, vec![review("gone.txt")]),
    ];
    if later {
        links.push(link(
            "late.rs",
            None,
            true,
            false,
            vec![review("lib/util.rs")],
        ));
    }
    let text = "已完成。請看main.dart:120的內容，再看 `util.rs`。\n\n- 首頁是 **index.html**\n- 這裡的 inside.rs:250\n- 已刪除 gone.txt，late.rs 還沒找到\n\n```sh\ncat main.dart:120\n```";
    let mine = link(
        "main.dart:7",
        Some(7),
        true,
        false,
        vec![review("lib/main.dart")],
    );
    let messages = json!([
        {"sequence":1,"id":"mine","author":"user","authorName":"You","projectId":"p",
            "createdAt":"2026-12-29T10:00:00Z","text":"請看一下main.dart:7，謝謝。",
            "fileLinks":[mine]},
        {"sequence":2,"id":"report","author":"worker","authorId":"a","projectId":"p",
            "authorName":"Claude Code","event":"reported","assignmentId":"a",
            "createdAt":"2026-12-29T10:01:00Z","text":text,"fileLinks":links},
    ]);
    let work = json!({"id":"a","title":"登入逾時","state":"reported","projectId":"p",
        "workspaceId":"v","workspaceInstanceId":"i","workspaceName":"review-smoke",
        "profileName":"Claude Code","tabId":"t","canBeTold":true});
    let page = json!({"hasMore":false,"chats":[],"assignments":[work],"messages":messages});
    RoomPage::read(&page).expect("a page")
}

fn fill_room(room: &Entity<NativeManagementPanel>, page: RoomPage, cx: &mut gpui::App) {
    let rooms = json!({"rooms":[{"projectId":"p","name":"Alera"},{"projectId":"q","name":"網站"}]});
    let look = RoomLook {
        rooms: read_rooms(&rooms).expect("the projects"),
        state: RoomState::read(&json!({"room":{"workers":[],"features":["review"]}})),
        page: Some(Ok((Some(page), None))),
        board: None,
        ended: Vec::new(),
    };
    room.update(cx, |panel, cx| panel.take_rooms(Ok(look), cx));
}

/// Where the words were drawn since the last look. None until then.
pub(super) fn drawn(words: &str) -> Option<gpui::Point<gpui::Pixels>> {
    LINKS.with_borrow(|links| links.get(words).map(|place| place.center()))
}

fn hover(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let event = gpui::MouseMoveEvent {
        position,
        pressed_button: None,
        modifiers: Default::default(),
    };
    window.dispatch_event(gpui::PlatformInput::MouseMove(event), cx);
}

/// False when the words are not on the screen yet.
pub(super) fn click(words: &str, window: &mut Window, cx: &mut gpui::App) -> bool {
    let Some(position) = drawn(words) else {
        return false;
    };
    hover(position, window, cx);
    let (button, modifiers, click_count) = (gpui::MouseButton::Left, Default::default(), 1);
    let down = gpui::MouseDownEvent {
        button,
        position,
        modifiers,
        click_count,
        first_mouse: false,
    };
    window.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
    let up = gpui::MouseUpEvent {
        button,
        position,
        modifiers,
        click_count,
    };
    window.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
    true
}

fn key(name: &'static str, window: &mut Window, cx: &mut gpui::App) {
    window.dispatch_keystroke(gpui::Keystroke::parse(name).expect("a key"), cx);
}

fn back_to_chat(entity: &Entity<Workbench>, cx: &mut gpui::App) {
    LINKS.with_borrow_mut(HashMap::clear);
    entity.update(cx, |view, cx| {
        view.bot_tabs.state.open(ROOM_TAB);
        cx.notify();
    });
}

pub(crate) fn advance(
    step: usize,
    root: &Path,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    if step == 0 {
        let places = prepare(root).map_err(|error| error.to_string())?;
        entity.update(cx, |view, cx| {
            view.settings_menu_locale = UiLocale::TraditionalChinese;
            view.project_tree_loading = true;
            view.runtime_catalog = Some(Arc::new(catalog(&places)));
            let missing = root.join("file-links/no-such-cli.exe");
            let runtime = root.join("file-links/runtime");
            view.runtime_bridge = Some(RuntimeCliBridge::new(missing, runtime));
            view.bot_tabs.state.open(ROOM_TAB);
            cx.notify();
        });
        PLACES.set(Some(places));
        return Ok(true);
    }
    PLACES.with_borrow(|places| {
        let places = places.as_ref().ok_or("no places")?;
        let done = run(step, places, entity, window, cx)?;
        cx.refresh_windows();
        Ok(done)
    })
}

fn run(
    step: usize,
    places: &Places,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    let room = entity.read(cx).bot_tabs.panels.get(ROOM_TAB).cloned();
    let Some(room) = room else {
        // The first worktree that is shown comes in front of the chat.
        back_to_chat(entity, cx);
        return Ok(false);
    };
    require(
        entity.read(cx).model.root() == places.open,
        "a click changed the open worktree",
    )?;
    let shown = entity.read(cx).shown_chat_file();
    let tabs = entity.read(cx).chat_files.tabs.len();
    let menu = room.read(cx).rooms.file_menu.is_some();
    let front = |cx: &gpui::App| -> Option<Entity<ChatFileView>> {
        let mut tabs = entity.read(cx).chat_files.tabs.iter();
        tabs.find(|(id, _)| Some(*id) == shown)
            .map(|(_, view)| view.clone())
    };
    match step {
        1 => fill_room(&room, page(places, false), cx),
        2 => {
            let Some(at) = drawn("main.dart:120") else {
                return Ok(false);
            };
            require(
                drawn("main.dart:7").is_some(),
                "the own message has no link",
            )?;
            require(
                drawn("late.rs").is_none(),
                "a name without a file is a link",
            )?;
            // The tooltip comes after a moment.
            let since = HOVERED.get().unwrap_or_else(|| {
                hover(at, window, cx);
                Instant::now()
            });
            HOVERED.set(Some(since));
            if since.elapsed() < Duration::from_millis(900) {
                return Ok(false);
            }
            capture_window(window, "link-gpui-message");
            require(click("main.dart:120", window, cx), "no link")?;
        }
        3 => {
            let Some(view) = front(cx) else {
                return Ok(false);
            };
            let view = view.read(cx);
            let Shown::Text(state) = &view.shown else {
                return Err("the file is not shown as text".into());
            };
            let (state, spot) = (state.read(cx), view.link.spot.clone());
            let seen = state
                .visible_row_range()
                .is_some_and(|rows| rows.contains(&119));
            if view.line.is_some() || !seen {
                return Ok(false);
            }
            require(
                state.cursor_position().line == 119,
                "the line is not marked",
            )?;
            require(
                spot.is_some_and(|spot| spot.place == "Alera › review-smoke"),
                "the tab does not say where the file is",
            )?;
        }
        4 => {
            capture_window(window, "link-gpui-line");
            back_to_chat(entity, cx);
        }
        5 => {
            if !click("util.rs", window, cx) {
                return Ok(false);
            }
            let open = room.read(cx).rooms.file_menu.is_some();
            require(open, "several files are not offered")?;
        }
        6 => {
            capture_window(window, "link-gpui-list");
            require(menu && tabs == 1, "a file was opened without a choice")?;
            key("escape", window, cx);
        }
        7 => {
            require(!menu && shown.is_none(), "Escape does not close the list")?;
            if !click("index.html", window, cx) {
                return Ok(false);
            }
        }
        8 => {
            capture_window(window, "link-gpui-elsewhere");
            require(
                menu && tabs == 1,
                "a file of another project opened directly",
            )?;
            key("down", window, cx);
            key("enter", window, cx);
        }
        9 => {
            let Some(view) = front(cx) else {
                return Ok(false);
            };
            let link = view.read(cx).link.clone();
            let place = link.spot.map(|spot| spot.place).unwrap_or_default();
            require(!menu && tabs == 2, "the choice did not open one tab")?;
            require(place == "網站 › main", &format!("another place: {place}"))?;
            capture_window(window, "link-gpui-elsewhere-open");
            back_to_chat(entity, cx);
        }
        10 => {
            if !click("gone.txt", window, cx) {
                return Ok(false);
            }
        }
        11 => {
            let toasts = entity.read(cx).toasts.read(cx).smoke_messages();
            let gone = management_tr(UiLocale::TraditionalChinese, "The file is no longer there.");
            if !toasts.contains(&gone) {
                return Ok(false);
            }
            capture_window(window, "link-gpui-gone");
            require(tabs == 2 && shown.is_none(), "a missing file has a tab")?;
            fill_room(&room, page(places, true), cx);
        }
        12 => {
            // Found by the Host after the message was drawn.
            if drawn("late.rs").is_none() || !click("inside.rs:250", window, cx) {
                return Ok(false);
            }
        }
        _ => {
            if entity.read(cx).bot_chat_visible() {
                return Ok(false);
            }
            let editor = entity.read(cx).focused_editor().ok_or("no editor")?;
            let document = editor.read(cx).document();
            let path = places.open.join("file-links/inside.rs");
            require(
                document.path() == Some(path.as_path()),
                "another file is open",
            )?;
            let before = &document.content()[..document.cursor()];
            require(
                before.matches('\n').count() == 249,
                "the editor is at another line",
            )?;
            window.draw(cx).clear(cx);
            capture_window(window, "link-gpui-open-worktree");
            if let Some(folder) = places.other.parent() {
                let _ = std::fs::remove_dir_all(folder);
            }
            println!("FILE_LINKS_PASS");
        }
    }
    Ok(true)
}
