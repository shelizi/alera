//! The chats cover the real Workbench until something of the workspace is
//! opened or selected, also when it already was the selected one below.
use super::*;
use alera_gpui_desktop::management_bot_tabs::ROOM_TAB;

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

pub(crate) fn run(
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
            view.bot_tabs.state.open(ROOM_TAB, "");
            open(view, window, cx);
            require(!view.bot_chat_visible(), &format!("the chat still covers {name}"))?;
            println!("CHAT_COVER_PASS {name}");
        }
        Ok(())
    })
}
