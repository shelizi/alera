//! Real CLI/Host/PTY reconnect acceptance. Only invoked by the opt-in
//! isolated Windows Host conformance test with a disposable runtime.
use alera_gpui_desktop::{
    runtime_bridge::RuntimeCliBridge,
    terminal::{TerminalDock, TerminalSession, TranscriptPageMove},
    terminal_stream_bridge::{NativeTerminalStreamBridge, StreamViewUpdate},
};
use std::{path::Path, time::{Duration, Instant}};

const SESSION: &str = "gpui-reconnect-fixture";
const WS: &str = "gpui-reconnect-workspace";
const TAB: &str = "gpui-reconnect-tab";
const ANCHOR: &str = "ALERA_OLD_HISTORY_ANCHOR";
const FIRST: &str = "ALERA_BEFORE_DISCONNECT";
const SECOND: &str = "ALERA_DURING_DISCONNECT";
const THIRD: &str = "ALERA_LIVE_AFTER_RESUME";

#[derive(Default)]
struct Counts { snapshots: usize, resumed: usize, bytes: usize }

fn poll(bridge: &mut NativeTerminalStreamBridge, dock: &mut TerminalDock, counts: &mut Counts) {
    let started = Instant::now();
    let mut parsed = 0;
    for event in bridge.poll_updates() {
        match event {
            StreamViewUpdate::Snapshot { identity, bytes, cursor, rows, cols } => {
                assert!(dock.stage_stream_snapshot(&identity.session_id, &identity.workspace_id,
                    &identity.tab_id, cursor, rows, cols, &bytes), "snapshot owner mismatch");
                parsed += bytes.len();
            }
            StreamViewUpdate::SnapshotComplete { identity } => {
                assert!(dock.finish_stream_snapshot(&identity.session_id, &identity.workspace_id,
                    &identity.tab_id), "snapshot completion rejected");
                counts.snapshots += 1;
            }
            StreamViewUpdate::Resumed { identity, from_cursor, rows, cols } => {
                assert!(dock.resume_stream_delta(&identity.session_id, &identity.workspace_id,
                    &identity.tab_id, from_cursor, rows, cols), "resume identity/cursor/geometry rejected");
                counts.resumed += 1;
            }
            StreamViewUpdate::Output { identity, bytes, .. } => {
                if !bytes.is_empty() {
                    assert!(dock.apply_stream_output(&identity.session_id, &identity.workspace_id,
                        &identity.tab_id, &bytes), "ordered output rejected");
                    parsed += bytes.len();
                }
            }
            StreamViewUpdate::Failed(_) => panic!("real CLI/Host stream refused a fixture request"),
            StreamViewUpdate::Disconnected => panic!("unexpected stream disconnect"),
            _ => {}
        }
    }
    counts.bytes += parsed;
    bridge.note_ui_parse(parsed, started.elapsed());
}

