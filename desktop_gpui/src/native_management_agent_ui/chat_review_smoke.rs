//! The way from a card of the group chat to the changes and the Git Graph of
//! another worktree, on the real Workbench with a real repository.
use super::{center_tabs::BotChatEvent, chat_project::ChatProject, rooms::RoomLook, *};
use alera_gpui_desktop::{
    management_bot_tabs::ROOM_TAB,
    management_rooms::{read_rooms, RoomPage, RoomState},
    runtime_catalog::{RuntimeCatalog, RuntimeProject, RuntimeWorkspace},
    worktree_review::{ReviewScope, ReviewView},
};
use std::sync::Arc;

pub(crate) const STEPS: usize = 18;
const CHAT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const GENERATION: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const BRANCH: &str = "review-smoke";

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

struct Repo {
    root: PathBuf,
    other: PathBuf,
    base: String,
    head: String,
}

thread_local! {
    static REPO: std::cell::RefCell<Option<Repo>> = const { std::cell::RefCell::new(None) };
}

/// A second worktree with one commit more and a change without a commit.
fn second_worktree(root: &Path) -> Result<Repo, git2::Error> {
    let failed = |error: std::io::Error| git2::Error::from_str(&error.to_string());
    let root = dunce::canonicalize(root).map_err(failed)?;
    let repo = git2::Repository::open(&root)?;
    std::fs::create_dir_all(root.join(".git/info")).map_err(failed)?;
    std::fs::write(root.join(".git/info/exclude"), "review-smoke/\n").map_err(failed)?;
    let base = repo.head()?.peel_to_commit()?;
    let place = root.parent().unwrap().join(format!(
        "{}-review",
        root.file_name().unwrap_or_default().to_string_lossy()
    ));
    let branch = repo.branch("feat/login-timeout", &base, false)?;
    let mut options = git2::WorktreeAddOptions::new();
    options.reference(Some(branch.get()));
    repo.worktree(BRANCH, &place, Some(&options))?;
    let place = dunce::canonicalize(&place).map_err(failed)?;
    let other = git2::Repository::open(&place)?;
    std::fs::write(place.join("login.rs"), "fn login() {\n    retry(3);\n}\n").map_err(failed)?;
    let mut index = other.index()?;
    index.add_path(Path::new("login.rs"))?;
    index.write()?;
    let tree = other.find_tree(index.write_tree()?)?;
    let sign = git2::Signature::now("Alera smoke", "smoke@example.invalid")?;
    let base = other.find_commit(base.id())?;
    let head = other.commit(Some("HEAD"), &sign, &sign, "fix: try the login again", &tree, &[&base])?;
    std::fs::write(place.join("login.rs"), "fn login() {\n    retry(5);\n}\n").map_err(failed)?;
    Ok(Repo { root, other: place, base: base.id().to_string(), head: head.to_string() })
}

fn catalog(repo: &Repo) -> RuntimeCatalog {
    let mut catalog = RuntimeCatalog::default();
    let project = |id: &str, name: &str, root: &Path| RuntimeProject {
        id: id.into(),
        name: name.into(),
        root: root.into(),
    };
    catalog.projects.push(project("p", "Alera", &repo.root));
    catalog.projects.push(project("q", "網站", &repo.root.join("elsewhere")));
    let places = [("w", "main", &repo.root, "main"), ("v", BRANCH, &repo.other, "feat/login-timeout")];
    catalog.workspaces.extend(places.map(|(id, name, path, branch)| RuntimeWorkspace {
        id: id.into(),
        project_id: "p".into(),
        name: name.into(),
        path: path.clone(),
        branch: Some(branch.into()),
        is_pinned: false,
        tag_names: Vec::new(),
        tag_ids: Vec::new(),
        section_id: None,
        parent_workspace_id: None,
        is_archived: false,
    }));
    catalog
}

