// Included by the isolated debug Workbench smoke runner. Banner buttons are
// clicked at their laid-out locations; no Host or phone is involved.
fn advance_mobile_driver_ui(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    const DRIVEN: &str = "mobile-driver-terminal";
    const WORKSPACE: &str = "mobile-driver-fixture";
    const HEADER: &str = "mobile-driver-Primary-header";
    const ACTIONS: &str = "mobile-driver-Primary-actions";
    const CHIP: &str = "mobile-driver-Primary-chip";
    let grid = |view: &Workbench| view.terminals.active().map(|tab| tab.screen.dimensions());
    let type_key = |entity: &Entity<Workbench>, cx: &mut App| {
        entity.update(cx, |view, cx| view.enqueue_terminal_text_for_pane(PaneSlot::Primary, "x".into(), cx))
    };
    match step {
        0 => {
            require(entity.read(cx).runtime_bridge.is_none(), "mobile driver fixture not isolated")?;
            entity.update(cx, |view, cx| {
                view.terminals.update_sessions(vec![TerminalSession {
                    handle: DRIVEN.into(), workspace_id: WORKSPACE.into(),
                    tab_id: "tab-driven".into(), running: true,
                    agent_type: None, agent_state: None, interrupted: false,
                    agent_state_started_at: None, agent_updated_at: None,
                    agent_context: None, builtin_mcp_status: None, shell_family: None, awaits_confirmation: false, display_agent_type: None,
                }]);
                view.select_terminal(DRIVEN.into(), cx);
                let text = b"desktop output\r\n";
                assert!(view.terminals.apply_stream_snapshot(DRIVEN, WORKSPACE, "tab-driven",
                    text.len() as u64, 12, 80, text));
                view.terminals.view_mode = TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(0).unwrap());
                view.focus_mixed_tab(&identity, window, cx);
                view.terminal_drivers.set("another-terminal", Some("Pixel 9".into()));
                view.apply_terminal_driver_change(DRIVEN, Some("Pixel 9".into()), Some((48, 22)));
                cx.notify();
            });
        }
        1 => {
            require(grid(entity.read(cx)) == Some((22, 48)), "grid must follow the phone viewport")?;
            require(!type_key(entity, cx) && entity.read(cx).terminal_key_queue.is_empty(),
                "desktop typed into a phone-driven terminal")?;
            if !click_replace_control(HEADER, "collapse", window, cx)? { return Ok(false); }
        }
        2 => {
            require(entity.read(cx).terminal_drivers.is_collapsed(DRIVEN), "Collapse did nothing")?;
            if !click_replace_control(CHIP, "expand", window, cx)? { return Ok(false); }
        }
        3 => {
            require(!entity.read(cx).terminal_drivers.is_collapsed(DRIVEN), "Expand did nothing")?;
            // Both buttons fit, and without a Host the terminal stays locked.
            if native_git_compare_viewport::smoke_toolbar_bounds(ACTIONS, "take-back-all").is_none()
                || !click_replace_control(ACTIONS, "take-back", window, cx)? { return Ok(false); }
        }
        4 => {
            let view = entity.read(cx);
            require(view.terminal_drivers.is_mobile_driven(DRIVEN), "unlocked without the Host")?;
            if !view.terminal_input.read(cx).focus_handle(cx).is_focused(window) { return Ok(false); }
            entity.update(cx, |view, cx| {
                view.apply_terminal_driver_change(DRIVEN, None, Some((80, 12)));
                cx.notify();
            });
        }
        5 => {
            require(grid(entity.read(cx)) == Some((12, 80)), "release must restore the desktop grid")?;
            require(type_key(entity, cx), "desktop input stayed locked after release")?;
            fixture.verify_untouched()?;
            println!("MOBILE_DRIVER_UI_PASS lock, collapse, expand, take back and release");
        }
        _ => return Err("unexpected mobile driver UI step".into()),
    }
    Ok(true)
}
