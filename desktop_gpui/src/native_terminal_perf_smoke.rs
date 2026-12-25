// Included by the isolated debug Workbench smoke runner. Measures drawn
// frames of a full terminal, without a Host and without asserting a time.

thread_local! {
    static PERF_PHASE: std::cell::Cell<Option<(Instant, f64, u64)>> = const { std::cell::Cell::new(None) };
}

/// Processor seconds of this process.
#[cfg(windows)]
fn perf_cpu() -> f64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the pseudo handle and the four local outputs are valid.
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) }.is_err() { return 0.; }
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as f64;
    (ticks(kernel) + ticks(user)) / 1e7
}
#[cfg(not(windows))]
fn perf_cpu() -> f64 { 0. }

fn perf_line(index: u64) -> String {
    format!("\x1b[3{}m{index:06}\x1b[0m src/module_{index}.rs: \x1b[1mcompiled\x1b[0m 測試輸出 with {} warnings in {}ms\r\n",
        1 + index % 6, index % 9, index * 7 % 1000)
}

fn perf_frames(name: &str, frames: u32, window: &mut Window, cx: &mut App,
    mut change: impl FnMut(u32, &mut Window, &mut App)) {
    window.draw(cx).clear(cx);
    crate::native_render_metrics::take();
    let mut samples = Vec::new();
    for frame in 0..frames {
        change(frame, window, cx);
        let started = Instant::now();
        window.draw(cx).clear(cx);
        samples.push(started.elapsed().as_secs_f64() * 1000.);
    }
    let costs = crate::native_render_metrics::take();
    samples.sort_by(f64::total_cmp);
    let each = |index: usize| costs[index].1.as_secs_f64() * 1000. / f64::from(frames);
    println!("TERMINAL_PERF {name} frame median={:.2}ms p95={:.2}ms | workbench renders={} {:.2}ms | rows={:.2}ms | shaped rows={:.1} {:.2}ms",
        samples[samples.len() / 2], samples[samples.len() * 95 / 100],
        costs[0].0, each(0), each(1), f64::from(costs[2].0) / f64::from(frames), each(2));
}

fn advance_terminal_perf(step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App) -> Result<bool, String> {
    const HANDLE: &str = "terminal-perf";
    const WORKSPACE: &str = "terminal-perf-fixture";
    let feed = |lines: std::ops::Range<u64>, cx: &mut App| {
        let text = lines.map(perf_line).collect::<String>();
        entity.update(cx, |view, cx| {
            let index = view.terminals.tabs.iter().position(|tab| tab.handle == HANDLE).unwrap();
            view.terminals.tabs[index].screen.feed(&text);
            cx.notify();
        });
    };
    match step {
        0 => {
            for index in 0..120 {
                std::fs::write(fixture.root.join(format!("changed-{index:03}.txt")), "changed\n").map_err(|e| e.to_string())?;
            }
            entity.update(cx, |view, cx| {
                view.terminals.update_sessions(vec![TerminalSession {
                    handle: HANDLE.into(), workspace_id: WORKSPACE.into(), tab_id: "tab-perf".into(), running: true,
                    agent_type: None, agent_state: None, interrupted: false,
                    agent_state_started_at: None, agent_updated_at: None,
                    agent_context: None, builtin_mcp_status: None, display_agent_type: None,
                }]);
                view.select_terminal(HANDLE.into(), cx);
                let text = (0..200).map(perf_line).collect::<String>();
                assert!(view.terminals.apply_stream_snapshot(HANDLE, WORKSPACE, "tab-perf", text.len() as u64, 45, 120, text.as_bytes()));
                view.terminals.view_mode = TerminalViewMode::Screen;
                view.sync_mixed_tabs(cx);
                let index = view.terminals.tabs.iter().position(|tab| tab.handle == HANDLE).unwrap();
                let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(index).unwrap());
                view.focus_mixed_tab(&identity, window, cx);
                view.right_sidebar_view = RightSidebarView::Git;
                view.right_sidebar_visible = true;
                view.refresh_git(cx);
                cx.notify();
            });
        }
        1 => {
            let view = entity.read(cx);
            if view.git_snapshot.as_ref().is_none_or(|snapshot| snapshot.changed_files.len() < 100) { return Ok(false); }

        }
        2 => {
            perf_frames("unchanged", 60, window, cx, |_, _, cx| entity.update(cx, |_, cx| cx.notify()));
            perf_frames("one-line", 60, window, cx, |frame, _, cx| feed(1000 + u64::from(frame)..1001 + u64::from(frame), cx));
            perf_frames("full-screen", 60, window, cx, |frame, _, cx| {
                let first = 5000 + u64::from(frame) * 45;
                feed(first..first + 45, cx);
            });
            // Which part of the window a redraw pays for.
            let notify = |_: u32, _: &mut Window, cx: &mut App| entity.update(cx, |_, cx| cx.notify());
            entity.update(cx, |view, _| view.right_sidebar_visible = false);
            perf_frames("no right panel", 60, window, cx, notify);
            entity.update(cx, |view, _| view.projects_sidebar_collapsed = true);
            perf_frames("terminal only", 60, window, cx, notify);
            entity.update(cx, |view, _| view.terminals.view_mode = TerminalViewMode::Transcript);
            perf_frames("no terminal grid", 60, window, cx, notify);
            entity.update(cx, |view, _| {
                view.terminals.view_mode = TerminalViewMode::Screen;
                view.projects_sidebar_collapsed = false;
                view.right_sidebar_visible = true;
            });
        }
        // The drawing below follows the display, so this needs a visible window.
        3 | 5 | 7 | 9 => {
            entity.update(cx, |view, cx| {
                view.quota_loading = step == 7 || step == 9;
                cx.notify();
            });
            crate::native_render_metrics::take();
            PERF_PHASE.set(Some((Instant::now(), perf_cpu(), 0)));
        }
        4 | 6 | 8 | 10 => {
            let (started, cpu, lines) = PERF_PHASE.get().ok_or("phase not started")?;
            if step == 6 || step == 10 {
                // The runner ticks every 80 ms; each tick stands for new output.
                feed(20_000 + lines..20_002 + lines, cx);
                PERF_PHASE.set(Some((started, cpu, lines + 2)));
            }
            let spent = started.elapsed().as_secs_f64();
            if spent < 5. { return Ok(false); }
            let costs = crate::native_render_metrics::take();
            println!("TERMINAL_PERF live {} | {:.1}% of one core | {:.0} workbench renders/s",
                match step { 4 => "idle", 6 => "output", 8 => "spinner", _ => "output+spinner" },
                (perf_cpu() - cpu) / spent * 100., f64::from(costs[0].0) / spent);
        }
        _ => return Ok(false),
    }
    Ok(true)
}