/// The group chat as a Host reports it.
fn fill_room(panel: &mut NativeManagementPanel, cx: &mut Context<NativeManagementPanel>) {
    let work = json!({"id":"a","title":"登入逾時","state":"reported","projectId":"p",
        "workspaceId":"v","workspaceInstanceId":"i","workspaceName":BRANCH,
        "profileName":"Claude Code","tabId":"t","canBeTold":true});
    let mut messages = (1..=12)
        .map(|_| json!({"author":"user","authorName":"You","text":"請看一下登入的問題。\n\n它會逾時。"}))
        .collect::<Vec<_>>();
    messages.push(json!({"id":"report","author":"worker","authorId":"a","authorName":"Claude Code",
        "event":"reported","assignmentId":"a","text":"已完成：登入會再試三次。",
        "changes":{"files":[{"path":"login.rs","added":3,"removed":0}],"more":0,"shared":false}}));
    messages.push(json!({"id":"shown","author":"bot","authorId":"b","authorName":"組長",
        "text":"這是目前的分支。","showsWorktree":{"projectId":"p","workspaceId":"v",
        "workspaceInstanceId":"i","workspaceName":BRANCH}}));
    for (index, message) in messages.iter_mut().enumerate() {
        message["sequence"] = json!(index + 1);
        message["projectId"] = json!("p");
        message["createdAt"] = json!("2026-12-29T10:00:00Z");
        if message["id"].is_null() {
            message["id"] = json!(format!("m{index}"));
        }
    }
    let page = json!({"hasMore":false,"chats":[],"assignments":[work],"messages":messages});
    let rooms = json!({"rooms":[{"projectId":"p","name":"Alera"},{"projectId":"q","name":"網站"}]});
    let look = RoomLook {
        rooms: read_rooms(&rooms).unwrap(),
        state: RoomState::read(&json!({"room":{"workers":[],"features":["review"]}})),
        page: Some(Ok((Some(RoomPage::read(&page).unwrap()), None))),
        board: None,
        ended: Vec::new(),
    };
    panel.take_rooms(Ok(look), cx);
}

fn answer(repo: &Repo) -> Value {
    json!({"state":"ready","projectId":"p","projectName":"Alera","workspaceId":"v",
        "workspaceInstanceId":"i","workspaceName":BRANCH,"branch":"feat/login-timeout",
        "head":repo.head,"onBase":false,"base":{"name":"main","mergeBase":repo.base},
        "work":{"files":[{"path":"login.rs","added":3,"removed":0,"truncated":true,
            "diff":"@@ -0,0 +1,3 @@\n+fn login() {\n+    retry(3);\n+}\n"}],
            "more":2,"shared":true}})
}

/// Presses the button of a message.
fn press(
    room: &Entity<NativeManagementPanel>,
    message: &str,
    view: ReviewView,
    cx: &mut gpui::App,
) -> Result<(), String> {
    room.update(cx, |panel, cx| {
        let found = panel.rooms.page.messages.iter().find(|one| one.id == message);
        let target = panel.review_target(found.ok_or("no message")?).ok_or("no button")?;
        cx.emit(BotChatEvent::Review { target, view });
        Ok(())
    })
}

fn right_click(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (button, modifiers, click_count) = (gpui::MouseButton::Right, Default::default(), 1);
    window.dispatch_event(
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, modifiers, click_count }),
        cx,
    );
}

fn escape(window: &mut Window, cx: &mut gpui::App) {
    let key = gpui::Keystroke::parse("escape").unwrap();
    window.dispatch_keystroke(key, cx);
}

/// Whether a read is still going on. The Host of the fixture is missing, so
/// its answer is given here once the request has failed.
fn settled(entity: &Entity<Workbench>, repo: &Repo, cx: &mut gpui::App) -> bool {
    let Some((_, review)) = entity.read(cx).chat_files.reviews.last().cloned() else {
        return false;
    };
    if review.read(cx).loading {
        return false;
    }
    if review.read(cx).review.is_none() {
        let answer = answer(repo);
        review.update(cx, |review, cx| review.take(Some(&answer), cx));
        return false;
    }
    true
}

pub(crate) fn advance(
    step: usize,
    root: &Path,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    if step == 0 {
        let repo = second_worktree(root).map_err(|error| error.to_string())?;
        entity.update(cx, |view, cx| {
            view.settings_menu_locale = UiLocale::TraditionalChinese;
            view.project_tree_loading = true;
            view.runtime_catalog = Some(Arc::new(catalog(&repo)));
            let missing = root.join("review-smoke/no-such-cli.exe");
            let runtime = root.join("review-smoke/runtime");
            view.runtime_bridge = Some(RuntimeCliBridge::new(missing, runtime));
            view.bot_tabs.state.open(ROOM_TAB);
            cx.notify();
        });
        REPO.set(Some(repo));
        return Ok(true);
    }
    REPO.with_borrow(|repo| {
        let repo = repo.as_ref().ok_or("no repository")?;
        let done = run(step, repo, entity, window, cx)?;
        cx.refresh_windows();
        Ok(done)
    })
}

