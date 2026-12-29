//! The chats cover the real Workbench until something of the workspace is
//! opened or selected, also when it already was the selected one below.
use super::*;
use crate::native_chat_file_ui::ChatFileLink;
use alera_gpui_desktop::management_bot_tabs::ROOM_TAB;

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

fn run(
    root: &Path, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App,
) -> Result<(), String> {
    let text = |error: std::io::Error| error.to_string();
    let root = dunce::canonicalize(root).map_err(text)?;
    std::fs::create_dir_all(root.join(".git/info")).map_err(text)?;
    std::fs::write(root.join(".git/info/exclude"), "chat-cover/\n").map_err(text)?;
    std::fs::create_dir_all(root.join("chat-cover")).map_err(text)?;
    let (code, notes) = (root.join("chat-cover/one.rs"), root.join("chat-cover/notes.md"));
    std::fs::write(&code, "fn one() {}\n").map_err(text)?;
    std::fs::write(&notes, "# Notes\n").map_err(text)?;
    entity.update(cx, |view, cx| {
        require(view.runtime_bridge.is_none(), "fixture not isolated")?;
        type Open<'a> = &'a dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>);
        let file = |path: &PathBuf| {
            let path = path.clone();
            move |view: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                view.click_explorer_file(&path, false, window, cx);
            }
        };
        let (code_file, notes_file) = (file(&code), file(&notes));
        let same_tab = |view: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
            let pane = view.mixed_panes.focused_pane();
            let active = view.mixed_panes.active_in(pane).cloned().expect("a tab is open");
            view.focus_mixed_tab(&active, window, cx);
        };
        let working = |view: &mut Workbench, _: &mut Window, cx: &mut Context<Workbench>| {
            let _ = view.open_main_working_editor_path(&code, cx);
        };
        let worktree = |view: &mut Workbench, _: &mut Window, cx: &mut Context<Workbench>| {
            view.switch_workspace(root.clone(), cx);
        };
        let scratch = |view: &mut Workbench, _: &mut Window, cx: &mut Context<Workbench>| {
            view.new_editor(cx);
        };
        let cases: [(&str, Open); 8] = [
            ("a file", &code_file),
            ("the file that is open", &code_file),
            ("the tab that is selected", &same_tab),
            ("the open file from Git", &working),
            ("the worktree that is active", &worktree),
            ("Markdown", &notes_file),
            ("the Markdown that is open", &notes_file),
            ("a new file", &scratch),
        ];
        for (name, open) in cases {
            view.bot_tabs.state.open(ROOM_TAB);
            open(view, window, cx);
            require(!view.bot_chat_visible(), &format!("the chat still covers {name}"))?;
            println!("CHAT_COVER_PASS {name}");
        }
        Ok(())
    })
}

pub(crate) const STEPS: usize = 12;
const MISSING_CLI: &str = "chat-cover/no-such-cli.exe";

/// The chat tab in the real rows of tabs, for one pane and for two.
pub(crate) fn advance(
    step: usize, root: &Path, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    let click = |position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App| {
        let (button, modifiers, click_count) = (gpui::MouseButton::Left, Default::default(), 1);
        window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position, pressed_button: None, modifiers,
        }), cx);
        window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            button, position, modifiers, click_count, first_mouse: false,
        }), cx);
        window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            button, position, modifiers, click_count,
        }), cx);
    };
    let covered = entity.read(cx).bot_chat_visible();
    if (1..=5).contains(&step) {
        native_management_agent_ui::capture_window(window, &format!("chat-tab-{step}"));
    }
    match step {
        0 => {
            run(root, entity, window, cx)?;
            entity.update(cx, |view, cx| {
                let runtime = root.join("chat-cover/runtime");
                view.runtime_bridge = Some(RuntimeCliBridge::new(root.join(MISSING_CLI), runtime));
                cx.notify();
            });
        }
        1 => {
            require(!covered, "the chat covers the last file at the start")?;
            FIRST.set(Some(chat_tab_at()?));
            click(FIRST.get().unwrap(), window, cx);
        }
        2 => {
            require(covered, "a click on the chat tab does not show the chat")?;
            entity.update(cx, |view, cx| {
                view.close_mixed_tab_shortcut(&CloseMixedTab, window, cx);
                require(view.bot_chat_visible(), "the chat tab was closed")?;
                view.select_mixed_tab_shortcut(TabShortcut::Number(1), window, cx);
                require(!view.bot_chat_visible(), "a key for a tab leaves the chat there")?;
                // Two panes, the second one at the left.
                let tabs = view.mixed_panes.tabs_in(PaneSlot::Primary).to_vec();
                let moved = view.transfer_editor_to_pane(tabs.last().unwrap(), PaneSlot::Secondary, cx);
                require(moved, "the tab did not move to the second pane")?;
                view.mixed_panes.set_direction(PaneDirection::Left);
                cx.notify();
                Ok::<_, String>(())
            })?;
        }
        3 => {
            require(entity.read(cx).mixed_panes.has_secondary(), "the split is gone")?;
            let tab = chat_tab_at()?;
            require(FIRST.get() == Some(tab), "the chat tab has moved")?;
            click(tab, window, cx);
        }
        4 => {
            require(covered, "the chat tab of two panes does not show the chat")?;
            entity.update(cx, |view, cx| {
                view.mixed_panes.set_direction(PaneDirection::Up);
                cx.notify();
            });
        }
        5 => {
            require(covered, "another split hides the chat")?;
            require(FIRST.get() == Some(chat_tab_at()?), "the chat tab is not in the upper pane")?;
            let picture = outside(root, "picture.bmp")?;
            entity.update(cx, |view, cx| view.open_chat_file(picture, cx));
        }
        _ => return files(step, root, entity, window, cx),
    }
    Ok(true)
}

