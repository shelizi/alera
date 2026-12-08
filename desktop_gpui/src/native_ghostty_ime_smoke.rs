// Included only by the debug Workbench smoke module. Drive the actual
// EntityInputHandler callbacks used by Windows IMM, with a real GPUI window
// and native Ghostty screens. No installed IME/layout changes or Host writes.
#[cfg(feature="ghostty-vt-experiment")]
fn advance_ghostty_ime(
    step:usize,fixture:&Fixture,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App,
)->Result<bool,String>{
    use gpui::EntityInputHandler;
    const FIRST:&str="ime-ghostty-primary";
    const SECOND:&str="ime-ghostty-secondary";
    let view=entity.read(cx);
    let primary=view.terminal_input.clone();
    let secondary=view.secondary_terminal_input.clone();
    // Own both identities before dispatching any entity update.
    let target=|name:&str|view.terminals.tabs.iter().position(|tab|tab.handle==name)
        .and_then(|i|view.terminals.context_target_at(i));
    let first_target=target(FIRST);
    let second_target=target(SECOND);
    match step{
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"IME fixture not isolated")?;
            let session=|handle:&str|TerminalSession{handle:handle.into(),workspace_id:"ghostty-ime-fixture".into(),tab_id:format!("tab-{handle}"),running:true,agent_type:None,agent_state:None,interrupted:false,agent_state_started_at:None,agent_updated_at:None,agent_context:None,builtin_mcp_status:None};
            entity.update(cx,|view,cx|{
                view.terminals.update_sessions(vec![session(FIRST),session(SECOND)]);
                for (handle,label) in [(FIRST,"IME PRIMARY"),(SECOND,"IME SECONDARY")]{
                    view.select_terminal(handle.into(),cx);
                    assert!(view.terminals.apply_stream_snapshot(handle,"ghostty-ime-fixture",&format!("tab-{handle}"),label.len() as u64,12,40,label.as_bytes()));
                }
                view.select_terminal(FIRST.into(),cx);
                view.terminals.view_mode=TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                let id=|name:&str|WorkbenchTabIdentity::Host(view.terminals.context_target_at(view.terminals.tabs.iter().position(|t|t.handle==name).unwrap()).unwrap());
                let first=id(FIRST);let second=id(SECOND);
                assert!(view.mixed_panes.move_to(&second,PaneSlot::Secondary));
                view.focus_mixed_tab(&first,window,cx);
                cx.notify();
            });
        }
        1=>{
            if !window.is_window_active()||!primary.read(cx).focus_handle(cx).is_focused(window){return Ok(false);}
            // The same real executable must honor its startup default
            // and explicit emergency opt-out without forcing the fixture.
            let visible=std::env::var_os("ALERA_GPUI_GHOSTTY_VISIBLE");
            require(std::env::var_os("ALERA_GPUI_GHOSTTY_MIRROR").is_none(),"IME acceptance requires no explicit mirror override")?;
            let expected_native=match visible.as_deref(){
                None=>cfg!(feature="ghostty-vt-default-preview"),
                Some(v)=>v==std::ffi::OsStr::new("1"),
            };
            require(view.terminals.tabs.len()==2&&view.terminals.tabs.iter().all(|t|t.screen.uses_ghostty()==expected_native),"fixture startup backend mismatch")?;
            println!("GHOSTTY_IME_BACKEND_PASS visible={expected_native}");
            require(view.terminals.active().is_some_and(|t|t.handle==FIRST),"primary must own input")?;
            primary.update(cx,|input,cx|input.replace_and_mark_text_in_range(None,"\u{310b}\u{3127}",Some(1..1),window,cx));
        }
        2=>{
            require(primary.read(cx).composing()&&view.terminal_key_queue.is_empty(),"phonetic preedit must never enter Host queue")?;
            let caret=primary.update(cx,|input,cx|input.selected_text_range(false,window,cx).map(|s|s.range));
            require(caret==Some(1..1),"native UTF-16 preedit caret not preserved")?;
            let second=WorkbenchTabIdentity::Host(second_target.clone().ok_or("secondary target absent")?);
            entity.update(cx,|view,cx|{
                view.select_terminal(FIRST.into(),cx); // Same-tab click may not erase preedit.
                view.select_terminal(SECOND.into(),cx);
                view.focus_mixed_tab(&second,window,cx);
                assert!(!view.focus_mixed_terminal_pane(PaneSlot::Secondary,cx));
            });
            println!("GHOSTTY_IME_PASS marked phonetic text and UTF-16 caret are local; all tab/pane handoffs blocked");
        }
        3=>{
            require(primary.read(cx).composing()&&primary.read(cx).focus_handle(cx).is_focused(window)
                &&view.terminals.active().is_some_and(|t|t.handle==FIRST)&&view.mixed_panes.focused_pane()==PaneSlot::Primary,
                "blocked handoff lost primary composition or ownership")?;
            require(view.terminal_key_queue.is_empty(),"preedit escaped to queue")?;
            primary.update(cx,|input,cx|input.replace_and_mark_text_in_range(None,"\u{4f60}\u{597d}",Some(2..2),window,cx));
        }
        4=>{
            require(primary.read(cx).composing()&&view.terminal_key_queue.is_empty(),"candidate replacement leaked provisional text")?;
            // Hold the real production input queue before dispatch, not a
            // mock of the IME or Host authorization. No Runtime bridge exists.
            entity.update(cx,|view,_|view.terminal_key_sending=true);
            primary.update(cx,|input,cx|input.replace_text_in_range(None,"\u{4f60}\u{597d}",window,cx));
        }
        5=>{
            require(!primary.read(cx).composing()&&view.terminal_key_queue.iter().map(String::as_str).collect::<Vec<_>>()==vec!["\u{4f60}\u{597d}"]
                &&view.terminal_key_queue_target==first_target,"candidate commit missing, duplicated or assigned to wrong Host")?;
            let second=WorkbenchTabIdentity::Host(second_target.clone().ok_or("secondary target absent")?);
            entity.update(cx,|view,cx|{
                view.focus_mixed_tab(&second,window,cx);
                assert!(view.terminals.active().is_some_and(|t|t.handle==FIRST));
                view.terminal_key_queue.clear();
                view.terminal_key_queue_target=None;
                view.terminal_key_sending=false;
                view.focus_mixed_tab(&second,window,cx);
            });
            println!("GHOSTTY_IME_PASS finalized candidate enqueued once to primary; queued input blocks handoff until drained");
        }
        6=>{
            require(view.terminals.active().is_some_and(|t|t.handle==SECOND)&&secondary.read(cx).focus_handle(cx).is_focused(window),"secondary focus did not transfer after commit")?;
            secondary.update(cx,|input,cx|input.replace_and_mark_text_in_range(None,"\u{3113}\u{3128}\u{3125}",Some(2..2),window,cx));
            // Old logical input sharing the same HWND must refuse delayed
            // commit and marked callbacks, even with OS window still active.
            primary.update(cx,|input,cx|{
                input.replace_and_mark_text_in_range(None,"\u{3105}",None,window,cx);
                input.replace_text_in_range(None,"\u{6f0f}",window,cx);
            });
        }
        7=>{
            require(secondary.read(cx).composing()&&!primary.read(cx).composing()&&view.terminal_key_queue.is_empty(),"unfocused callback contaminated secondary preedit")?;
            secondary.update(cx,|input,cx|input.replace_text_in_range(None,"",window,cx));
        }
        8=>{
            require(!secondary.read(cx).composing()&&view.terminal_key_queue.is_empty(),"cancelled candidate produced Host input")?;
            println!("GHOSTTY_IME_PASS stale callbacks rejected; secondary candidate cancellation emits zero bytes");
            secondary.update(cx,|input,cx|input.replace_and_mark_text_in_range(None,"\u{4e2d}\u{6587}\u{6e2c}\u{8a66}",Some(4..4),window,cx));
        }
        9=>{
            require(secondary.read(cx).composing()&&view.terminal_key_queue.is_empty(),"secondary candidate leaked")?;
            entity.update(cx,|view,_|view.terminal_key_sending=true);
            secondary.update(cx,|input,cx|input.replace_text_in_range(None,"\u{4e2d}\u{6587}\u{6e2c}\u{8a66}",window,cx));
        }
        10=>{
            require(!secondary.read(cx).composing()&&view.terminal_key_queue.iter().map(String::as_str).collect::<Vec<_>>()==vec!["\u{4e2d}\u{6587}\u{6e2c}\u{8a66}"]
                &&view.terminal_key_queue_target==second_target,"secondary commit missing, duplicated or misrouted")?;
            require(view.runtime_bridge.is_none(),"unexpected real Host bridge")?;
            entity.update(cx,|view,_|{
                view.terminal_key_queue.clear();view.terminal_key_queue_target=None;view.terminal_key_sending=false;
            });
            fixture.verify_untouched()?;
            println!("GHOSTTY_IME_PASS secondary four-character commit enqueued exactly once; no real PTY writes");
            println!("GHOSTTY_IME_CONTEXT native_conversion_mode={} (callback fixture, not real candidate generation)",crate::win_ime::focused_native_text_mode());
        }
        _=>return Err("unexpected Ghostty IME smoke step".into()),
    }
    Ok(true)
}
