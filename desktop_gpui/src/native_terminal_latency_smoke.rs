// Included by the isolated debug Workbench smoke runner. Types into a real
// shell of an isolated Host and measures the time until its echo is drawn.

#[derive(Default)]
struct EchoRun {
    typed: Option<(Instant, String)>,
    busy: bool,
    samples: Vec<f64>,
    seen: Option<Instant>,
    watchers: Vec<gpui::Subscription>,
}

thread_local! {
    static ECHO: std::cell::RefCell<EchoRun> = std::cell::RefCell::default();
}

const LATENCY_HANDLE: &str = "terminal-latency";
const LATENCY_WORKSPACE: &str = "terminal-latency-fixture";
const LATENCY_KEYS: usize = 60;
const FLOOD_LINES: usize = 40_000;

fn latency_screen(view: &Workbench) -> String {
    view.terminals.tabs.iter().find(|tab| tab.handle == LATENCY_HANDLE)
        .map(|tab| tab.screen.contents()).unwrap_or_default()
}

fn advance_terminal_latency(step: usize, fixture: &Fixture, host: &mut FavoriteHost, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App) -> Result<bool, String> {
    let expect = |text: String, cx: &mut App| {
        ECHO.with_borrow_mut(|run| { run.typed = Some((Instant::now(), text)); run.seen = None; });
        entity.update(cx, |_, cx| cx.notify());
    };
    match step {
        0 => {
            let flood = (0..FLOOD_LINES).map(|n| format!("{n:06} the quick brown fox jumps over the lazy dog\r\n")).collect::<String>();
            std::fs::write(host.runtime.join("flood.txt"), flood).map_err(|e| e.to_string())?;
            host.peer.as_mut().ok_or("isolated Host peer unavailable")?.request("createOrAttach", serde_json::json!({
                "sessionId": LATENCY_HANDLE, "workspaceId": LATENCY_WORKSPACE, "tabId": "tab-latency",
                "workingDirectory": host.runtime.to_string_lossy(),
                "launch": {"shell": "cmd.exe", "arguments": ["/d", "/q", "/k", "prompt $G"], "environment": {
                    "SystemRoot": std::env::var("SystemRoot").unwrap_or_default(),
                    "PATH": std::env::var("PATH").unwrap_or_default()}},
                "cols": 120, "rows": 40,
            }))?;
            entity.update(cx, |view, cx| {
                view.runtime_bridge = Some(host.bridge.clone());
                view.terminals.update_sessions(vec![TerminalSession {
                    handle: LATENCY_HANDLE.into(), workspace_id: LATENCY_WORKSPACE.into(), tab_id: "tab-latency".into(), running: true,
                    agent_type: None, agent_state: None, interrupted: false,
                    agent_state_started_at: None, agent_updated_at: None,
                    agent_context: None, builtin_mcp_status: None, shell_family: None, awaits_confirmation: false, display_agent_type: None,
                }]);
                view.select_terminal(LATENCY_HANDLE.into(), cx);
                view.terminals.view_mode = TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                let index = view.terminals.tabs.iter().position(|tab| tab.handle == LATENCY_HANDLE).unwrap();
                let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(index).unwrap());
                view.focus_mixed_tab(&identity, window, cx);
                view.start_terminal_polling(window.window_handle(), cx);
                cx.notify();
            });
            // Every drawn output passes a notification of one of the two first.
            let look = |view: &Workbench| ECHO.with_borrow_mut(|run| {
                if run.seen.is_some() { return; }
                let Some((_, text)) = &run.typed else { return };
                if latency_screen(view).contains(text.as_str()) { run.seen = Some(Instant::now()); }
            });
            let redraw = entity.read(cx).terminal_redraw.clone();
            let workbench = entity.downgrade();
            let watchers = vec![
                cx.observe(entity, move |view, cx| look(view.read(cx))),
                cx.observe(&redraw, move |_, cx| if let Some(view) = workbench.upgrade() { look(view.read(cx)) }),
            ];
            ECHO.with_borrow_mut(|run| run.watchers = watchers);
        }
        1 => if !latency_screen(entity.read(cx)).contains('>') { return Ok(false); },
        2 => {
            let count = ECHO.with_borrow_mut(|run| {
                if let (Some((typed, _)), Some(seen)) = (&run.typed, run.seen) {
                    run.samples.push(seen.duration_since(*typed).as_secs_f64() * 1000.);
                    run.typed = None;
                }
                if run.busy || run.typed.is_some() { return None; }
                run.busy = run.samples.len() < LATENCY_KEYS;
                Some(run.samples.len())
            });
            let Some(count) = count else { return Ok(false) };
            if count < LATENCY_KEYS {
                // Do not type in step with any timer.
                let delay = Duration::from_millis(count as u64 * 17 % 50);
                let entity = entity.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(delay).await;
                    entity.update(cx, |view, cx| {
                        let key = char::from(b'a' + (count % 26) as u8);
                        let text = format!(">{}{key}", (0..count).map(|n| char::from(b'a' + (n % 26) as u8)).collect::<String>());
                        ECHO.with_borrow_mut(|run| { run.busy = false; run.typed = Some((Instant::now(), text)); run.seen = None; });
                        view.enqueue_terminal_text(key.into(), cx);
                    });
                }).detach();
                return Ok(false);
            }
            let mut samples = ECHO.with_borrow_mut(|run| std::mem::take(&mut run.samples));
            samples.sort_by(f64::total_cmp);
            println!("TERMINAL_PERF echo median={:.1}ms p90={:.1}ms max={:.1}ms",
                samples[samples.len() / 2], samples[samples.len() * 9 / 10], samples[samples.len() - 1]);
            entity.update(cx, |view, cx| view.enqueue_terminal_text("\x1b".into(), cx));
        }
        3 => {
            expect("FLOOD-END".into(), cx);
            crate::native_render_metrics::take();
            entity.update(cx, |view, cx| view.enqueue_terminal_text("type flood.txt & echo FLOOD^-END\r".into(), cx));
        }
        4 => {
            let Some(spent) = ECHO.with_borrow(|run| Some(run.seen? - run.typed.as_ref()?.0)) else { return Ok(false) };
            println!("TERMINAL_PERF flood of {FLOOD_LINES} lines shown after {:.2}s | {:.0} redraws/s", spent.as_secs_f64(),
                f64::from(crate::native_render_metrics::take()[0].0) / spent.as_secs_f64());
            ECHO.take();
            fixture.verify_untouched()?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
