// Isolated settings smoke: click the actual Native controls and retain
// the existing TerminalDock and PTY identity while saving preferences.
fn reveal_engine_choice(control: &str, entity: &Entity<Workbench>, window: &Window, cx: &mut App) -> bool {
    let scroll = entity.read(cx).settings_catalog_scroll.clone();
    let viewport = scroll.bounds();
    if viewport.size.height <= px(20.) || viewport.size.width <= px(20.) { return false; }
    let Some(bounds) = native_git_compare_viewport::smoke_toolbar_bounds("terminal-engine-setting", control) else {
        // The Advanced group can extend below the clipped catalog. Let
        // the real scroll container reveal its children before hit testing.
        let offset = scroll.offset();
        scroll.set_offset(gpui::point(offset.x, offset.y - px(120.)));
        entity.update(cx, |_, cx| cx.notify());
        return false;
    };
    let center = gpui::point(bounds.left()+bounds.size.width/2., bounds.top()+bounds.size.height/2.);
    if center.y < viewport.top()+px(6.) || center.y >= viewport.bottom()-px(6.) {
        let offset = scroll.offset();
        scroll.set_offset(gpui::point(offset.x, offset.y+viewport.top()+viewport.size.height/2.-center.y));
        entity.update(cx, |_, cx| cx.notify());
        return false;
    }
    window.is_window_active() && center.x >= viewport.left() && center.x < viewport.right()
        && bounds.left() >= px(0.) && bounds.right() <= window.viewport_size().width
        && bounds.top() >= px(0.) && bounds.bottom() <= window.viewport_size().height
        && bounds.size.width >= px(10.) && bounds.size.height >= px(10.)
}

fn click_engine_choice(control: &str, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App) -> Result<bool, String> {
    if !reveal_engine_choice(control, entity, window, cx) { return Ok(false); }
    click_replace_control("terminal-engine-setting", control, window, cx)
}

