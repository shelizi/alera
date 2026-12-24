// Included by the isolated debug Workbench smoke runner. Every toolbar
// action is dispatched at its actual laid-out location.
fn advance_terminal_search_ui(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    use crate::native_terminal_tools_ui::TerminalToolKind;
    const FIRST: &str = "terminal-search-first";
    const SECOND: &str = "terminal-search-second";
    const WORKSPACE: &str = "terminal-search-fixture";
    let view = entity.read(cx);
    let state = view.terminal_search_smoke_state(cx);
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "terminal search fixture not isolated")?;
            let session = |handle: &str| TerminalSession {
                handle: handle.into(), workspace_id: WORKSPACE.into(),
                tab_id: format!("tab-{handle}"), running: true,
                agent_type: None, agent_state: None, interrupted: false,
                agent_state_started_at: None, agent_updated_at: None,
                agent_context: None, builtin_mcp_status: None, display_agent_type: None,
            };
            entity.update(cx, |view, cx| {
                view.terminals.update_sessions(vec![session(FIRST), session(SECOND)]);
                for (handle, text) in [
                    (FIRST, "older needle\r\nmiddle row\r\nnewer needle\r\n"),
                    (SECOND, "foreign needle\r\n"),
                ] {
                    view.select_terminal(handle.into(), cx);
                    assert!(view.terminals.apply_stream_snapshot(handle, WORKSPACE,
                        &format!("tab-{handle}"), text.len() as u64, 12, 80, text.as_bytes()));
                }
                view.select_terminal(FIRST.into(), cx);
                view.terminals.view_mode = TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                let index = view.terminals.tabs.iter().position(|tab| tab.handle == FIRST).unwrap();
                let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(index).unwrap());
                view.focus_mixed_tab(&identity, window, cx);
                cx.notify();
            });
        }
        1 => {
            if !window.is_window_active() || !view.terminal_input.read(cx).focus_handle(cx).is_focused(window) {
                return Ok(false);
            }
            require(view.terminals.active().is_some_and(|tab| tab.handle == FIRST),
                "initial search must belong to first terminal")?;
            entity.update(cx, |view, cx| view.open_terminal_tool(TerminalToolKind::Search, window, cx));
        }
        2 => {
            let state = state.ok_or("search overlay did not open")?;
            if !state.input.read(cx).focus_handle(cx).is_focused(window) { return Ok(false); }
            require(state.hits == 0 && state.input.read(cx).query().is_empty(),
                "new search must begin empty")?;
            require(state.input.update(cx, |input, cx| input.set_query("needle", cx)),
                "search query rejected")?;
        }
        3 => {
            let state = state.ok_or("search overlay disappeared")?;
            if !state.fresh || state.scanned_query != "needle" { return Ok(false); }
            require(state.hits == 2 && state.selected == 1 && state.highlight.is_some(),
                "initial scan must select newest of exactly two matches")?;
            if !click_replace_control(&format!("terminal-search-actions-{}", state.ticket),
                "previous", window, cx)? { return Ok(false); }
        }
        4 => {
            let state = state.ok_or("search disappeared after Previous")?;
            require(state.selected == 0 && state.highlight.is_some(),
                "painted Previous button did not reveal earlier match")?;
            if !click_replace_control(&format!("terminal-search-actions-{}", state.ticket),
                "next", window, cx)? { return Ok(false); }
        }
        5 => {
            let state = state.ok_or("search disappeared after Next")?;
            require(state.selected == 1 && state.highlight.is_some(),
                "painted Next button did not reveal newest match")?;
            // Exercise the real native single-line widget, not a synthetic
            // committed query masquerading as IME preedit.
            let native = state.input.read(cx).smoke_single_state().ok_or("native search widget absent")?;
            state.input.update(cx, |input, cx| input.focus_native_form(window, cx));
            native.update(cx, |native, cx| gpui::EntityInputHandler::replace_and_mark_text_in_range(
                native, Some(0..6), "\u{310b}", None, window, cx));
        }
        6 => {
            let state = state.ok_or("search disappeared during composition")?;
            if !state.input.read(cx).composing() { return Ok(false); }
            require(!state.fresh && state.highlight.is_none() && state.selected == 1,
                "provisional native text must hide old highlight and retain the selected match")?;
            if !click_replace_control(&format!("terminal-search-actions-{}", state.ticket),
                "previous", window, cx)? { return Ok(false); }
        }
        7 => {
            let state = state.ok_or("search closed while composing")?;
            require(state.input.read(cx).composing() && state.selected == 1,
                "disabled navigation acted during native preedit")?;
            let native = state.input.read(cx).smoke_single_state().ok_or("native search widget absent")?;
            native.update(cx, |native, cx| gpui::EntityInputHandler::replace_text_in_range(
                native, None, "middle", window, cx));
            println!("TERMINAL_SEARCH_UI_PASS painted navigation and provisional native text isolation");
        }
        8 => {
            let state = state.ok_or("search disappeared after commit")?;
            if !state.fresh || state.scanned_query != "middle" { return Ok(false); }
            require(state.hits == 1 && state.highlight.is_some(),
                "committed search must discard the old two-match result")?;
            if !click_replace_control(&format!("terminal-search-input-{}", state.ticket),
                "clear", window, cx)? { return Ok(false); }
        }
        9 => {
            let state = state.ok_or("Clear closed search overlay")?;
            let input = state.input.read(cx);
            require(input.query().is_empty() && state.hits == 0
                && state.highlight.is_none() && input.focus_handle(cx).is_focused(window),
                &format!("painted Clear must reset results and restore search focus: query={:?} scanned={:?} hits={} highlight={:?} focused={} fresh={} composing={}",
                    input.query(), state.scanned_query, state.hits, state.highlight,
                    input.focus_handle(cx).is_focused(window), state.fresh, input.composing()))?;
            println!("TERMINAL_SEARCH_UI_PASS Clear retains overlay and restores input focus");
            require(state.input.update(cx, |input, cx| input.set_query("needle", cx)),
                "repeat search rejected")?;
            let pending = entity.read(cx).terminal_search_smoke_state(cx).ok_or("pending search absent")?;
            require(pending.highlight.is_none() && !pending.fresh,
                "debounced query must not paint stale highlights")?;
        }
        10 => {
            let state = state.ok_or("repeat search disappeared")?;
            if !state.fresh || state.scanned_query != "needle" { return Ok(false); }
            require(state.hits == 2, "repeat search did not restore two results")?;
            entity.update(cx, |view, cx| {
                assert!(view.terminals.apply_stream_output(FIRST, WORKSPACE,
                    &format!("tab-{FIRST}"), b"third needle\r\n"));
                cx.notify();
            });
        }
        11 => {
            let state = state.ok_or("search disappeared on live output")?;
            require(!state.fresh && state.highlight.is_none() && state.hits == 2,
                "live output must invalidate old coordinates")?;
            if !click_replace_control(&format!("terminal-search-actions-{}", state.ticket),
                "previous", window, cx)? { return Ok(false); }
        }
        12 => {
            let state = state.ok_or("search disappeared after stale navigation")?;
            require(!state.fresh && state.selected == 1 && state.hits == 2,
                "stale Previous must remain disabled")?;
            if !click_replace_control(&format!("terminal-search-actions-{}", state.ticket),
                "refresh", window, cx)? { return Ok(false); }
        }
        13 => {
            let state = state.ok_or("search disappeared after Refresh")?;
            require(state.fresh && state.hits == 3 && state.selected == 2 && state.highlight.is_some(),
                "painted Refresh must rebuild coordinates from live output")?;
            println!("TERMINAL_SEARCH_UI_PASS live output invalidates old highlight; Refresh finds new match");
            if !click_replace_control(&format!("terminal-search-actions-{}", state.ticket),
                "close", window, cx)? { return Ok(false); }
        }
        14 => {
            require(state.is_none() && view.terminal_input.read(cx).focus_handle(cx).is_focused(window)
                && view.terminal_key_queue.is_empty(), "Close must restore terminal focus without PTY writes")?;
            let index = view.terminals.tabs.iter().position(|tab| tab.handle == SECOND)
                .ok_or("second terminal absent")?;
            let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(index)
                .ok_or("second terminal identity absent")?);
            entity.update(cx, |view, cx| {
                view.focus_mixed_tab(&identity, window, cx);
                view.open_terminal_tool(TerminalToolKind::Search, window, cx);
            });
        }
        15 => {
            let state = state.ok_or("second terminal search did not open")?;
            require(view.terminals.active().is_some_and(|tab| tab.handle == SECOND)
                && state.input.read(cx).query().is_empty() && state.hits == 0
                && state.highlight.is_none() && view.terminal_key_queue.is_empty()
                && view.runtime_bridge.is_none(), "search state crossed terminal ownership")?;
            fixture.verify_untouched()?;
            println!("TERMINAL_SEARCH_UI_PASS Close restores focus; independent Tab search; no Host writes");
        }
        _ => return Err("unexpected terminal search UI step".into()),
    }
    Ok(true)
}
