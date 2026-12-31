// Included by the debug-only Workbench smoke module. Test actual widget
// event dispatch with disposable snapshots, never the global mouse/clipboard.
thread_local! {
    static LEGACY_PREVIEW_ROWS: std::cell::RefCell<std::collections::HashMap<usize,(native_terminal_grid_ui::RowHit,f32,f32)>>=Default::default();
}
pub(super) fn record_legacy_preview_row(row:usize,hit:native_terminal_grid_ui::RowHit,width:f32,height:f32){
    if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("ghostty-legacy-preview"){
        LEGACY_PREVIEW_ROWS.with(|rows|rows.borrow_mut().insert(row,(hit,width,height)));
    }
}
pub(super) fn clear_legacy_preview_rows(){
    LEGACY_PREVIEW_ROWS.with(|rows|rows.borrow_mut().clear());
}
#[cfg(feature="ghostty-vt-experiment")]
fn legacy_preview_point(row:usize,column:u16,y:f32,window:&Window)->Option<gpui::Point<gpui::Pixels>>{
    LEGACY_PREVIEW_ROWS.with(|rows|{
        let rows=rows.borrow();
        let (hit,width,height)=rows.get(&row)?;
        let bounds=hit.smoke_bounds()?;
        let point=gpui::point(bounds.left()+px((f32::from(column)+0.5)*width),bounds.top()+px(y*height));
        let viewport=window.viewport_size();
        (point.x>=bounds.left()&&point.x<bounds.right()&&point.y>=bounds.top()&&point.y<bounds.bottom()
            &&point.x>=px(0.)&&point.y>=px(0.)&&point.x<viewport.width&&point.y<viewport.height).then_some(point)
    })
}
#[cfg(feature="ghostty-vt-experiment")]
fn advance_ghostty_legacy_preview(
    step:usize,fixture:&Fixture,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App,
)->Result<bool,String>{
    const FIRST:&str="legacy-ghostty-primary";
    const SECOND:&str="legacy-ghostty-preview";
    let view=entity.read(cx);
    let tab=|name:&str|view.terminals.tabs.iter().find(|tab|tab.handle==name);
    let selected=|name:&str|{
        let tab=tab(name)?;
        let index=view.terminals.tabs.iter().position(|candidate|candidate.handle==name)?;
        let target=view.terminals.context_target_at(index)?;
        view.terminal_line_selection.as_ref()?.selected_text_on_screen(&target, &tab.screen)
    };
    let mods=gpui::Modifiers::default();
    let mouse_move=|position,button,window:&mut Window,cx:&mut App|{
        window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent{position,modifiers:mods,pressed_button:button}),cx);
    };
    let down=|position,count,window:&mut Window,cx:&mut App|{
        mouse_move(position,None,window,cx);
        window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent{button:gpui::MouseButton::Left,position,modifiers:mods,click_count:count,first_mouse:false}),cx);
    };
    let up=|position,count,window:&mut Window,cx:&mut App|{
        window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent{button:gpui::MouseButton::Left,position,modifiers:mods,click_count:count}),cx);
    };
    match step{
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"legacy preview fixture not isolated")?;
            let session=|handle:&str|TerminalSession{handle:handle.into(),workspace_id:"legacy-ghostty-fixture".into(),tab_id:format!("tab-{handle}"),running:true,agent_type:None,agent_state:None,interrupted:false,agent_state_started_at:None,agent_updated_at:None,agent_context:None,builtin_mcp_status:None,shell_family:None,display_agent_type:None};
            entity.update(cx,|view,cx|{
                view.terminals.set_ghostty_visible_experiment(true);
                view.settings_extra_values.insert("terminal.clipboardOnSelect".into(),serde_json::Value::Bool(false));
                view.terminals.update_sessions(vec![session(FIRST),session(SECOND)]);
                for (handle,label) in [(FIRST,"PRIMARY"),(SECOND,"SECOND")]{
                    view.select_terminal(handle.into(),cx);
                    let text=(0..60).map(|i|format!("{label}-{i:02} word\r\n")).collect::<String>();
                    assert!(view.terminals.apply_stream_snapshot(handle,"legacy-ghostty-fixture",&format!("tab-{handle}"),text.len() as u64,12,40,text.as_bytes()));
                }
                view.select_terminal(FIRST.into(),cx);
                view.terminals.view_mode=TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                view.toggle_terminal_split(cx);
                cx.notify();
            });
        }
        1=>{
            require(tab(FIRST).is_some_and(|t|t.screen.uses_ghostty())&&tab(SECOND).is_some_and(|t|t.screen.uses_ghostty()),"both preview screens must use actual Ghostty")?;
            require(view.terminal_index_in_pane(PaneSlot::Secondary).is_some_and(|i|view.terminals.tabs[i].handle==SECOND),"legacy preview does not bind second Host")?;
            if !window.is_window_active(){return Ok(false);}
            let Some(start)=legacy_preview_point(1,0,0.5,window)else{return Ok(false);};
            let Some(end)=legacy_preview_point(1,5,0.5,window)else{return Ok(false);};
            down(start,1,window,cx);
            mouse_move(end,Some(gpui::MouseButton::Left),window,cx);
            up(end,1,window,cx);
        }
        2=>{
            require(selected(SECOND).as_deref()==Some("SECOND"),"painted cell drag did not select exact secondary text")?;
            require(selected(FIRST).is_none()&&view.terminals.active().is_some_and(|t|t.handle==FIRST),"preview drag changed primary selection or focus")?;
            require(view.terminal_line_selection.as_ref().is_some_and(|s|!s.is_dragging()),"mouse release did not finish preview selection")?;
            println!("GHOSTTY_LEGACY_PREVIEW_PASS exact six-cell drag; no primary focus change");
            let Some(position)=legacy_preview_point(1,2,0.5,window)else{return Ok(false);};
            window.dispatch_event(gpui::PlatformInput::Scroll(gpui::ScrollEvent{
                position,delta:gpui::ScrollDelta::Lines(gpui::point(0.,3.)),modifiers:mods,touch_phase:gpui::TouchPhase::Moved,source:gpui::ScrollSource::default(),
            }),cx);
        }
        3=>{
            require(tab(SECOND).is_some_and(|t|t.screen.scrollback_offset()==3)&&tab(FIRST).is_some_and(|t|t.screen.scrollback_offset()==0),"painted wheel changed wrong history or wrong offset")?;
            require(selected(SECOND).as_deref()==Some("SECOND"),"scroll dropped the preview selection")?;
            println!("GHOSTTY_LEGACY_PREVIEW_PASS wheel moves secondary three lines only");
            let Some(start)=legacy_preview_point(1,0,0.5,window)else{return Ok(false);};
            let Some(edge)=legacy_preview_point(0,0,0.2,window)else{return Ok(false);};
            down(start,1,window,cx);
            mouse_move(edge,Some(gpui::MouseButton::Left),window,cx);
        }
        4=>{
            require(view.terminal_line_selection.as_ref().is_some_and(|s|s.is_dragging()),"edge drag not armed")?;
            if tab(SECOND).is_some_and(|t|t.screen.scrollback_offset()<=3){return Ok(false);}
            require(tab(FIRST).is_some_and(|t|t.screen.scrollback_offset()==0),"edge drag scrolled primary")?;
            let Some(bounds)=native_git_compare_viewport::smoke_toolbar_bounds("legacy-preview","focus")else{return Ok(false);};
            up(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),1,window,cx);
        }
        5=>{
            require(view.terminal_drag_edge_pane.is_none()&&view.terminal_line_selection.as_ref().is_some_and(|s|!s.is_dragging()),"out-of-grid release did not stop edge drag")?;
            require(selected(SECOND).is_some()&&selected(FIRST).is_none(),"edge drag lost secondary selection ownership")?;
            println!("GHOSTTY_LEGACY_PREVIEW_PASS edge autoscroll and outside mouse-up");
            let Some(position)=legacy_preview_point(1,1,0.5,window)else{return Ok(false);};
            down(position,2,window,cx);up(position,2,window,cx);
        }
        6=>{
            let expected=tab(SECOND).and_then(|t|t.screen.word_at_visible_cell(1,1,None)).map(|word|word.text);
            require(expected.is_some()&&selected(SECOND)==expected,"painted double click word selection mismatch")?;
            println!("GHOSTTY_LEGACY_PREVIEW_PASS double-click native word selection");
            if !click_replace_control("legacy-preview","focus",window,cx)?{return Ok(false);}
        }
        7=>{
            require(view.terminals.active().is_some_and(|t|t.handle==SECOND)&&view.terminal_index_in_pane(PaneSlot::Secondary).is_some_and(|i|view.terminals.tabs[i].handle==FIRST),"painted header focus swap changed wrong Host")?;
            require(selected(SECOND).is_some()&&selected(FIRST).is_none(),"focus swap lost original selection")?;
            require(view.terminal_input.read(cx).focus_handle(cx).is_focused(window),"focus swap did not restore primary terminal input")?;
            require(view.terminal_key_queue.is_empty()&&view.terminal_pointer_capture.is_none()&&view.runtime_bridge.is_none(),"passive preview generated unexpected Host input")?;
            fixture.verify_untouched()?;
            println!("GHOSTTY_LEGACY_PREVIEW_PASS focus swap retains exact Host selection and IME focus; no writes");
        }
        _=>return Err("unexpected Ghostty legacy preview step".into()),
    }
    Ok(true)
}