/// A file that belongs to no worktree.
fn outside(root: &Path, name: &str) -> Result<ChatFileLink, String> {
    let folder = root.parent().ok_or("no folder")?.join("chat-files");
    let text = |error: std::io::Error| error.to_string();
    std::fs::create_dir_all(&folder).map_err(text)?;
    let path = folder.join(name);
    if name == "picture.bmp" {
        let (width, height) = (320_u32, 200_u32);
        let mut bytes = b"BM".to_vec();
        for value in [54 + width * height * 3, 0, 54, 40, width, height, 0x18_0001, 0, 0, 0, 0, 0, 0] {
            bytes.extend(value.to_le_bytes());
        }
        for at in 0..width * height {
            let (x, y) = (at % width, at / width);
            bytes.extend([(x * 255 / width) as u8, (y * 255 / height) as u8, 120]);
        }
        std::fs::write(&path, bytes).map_err(text)?;
    } else if name != "gone.txt" {
        std::fs::write(&path, "fn main() {\n    println!(\"hello\");\n}\n").map_err(text)?;
    }
    Ok(ChatFileLink { name: name.into(), path: Some(path), picture: None, spot: None })
}

/// Files of messages in tabs beside the chat, and the way back.
fn files(
    step: usize, root: &Path, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    let shown = entity.read(cx).shown_chat_file();
    let capture = |window: &Window, name| native_management_agent_ui::capture_window(window, name);
    entity.update(cx, |view, cx| {
        match step {
            6 => {
                if shown.is_none() {
                    return Ok(false);
                }
                require(!view.bot_chat_shown(), "the chat counts as shown behind a file")?;
                // Its picture is read off this thread.
                view.open_chat_file(outside(root, "main.rs")?, cx);
            }
            7 => {
                if shown != Some(2) {
                    return Ok(false);
                }
                view.show_chat_file_tab(1, cx);
                view.open_chat_file(outside(root, "gone.txt")?, cx);
            }
            8 => {
                capture(window, "chat-file-picture");
                require(shown == Some(1) && view.chat_files.tabs.len() == 2, "a missing file has a tab")?;
                view.show_chat_file_tab(2, cx);
            }
            9 => {
                capture(window, "chat-file-text");
                let path = root.join("chat-cover/one.rs");
                let link = ChatFileLink { name: "one.rs".into(), path: Some(path), picture: None, spot: None };
                view.open_chat_file(link, cx);
            }
            10 => {
                if view.bot_chat_visible() {
                    return Ok(false);
                }
                let pane = view.mixed_panes.focused_pane();
                let active = view.mixed_panes.active_in(pane).cloned().ok_or("no tab is open")?;
                require(view.chat_files.tabs.len() == 2, "a file of a worktree has two tabs")?;
                view.request_close_tabs(vec![active], window, cx);
            }
            _ => {
                if shown.is_none() {
                    return Ok(false);
                }
                require(shown == Some(2), "closing the tab does not lead back")?;
                view.close_chat_file(1, cx);
                require(view.shown_chat_file() == Some(2), "closing another file changes the place")?;
                view.close_mixed_tab_shortcut(&CloseMixedTab, window, cx);
                require(view.bot_chat_shown(), "the last file does not lead back to the chat")?;
                println!("CHAT_COVER_PASS files of messages");
            }
        }
        cx.notify();
        Ok(true)
    })
}

thread_local! {
    static FIRST: std::cell::Cell<Option<gpui::Point<gpui::Pixels>>> = const { std::cell::Cell::new(None) };
    static PLACE: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>> = const { std::cell::Cell::new(None) };
}

/// Notes where the chat tab was drawn.
pub(crate) fn note_place(tab: impl IntoElement) -> gpui::Div {
    let note = gpui::canvas(|_, _, _| (), |bounds, _, _, _| PLACE.set(Some(bounds)));
    div().relative().child(tab).child(note.absolute().size_full().top_0().left_0())
}

pub(crate) fn chat_tab_at() -> Result<gpui::Point<gpui::Pixels>, String> {
    PLACE.take().map(|place| place.center()).ok_or_else(|| "the chat tab was not drawn".into())
}
