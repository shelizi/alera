//! Real Workbench switches between two workspaces with unsaved buffers and
//! unfinished terminal creates. No Runtime Host or user state is contacted.
use super::*;
use alera_gpui_desktop::terminal::RegisteredHostWorkspace;

fn require(ok: bool, message: impl Into<String>) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message.into()) }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(crate) fn run(
    root: &Path,
    entity: &Entity<Workbench>,
    cx: &mut App,
) -> Result<(), String> {
    let scratch = root.with_extension("workspace-switch");
    std::fs::create_dir_all(scratch.join("other")).map_err(text)?;
    let result = switch(root, &scratch, entity, cx);
    let removed = std::fs::remove_dir_all(&scratch).map_err(text);
    result.and(removed)
}

fn switch(root: &Path, scratch: &Path, entity: &Entity<Workbench>, cx: &mut App) -> Result<(), String> {
    let root = dunce::canonicalize(root).map_err(text)?;
    let other = dunce::canonicalize(scratch.join("other")).map_err(text)?;
    let edited = other.join("edited.txt");
    std::fs::write(&edited, "disk").map_err(text)?;
    let store = PreviewSessionStore::new(scratch.join("state"));
    entity.update(cx, |view, cx| {
        require(
            view.session_store.is_none() && view.runtime_bridge.is_none(),
            "workspace switch fixture not isolated",
        )?;
        view.session_store = Some(store.clone());
        view.switch_workspace(other.clone(), cx);
        require(view.model.root() == other, "could not open the second workspace")?;

        view.mcp_host_workspaces = vec![
            RegisteredHostWorkspace {
                id: "first".into(),
                path: root.clone(),
            },
            RegisteredHostWorkspace {
                id: "second".into(),
                path: other.clone(),
            },
        ];
        require(
            !view.shows_mcp_workspace("first") && view.shows_mcp_workspace("second"),
            "MCP creation should only select from the caller's displayed workspace",
        )?;
        view.global_agent_maximized = true;
        require(
            !view.shows_mcp_workspace("second"),
            "MCP creation should leave the maximized Agent view in place",
        )?;
        view.global_agent_maximized = false;
        view.mcp_host_workspaces.clear();

        view.open_restored_file(&other, &edited, cx).map_err(text)?;
        let editor = view.editor.clone().ok_or("editor missing")?;
        // A file opens with the caret at its start.
        editor.update(cx, |editor, cx| editor.smoke_type("unsaved ", cx));
        require(view.editor_dirty(cx), "fixture edit is not dirty")?;
        view.switch_workspace(root.clone(), cx);
        require(view.model.root() == root, format!("unsaved file blocked the switch: {}", view.model.status()))?;
        require(!view.editor_dirty(cx), "unsaved buffer leaked into another workspace")?;
        require(std::fs::read_to_string(&edited).map_err(text)? == "disk", "switching wrote the file")?;
        view.switch_workspace(other.clone(), cx);
        let editor = view.editor.clone().ok_or("unsaved file was not reopened")?;
        require(
            editor.read(cx).document().path() == Some(edited.as_path())
                && editor.read(cx).document().content() == "unsaved disk"
                && view.editor_dirty(cx),
            "unsaved text was lost",
        )?;
        println!("WORKSPACE_SWITCH_PASS unsaved file never blocks switching and returns intact");

        let reserve = |view: &mut Workbench| -> Result<u64, String> {
            view.terminal_create_journal = Some(store.reserve_host_create(&other, None).map_err(text)?);
            view.terminal_create_flow.start_request().ok_or_else(|| "create already active".into())
        };
        let request = reserve(view)?;
        let created = alera_gpui_desktop::terminal::CreatedHostTerminal {
            handle: "term-1".into(), workspace_id: "ws-1".into(), tab_id: "tab-1".into(),
        };
        require(view.terminal_create_flow.finish_request(request, created), "create refused")?;
        view.switch_workspace(root.clone(), cx);
        view.switch_workspace(other.clone(), cx);
        require(
            !view.terminal_create_flow.is_active()
                && store.pending_host_create(&other).map_err(text)?.is_none(),
            "an answered create came back as interrupted",
        )?;
        println!("WORKSPACE_SWITCH_PASS leaving before confirmation does not block new terminals");

        let request = reserve(view)?;
        view.terminal_create_flow.mark_request_outcome_unknown(request);
        let target = PaneAttachGuard::capture(view.workspace_generation, PaneSlot::Primary, &view.mixed_panes)
            .ok_or("primary pane missing")?;
        view.create_host_terminal_in_pane(target, cx);
        require(view.queued_terminal_creates.len() == 1, "new terminal was refused instead of queued")?;
        view.drain_queued_terminal_creates(false, cx);
        require(
            view.queued_terminal_creates.len() == 1 && view.terminal_create_flow.is_active(),
            "queued create ran before the Host session list was checked",
        )?;
        view.terminal_create_inventory_verified = true;
        view.drain_queued_terminal_creates(false, cx);
        require(
            view.queued_terminal_creates.is_empty()
                && !view.terminal_create_flow.is_active()
                && store.pending_host_create(&other).map_err(text)?.is_none()
                && view.model.status().contains("New Terminal unavailable"),
            format!("queued create did not start: {}", view.model.status()),
        )?;
        println!("WORKSPACE_SWITCH_PASS queued terminal starts once the earlier create is settled");
        view.switch_workspace(root.clone(), cx);
        view.session_store = None;
        Ok(())
    })
}