fn advance_terminal_engine_settings(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    use alera_gpui_desktop::ghostty_backend_policy::GhosttyBackendPolicy as Backend;
    use alera_gpui_desktop::terminal_engine_preference::{TerminalEnginePreference as Preference, TerminalEngineStore, TERMINAL_ENGINE_FILENAME};
    const HANDLE: &str = "engine-settings-pty";
    const WORKSPACE: &str = "engine-settings-fixture";
    const TAB: &str = "engine-settings-tab";
    let directory = fixture.root.join(".git/native-engine-smoke");
    let store = TerminalEngineStore::new(&directory);
    let legacy = directory.join("native-settings-v1.json");
    let view = entity.read(cx);
    let (saved, startup, busy, status) = view.terminal_engine_ui.smoke_state();
    let current = || -> Result<(), String> {
        let tab = view.terminals.active().ok_or("owned terminal disappeared")?;
        require(tab.handle == HANDLE && tab.next_cursor == Some(11)
            && tab.screen.contents().contains("hello world"), "saving engine replaced terminal identity or output")?;
        #[cfg(feature = "ghostty-vt-experiment")]
        require(tab.screen.uses_ghostty() == (startup == Backend::Visible),
            "saving engine switched the existing parser")?;
        require(view.terminal_key_queue.is_empty() && view.runtime_bridge.is_none(),
            "settings emitted a Host write")
    };
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "engine fixture not isolated")?;
            require(Backend::ghostty_available() && !Backend::environment_override_active(),
                "engine fixture requires Ghostty capability without environment overrides")?;
            std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
            std::fs::write(&legacy, b"legacy settings sentinel").map_err(|e| e.to_string())?;
            store.compare_and_set(Preference::Automatic, Preference::Ghostty).map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| {
                view.terminal_engine_ui = crate::native_terminal_engine_ui::TerminalEngineUi::new(Some(store.clone()));
                view.terminals = TerminalDock::for_workspace_with_backend(0, view.terminal_engine_ui.startup_policy());
                view.terminals.update_sessions(vec![TerminalSession {
                    handle: HANDLE.into(), workspace_id: WORKSPACE.into(), tab_id: TAB.into(),
                    running: true, agent_type: None, agent_state: None, interrupted: false,
                    agent_state_started_at: None, agent_updated_at: None, agent_context: None, builtin_mcp_status: None, shell_family: None, awaits_confirmation: false, display_agent_type: None,
                }]);
                view.select_terminal(HANDLE.into(), cx);
                assert!(view.terminals.apply_stream_snapshot(HANDLE, WORKSPACE, TAB, 5, 12, 80, b"hello"));
                assert!(view.terminals.apply_stream_output(HANDLE, WORKSPACE, TAB, b" world"));
                view.terminals.view_mode = TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                view.settings_shared_busy = true;
                view.show_native_settings_section("terminal", cx).unwrap();
                view.settings_menu_search.update(cx, |input,cx| input.set_query("Terminal Engine", cx));
                view.show_native_settings_section("terminal", cx).unwrap();
                view.settings_shared_busy = false;
                cx.notify();
            });
        }
        1 => {
            current()?;
            require(saved == Some(Preference::Ghostty) && startup == Backend::Visible && !busy, "initial persisted Ghostty choice missing")?;
            if !click_engine_choice("alacritty", entity, window, cx)? { return Ok(false); }
        }
        2 => {
            if busy { return Ok(false); }
            require(saved == Some(Preference::Alacritty) && startup == Backend::Visible
                && status == "Terminal engine preference saved.", "painted Alacritty click did not persist")?;
            current()?;
            require(store.read().map_err(|e| e.to_string())? == Preference::Alacritty, "disk readback mismatch")?;
            require(crate::native_terminal_engine_ui::TerminalEngineUi::new(Some(store.clone())).startup_policy()
                == Backend::Alacritty, "new startup did not select Alacritty")?;
            println!("TERMINAL_ENGINE_UI_PASS actual Alacritty click; persistent rollback; live Ghostty unchanged");
            if !click_engine_choice("automatic", entity, window, cx)? { return Ok(false); }
        }
        3 => {
            if busy { return Ok(false); }
            current()?;
            require(saved == Some(Preference::Automatic) && startup == Backend::Visible
                && store.read().map_err(|e| e.to_string())? == Preference::Automatic, "Automatic choice did not persist")?;
            if !reveal_engine_choice("ghostty", entity, window, cx) { return Ok(false); }
            // External window wins. A stale UI click must not overwrite it.
            store.compare_and_set(Preference::Automatic, Preference::Alacritty).map_err(|e| e.to_string())?;
            if !click_replace_control("terminal-engine-setting", "ghostty", window, cx)? {
                return Err("Ghostty button not painted after Automatic save".into());
            }
        }
        4 => {
            if busy { return Ok(false); }
            current()?;
            require(saved == Some(Preference::Alacritty) && status == "Terminal engine preference not confirmed; review the saved choice and retry."
                && store.read().map_err(|e| e.to_string())? == Preference::Alacritty, "stale click overwrote another window's choice")?;
            println!("TERMINAL_ENGINE_UI_PASS stale settings click rejected; current saved choice read back");
            if !click_engine_choice("ghostty", entity, window, cx)? { return Ok(false); }
        }
        5 => {
            if busy { return Ok(false); }
            current()?;
            require(saved == Some(Preference::Ghostty) && startup == Backend::Visible
                && store.read().map_err(|e| e.to_string())? == Preference::Ghostty, "explicit Ghostty choice was not saved")?;
            require(std::fs::read(&legacy).map_err(|e| e.to_string())? == b"legacy settings sentinel", "legacy settings changed")?;
            require(!directory.join(TERMINAL_ENGINE_FILENAME).with_extension("txt.lock").exists(), "engine settings lock leaked")?;
            println!("TERMINAL_ENGINE_UI_PASS explicit Ghostty retry; legacy settings preserved");
            entity.update(cx, |view, cx| view.dismiss_native_settings(window, cx));
        }
        6 => {
            current()?;
            require(view.settings_section.is_none(), "settings did not close")?;
            fixture.verify_untouched()?;
            println!("TERMINAL_ENGINE_UI_PASS closed settings; same terminal retained; no Host writes");
        }
        _ => return Err("unexpected terminal engine settings step".into()),
    }
    Ok(true)
}
