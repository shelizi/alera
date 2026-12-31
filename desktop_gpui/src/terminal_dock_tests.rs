use super::*;
use crate::terminal::test_fixtures::chunk;
use crate::terminal::test_fixtures::session;
use serde_json::json;


#[test]
fn host_accepted_resize_expands_only_the_matching_live_preview() {
    let mut dock = TerminalDock::for_workspace(5);
    assert!(dock.apply_session_list(5, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    let current = dock.context_target_at(0).unwrap();
    let mut stale = current.clone();
    stale.tab_id = "different-tab".to_owned();
    assert!(!dock.apply_host_accepted_viewport(&stale, 320, 64));
    assert_eq!(dock.active().unwrap().screen.dimensions(), (24, 80));
    assert!(dock.apply_host_accepted_viewport(&current, 320, 64));
    assert_eq!(dock.active().unwrap().screen.dimensions(), (64, 320));
}


#[test]
fn native_terminal_read_budget_is_scoped_to_the_active_host_tab() {
    use crate::runtime_bridge::terminal_cli_arguments;
    use std::path::Path;

    let mut dock = TerminalDock::for_workspace(6);
    assert!(dock.apply_session_list(6, vec![session("term-1")]));
    assert!(dock.open("term-1"));
    let ticket = dock.active_ticket().expect("confirmed Host session");
    assert_eq!(ticket.max_bytes, 16 * 1024);
    let args = read_terminal_verb_bounded(&ticket.handle, ticket.cursor, ticket.max_bytes)
        .expect("Host read within adaptive budget");
    assert!(args.iter().any(|argument| argument == "16384"));
    assert!(terminal_cli_arguments(Path::new("C:/runtime"), &args)
        .iter()
        .any(|argument| argument == "--no-start"));
    assert!(read_terminal_verb_bounded("term-1", None, 4095).is_err());
    assert!(read_terminal_verb_bounded("term-1", None, 65_537).is_err());
    assert!(read_terminal_verb_bounded("bad\nhandle", None, 8192).is_err());
    assert!(read_terminal_verb("term-1", None)
        .unwrap()
        .iter()
        .any(|argument| argument == "65536"));
}


#[test]
fn host_push_preserves_split_unicode_and_rejects_recycled_session_identity() {
    let mut dock = TerminalDock::for_workspace(3);
    assert!(dock.apply_session_list(3, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    assert!(dock.apply_stream_snapshot(
        "pty-1",
        "workspace-1",
        "tab-pty-1",
        120,
        24,
        80,
        b"hello\n"
    ));
    let unicode = "貓".as_bytes();
    assert!(dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", &unicode[..1]));
    assert!(dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", &unicode[1..]));
    assert!(dock.active().unwrap().output.contains("貓"));
    assert_eq!(dock.active().unwrap().next_cursor, Some(120 + 3));

    let before = dock.active().unwrap().output.clone();
    assert!(!dock.apply_stream_output("pty-1", "other-worktree", "tab-pty-1", b"stale"));
    assert_eq!(dock.active().unwrap().output, before);
    assert!(!dock.apply_stream_snapshot(
        "pty-1",
        "workspace-1",
        "other-tab",
        999,
        24,
        80,
        b"wrong"
    ));
    assert_eq!(dock.active().unwrap().next_cursor, Some(123));
}


#[test]
fn existing_agent_tab_switch_keeps_emulator_and_incremental_cursor() {
    let mut dock = TerminalDock::for_workspace(34);
    assert!(dock.apply_session_list(
        34, vec![session("pty-1"), session("pty-2")]
    ));
    assert!(dock.open("pty-1"));
    assert!(dock.apply_stream_snapshot(
        "pty-1", "workspace-1", "tab-pty-1", 19, 24, 80, b"agent one"
    ));
    let first_generation = dock.active().unwrap().view_generation();
    assert!(dock.open("pty-2"));
    assert!(dock.apply_stream_snapshot(
        "pty-2", "workspace-1", "tab-pty-2", 42, 24, 80, b"agent two"
    ));
    assert!(dock.open("pty-1"));
    assert_eq!(dock.active().unwrap().view_generation(), first_generation);
    assert_eq!(dock.active().unwrap().next_cursor, Some(19));
    assert_eq!(dock.active().unwrap().output, "agent one");
    assert!(dock.apply_stream_output(
        "pty-1", "workspace-1", "tab-pty-1", b" continues"
    ));
    assert_eq!(dock.active().unwrap().output, "agent one continues");
    assert_eq!(dock.active().unwrap().next_cursor, Some(29));
    assert!(dock.open("pty-2"));
    assert_eq!(dock.active().unwrap().next_cursor, Some(42));
    assert_eq!(dock.active().unwrap().output, "agent two");
}

#[test]
fn switching_back_to_agent_does_not_paint_partial_host_history() {
    let mut dock = TerminalDock::for_workspace(29);
    assert!(dock.apply_session_list(29, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    assert!(dock.apply_stream_snapshot(
        "pty-1", "workspace-1", "tab-pty-1", 30, 24, 80, b"cached frame\n"
    ));
    let before = dock.active().unwrap().output.clone();
    assert!(dock.stage_stream_snapshot(
        "pty-1", "workspace-1", "tab-pty-1", 103, 40, 100, b"new"
    ));
    assert!(dock.apply_stream_output(
        "pty-1", "workspace-1", "tab-pty-1", b" state"
    ));
    assert_eq!(dock.active().unwrap().output, before);
    assert_eq!(dock.active().unwrap().next_cursor, Some(30));
    assert_eq!(dock.active().unwrap().screen.dimensions(), (24, 80));
    assert!(!dock.finish_stream_snapshot("pty-1", "other-ws", "tab-pty-1"));
    assert!(dock.finish_stream_snapshot("pty-1", "workspace-1", "tab-pty-1"));
    assert_eq!(dock.active().unwrap().screen.dimensions(), (40, 100));
    assert_eq!(dock.active().unwrap().output, "new state");
    assert_eq!(dock.active().unwrap().next_cursor, Some(109));
    assert!(!dock.finish_stream_snapshot("pty-1", "workspace-1", "tab-pty-1"));
    assert!(dock.apply_stream_output(
        "pty-1", "workspace-1", "tab-pty-1", b"!"
    ));
    assert_eq!(dock.active().unwrap().output, "new state!");
    assert_eq!(dock.active().unwrap().next_cursor, Some(110));
}


#[test]
fn aborted_host_snapshot_keeps_last_complete_terminal_frame() {
    let mut dock = TerminalDock::for_workspace(31);
    assert!(dock.apply_session_list(31, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    assert!(dock.apply_stream_snapshot(
        "pty-1", "workspace-1", "tab-pty-1", 20, 24, 80, b"old"
    ));
    assert!(dock.stage_stream_snapshot(
        "pty-1", "workspace-1", "tab-pty-1", 60, 24, 80, b"unfinished"
    ));
    dock.invalidate_stream_observers();
    assert_eq!(dock.active().unwrap().output, "old");
    assert!(!dock.finish_stream_snapshot("pty-1", "workspace-1", "tab-pty-1"));
}

#[test]
fn host_snapshot_replays_at_original_pty_geometry_without_host_resize() {
    let mut dock = TerminalDock::for_workspace(5);
    assert!(dock.apply_session_list(5, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    let tab = dock.active().unwrap();
    assert_eq!(tab.screen.dimensions(), (24, 80));
    assert!(dock.apply_stream_snapshot(
        "pty-1",
        "workspace-1",
        "tab-pty-1",
        11,
        36,
        44,
        b"hello\n"
    ));
    assert_eq!(dock.active().unwrap().screen.dimensions(), (36, 44));
}


#[test]
fn osc52_dock_requires_fresh_verified_live_output_and_never_replays_history() {
    let mut dock = TerminalDock::for_workspace(7);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    let write = b"\x1b]52;c;aGVsbG8=\x07";
    let snapshot = b"history\x1b]52;c;b2xk\x07";
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",snapshot.len() as u64,24,80,snapshot));
    assert!(!dock.tabs[0].output.contains("b2xk"));
    assert_eq!(dock.apply_stream_output_with_clipboard("pty-1","wrong","tab-pty-1",write,true), (false,None));
    assert_eq!(dock.apply_stream_output_with_clipboard("pty-1","workspace-1","tab-pty-1",write,false), (true,None));
    assert_eq!(dock.apply_stream_output_with_clipboard("pty-1","workspace-1","tab-pty-1",write,true), (true,Some("hello".into())));
    assert_eq!(dock.apply_stream_output_with_clipboard("pty-1","workspace-1","tab-pty-1",b"\x1b]52;c;",true), (true,None));
    dock.invalidate_osc52_except(None);
    assert_eq!(dock.apply_stream_output_with_clipboard("pty-1","workspace-1","tab-pty-1",b"aGVsbG8=\x07",true), (true,None));
    assert!(!dock.tabs[0].output.contains("aGVsbG8="));
}


#[test]
fn terminal_memory_budget_evicts_lru_and_restores_verified_snapshot_without_changing_identity(){
    let mut dock=TerminalDock::for_workspace(7);
    dock.update_sessions(vec![session("pty-1"),session("pty-2"),session("pty-3")]);
    for handle in ["pty-1","pty-2","pty-3"]{
        assert!(dock.open(handle));
        let data=format!("{handle}\r\n{}", "row data\r\n".repeat(2000));
        assert!(dock.apply_stream_snapshot(handle,"workspace-1",&format!("tab-{handle}"),data.len() as u64,24,80,data.as_bytes()));
    }
    let now=Instant::now();
    let pinned=vec!["pty-3".to_owned()];
    dock.prepare_visible_buffers(&["pty-1".to_owned()],now-Duration::from_secs(10));
    dock.prepare_visible_buffers(&["pty-2".to_owned()],now-Duration::from_secs(5));
    dock.prepare_visible_buffers(&pinned,now);
    let old=dock.tabs.iter().position(|tab|tab.handle=="pty-1").unwrap();
    let target=dock.context_target_at(old).unwrap();
    let ticket=dock.ticket_at(old).unwrap();
    let before=dock.tabs[old].estimated_buffer_bytes();
    let total=dock.tabs.iter().map(TerminalTab::estimated_buffer_bytes).sum::<usize>();
    assert_eq!(dock.enforce_buffer_budget(0,&pinned),0);
    assert_eq!(dock.enforce_buffer_budget(total-before/2,&pinned),1);
    assert!(dock.tabs[old].buffer_is_evicted());
    assert!(dock.tabs[old].estimated_buffer_bytes()<before);
    assert!(dock.tabs.iter().filter(|tab|tab.handle!="pty-1").all(|tab|!tab.buffer_is_evicted()));
    assert!(dock.context_target_is_live(&target));
    assert_eq!(dock.sessions.len(),3);
    assert!(dock.ticket_at(old).is_none());
    assert!(!dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",b"late"));
    assert!(!dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",10,24,80,b"late"));
    dock.prepare_stream_reconnect();
    assert!(dock.tabs[old].retained_stream_resume_cursor().is_none());
    assert!(dock.prepare_visible_buffers(&["pty-1".to_owned()],now));
    assert!(dock.tabs[old].buffer_is_restoring());
    assert!(!dock.apply_ticket_chunk(&ticket,chunk("pty-1",0,10,"stale")));
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",500,24,80,b"restored Host history"));
    assert!(!dock.tabs[old].buffer_is_restoring());
    assert!(dock.tabs[old].output.contains("restored Host history"));
    assert!(dock.context_target_is_live(&target));
    assert_eq!(dock.tabs[old].next_cursor,Some(500));
    assert!(dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",b" new"));
    assert!(dock.tabs[old].output.ends_with("new"));
}


#[test]
fn terminal_memory_budget_protects_visible_stopped_and_unverified_tabs(){
    let mut dock=TerminalDock::for_workspace(7);
    dock.update_sessions(vec![session("pty-1"),session("pty-2")]);
    for handle in ["pty-1","pty-2"]{
        assert!(dock.open(handle));
        let data="row\r\n".repeat(2000);
        assert!(dock.apply_stream_snapshot(handle,"workspace-1",&format!("tab-{handle}"),data.len() as u64,24,80,data.as_bytes()));
    }
    let pinned=vec!["pty-2".to_owned()];
    dock.note_session_list_failure();
    assert_eq!(dock.enforce_buffer_budget(1,&pinned),0);
    let mut stopped=session("pty-1");
    stopped.running=false;
    dock.update_sessions(vec![stopped,session("pty-2")]);
    assert_eq!(dock.enforce_buffer_budget(1,&pinned),0);
    assert!(dock.tabs.iter().all(|tab|!tab.buffer_is_evicted()));
}


#[test]
fn reconnect_delta_preserves_old_grid_and_split_utf8_across_unrelated_tab_close() {
    let mut dock = TerminalDock::for_workspace(7);
    assert!(dock.apply_session_list(7, vec![session("pty-1"), session("pty-2")]));
    assert!(dock.open("pty-1"));
    let snapshot = format!("OLD_ANCHOR\r\n{}", "ordinary row\r\n".repeat(9000));
    let cursor = snapshot.len() as u64;
    assert!(dock.apply_stream_snapshot("pty-1", "workspace-1", "tab-pty-1", cursor, 24, 80, snapshot.as_bytes()));
    let utf8 = "貓".as_bytes();
    assert!(dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", &utf8[..1]));
    let end = cursor + 1;
    let before = dock.active().unwrap().screen.search_literal("OLD_ANCHOR");
    assert_eq!(before.total_matches, 1);
    let old_rows = dock.active().unwrap().screen.scrollback_available();
    dock.prepare_stream_reconnect();
    assert_eq!(dock.active().unwrap().retained_stream_resume_cursor(), Some(end));
    assert!(dock.active().unwrap().defer_stream_fallback());
    let late_poll = dock.active_ticket().unwrap();
    assert_eq!(late_poll.cursor, None);
    assert!(!dock.apply_workspace_read(7, &late_poll, chunk("pty-1", 0, 3, "bad")));
    assert!(!dock.resume_stream_delta("pty-1", "wrong", "tab-pty-1", end, 24, 80));
    assert!(!dock.resume_stream_delta("pty-1", "workspace-1", "tab-pty-1", end + 1, 24, 80));
    assert!(!dock.resume_stream_delta("pty-1", "workspace-1", "tab-pty-1", end, 30, 80));
    assert!(!dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", b"unconfirmed"));
    assert!(dock.resume_stream_delta("pty-1", "workspace-1", "tab-pty-1", end, 24, 80));
    assert!(dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", &utf8[1..]));
    assert!(dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", b" new"));
    let tab = dock.active().unwrap();
    assert!(tab.output.ends_with("貓 new"));
    assert_eq!(tab.next_cursor, Some(end + 6));
    assert_eq!(tab.screen.search_literal("OLD_ANCHOR").total_matches, 1);
    assert!(tab.screen.scrollback_available() >= old_rows);
    assert!(!dock.apply_workspace_read(7, &late_poll, chunk("pty-1", 0, 4, "late")));
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_host_mirror_follows_staged_snapshot_delta_and_exact_identity() {
    let mut dock = TerminalDock::for_workspace(7);
    dock.set_ghostty_stream_experiment(true);
    assert!(dock.apply_session_list(7, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    let target = dock.context_target_at(0).unwrap();
    let snapshot = format!("OLD_ANCHOR\r\n{}", "ordinary row\r\n".repeat(1000));
    let bytes = snapshot.as_bytes();
    let cursor = bytes.len() as u64;
    assert!(dock.stage_stream_snapshot("pty-1","workspace-1","tab-pty-1",20,24,80,&bytes[..20]));
    assert!(dock.ghostty_stream_frame(&target).unwrap().is_none());
    assert!(dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",&bytes[20..]));
    assert!(dock.finish_stream_snapshot("pty-1","workspace-1","tab-pty-1"));
    let split = "貓".as_bytes();
    assert!(dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",&split[..1]));
    let checkpoint = dock.capture_ghostty_checkpoint(&target).unwrap().unwrap();
    let mut restore = checkpoint.begin_restore().unwrap();
    for _ in 0..10000 {
        if restore.advance(2).unwrap().complete { break; }
    }
    assert!(dock.install_ghostty_checkpoint(restore.finish().unwrap()));
    assert!(dock.active().unwrap().screen.ghostty.borrow().as_ref().unwrap().history_contains("OLD_ANCHOR").unwrap());
    dock.prepare_stream_reconnect();
    assert!(dock.ghostty_stream_frame(&target).unwrap().is_none());
    assert!(!dock.resume_stream_delta("pty-1","wrong","tab-pty-1",cursor+1,24,80));
    assert!(dock.resume_stream_delta("pty-1","workspace-1","tab-pty-1",cursor+1,24,80));
    assert!(dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",&split[1..]));
    let frame = dock.ghostty_stream_frame(&target).unwrap().unwrap();
    assert!(frame.rows.iter().flat_map(|row|row.cells.iter()).any(|cell|cell.text=="貓"));
    let mut old = checkpoint.begin_restore().unwrap();
    for _ in 0..10000 { if old.advance(16).unwrap().complete {break;} }
    assert!(!dock.install_ghostty_checkpoint(old.finish().unwrap()));
    assert_eq!(dock.active().unwrap().next_cursor, Some(cursor+3));
    assert!(dock.active().unwrap().output.ends_with("貓"));
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_host_mirror_resize_fallback_and_opt_out() {
    let mut dock = TerminalDock::for_workspace(4);
    dock.set_ghostty_stream_experiment(true);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    let target = dock.context_target_at(0).unwrap();
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",10,24,80,b"old"));
    assert!(dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",b"\x1b[8;"));
    assert!(dock.apply_stream_output("pty-1","workspace-1","tab-pty-1",b"12;44tredraw"));
    assert_eq!(dock.active().unwrap().screen.dimensions(),(12,44));
    assert_eq!(dock.active().unwrap().screen.ghostty.borrow().as_ref().unwrap().dimensions(),(12,44));
    assert!(dock.apply_host_accepted_viewport(&target,100,30));
    assert_eq!(dock.active().unwrap().screen.ghostty.borrow().as_ref().unwrap().dimensions(),(30,100));
    assert!(dock.stage_stream_snapshot("pty-1","workspace-1","tab-pty-1",50,24,80,b"unfinished"));
    dock.invalidate_stream_observers();
    assert!(dock.ghostty_stream_frame(&target).unwrap().is_none());
    let ticket=dock.active_ticket().unwrap();
    assert!(dock.apply_workspace_read(4,&ticket,chunk("pty-1",0,8,"fallback")));
    assert!(dock.active().unwrap().screen.ghostty.borrow().is_none());
    dock.set_ghostty_stream_experiment(false);
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",100,24,80,b"new"));
    assert!(dock.ghostty_stream_frame(&target).unwrap().is_none());
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_pointer_native_range_and_mouse_route_use_exact_grid(){
    let mut dock=TerminalDock::for_workspace(4);
    dock.set_ghostty_visible_experiment(true);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    let target=dock.context_target_at(0).unwrap();
    let input="A中Bcd\r\n12345\r\n";
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",20,5,40,input.as_bytes()));
    let screen=&mut dock.tabs[0].screen;
    let mut selection=TerminalLineSelection::begin_pointer(target.clone(), screen,0,1,false).unwrap();
    assert!(selection.extend_pointer(&target, screen,1,2));
    assert_eq!(selection.word_columns(0),Some(1..40));
    assert_eq!(selection.word_columns(1),Some(0..3));
    assert_eq!(selection.selected_text_on_screen(&target, screen).as_deref(),Some("中Bcd\n123"));
    let mut rect=TerminalLineSelection::begin_pointer(target.clone(), screen,0,3,true).unwrap();
    assert!(rect.extend_pointer(&target, screen,1,4));
    assert_eq!(rect.selected_text_on_screen(&target, screen).as_deref(),Some("Bc\n45"));
    let sample=TerminalPointerSample{row:1,column:2,x_fraction:0.2,y_fraction:0.4,cell_width:16,cell_height:32};
    assert_eq!(terminal_pointer_route(screen,sample,TerminalPointerAction::Press,false,false,false,true),TerminalPointerRoute::Local);
    screen.feed_ghostty_raw(b"\x1b[?1002h\x1b[?1006h");
    screen.feed("\x1b[?1002h\x1b[?1006h");
    assert!(selection.selected_text_on_screen(&target, screen).is_some());
    assert_eq!(terminal_pointer_route(screen,sample,TerminalPointerAction::Press,false,false,false,true),TerminalPointerRoute::Report("\x1b[<0;3;2M".into()));
    assert_eq!(terminal_pointer_route(screen,sample,TerminalPointerAction::Release,false,false,false,false),TerminalPointerRoute::Report("\x1b[<0;3;2m".into()));
    assert_eq!(terminal_pointer_route(screen,sample,TerminalPointerAction::Press,true,false,false,true),TerminalPointerRoute::Local);
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_drag_edge_ticks_preserve_anchor_and_go_on_after_output(){
    let mut dock=TerminalDock::for_workspace(4);
    dock.set_ghostty_visible_experiment(true);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    let target=dock.context_target_at(0).unwrap();
    let text=(0..30).map(|n|format!("row-{n:02}\r\n")).collect::<String>();
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",text.len() as u64,5,40,text.as_bytes()));
    let cursor=Some(text.len() as u64);
    let screen=&mut dock.tabs[0].screen;
    let mut range=TerminalLineSelection::begin_pointer(target.clone(), screen,1,0,false).unwrap();
    let top=TerminalPointerSample{row:0,column:0,x_fraction:0.2,y_fraction:0.1,cell_width:16,cell_height:32};
    let interior=TerminalPointerSample{row:2,..top};
    let bottom=TerminalPointerSample{row:4,y_fraction:0.9,..top};
    assert!(!range.tick_drag_edge(&target, screen));
    assert!(range.update_drag_edge(&target, screen,top));
    assert!(range.tick_drag_edge(&target, screen));
    assert!(range.tick_drag_edge(&target, screen));
    assert_eq!(screen.scrollback_offset(),4);
    let copied=range.selected_text_on_screen(&target, screen).unwrap();
    assert!(copied.starts_with("row-22"));
    assert!(copied.contains("row-26"));
    assert!(!range.update_drag_edge(&target, screen,interior));
    assert!(!range.tick_drag_edge(&target, screen));
    assert!(range.update_drag_edge(&target, screen,bottom));
    assert!(range.tick_drag_edge(&target, screen));
    assert_eq!(screen.scrollback_offset(),2);
    assert!(range.tick_drag_edge(&target, screen));
    assert_eq!(screen.scrollback_offset(),0);
    assert!(!range.tick_drag_edge(&target, screen));
    assert!(range.update_drag_edge(&target, screen,top));
    screen.feed_ghostty_raw(b"new output");
    let offset=screen.scrollback_offset();
    assert!(range.tick_drag_edge(&target, screen));
    assert_eq!(screen.scrollback_offset(),offset+2);
    screen.scroll_to_live();
    let mut next=TerminalLineSelection::begin_pointer(target.clone(), screen,1,0,false).unwrap();
    assert!(next.update_drag_edge(&target, screen,top));
    next.finish();
    assert!(!next.tick_drag_edge(&target, screen));
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_native_range_preserves_anchor_when_scrolling_history(){
    let mut dock=TerminalDock::for_workspace(4);
    dock.set_ghostty_visible_experiment(true);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    let target=dock.context_target_at(0).unwrap();
    let text=(0..20).map(|n|format!("row-{n:02}\r\n")).collect::<String>();
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",text.len() as u64,5,40,text.as_bytes()));
    let cursor=Some(text.len() as u64);
    let screen=&mut dock.tabs[0].screen;
    let mut range=TerminalLineSelection::begin_pointer(target.clone(), screen,0,0,false).unwrap();
    assert!(screen.scroll_history_lines(4));
    assert!(range.extend_pointer(&target, screen,0,0));
    let copied=range.selected_text_on_screen(&target, screen).unwrap();
    assert!(copied.starts_with("row-12"));
    assert!(copied.contains("row-15"));
    assert!(!copied.contains("row-11"));
    let sample=TerminalPointerSample{row:1,column:2,x_fraction:0.2,y_fraction:0.4,cell_width:16,cell_height:32};
    screen.scroll_to_live();
    screen.feed_ghostty_raw(b"\x1b[?1000h\x1b[?1006h");
    screen.feed("\x1b[?1000h\x1b[?1006h");
    assert_eq!(terminal_pointer_route(screen,sample,TerminalPointerAction::WheelUp,false,false,false,false),TerminalPointerRoute::Report("\x1b[<64;3;2M".into()));
    assert_eq!(terminal_pointer_route(screen,sample,TerminalPointerAction::WheelDown,false,false,false,false),TerminalPointerRoute::Report("\x1b[<65;3;2M".into()));
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_key_event_lease_repeat_release_and_focus(){
    let mut screen=VtScreen::new(5,40);
    screen.start_ghostty(true);
    screen.feed_ghostty_raw(b"\x1b[>3u\x1b[?1004h");
    let press=encode_terminal_key_event_on_screen(&screen,"escape",None,false,false,false,false,false).unwrap();
    assert_eq!(press.payload,"\x1b[27u");
    let epoch=press.release_epoch.unwrap();
    let repeated=encode_terminal_key_event_on_screen(&screen,"escape",None,false,false,false,false,true).unwrap();
    assert_eq!(repeated.payload,"\x1b[27;1:2u");
    let mut dock=TerminalDock::for_workspace(4);
    dock.update_sessions(vec![session("pty-1"),session("pty-2")]);
    assert!(dock.open("pty-1"));
    let target=dock.context_target_at(0).unwrap();
    let mut gate=TerminalKeyReleaseGate::default();
    gate.record(&target,epoch,"escape");
    screen.feed_ghostty_raw(b"ordinary output");
    assert_eq!(screen.ghostty_input_epoch(),Some(epoch));
    assert!(gate.take(&target,epoch,"ESCAPE"));
    assert!(!gate.take(&target,epoch,"escape"));
    assert_eq!(encode_terminal_key_release_on_screen(&screen,"escape",false,false,false,false,epoch).as_deref(),Some("\x1b[27;1:3u"));
    assert_eq!(terminal_focus_payload(&screen,true).as_deref(),Some("\x1b[I"));
    assert_eq!(terminal_focus_payload(&screen,false).as_deref(),Some("\x1b[O"));
    gate.record(&target,epoch,"escape");
    assert!(dock.open("pty-2"));
    let other=dock.context_target_at(1).unwrap();
    assert!(!gate.take(&other,epoch,"escape"));
    screen.disable_ghostty();
    screen.start_ghostty(true);
    assert_ne!(screen.ghostty_input_epoch(),Some(epoch));
    assert!(encode_terminal_key_release_on_screen(&screen,"escape",false,false,false,false,epoch).is_none());
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_persisted_engine_requires_restart_and_new_authoritative_snapshot() {
    use crate::ghostty_backend_policy::GhosttyBackendPolicy::{self, Alacritty, Visible, Mirror};
    use crate::terminal_engine_preference::{TerminalEnginePreference, TerminalEngineStore};
    let state = tempfile::tempdir().unwrap();
    let store = TerminalEngineStore::new(state.path());
    store.compare_and_set(TerminalEnginePreference::Automatic, TerminalEnginePreference::Ghostty).unwrap();
    let launch = |generation, backend: GhosttyBackendPolicy| {
        let mut dock = TerminalDock::for_workspace_with_backend(generation, backend);
        dock.update_sessions(vec![session("pty-1")]);
        assert!(dock.open("pty-1"));
        assert!(!dock.active().unwrap().screen.uses_ghostty());
        assert!(dock.apply_stream_snapshot("pty-1", "workspace-1", "tab-pty-1", 5, 5, 40, b"hello"));
        dock
    };
    let startup = Visible;
    let mut current = launch(1, startup);
    assert!(current.active().unwrap().screen.uses_ghostty());
    let target = current.context_target_at(0).unwrap();
    store.compare_and_set(TerminalEnginePreference::Ghostty, TerminalEnginePreference::Alacritty).unwrap();
    assert_eq!(store.read().unwrap(), TerminalEnginePreference::Alacritty);
    assert!(current.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", b" world"));
    assert!(current.active().unwrap().screen.uses_ghostty());
    assert_eq!(current.context_target_at(0).unwrap(), target);
    assert_eq!(current.active().unwrap().next_cursor, Some(11));
    assert!(launch(2, startup).active().unwrap().screen.uses_ghostty());
    let rollback = launch(3, Alacritty);
    assert!(!rollback.active().unwrap().screen.uses_ghostty());
    assert!(rollback.active().unwrap().screen.contents().contains("hello"));
    let mirror = launch(4, Mirror);
    assert!(!mirror.active().unwrap().screen.uses_ghostty());
    assert!(mirror.active().unwrap().screen.ghostty.borrow().is_some());
}


#[cfg(feature = "ghostty-vt-experiment")]
#[test]
fn ghostty_visible_backend_routes_grid_search_word_modes_and_safe_fallback() {
    let mut dock = TerminalDock::for_workspace(4);
    dock.set_ghostty_visible_experiment(true);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    assert!(!dock.active().unwrap().screen.uses_ghostty());
    let target = dock.context_target_at(0).unwrap();
    let replay = format!("OLD Äbc\r\n{}\x1b[?2004h\x1b[?1h\x1b[38;2;1;2;3m中word\x1b[0m", "filler\r\n".repeat(100));
    assert!(dock.apply_stream_snapshot("pty-1","workspace-1","tab-pty-1",replay.len() as u64,5,40,replay.as_bytes()));
    let screen = &mut dock.tabs[0].screen;
    assert!(screen.uses_ghostty());
    assert!(screen.bracketed_paste());
    assert!(screen.application_cursor_keys());
    assert!(screen.contents().contains("中word"));
    let rows = screen.styled_rows_themed(&crate::terminal_theme::CLASSIC_TERMINAL_THEMES[0]);
    let row = rows.iter().position(|r| r.text.contains("中word")).unwrap();
    assert_eq!(screen.word_at_visible_cell(row,1,None).unwrap().text,"中word");
    let found = screen.search_literal("äbc");
    assert_eq!(found.total_matches,1);
    assert!(screen.reveal_search_hit(found.revision,&found.hits[0]));
    assert!(screen.contents().contains("OLD Äbc"));
    assert!(screen.visible_search_row(found.revision,&found.hits[0]).is_some());
    assert!(screen.scroll_to_live());
    let selection = TerminalLineSelection::begin_on_screen(target.clone(), screen, row).unwrap();
    assert!(selection.is_current_on_screen(&target, screen));
    let revision = screen.search_revision();
    dock.set_ghostty_visible_experiment(false);
    let screen = &dock.active().unwrap().screen;
    assert!(!screen.uses_ghostty());
    assert_ne!(screen.search_revision(),revision);
    assert!(!selection.is_current_on_screen(&target, screen));
    assert!(screen.contents().contains("中word"));
    assert!(screen.visible_search_row(found.revision,&found.hits[0]).is_none());
    assert!(dock.ghostty_stream_frame(&target).unwrap().is_none());
}


#[test]
fn reconnect_snapshot_or_expired_fallback_retires_saved_delta_cursor() {
    let mut dock = TerminalDock::for_workspace(4);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    assert!(dock.apply_stream_snapshot("pty-1", "workspace-1", "tab-pty-1", 100, 24, 80, b"old"));
    dock.prepare_stream_reconnect();
    assert!(dock.apply_stream_snapshot("pty-1", "workspace-1", "tab-pty-1", 200, 24, 80, b"authoritative"));
    assert_eq!(dock.active().unwrap().retained_stream_resume_cursor(), None);
    assert!(!dock.resume_stream_delta("pty-1", "workspace-1", "tab-pty-1", 100, 24, 80));
    dock.prepare_stream_reconnect();
    // Simulate a bounded retry grace expiring without sleeping.
    dock.tabs[0].stream_resume_deadline = Some(Instant::now() - Duration::from_secs(1));
    let ticket = dock.active_ticket().unwrap();
    assert!(dock.apply_workspace_read(4, &ticket, chunk("pty-1", 0, 8, "fallback")));
    assert!(!dock.resume_stream_delta("pty-1", "workspace-1", "tab-pty-1", 200, 24, 80));
    assert_eq!(dock.active().unwrap().output, "fallback");
}


#[test]
fn disconnected_host_stream_resets_next_cli_read_without_duplicate_snapshot() {
    let mut dock = TerminalDock::for_workspace(4);
    assert!(dock.apply_session_list(4, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    assert!(dock.apply_stream_snapshot(
        "pty-1",
        "workspace-1",
        "tab-pty-1",
        500,
        24,
        80,
        b"old state\n"
    ));
    assert!(dock.apply_stream_output("pty-1", "workspace-1", "tab-pty-1", b"new"));
    dock.invalidate_stream_observers();
    let ticket = dock.active_ticket().expect("Host session remains live");
    assert_eq!(
        ticket.cursor, None,
        "recovery must reread authoritative retained output"
    );
    assert!(dock.apply_workspace_read(4, &ticket, chunk("pty-1", 0, 9, "new host\n")));
    assert_eq!(dock.active().unwrap().output, "new host\n");
    assert_eq!(dock.active().unwrap().next_cursor, Some(9));
}


#[test]
fn late_cli_read_must_not_overwrite_authenticated_host_stream_snapshot() {
    let mut dock = TerminalDock::for_workspace(13);
    assert!(dock.apply_session_list(13, vec![session("pty-1")]));
    assert!(dock.open("pty-1"));
    let initial = dock.active_ticket().unwrap();
    assert!(dock.apply_workspace_read(13, &initial, chunk("pty-1", 0, 30, "prior\n")));
    let pending_legacy_read = dock.active_ticket().unwrap();
    assert_eq!(pending_legacy_read.cursor, Some(30));
    assert!(dock.apply_stream_snapshot(
        "pty-1",
        "workspace-1",
        "tab-pty-1",
        30,
        24,
        80,
        b"stream\n"
    ));
    assert!(!dock.apply_workspace_read(
        13,
        &pending_legacy_read,
        chunk("pty-1", 30, 36, "stale\n")
    ));
    assert_eq!(dock.active().unwrap().output, "stream\n");
    dock.invalidate_stream_observers();
    let recovery_read = dock.active_ticket().unwrap();
    assert_eq!(recovery_read.cursor, None);
    assert!(dock.apply_workspace_read(13, &recovery_read, chunk("pty-1", 0, 7, "host\n")));
    assert_eq!(dock.active().unwrap().output, "host\n");
}


#[test]
fn native_scrollback_setting_applies_to_live_and_replayed_host_tabs() {
    let mut dock = TerminalDock::for_workspace(13);
    assert_eq!(dock.scrollback_lines(), DEFAULT_SCROLLBACK_LINES);
    dock.set_scrollback_lines(2_000);
    dock.update_sessions(vec![session("pty-1")]);
    assert!(dock.open("pty-1"));
    let tab = dock.active().unwrap();
    assert_eq!(tab.screen.scrollback_lines(), 2_000);
    let identity = dock.context_target_at(0).unwrap();
    dock.tabs[0].screen.feed("original");
    dock.set_scrollback_lines(300);
    assert_eq!(dock.tabs[0].screen.scrollback_lines(), 300);
    assert!(dock.tabs[0].screen.contents().contains("original"));
    assert!(dock.apply_stream_snapshot(
        &identity.handle,
        &identity.workspace_id,
        &identity.tab_id,
        3,
        24,
        80,
        b"new",
    ));
    assert_eq!(dock.tabs[0].screen.scrollback_lines(), 300);
    dock.update_sessions(vec![session("pty-1"), session("pty-2")]);
    assert!(dock.open("pty-2"));
    assert_eq!(dock.active().unwrap().screen.scrollback_lines(), 300);
    // A different Workspace receives the saved Native cap from Workbench,
    // not from stale tabs in the previous workspace.
    let mut next = TerminalDock::for_workspace(14);
    next.set_scrollback_lines(300);
    assert_eq!(next.scrollback_lines(), 300);
}


#[test]
fn restored_preview_requires_three_matching_ids_and_keeps_saved_order() {
    use crate::session::{TerminalLayout, TerminalLayoutTab};
    let mut dock = TerminalDock::for_workspace(4);
    dock.apply_session_list(4, vec![session("one"), session("two"), session("reused")]);
    let layout = TerminalLayout {
        tabs: vec![
            TerminalLayoutTab {
                handle: "two".into(),
                workspace_id: "workspace-1".into(),
                tab_id: "tab-two".into(),
            },
            TerminalLayoutTab {
                handle: "reused".into(),
                workspace_id: "workspace-1".into(),
                tab_id: "old-tab".into(),
            },
            TerminalLayoutTab {
                handle: "one".into(),
                workspace_id: "workspace-1".into(),
                tab_id: "tab-one".into(),
            },
            TerminalLayoutTab {
                handle: "wrong-ws".into(),
                workspace_id: "elsewhere".into(),
                tab_id: "tab-wrong-ws".into(),
            },
        ],
        active_handle: Some("one".into()),
        transcript_view: true,
    };
    assert_eq!(dock.restore_previews_from_host_layout(&layout), 2);
    assert_eq!(dock.tabs.len(), 2);
    assert_eq!(dock.tabs[0].handle, "two");
    assert_eq!(dock.tabs[1].handle, "one");
    assert_eq!(dock.active().unwrap().handle, "one");
    assert_eq!(dock.view_mode, TerminalViewMode::Transcript);
    assert_eq!(
        dock.sessions.len(),
        3,
        "restore must not terminate Host sessions"
    );
    assert_eq!(
        dock.restore_previews_from_host_layout(&layout),
        0,
        "do not replace user-opened tabs"
    );
}


#[test]
fn an_agent_that_has_not_reported_is_listed_with_an_unknown_state() {
    use crate::agent_status_visual::AgentVisualState;
    let mut dock = TerminalDock::for_workspace(34);
    let inventory = json!({"items":[
        {"handle":"pty-1","workspaceId":"w1","tabId":"t1","running":true,"agentType":null,
         "displayAgentType":"codex","unreportedAgentType":"codex","agentState":null},
        {"handle":"pty-2","workspaceId":"w1","tabId":"t2","running":true,"agentType":null,
         "displayAgentType":"codex","unreportedAgentType":null,"agentState":null}
    ]});
    assert!(dock.apply_session_list(34, parse_terminal_list(&inventory).unwrap()));
    assert_eq!(dock.sessions[0].agent_type.as_deref(), Some("codex"));
    assert_eq!(dock.sessions[0].agent_state, None);
    assert_eq!(
        AgentVisualState::for_session(&dock.sessions[0], true),
        Some(AgentVisualState::Unknown)
    );
    assert_eq!(dock.sessions[1].agent_type, None);
    assert_eq!(AgentVisualState::for_session(&dock.sessions[1], true), None);

    // The first Hook decides, also when another Agent was started there.
    let at = "2026-12-30T12:00:00Z";
    assert!(dock.apply_agent_presence_changes(&[AgentPresenceChange {
        session_id: "pty-1".into(),
        workspace_id: "w1".into(),
        tab_id: "t1".into(),
        agent_type: Some("claude".into()),
        state: Some(AgentActivityState::Working),
        state_started_at: at.into(),
        updated_at: at.into(),
        interrupted: false,
        context_changed: false,
        removed: false,
    }]));
    assert_eq!(dock.sessions[0].agent_type.as_deref(), Some("claude"));
    assert_eq!(
        AgentVisualState::for_session(&dock.sessions[0], true),
        Some(AgentVisualState::Working)
    );
}


#[test]
fn h01_late_authenticated_hook_identifies_exact_running_session_without_waiting_for_inventory()
{
    let mut dock = TerminalDock::for_workspace(17);
    let initial = json!({"items":[
        {"handle":"pty-late","workspaceId":"ws-1","tabId":"tab-A","running":true},
        {"handle":"pty-other","workspaceId":"ws-1","tabId":"tab-B","running":true,
            "agentType":"claude","agentState":"working","stateStartedAt":"2026-11-13T13:00:00Z","updatedAt":"2026-11-13T13:00:00Z"}
    ]});
    assert!(dock.apply_session_list(17, parse_terminal_list(&initial).unwrap()));
    assert!(dock.open("pty-late"));
    assert_eq!(dock.sessions[0].agent_type, None);
    let change = AgentPresenceChange {
        session_id: "pty-late".into(),
        workspace_id: "ws-1".into(),
        tab_id: "tab-A".into(),
        agent_type: Some("codex".into()),
        state: Some(AgentActivityState::Waiting),
        state_started_at: "2026-11-13T13:00:01Z".into(),
        updated_at: "2026-11-13T13:00:02Z".into(),
        interrupted: false,
        context_changed: false,
        removed: false,
    };
    assert!(dock.apply_agent_presence_changes(&[change.clone()]));
    assert_eq!(dock.sessions[0].agent_type.as_deref(), Some("codex"));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Waiting)
    );
    assert_eq!(
        dock.sessions[1].agent_state,
        Some(AgentActivityState::Working)
    );
    assert_eq!(dock.active_tab, Some(0));
    assert_eq!(dock.tabs.len(), 1);

    let mut wrong_tab = change.clone();
    wrong_tab.tab_id = "tab-B".into();
    wrong_tab.state = Some(AgentActivityState::Blocked);
    assert!(!dock.apply_agent_presence_changes(&[wrong_tab]));
    let mut wrong_adapter = change.clone();
    wrong_adapter.agent_type = Some("claude".into());
    wrong_adapter.state = Some(AgentActivityState::Done);
    assert!(!dock.apply_agent_presence_changes(&[wrong_adapter]));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Waiting)
    );

    for (moment, state) in [
        ("2026-11-13T13:00:03Z", AgentActivityState::Blocked),
        ("2026-11-13T13:00:04Z", AgentActivityState::Done),
        ("2026-11-13T13:00:05Z", AgentActivityState::Working),
    ] {
        let mut next = change.clone();
        next.state = Some(state);
        next.updated_at = moment.into();
        next.state_started_at = moment.into();
        assert!(dock.apply_agent_presence_changes(&[next]));
        assert_eq!(dock.sessions[0].agent_state, Some(state));
        assert_eq!(dock.active_tab, Some(0));
    }
}

#[test]
fn host_presence_delta_rejects_stale_events_and_old_inventory_snapshots() {
    let mut dock = TerminalDock::for_workspace(7);
    let newer = "2026-11-11T07:00:02+00:00";
    let older = "2026-11-11T07:00:01Z";
    let start = "2026-11-11T07:00:00Z";
    let snapshot = json!({"items":[{
        "handle":"pty-1","workspaceId":"ws-1","tabId":"tab-1",
        "running":true,"agentType":"codex","agentState":"working",
        "stateStartedAt":start,"updatedAt":older
    }]});
    assert!(dock.apply_session_list(7, parse_terminal_list(&snapshot).unwrap()));
    let delta = AgentPresenceChange {
        session_id: "pty-1".into(),
        workspace_id: "ws-1".into(),
        tab_id: "tab-1".into(),
        agent_type: Some("codex".into()),
        state: Some(AgentActivityState::Waiting),
        updated_at: newer.into(),
        state_started_at: start.into(),
        interrupted: false,
        context_changed: false,
        removed: false,
    };
    assert!(dock.apply_agent_presence_changes(&[delta.clone()]));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Waiting)
    );
    let mut stale = delta.clone();
    stale.state = Some(AgentActivityState::Blocked);
    stale.updated_at = older.into();
    assert!(!dock.apply_agent_presence_changes(&[stale]));
    assert!(dock.apply_session_list(7, parse_terminal_list(&snapshot).unwrap()));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Waiting),
        "old snapshot must not reverse a newer delta"
    );
    let mut recycled = delta.clone();
    recycled.tab_id = "new-tab-with-recycled-handle".into();
    assert!(!dock.apply_agent_presence_changes(&[recycled]));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Waiting)
    );
    let mut removed = delta;
    removed.removed = true;
    assert!(dock.apply_agent_presence_changes(&[removed]));
    assert_eq!(dock.sessions[0].agent_state, None);
}


#[test]
fn removed_agent_hook_rejects_stale_remove_and_keeps_newer_revision() {
    let mut dock = TerminalDock::for_workspace(31);
    let snapshot = json!({"items":[{
        "handle":"pty-1","workspaceId":"w1","tabId":"t1","running":true,
        "agentType":"codex","agentState":"working",
        "stateStartedAt":"2026-11-16T12:00:00Z",
        "updatedAt":"2026-11-16T12:00:02Z"
    }]});
    assert!(dock.apply_session_list(31, parse_terminal_list(&snapshot).unwrap()));
    let make_delta =
        |time: &str, removed: bool, state: Option<AgentActivityState>| AgentPresenceChange {
            session_id: "pty-1".into(),
            workspace_id: "w1".into(),
            tab_id: "t1".into(),
            agent_type: Some("codex".into()),
            state,
            state_started_at: time.into(),
            updated_at: time.into(),
            interrupted: false,
            context_changed: false,
            removed,
        };
    assert!(
        !dock.apply_agent_presence_changes(&[make_delta("2026-11-16T12:00:01Z", true, None),]),
        "out-of-order removal cannot clear newer Hook"
    );
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Working)
    );

    let mut spoofed = make_delta("2026-11-16T12:00:05Z", true, None);
    spoofed.agent_type = Some("claude".into());
    assert!(!dock.apply_agent_presence_changes(&[spoofed]));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Working)
    );

    assert!(dock.apply_agent_presence_changes(&[make_delta(
        "2026-11-16T12:00:06Z",
        true,
        None
    ),]));
    assert_eq!(dock.sessions[0].agent_state, None);
    assert_eq!(
        dock.sessions[0].agent_updated_at.as_deref(),
        Some("2026-11-16T12:00:06Z"),
        "keep revision tombstone without showing a live state"
    );
    assert!(!dock.apply_agent_presence_changes(&[make_delta(
        "2026-11-16T12:00:04Z",
        false,
        Some(AgentActivityState::Waiting)
    ),]));
    assert_eq!(dock.sessions[0].agent_state, None);
    assert!(dock.apply_agent_presence_changes(&[make_delta(
        "2026-11-16T12:00:07Z",
        false,
        Some(AgentActivityState::Working)
    ),]));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Working)
    );
}


#[test]
fn removed_agent_hook_stays_removed_across_older_and_unversioned_host_lists() {
    let mut dock = TerminalDock::for_workspace(32);
    let old = json!({"items":[{
        "handle":"pty-1","workspaceId":"w1","tabId":"t1","running":true,
        "agentType":"codex","agentState":"working",
        "stateStartedAt":"2026-11-16T12:00:00Z",
        "updatedAt":"2026-11-16T12:00:02Z"
    }]});
    assert!(dock.apply_session_list(32, parse_terminal_list(&old).unwrap()));
    let removed = AgentPresenceChange {
        session_id: "pty-1".into(),
        workspace_id: "w1".into(),
        tab_id: "t1".into(),
        agent_type: Some("codex".into()),
        state: None,
        state_started_at: "2026-11-16T12:00:06Z".into(),
        updated_at: "2026-11-16T12:00:06Z".into(),
        interrupted: false,
        context_changed: false,
        removed: true,
    };
    assert!(dock.apply_agent_presence_changes(&[removed]));
    assert!(dock.apply_session_list(32, parse_terminal_list(&old).unwrap()));
    assert_eq!(dock.sessions[0].agent_state, None);
    let unversioned = json!({"items":[{
        "handle":"pty-1","workspaceId":"w1","tabId":"t1","running":true,
        "agentType":"codex"
    }]});
    assert!(dock.apply_session_list(32, parse_terminal_list(&unversioned).unwrap()));
    assert_eq!(
        dock.sessions[0].agent_updated_at.as_deref(),
        Some("2026-11-16T12:00:06Z")
    );
    assert!(dock.apply_session_list(32, parse_terminal_list(&old).unwrap()));
    assert_eq!(dock.sessions[0].agent_state, None);
    let newer = json!({"items":[{
        "handle":"pty-1","workspaceId":"w1","tabId":"t1","running":true,
        "agentType":"codex","agentState":"done",
        "stateStartedAt":"2026-11-16T12:00:07Z",
        "updatedAt":"2026-11-16T12:00:07Z"
    }]});
    assert!(dock.apply_session_list(32, parse_terminal_list(&newer).unwrap()));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Done),
        "a genuinely newer state must recover normally"
    );
    let reused = json!({"items":[{
        "handle":"pty-1","workspaceId":"w2","tabId":"t2","running":true,
        "agentType":"claude","agentState":"working",
        "stateStartedAt":"2026-11-16T12:00:01Z",
        "updatedAt":"2026-11-16T12:00:01Z"
    }]});
    assert!(dock.apply_session_list(32, parse_terminal_list(&reused).unwrap()));
    assert_eq!(dock.sessions[0].agent_type.as_deref(), Some("claude"));
    assert_eq!(
        dock.sessions[0].agent_state,
        Some(AgentActivityState::Working),
        "the old session tombstone must not leak to a new Host identity"
    );
}


#[test]
fn isolated_multi_agent_host_payload_to_summary_survives_transitions_and_outage() {
    use crate::agent_status_visual::AgentStateSummary;
    let mut dock = TerminalDock::for_workspace(33);
    let inventory = json!({"kind":"terminals","items":[
        {"handle":"a","workspaceId":"ws1","tabId":"t1","running":true,"agentType":"codex",
         "agentState":"working","updatedAt":"2026-11-16T12:00:01Z"},
        {"handle":"b","workspaceId":"ws2","tabId":"t2","running":true,"agentType":"claude",
         "agentState":"waiting","updatedAt":"2026-11-16T12:00:01Z"},
        {"handle":"c","workspaceId":"ws1","tabId":"t3","running":true,"agentType":"agy",
         "agentState":"blocked","updatedAt":"2026-11-16T12:00:01Z"},
        {"handle":"d","workspaceId":"ws3","tabId":"t4","running":true,"agentType":"copilot",
         "agentState":"done","interrupted":true,"updatedAt":"2026-11-16T12:00:01Z"}
    ]});
    assert!(dock.apply_session_list(33, parse_terminal_list(&inventory).unwrap()));
    assert!(dock.open("a"));
    let original_active = dock.active_tab;
    let original_tabs = dock.tabs.len();
    let summary =
        AgentStateSummary::from_sessions(&dock.sessions, !dock.session_list_is_stale());
    assert_eq!(
        (
            summary.working,
            summary.waiting,
            summary.blocked,
            summary.interrupted,
            summary.done
        ),
        (1, 1, 1, 1, 0)
    );
    let change = AgentPresenceChange {
        session_id: "b".into(),
        workspace_id: "ws2".into(),
        tab_id: "t2".into(),
        agent_type: Some("claude".into()),
        state: Some(AgentActivityState::Working),
        state_started_at: "2026-11-16T12:00:04Z".into(),
        updated_at: "2026-11-16T12:00:04Z".into(),
        interrupted: false,
        context_changed: false,
        removed: false,
    };
    assert!(dock.apply_agent_presence_changes(&[change]));
    let summary =
        AgentStateSummary::from_sessions(&dock.sessions, !dock.session_list_is_stale());
    assert_eq!(
        (
            summary.working,
            summary.waiting,
            summary.blocked,
            summary.interrupted
        ),
        (2, 0, 1, 1)
    );
    dock.note_session_list_failure();
    assert_eq!(
        AgentStateSummary::from_sessions(&dock.sessions, !dock.session_list_is_stale()).total(),
        0
    );
    assert!(dock.apply_session_list(33, parse_terminal_list(&inventory).unwrap()));
    let summary =
        AgentStateSummary::from_sessions(&dock.sessions, !dock.session_list_is_stale());
    assert_eq!(
        (
            summary.working,
            summary.waiting,
            summary.blocked,
            summary.interrupted
        ),
        (2, 0, 1, 1),
        "older list must not undo newer authenticated delta"
    );
    assert_eq!(dock.active_tab, original_active);
    assert_eq!(dock.tabs.len(), original_tabs);
}


#[test]
fn keeps_multiple_preview_tabs_and_ignores_stale_response() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1"), session("term-2")]);
    assert!(dock.open("term-1"));
    assert!(dock.open("term-2"));
    assert_eq!(dock.active_tab, Some(1));
    assert!(dock.apply_chunk(chunk("term-1", 0, 3, "abc")));
    assert_eq!(dock.tabs[0].output, "abc");
    dock.close(0);
    assert_eq!(dock.active_tab, Some(0));
    assert!(!dock.apply_chunk(chunk("term-1", 3, 6, "def")));
    assert_eq!(dock.tabs[0].handle, "term-2");
}


#[test]
fn replay_ignores_duplicates_and_resets_cursors_on_host_restart() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    assert!(dock.apply_chunk(chunk("term-1", 0, 10, "first")));
    assert!(!dock.apply_chunk(chunk("term-1", 0, 10, "duplicate")));
    assert_eq!(dock.active().unwrap().output, "first");
    assert!(dock.apply_chunk(chunk("term-1", 0, 4, "")));
    assert_eq!(dock.read_request().unwrap().1, None);
    assert!(dock.active().unwrap().output.is_empty());
    assert!(dock.apply_chunk(chunk("term-1", 0, 6, "fresh")));
    assert_eq!(dock.active().unwrap().output, "fresh");
}


#[test]
fn strips_ansi_osc52_dcs_and_handles_split_controls() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    dock.apply_chunk(chunk("term-1", 0, 5, "safe\u{1b}]52;secret"));
    dock.apply_chunk(chunk("term-1", 5, 10, "clipboard\u{1b}"));
    dock.apply_chunk(chunk("term-1", 10, 15, "\\world\u{1b}[31m紅色\u{1b}[0m\n"));
    dock.apply_chunk(chunk("term-1", 15, 20, "\u{1b}Pprivate\u{1b}\\normal"));
    let output = &dock.active().unwrap().output;
    assert_eq!(output, "safeworld紅色\nnormal");
    assert!(!output.contains("clipboard"));
    assert!(!output.contains("private"));
}


#[test]
fn transcript_paging_offsets_follow_retained_utf8_text_not_host_cursor() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    assert!(dock.open("term-1"));
    let text = "甲🙂".repeat(5000);
    assert!(dock.apply_stream_snapshot(
        "term-1", "workspace-1", "tab-term-1", 999_999, 24, 80, text.as_bytes(),
    ));
    let tab = &mut dock.tabs[0];
    let latest = tab.transcript_page();
    assert_eq!(latest.end, text.len());
    assert_eq!(latest.retained_bytes, text.len());
    assert!(text.is_char_boundary(latest.start));
    assert_eq!(latest.text, text[latest.start..]);
    assert!(tab.navigate_transcript(TranscriptPageMove::Older));
    let older = tab.transcript_page();
    assert_eq!(older.end, latest.start);
    assert_eq!(older.text, text[older.start..older.end]);
    assert!(tab.navigate_transcript(TranscriptPageMove::Latest));
    assert_eq!(tab.transcript_page(), latest);
}


#[test]
fn transcript_retention_follows_scrollback_and_history_pages_are_bounded() {
    let mut dock = TerminalDock::for_workspace(9);
    dock.update_sessions(vec![session("term-1"), session("term-2")]);
    assert!(dock.open("term-1"));
    let old = format!("OLD_AGENT_ANCHOR\r\n{}", "甲🙂 line\r\n".repeat(10000));
    let cursor = old.len() as u64;
    assert!(dock.apply_stream_snapshot("term-1", "workspace-1", "tab-term-1", cursor, 24, 80, old.as_bytes()));
    let tab = &mut dock.tabs[0];
    assert!(tab.output.len() > 48 * 1024);
    assert!(tab.output.contains("OLD_AGENT_ANCHOR"));
    assert_eq!(tab.transcript.byte_limit(), 2_560_000);
    let latest = tab.transcript_page();
    assert!(latest.following_latest && latest.start > 0 && latest.text.len() <= TRANSCRIPT_PAGE_BYTES);
    let mut complete = latest.text;
    let mut last_start = latest.start;
    while tab.navigate_transcript(TranscriptPageMove::Older) {
        let page = tab.transcript_page();
        assert_eq!(page.end, last_start);
        assert!(page.text.len() <= TRANSCRIPT_PAGE_BYTES);
        complete.insert_str(0, &page.text);
        last_start = page.start;
    }
    assert_eq!(last_start, 0);
    assert_eq!(complete, tab.output);
    assert!(complete.starts_with("OLD_AGENT_ANCHOR"));
    let first = tab.transcript_page();
    assert!(dock.apply_stream_output("term-1", "workspace-1", "tab-term-1", "晚來訊息".as_bytes()));
    assert_eq!(dock.tabs[0].transcript_page().text, first.text);
    assert!(dock.tabs[0].navigate_transcript(TranscriptPageMove::Newer));
    assert_eq!(dock.tabs[0].transcript_page().start, first.end);
    assert!(dock.open("term-2"));
    assert!(dock.active().unwrap().transcript_page().following_latest);
    assert!(dock.tabs[0].navigate_transcript(TranscriptPageMove::Latest));
    assert!(dock.tabs[0].transcript_page().text.ends_with("晚來訊息"));
    dock.set_scrollback_lines(100);
    assert!(dock.tabs[0].output.len() <= MIN_TRANSCRIPT_BYTES);
    assert!(dock.tabs[0].transcript_page().discarded_bytes > 0);
    assert_eq!(transcript_byte_budget(200_000), MAX_TRANSCRIPT_BYTES);
}


#[test]
fn transcript_eviction_clamps_pinned_history_and_snapshot_resets_page() {
    let mut dock = TerminalDock::for_workspace(1);
    dock.set_scrollback_lines(100);
    dock.update_sessions(vec![session("term-1")]);
    assert!(dock.open("term-1"));
    let text = "甲🙂".repeat(6000);
    assert!(dock.apply_stream_snapshot("term-1", "workspace-1", "tab-term-1", text.len() as u64, 24, 80, text.as_bytes()));
    while dock.tabs[0].navigate_transcript(TranscriptPageMove::Older) {}
    assert_eq!(dock.tabs[0].transcript_page().start, 0);
    assert!(dock.apply_stream_output("term-1", "workspace-1", "tab-term-1", "後🙂".repeat(15000).as_bytes()));
    let page = dock.tabs[0].transcript_page();
    assert!(page.discarded_bytes > text.len() as u64);
    assert_eq!(page.start, 0);
    assert!(!page.following_latest);
    assert!(page.text.len() <= TRANSCRIPT_PAGE_BYTES);
    assert!(page.text.chars().all(|c| c == '後' || c == '🙂'));
    assert!(dock.apply_stream_snapshot("term-1", "workspace-1", "tab-term-1", 999_999, 24, 80, "new".as_bytes()));
    let page = dock.tabs[0].transcript_page();
    assert_eq!(page.text, "new");
    assert_eq!(page.discarded_bytes, 0);
    assert!(page.following_latest);
}


#[test]
fn terminal_transcript_is_bounded_and_utf8_safe() {
    let mut dock = TerminalDock::default();
    dock.set_scrollback_lines(100);
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    for i in 1..=65 {
        dock.apply_chunk(chunk("term-1", (i - 1) * 900, i * 900, &"你".repeat(300)));
    }
    let output = &dock.active().unwrap().output;
    assert!(output.len() <= MIN_TRANSCRIPT_BYTES);
    assert!(dock.active().unwrap().transcript_page().discarded_bytes > 0);
    assert!(output.chars().all(|c| c == '你'));
}


#[test]
fn real_vt_screen_tracks_cursor_while_text_log_remains_readable() {
    let mut dock = TerminalDock::default();
    assert_eq!(dock.view_mode, TerminalViewMode::Screen);
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    assert!(dock.apply_chunk(chunk("term-1", 0, 10, "hello\x1b[2DXY")));
    let tab = dock.active().unwrap();
    assert!(tab.screen.contents().starts_with("helXY"));
    assert!(!tab.screen.contents().contains("\x1b"));
    assert_eq!(tab.output, "helloXY");
    dock.toggle_view_mode();
    assert_eq!(dock.view_mode, TerminalViewMode::Transcript);
    dock.toggle_view_mode();
    assert_eq!(dock.view_mode, TerminalViewMode::Screen);
}


#[test]
fn truncated_host_scroll_reinitializes_vt_state_and_text_decoder() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    dock.apply_chunk(chunk("term-1", 0, 12, "old\x1b[?1049hAPP"));
    assert!(dock.active().unwrap().screen.alternate_screen());
    let mut snapshot = chunk("term-1", 12, 25, "new\n");
    snapshot.truncated = true;
    dock.apply_chunk(snapshot);
    assert!(!dock.active().unwrap().screen.alternate_screen());
    assert!(dock.active().unwrap().screen.contents().contains("new"));
    assert!(!dock.active().unwrap().screen.contents().contains("APP"));
    assert!(dock.active().unwrap().output.contains("truncated"));
}


#[test]
fn old_terminal_handles_are_not_silently_reattached_to_new_sessions() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    dock.update_sessions(vec![session("term-2")]);
    // Keep the old read-only transcript for inspection, but the caller
    // must explicitly choose a new handle; it is not taken over.
    assert_eq!(dock.active().unwrap().handle, "term-1");
    assert!(!dock.open("absent"));
    assert!(dock.open("term-2"));
    assert_eq!(dock.active().unwrap().handle, "term-2");
}


#[test]
fn stale_async_response_never_populates_reopened_same_handle() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    assert!(dock.open("term-1"));
    let old = dock.active_ticket().unwrap();
    dock.close(0);
    assert!(dock.open("term-1"));
    let new = dock.active_ticket().unwrap();
    assert_ne!(new, old);
    assert!(!dock.apply_ticket_chunk(&old, chunk("term-1", 0, 5, "stale")));
    assert!(dock.active().unwrap().output.is_empty());
    assert!(dock.apply_ticket_chunk(&new, chunk("term-1", 0, 5, "fresh")));
    assert_eq!(dock.active().unwrap().output, "fresh");
    assert!(!dock.apply_ticket_chunk(&new, chunk("term-1", 0, 10, "duplicate")));
    assert_eq!(dock.active().unwrap().output, "fresh");
}


#[test]
fn disconnected_host_preserves_transcript_and_cancels_new_reads() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    assert!(dock.open("term-1"));
    assert!(dock.apply_chunk(chunk("term-1", 0, 4, "keep")));
    let ticket = dock.active_ticket().unwrap();
    dock.update_sessions(Vec::new());
    assert!(dock.active_ticket().is_none());
    assert!(!dock.apply_ticket_chunk(&ticket, chunk("term-1", 4, 8, "stale")));
    assert_eq!(dock.active().unwrap().output, "keep");
    assert!(!dock.active().unwrap().running);
    // Reconnecting with the same Host session lets the existing tab
    // advance from its previous cursor.
    dock.update_sessions(vec![session("term-1")]);
    let new = dock.active_ticket().unwrap();
    assert_eq!(new.cursor, Some(4));
    assert_eq!(new, ticket);
    assert!(dock.apply_ticket_chunk(&new, chunk("term-1", 4, 8, "more")));
    assert_eq!(dock.active().unwrap().output, "keepmore");
}


#[test]
fn reused_handle_with_different_tab_requires_explicit_new_selection() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![session("term-1")]);
    dock.open("term-1");
    let prior = dock.active_ticket().unwrap();
    assert!(dock.apply_chunk(chunk("term-1", 0, 4, "old!")));
    let mut replacement = session("term-1");
    replacement.tab_id = "completely-new-tab".into();
    dock.update_sessions(vec![replacement]);
    assert!(dock.active_ticket().is_none());
    assert!(!dock.active().unwrap().running);
    assert_eq!(dock.active().unwrap().output, "old!");
    assert!(!dock.apply_ticket_chunk(&prior, chunk("term-1", 4, 8, "bad!")));
    assert!(dock.open("term-1"));
    let next = dock.active_ticket().unwrap();
    assert_ne!(prior, next);
    assert!(dock.active().unwrap().output.is_empty());
    assert!(dock.apply_ticket_chunk(&next, chunk("term-1", 0, 4, "new!")));
    assert_eq!(dock.active().unwrap().output, "new!");
}


#[test]
fn move_tab_reorders_tabs_and_keeps_active_identity_and_state() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![
        session("term-1"),
        session("term-2"),
        session("term-3"),
    ]);
    dock.open("term-1");
    dock.open("term-2");
    dock.open("term-3");
    dock.apply_chunk(chunk("term-1", 0, 3, "one"));
    dock.apply_chunk(chunk("term-3", 0, 5, "three\x1b[31m!"));
    assert_eq!(dock.active_tab, Some(2));

    // Drag the active tab to the front: the index follows the terminal.
    assert!(dock.move_tab(2, 0));
    assert_eq!(dock.tabs[0].handle, "term-3");
    assert_eq!(dock.active_tab, Some(0));
    let active = dock.active().unwrap();
    assert_eq!(active.handle, "term-3");
    assert_eq!(active.output, "three!");
    assert_eq!(active.next_cursor, Some(5));
    assert!(active.screen.contents().contains('!'));

    // Drag another tab across the active one; selection still tracks
    // the same terminal tab rather than the numeric slot.
    assert!(dock.move_tab(2, 1));
    assert_eq!(dock.active_tab, Some(0));
    assert_eq!(dock.active().unwrap().handle, "term-3");

    assert!(dock.move_tab(0, 2));
    assert_eq!(dock.active_tab, Some(2));
    assert_eq!(dock.active().unwrap().handle, "term-3");
    assert_eq!(dock.active().unwrap().output, "three!");
    assert!(!dock.move_tab(3, 0));
    assert!(!dock.move_tab(0, 3));
}


#[test]
fn activate_next_and_previous_wrap_around_and_tolerate_empty_dock() {
    let mut dock = TerminalDock::default();
    assert!(!dock.activate_next());
    assert!(!dock.activate_previous());

    dock.update_sessions(vec![session("term-1"), session("term-2")]);
    dock.open("term-1");
    dock.open("term-2");
    assert_eq!(dock.active_tab, Some(1));
    assert!(dock.activate_previous());
    assert_eq!(dock.active_tab, Some(0));
    assert!(dock.activate_previous());
    assert_eq!(dock.active_tab, Some(1));
    assert!(dock.activate_next());
    assert_eq!(dock.active_tab, Some(0));
    assert!(dock.activate_next());
    assert_eq!(dock.active_tab, Some(1));

    // A single remaining tab wraps onto itself without error.
    dock.close(0);
    assert_eq!(dock.tabs.len(), 1);
    assert!(dock.activate_next());
    assert_eq!(dock.active_tab, Some(0));
    assert!(dock.activate_previous());
    assert_eq!(dock.active_tab, Some(0));

    dock.close(0);
    assert!(!dock.activate_next());
    assert!(!dock.activate_previous());
}


#[test]
fn workspace_reconciliation_mirrors_host_sessions_without_stealing_focus() {
    let mut dock = TerminalDock::default();
    let first = session("first");
    let mut shell = session("shell");
    shell.agent_type = None;
    let mut foreign = session("foreign");
    foreign.workspace_id = "workspace-2".into();
    dock.update_sessions(vec![first.clone(), shell.clone(), foreign.clone()]);
    assert!(dock.open("first"));
    assert!(dock.apply_chunk(chunk("first", 0, 5, "hello")));
    let original = dock.context_target_at(0).unwrap();
    assert!(dock.reconcile_workspace_sessions("workspace-1"));
    assert_eq!(dock.tabs.len(), 2);
    assert_eq!(dock.active().unwrap().handle, "first");
    assert_eq!(dock.active().unwrap().output, "hello");
    assert_eq!(dock.context_target_at(0), Some(original));
    assert!(!dock.reconcile_workspace_sessions("workspace-1"));
    assert!(!dock.tabs.iter().any(|tab| tab.handle == "foreign"));
    dock.update_sessions(vec![shell, foreign]);
    assert!(dock.reconcile_workspace_sessions("workspace-1"));
    assert_eq!(dock.tabs.len(), 1);
    assert_eq!(dock.active().unwrap().handle, "shell");
}


#[test]
fn confirmed_close_removes_only_the_exact_host_session() {
    let mut dock = TerminalDock::default();
    let first = session("first");
    let second = session("second");
    dock.update_sessions(vec![first.clone(), second.clone()]);
    assert!(dock.reconcile_workspace_sessions("workspace-1"));
    let target = dock.context_target_at(0).unwrap();
    dock.confirm_workspace_session_closed(&target);
    assert_eq!(dock.sessions, vec![second.clone()]);
    assert_eq!(dock.tabs.len(), 1);
    assert_eq!(dock.active().unwrap().handle, "second");
    assert!(!dock.reconcile_workspace_sessions("workspace-1"));

    // A late ACK cannot remove a different Workspace/Tab using the
    // same opaque handle.
    let mut recycled = first;
    recycled.workspace_id = "workspace-2".into();
    recycled.tab_id = "recycled-tab".into();
    dock.update_sessions(vec![second, recycled.clone()]);
    dock.confirm_workspace_session_closed(&target);
    assert!(dock.sessions.iter().any(|value| value == &recycled));
}


#[test]
fn workspace_session_tabs_are_not_limited_to_eight_previews() {
    let mut dock = TerminalDock::default();
    dock.update_sessions((0..12).map(|i| session(&format!("term-{i}"))).collect());
    assert!(dock.reconcile_workspace_sessions("workspace-1"));
    assert_eq!(dock.tabs.len(), 12);
}


#[test]
fn close_others_and_close_to_right_drop_only_local_preview_tabs() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![
        session("term-1"),
        session("term-2"),
        session("term-3"),
    ]);
    dock.open("term-1");
    dock.open("term-2");
    dock.open("term-3");
    dock.activate(0);

    assert_eq!(dock.close_others(1), 2);
    assert_eq!(dock.tabs.len(), 1);
    assert_eq!(dock.tabs[0].handle, "term-2");
    assert_eq!(dock.active_tab, Some(0));
    // Closing previews never removes Host sessions or terminates PTYs.
    assert_eq!(dock.sessions.len(), 3);

    dock.open("term-1");
    dock.open("term-3");
    assert_eq!(dock.tabs.len(), 3);
    assert_eq!(dock.active_tab, Some(2));
    assert_eq!(dock.close_to_right(0), 2);
    assert_eq!(dock.tabs.len(), 1);
    assert_eq!(dock.tabs[0].handle, "term-2");
    assert_eq!(dock.active_tab, Some(0));
    assert_eq!(dock.sessions.len(), 3);

    assert_eq!(dock.close_others(9), 0);
    assert_eq!(dock.close_to_right(9), 0);
    assert_eq!(dock.tabs.len(), 1);
}


#[test]
fn moved_tab_keeps_ticket_valid_but_bulk_close_makes_it_stale() {
    let mut dock = TerminalDock::default();
    dock.update_sessions(vec![
        session("term-1"),
        session("term-2"),
        session("term-3"),
    ]);
    dock.open("term-1");
    dock.open("term-2");
    dock.open("term-3");
    dock.activate(1);
    let moved = dock.active_ticket().unwrap();

    // Reordering preserves generation and cursor, so an in-flight read
    // for the moved tab still applies to the same terminal.
    assert!(dock.move_tab(1, 0));
    assert!(dock.apply_ticket_chunk(&moved, chunk("term-2", 0, 4, "fine")));
    assert_eq!(dock.tabs[0].output, "fine");

    dock.activate(2);
    let dropped = dock.active_ticket().unwrap();
    assert_eq!(dropped.handle, "term-3");
    assert_eq!(dock.close_others(0), 2);
    assert!(!dock.apply_ticket_chunk(&dropped, chunk("term-3", 0, 3, "stale")));
    assert_eq!(dock.tabs.len(), 1);
    assert_eq!(dock.tabs[0].output, "fine");
}


#[test]
fn terminal_context_tracks_host_identity_through_reorder_and_rejects_recycled_handle() {
    let mut dock = TerminalDock::for_workspace(11);
    dock.update_sessions(vec![
        session("term-1"),
        session("term-2"),
        session("term-3"),
    ]);
    for name in ["term-1", "term-2", "term-3"] {
        assert!(dock.open(name));
    }
    assert!(dock.activate(2));
    let context = dock.context_target_at(0).unwrap();
    assert_eq!(context.handle, "term-1");
    assert_eq!(dock.index_for_context(&context), Some(0));
    assert!(dock.context_target_is_live(&context));
    assert!(dock.move_tab(0, 1));
    assert_eq!(dock.index_for_context(&context), Some(1));
    assert_eq!(dock.active().unwrap().handle, "term-3");

    // Right-click "Close to Right" affects its clicked tab, while the
    // Host inventory remains intact and no PTY is terminated.
    let count = dock.close_to_right(dock.index_for_context(&context).unwrap());
    assert_eq!(count, 1);
    assert_eq!(dock.active().unwrap().handle, "term-1");
    assert_eq!(dock.sessions.len(), 3);

    dock.close(dock.index_for_context(&context).unwrap());
    assert!(dock.index_for_context(&context).is_none());
    assert!(dock.open("term-1"));
    assert!(dock.index_for_context(&context).is_none());

    // Even a Host-reused opaque handle with a different Tab ID must
    // never become the target of a stale context menu.
    let mut reused = session("term-1");
    reused.tab_id = "new-host-tab".into();
    dock.update_sessions(vec![reused, session("term-2")]);
    assert!(!dock.context_target_is_live(&dock.context_target_at(1).unwrap()));
    assert!(dock.open("term-1"));
    assert!(dock.index_for_context(&context).is_none());
    assert_eq!(dock.sessions.len(), 2);
}


#[test]
fn transient_host_inventory_failure_preserves_preview_until_authenticated_recovery() {
    let original = session("pty-recover");
    let mut dock = TerminalDock::for_workspace(7);
    dock.update_sessions(vec![original.clone()]);
    assert!(dock.open("pty-recover"));
    dock.tabs[0].screen.feed("before disconnect");
    let previous_screen = dock.tabs[0].screen.contents();
    let target = dock.context_target_at(0).unwrap();
    assert!(dock.context_target_is_live(&target));

    // A failed CLI list is NOT proof that Host terminated the PTY.
    dock.note_session_list_failure();
    assert_eq!(dock.sessions.len(), 1);
    assert!(dock.tabs[0].running);
    assert_eq!(dock.tabs[0].screen.contents(), previous_screen);
    assert!(!dock.context_target_is_live(&target)); // no stale writes

    assert!(dock.apply_session_list(7, vec![original]));
    assert!(dock.context_target_is_live(&target));
    assert_eq!(dock.tabs[0].screen.contents(), previous_screen);

    // A successful empty Host inventory is definitive; do not resurrect.
    assert!(dock.apply_session_list(7, vec![]));
    assert!(!dock.tabs[0].running);
    assert!(!dock.context_target_is_live(&target));
}


#[test]
fn context_target_cannot_cross_workspaces_or_select_stopped_host() {
    let mut old = TerminalDock::for_workspace(1);
    old.update_sessions(vec![session("shared")]);
    old.open("shared");
    let token = old.context_target_at(0).unwrap();
    let mut next = TerminalDock::for_workspace(2);
    next.update_sessions(vec![session("shared")]);
    next.open("shared");
    assert!(next.index_for_context(&token).is_none());
    assert!(!next.context_target_is_live(&token));
    next.sessions[0].running = false;
    assert!(!next.context_target_is_live(&next.context_target_at(0).unwrap()));
}
