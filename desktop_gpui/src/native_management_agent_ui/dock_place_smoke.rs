//! Hidden-window test: what the small window shows first, and where the
//! keyboard is when it opens and closes.
use super::{chat_smoke::*, dock_place::DockPlace, *};
use alera_gpui_desktop::management_bot_tabs::{load_dock_chat, ROOM_TAB};
use std::cell::RefCell;

thread_local! {
    static DIRECTORY: RefCell<Option<tempfile::TempDir>> = const { RefCell::new(None) };
    static ELSEWHERE: RefCell<Option<gpui::FocusHandle>> = const { RefCell::new(None) };
}

fn start(panel: &mut NativeManagementPanel, directory: &Path) {
    panel.center = false;
    panel.open = false;
    panel.rooms.open = None;
    panel.dock_place = DockPlace::load(directory.to_owned());
}

fn dock_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let directory = DIRECTORY.with_borrow_mut(|directory| {
        let directory = directory.get_or_insert_with(|| tempfile::tempdir().unwrap());
        directory.path().to_owned()
    });
    let focused = window.focused(cx);
    page.update(cx, |panel, cx| {
        let mut check = |ok: bool, name| {
            if !ok {
                failures.push(name);
            }
        };
        match step {
            0 => {
                start(panel, &directory);
                // Anything outside of the window.
                let before = cx.focus_handle();
                window.focus(&before, cx);
                ELSEWHERE.set(Some(before));
                panel.toggle_with_keyboard(window, cx);
                check(panel.in_room(), "the group chat is not shown at first");
                check(!directory.join("management-dock-gpui-v1.json").exists(), "nobody chose it");
            }
            1 => {
                let draft = panel.room_draft().unwrap().clone();
                check(
                    focused == Some(draft.read(cx).focus_handle(cx)),
                    "the caret is not in the message",
                );
                draft.update(cx, |input, cx| input.set_query("half", cx));
                panel.toggle_with_keyboard(window, cx);
                check(!panel.open, "the same key does not close it");
            }
            2 => {
                check(
                    ELSEWHERE.with_borrow(|before| focused == *before),
                    "the keyboard did not go back",
                );
                panel.toggle_with_keyboard(window, cx);
                let draft = panel.room_draft().unwrap().read(cx);
                check(draft.query() == "half", "the message being written is gone");
                panel.open_room(None, cx);
                panel.select(Some(CHAT.into()), cx);
                check(load_dock_chat(&directory) == CHAT, "the choice was not kept");
            }
            3 => {
                // The app starts again.
                start(panel, &directory);
                panel.toggle_with_keyboard(window, cx);
                check(
                    !panel.in_room() && panel.selected.as_deref() == Some(CHAT),
                    "the last conversation did not come back",
                );
            }
            4 => {
                let draft = panel.local[CHAT].draft.read(cx).focus_handle(cx);
                check(focused == Some(draft), "the caret is not in its message");
                panel.leave_lost_chat(cx);
                check(panel.in_room(), "a lost conversation does not lead to the group");
            }
            _ => check(
                load_dock_chat(&directory) == ROOM_TAB,
                "the group chat was not kept",
            ),
        }
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_dock_place_hidden_window() {
    run_steps("dock-place", 6, view("ready"), transcript(), dock_step);
}
