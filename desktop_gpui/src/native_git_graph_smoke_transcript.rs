//! Terminal transcript scenarios use synthetic sessions and the real workbench.
use super::*;

// Local synthetic Terminal sessions: no CLI or Host, no Agent process.
// Exercise real painted paging controls and tab ownership in Workbench.
pub(super) fn advance_transcript_workbench(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    const FIRST: &str = "transcript-smoke-first";
    const SECOND: &str = "transcript-smoke-second";
    let view = entity.read(cx);
    let page = |handle: &str| view.terminals.tabs.iter()
        .find(|tab| tab.handle == handle).map(|tab| tab.transcript_page());
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "transcript fixture not isolated")?;
            let session = |handle: &str| TerminalSession {
                handle: handle.into(), workspace_id: "transcript-fixture".into(),
                tab_id: format!("tab-{handle}"), running: true,
                agent_type: Some("codex".into()), agent_state: None, interrupted: false,
                agent_state_started_at: None, agent_updated_at: None,
                agent_context: None, builtin_mcp_status: None, shell_family: None, awaits_confirmation: false, display_agent_type: None,
            };
            let old = format!("OLD_AGENT_ANCHOR\r\n{}", "甲🙂 ordinary transcript row\r\n".repeat(2500));
            let second = format!("SECOND_AGENT_OLD\r\n{}SECOND_AGENT_LATEST\r\n", "乙🙂 SECOND transcript row\r\n".repeat(2500));
            entity.update(cx, |view, cx| {
                view.terminals.update_sessions(vec![session(FIRST), session(SECOND)]);
                view.select_terminal(FIRST.into(), cx);
                assert!(view.terminals.apply_stream_snapshot(FIRST, "transcript-fixture",
                    &format!("tab-{FIRST}"), old.len() as u64, 24, 80, old.as_bytes()));
                view.select_terminal(SECOND.into(), cx);
                assert!(view.terminals.apply_stream_snapshot(SECOND, "transcript-fixture",
                    &format!("tab-{SECOND}"), second.len() as u64, 24, 80, second.as_bytes()));
                view.select_terminal(FIRST.into(), cx);
                view.terminals.view_mode = TerminalViewMode::Transcript;
                view.sync_mixed_tabs(cx);
                cx.notify();
            });
        }
        1 => {
            let p = page(FIRST).ok_or("first transcript absent")?;
            require(p.following_latest && p.retained_bytes > 48 * 1024
                && p.text.len() <= 16 * 1024, "initial transcript not bounded or retained")?;
            if !click_replace_control("primary-transcript", "older", window, cx)? { return Ok(false); }
        }
        2 => {
            let before = page(FIRST).ok_or("first transcript absent")?;
            require(!before.following_latest && before.end < before.retained_bytes,
                "painted Previous page control did not pin earlier text")?;
            entity.update(cx, |view, cx| {
                assert!(view.terminals.apply_stream_output(FIRST, "transcript-fixture",
                    &format!("tab-{FIRST}"), "NEW_OUTPUT_晚來訊息".as_bytes()));
                cx.notify();
            });
            let after = entity.read(cx).terminals.tabs.iter().find(|t| t.handle == FIRST)
                .ok_or("first transcript absent after output")?.transcript_page();
            require(before.text == after.text && before.start == after.start && before.end == after.end,
                "new output moved the pinned page")?;
            println!("TRANSCRIPT_WORKBENCH_PASS actual Previous page and pinned live append");
        }
        3 => {
            let p = page(FIRST).ok_or("first transcript absent")?;
            if p.start > 0 {
                let _ = click_replace_control("primary-transcript", "older", window, cx)?;
                return Ok(false);
            }
            require(p.text.starts_with("OLD_AGENT_ANCHOR"), "could not reach original earlier text")?;
            println!("TRANSCRIPT_WORKBENCH_PASS actual navigation reaches older than 48 KiB");
            let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == SECOND).ok_or("second absent")?
            ).ok_or("second target absent")?);
            entity.update(cx, |view, cx| view.focus_mixed_tab(&identity, window, cx));
        }
        4 => {
            require(view.terminals.active().is_some_and(|t| t.handle == SECOND)
                && page(SECOND).is_some_and(|p| p.following_latest && p.text.contains("SECOND_AGENT_LATEST")),
                "second tab did not retain independent latest state")?;
            let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == FIRST).ok_or("first absent")?
            ).ok_or("first target absent")?);
            entity.update(cx, |view, cx| view.focus_mixed_tab(&identity, window, cx));
        }
        5 => {
            require(view.terminals.active().is_some_and(|t| t.handle == FIRST)
                && page(FIRST).is_some_and(|p| !p.following_latest && p.start == 0 && p.text.starts_with("OLD_AGENT_ANCHOR")),
                "switching tabs lost pinned history")?;
            println!("TRANSCRIPT_WORKBENCH_PASS exact Tab restores pinned page");
            if !click_replace_control("primary-transcript", "newer", window, cx)? { return Ok(false); }
        }
        6 => {
            require(page(FIRST).is_some_and(|p| !p.following_latest && p.start > 0),
                "painted Next page control did not advance")?;
            if !click_replace_control("primary-transcript", "latest", window, cx)? { return Ok(false); }
        }
        7 => {
            require(page(FIRST).is_some_and(|p| p.following_latest && p.text.ends_with("NEW_OUTPUT_晚來訊息")),
                "painted Latest output control did not restore tail")?;
            require(view.terminal_key_queue.is_empty() && view.runtime_bridge.is_none(),
                "local pagination queued unexpected terminal input")?;
            fixture.verify_untouched()?;
            println!("TRANSCRIPT_WORKBENCH_PASS actual Next and Latest controls; no PTY writes");
            entity.update(cx, |view, cx| view.toggle_terminal_split(cx));
        }
        8 => {
            require(view.terminal_panes.secondary_index(&view.terminals)
                .is_some_and(|i| view.terminals.tabs[i].handle == SECOND),
                "legacy split did not bind exact second session")?;
            if !click_replace_control("inner-split-transcript", "older", window, cx)? { return Ok(false); }
        }
        9 => {
            require(page(FIRST).is_some_and(|p| p.following_latest)
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "legacy secondary page changed wrong Agent")?;
            if !click_replace_control("primary-transcript", "older", window, cx)? { return Ok(false); }
        }
        10 => {
            require(page(FIRST).is_some_and(|p| !p.following_latest && p.text.contains("ordinary transcript row"))
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "legacy pane page ownership not independent")?;
            println!("TRANSCRIPT_WORKBENCH_PASS legacy split independent primary and secondary paging");
            entity.update(cx, |view, cx| view.switch_terminal_split_focus(cx));
        }
        11 => {
            require(view.terminals.active().is_some_and(|t| t.handle == SECOND)
                && view.terminal_panes.secondary_index(&view.terminals)
                    .is_some_and(|i| view.terminals.tabs[i].handle == FIRST)
                && page(FIRST).is_some_and(|p| !p.following_latest)
                && page(SECOND).is_some_and(|p| !p.following_latest),
                "legacy split focus swap lost pinned history")?;
            if !click_replace_control("inner-split-transcript", "latest", window, cx)? { return Ok(false); }
        }
        12 => {
            require(page(FIRST).is_some_and(|p| p.following_latest && p.text.ends_with("NEW_OUTPUT_晚來訊息"))
                && page(SECOND).is_some_and(|p| !p.following_latest),
                "legacy swapped secondary latest action changed wrong Agent")?;
            println!("TRANSCRIPT_WORKBENCH_PASS legacy split focus swap retains exact history owner");
            let first = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == FIRST).ok_or("first absent")?
            ).ok_or("first target absent")?);
            let second = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == SECOND).ok_or("second absent")?
            ).ok_or("second target absent")?);
            entity.update(cx, |view, cx| {
                view.toggle_terminal_split(cx);
                view.focus_mixed_tab(&first, window, cx);
                if !view.mixed_panes.move_to(&second, PaneSlot::Secondary) {
                    return Err("could not place exact second Agent in mixed split".to_string());
                }
                view.focus_mixed_tab(&first, window, cx);
                cx.notify();
                Ok(())
            })?;
        }
        13 => {
            require(view.mixed_panes.has_secondary()
                && view.terminal_index_in_pane(PaneSlot::Primary).is_some_and(|i| view.terminals.tabs[i].handle == FIRST)
                && view.terminal_index_in_pane(PaneSlot::Secondary).is_some_and(|i| view.terminals.tabs[i].handle == SECOND),
                "mixed split did not bind both exact Agent identities")?;
            #[cfg(feature = "terminal-visual-smoke")]
            native_git_graph_smoke_editor::editor_visual_capture(window, "transcript-mixed-split")?;
            // The toolbar in the corner of the pane must not cover this control.
            if !click_replace_control("mixed-secondary-transcript", "latest", window, cx)? { return Ok(false); }
        }
        14 => {
            require(page(FIRST).is_some_and(|p| p.following_latest)
                && page(SECOND).is_some_and(|p| p.following_latest && p.text.contains("SECOND_AGENT_LATEST")),
                "mixed secondary latest restored wrong tab")?;
            if !click_replace_control("mixed-secondary-transcript", "older", window, cx)? { return Ok(false); }
        }
        15 => {
            require(page(FIRST).is_some_and(|p| p.following_latest)
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "mixed secondary previous page changed wrong Agent")?;
            println!("TRANSCRIPT_WORKBENCH_PASS mixed split exact secondary Latest and Previous controls");
            let second = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == SECOND).ok_or("second absent")?
            ).ok_or("second target absent")?);
            entity.update(cx, |view, cx| {
                view.mixed_panes.close_secondary();
                view.focus_mixed_tab(&second, window, cx);
                cx.notify();
            });
        }
        16 => {
            require(!view.mixed_panes.has_secondary()
                && view.terminals.active().is_some_and(|t| t.handle == SECOND)
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "closing mixed split lost earlier history")?;
            require(view.terminal_key_queue.is_empty() && view.runtime_bridge.is_none(),
                "split paging queued unexpected terminal input")?;
            fixture.verify_untouched()?;
            println!("TRANSCRIPT_WORKBENCH_PASS closing mixed split retains pinned history; no PTY writes");
        }
        _ => return Err("unexpected transcript step".into()),
    }
    Ok(true)
}