fn run(
    step: usize,
    repo: &Repo,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Result<bool, String> {
    let panel = |chat: &str, cx: &gpui::App| entity.read(cx).bot_tabs.panels.get(chat).cloned();
    let Some(room) = panel(ROOM_TAB, cx) else {
        // The first worktree that is shown comes in front of the chat.
        entity.update(cx, |view, cx| {
            view.bot_tabs.state.open(ROOM_TAB);
            cx.notify();
        });
        return Ok(false);
    };
    let review = entity.read(cx).chat_files.reviews.last().map(|(_, review)| review.clone());
    let shown = entity.read(cx).shown_chat_file();
    if (3..=12).contains(&step) {
        require(entity.read(cx).model.root() == repo.root, "looking changed the open worktree")?;
    }
    let viewer = review.as_ref().and_then(|review| review.read(cx).viewer.clone());
    match step {
        1 => {
            room.update(cx, |panel, cx| {
                fill_room(panel, cx);
            });
            let place = room.read(cx).open_place.clone();
            require(place.is_some(), "the title does not know the open worktree")?;
        }
        2 => {
            capture_window(window, "review-gpui-title-wide");
            capture_window(window, "review-gpui-buttons");
            let without = room.read(cx).rooms.page.messages[0].clone();
            require(room.read(cx).review_target(&without).is_none(), "an ordinary message has buttons")?;
            press(&room, "report", ReviewView::Changes, cx)?;
            // Someone reads further up.
            let (item_ix, offset_in_item) = (4, px(20.));
            room.read(cx).rooms.rows.scroll_to(gpui::ListOffset { item_ix, offset_in_item });
        }
        3 => {
            if shown.is_none() || !settled(entity, repo, cx) {
                return Ok(false);
            }
            let Some((_, viewer)) = viewer else {
                return Ok(false);
            };
            let viewer = viewer.read(cx);
            require(viewer.read_only_view && viewer.runtime_bridge.is_none(), "the view can write")?;
            let Some(tab) = viewer.git_branch_range_tabs.first() else {
                return Ok(false);
            };
            let Some(files) = tab.smoke_files()? else {
                return Ok(false);
            };
            require(files == ["login.rs"], &format!("other files changed: {files:?}"))?;
        }
        4 => {
            capture_window(window, "review-gpui-changes");
            review.unwrap().update(cx, |review, cx| review.choose(ReviewScope::Uncommitted, cx));
        }
        5 | 6 => {
            let Some((_, viewer)) = viewer else {
                return Ok(false);
            };
            let owner = review.unwrap();
            let id = if step == 5 { owner.read(cx).working } else { owner.read(cx).work };
            let tab = id.and_then(|id| viewer.read(cx).working_diffs.get(id));
            let Some(text) = tab.and_then(|tab| tab.view.mcp_text()) else {
                return Ok(false);
            };
            let wanted = if step == 5 { "+    retry(5);" } else { "+    retry(3);" };
            require(text.contains(wanted), &format!("the wrong difference is shown: {text}"))?;
        }
        7 => {
            let name = "review-gpui-changes-work";
            capture_window(window, name);
            require(review.unwrap().read(cx).scope == ReviewScope::Work, "another scope is shown")?;
            press(&room, "shown", ReviewView::Graph, cx)?;
            window.resize(gpui::size(px(1500.), px(800.)));
        }
        8 => {
            if !settled(entity, repo, cx) || viewer.is_none() {
                return Ok(false);
            }
            let (_, viewer) = viewer.unwrap();
            let viewer = viewer.read(cx);
            require(entity.read(cx).chat_files.reviews.len() == 2, "the second tab is missing")?;
            if viewer.git_history.is_none() {
                return Ok(false);
            }
        }
        9 => {
            capture_window(window, "review-gpui-graph");
            // The row of the newest commit.
            right_click(gpui::point(window.viewport_size().width * 0.5, px(159.)), window, cx);
        }
        10 => {
            capture_window(window, "review-gpui-graph-menu");
            escape(window, cx);
            // The same button leads to the same tab.
            press(&room, "report", ReviewView::Changes, cx)?;
        }
        11 => {
            require(entity.read(cx).chat_files.reviews.len() == 2, "the tab was opened twice")?;
            require(shown == Some(1), "the open tab is not in front")?;
            let mut gone = answer(repo);
            gone["state"] = json!("gone");
            entity.update(cx, |view, cx| {
                let first = view.chat_files.reviews[0].1.clone();
                first.update(cx, |review, cx| review.take(Some(&gone), cx));
            });
        }
        12 => {
            capture_window(window, "review-gpui-gone");
            entity.update(cx, |view, cx| {
                view.close_mixed_tab_shortcut(&CloseMixedTab, window, cx);
                view.close_chat_file(2, cx);
                require(view.bot_chat_shown(), "closing does not lead back to the chat")?;
                require(view.chat_files.reviews.is_empty(), "a closed tab is kept")?;
                cx.notify();
                Ok::<_, String>(())
            })?;
            window.draw(cx).clear(cx);
            let place = room.read(cx).rooms.rows.logical_scroll_top();
            require(place.item_ix == 4, &format!("the chat is at another place: {}", place.item_ix))?;
            entity.update(cx, |view, _| view.bot_tabs.state.open(CHAT));
        }
        13 => {
            let Some(chat) = panel(CHAT, cx) else {
                return Ok(false);
            };
            chat.update(cx, |panel, cx| {
                fill_chat(panel, false);
                write(panel, "看一下 #ale", cx)?;
                require(panel.completion(cx).is_none(), "an older Host is offered projects")?;
                fill_chat(panel, true);
                cx.notify();
                Ok::<_, String>(())
            })?;
        }
        14 => {
            let chat = panel(CHAT, cx).ok_or("no chat")?;
            chat.update(cx, |panel, cx| {
                fill_chat(panel, true);
                cx.notify();
            });
            window.draw(cx).clear(cx);
            capture_window(window, "review-gpui-project-list");
            chat.update(cx, |panel, cx| {
                require(panel.accept_completion(None, window, cx), "no project is offered")?;
                let prompt = panel.draft_prompt(CHAT, cx).ok_or("no draft")?;
                require(prompt.text == "看一下 ", "the word stays in the message")?;
                require(prompt.request()["projectId"] == "p", "the project is not sent")?;
                write(panel, "看一下登入", cx)
            })?;
        }
        15 => {
            let chat = panel(CHAT, cx).ok_or("no chat")?;
            chat.update(cx, |panel, cx| {
                fill_chat(panel, true);
                let project = ChatProject { id: "q".into(), name: "網站".into() };
                let text = "接著看首頁".into();
                let prompt = prompt_queue::Prompt { text, project: Some(project), ..Default::default() };
                panel.local.get_mut(CHAT).unwrap().chat.queue.push(prompt);
                cx.notify();
            });
        }
        16 => {
            capture_window(window, "review-gpui-project-chip");
            entity.update(cx, |view, cx| {
                view.bot_tabs.state.open(ROOM_TAB);
                view.open_reviewed_worktree("v", cx);
                require(view.model.root() == repo.other, "it does not go to the worktree")?;
                require(!view.bot_chat_visible(), "the chat still covers the worktree")?;
                view.project_tree_loading = true;
                view.runtime_catalog = Some(Arc::new(catalog(repo)));
                view.bot_tabs.state.open(ROOM_TAB);
                cx.notify();
                Ok::<_, String>(())
            })?;
            window.resize(gpui::size(px(760.), px(700.)));
        }
        _ => {
            let open = room.read(cx).open_place.clone();
            let found = open_place::OpenPlace::find(&catalog(repo), &repo.other);
            if open != found {
                // Going there reads the list from the Host, which is missing.
                entity.update(cx, |view, cx| {
                    view.runtime_catalog = Some(Arc::new(catalog(repo)));
                    cx.notify();
                });
                return Ok(false);
            }
            room.update(cx, fill_room);
            window.draw(cx).clear(cx);
            capture_window(window, "review-gpui-title-narrow");
            // The fixture knows only its own folder.
            entity.update(cx, |view, cx| view.switch_workspace(repo.root.clone(), cx));
            let _ = std::fs::remove_dir_all(&repo.other);
            println!("CHAT_REVIEW_PASS");
        }
    }
    if step == 5 {
        capture_window(window, "review-gpui-changes-uncommitted");
        let review = entity.read(cx).chat_files.reviews[0].1.clone();
        review.update(cx, |review, cx| review.choose(ReviewScope::Work, cx));
    }
    Ok(true)
}

fn write(
    panel: &mut NativeManagementPanel,
    text: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> Result<(), String> {
    let draft = panel.local.get(CHAT).ok_or("no draft")?.draft.clone();
    draft.update(cx, |input, cx| input.set_query(text, cx));
    Ok(())
}

fn fill_chat(panel: &mut NativeManagementPanel, takes_project: bool) {
    let row = |cursor: u64, kind, text: &str| ManagementMessage {
        key: format!("{GENERATION}:{cursor}"),
        kind,
        text: text.into(),
        ..Default::default()
    };
    let mut asked = row(1, "You", "登入為什麼會逾時？");
    asked.project = Some(("p".into(), "Alera".into()));
    panel.messages = Arc::new(vec![asked, row(2, "Agent", "伺服器太慢時沒有再試。")]);
    panel.error = None;
    panel.fresh = true;
    panel.set_view(json!({"chatVersion":1,"canResume":true,
        "record":{"id":CHAT,"title":"登入","provider":"claude","archived":false,"mcpEnabled":true},
        "live":{"phase":"running","turnId":"t","generation":GENERATION,"managementSessionId":CHAT,
            "takesProject":takes_project}}));
}