fn until(bridge: &mut NativeTerminalStreamBridge, dock: &mut TerminalDock, counts: &mut Counts,
    predicate: impl Fn(&TerminalDock, &Counts) -> bool, description: &str)
{
    let deadline = Instant::now() + Duration::from_secs(35);
    while !predicate(dock, counts) {
        assert!(Instant::now() < deadline, "{description}");
        poll(bridge, dock, counts);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn settle(bridge: &mut NativeTerminalStreamBridge, dock: &mut TerminalDock, counts: &mut Counts) {
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        poll(bridge, dock, counts);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    assert_eq!(args.len(), 2, "requires private conformance CLI and runtime");
    let cli = Path::new(&args[0]);
    let root = Path::new(&args[1]);
    assert_eq!(std::fs::read_to_string(root.join("gpui-reconnect-fixture.marker"))?, "isolated-host-conformance");
    assert!(cli.is_file() && root.join("runtime-host.json").is_file());
    let runtime = RuntimeCliBridge::new(cli.to_path_buf(), root);
    let mut dock = TerminalDock::for_workspace(1);
    dock.set_scrollback_lines(10_000);
    dock.update_sessions(vec![TerminalSession {
        handle: SESSION.into(), workspace_id: WS.into(), tab_id: TAB.into(),
        running: true, agent_type: None, display_agent_type: None, agent_state: None, interrupted: false,
        agent_state_started_at: None, agent_updated_at: None, agent_context: None,
        builtin_mcp_status: None,
        shell_family: None,
        awaits_confirmation: false,
    }]);
    assert!(dock.open(SESSION));
    let mut bridge = NativeTerminalStreamBridge::start(&runtime)?;
    let mut counts = Counts::default();
    bridge.ensure_observing(SESSION, WS, TAB);
    until(&mut bridge, &mut dock, &mut counts, |_, c| c.snapshots == 1, "initial real Host snapshot missing");
    std::fs::write(root.join("phase1.trigger"), b"1")?;
    until(&mut bridge, &mut dock, &mut counts, |d, _| d.active().unwrap().output.contains(FIRST), "first PTY marker missing");
    settle(&mut bridge, &mut dock, &mut counts);
    let tab = dock.active().unwrap();
    assert!(tab.output.len() > 48 * 1024 && tab.output.contains(ANCHOR), "old transcript missing");
    assert_eq!(tab.screen.search_literal(ANCHOR).total_matches, 1);
    let before = tab.output.clone();
    let cursor = tab.next_cursor.expect("real Host cursor");
    while dock.tabs[0].navigate_transcript(TranscriptPageMove::Older) {}
    let pinned = dock.tabs[0].transcript_page();
    assert!(pinned.text.contains(ANCHOR));
    println!("REAL_RECONNECT_PASS first_snapshot=1 retained_bytes={} cursor={cursor}", before.len());

    // Drop the actual CLI child and keep the same Host-owned live PTY.
    drop(bridge);
    dock.prepare_stream_reconnect();
    assert_eq!(dock.tabs[0].retained_stream_resume_cursor(), Some(cursor));
    std::fs::write(root.join("phase2.trigger"), b"1")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !root.join("phase2.ready").is_file() {
        assert!(Instant::now() < deadline, "PTY did not emit while disconnected");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));

    let mut bridge = NativeTerminalStreamBridge::start(&runtime)?;
    let mut counts = Counts::default();
    bridge.ensure_observing_with_cursor(SESSION, WS, TAB, Some(cursor));
    until(&mut bridge, &mut dock, &mut counts, |d, c| c.resumed == 1 && d.active().unwrap().output.contains(SECOND), "real reconnect did not deliver delta");
    settle(&mut bridge, &mut dock, &mut counts);
    assert_eq!(counts.snapshots, 0, "valid retained cursor was replaced by a full snapshot");
    let tab = dock.active().unwrap();
    assert!(tab.output.starts_with(&before));
    assert_eq!(tab.output.matches(ANCHOR).count(), 1);
    assert_eq!(tab.output.matches(FIRST).count(), 1);
    assert_eq!(tab.output.matches(SECOND).count(), 1);
    assert_eq!(tab.screen.search_literal(ANCHOR).total_matches, 1);
    let page = tab.transcript_page();
    assert_eq!((page.start, page.end, page.text.as_str(), page.following_latest),
        (pinned.start, pinned.end, pinned.text.as_str(), pinned.following_latest));
    let resumed_cursor = tab.next_cursor.unwrap();
    assert_eq!(resumed_cursor - cursor, counts.bytes as u64);
    println!("REAL_RECONNECT_PASS resumed=1 snapshots=0 delta_bytes={} cursor={resumed_cursor} pinned_old_page=1", counts.bytes);

    std::fs::write(root.join("phase3.trigger"), b"1")?;
    until(&mut bridge, &mut dock, &mut counts, |d, _| d.active().unwrap().output.contains(THIRD), "live output missing after reconnect");
    settle(&mut bridge, &mut dock, &mut counts);
    let tab = dock.active().unwrap();
    assert_eq!(tab.output.matches(THIRD).count(), 1);
    assert_eq!(tab.output.matches(SECOND).count(), 1);
    let page = tab.transcript_page();
    assert_eq!((page.start, page.end, page.text.as_str(), page.following_latest),
        (pinned.start, pinned.end, pinned.text.as_str(), pinned.following_latest));
    assert_eq!(tab.next_cursor.unwrap() - cursor, counts.bytes as u64);
    assert!(dock.tabs[0].navigate_transcript(TranscriptPageMove::Latest));
    assert!(dock.tabs[0].transcript_page().text.contains(THIRD));
    println!("REAL_RECONNECT_PASS live_after_resume=1 exact_cursor=1 no_duplicate_markers=1");
    drop(bridge);
    Ok(())
}
