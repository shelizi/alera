//! Which redraws reach the status bar of the real Workbench. The isolated
//! smoke build starts no poll, so nothing here asks a user's Runtime Host.
use super::*;

pub(crate) const STEPS: usize = 6;

/// How often the Workbench and the bar were built for one frame.
fn draw(window: &mut Window, cx: &mut App) -> (u32, u32) {
    native_render_metrics::take();
    window.draw(cx).clear(cx);
    let costs = native_render_metrics::take();
    (
        costs[native_render_metrics::Cost::WorkbenchRender as usize].0,
        costs[native_render_metrics::Cost::StatusBarRender as usize].0,
    )
}

fn draw_after_workbench_change(
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> (u32, u32) {
    draw(window, cx);
    entity.update(cx, |_, cx| cx.notify());
    draw(window, cx)
}

fn show_quota(bar: &Entity<StatusBar>, used: u64, cx: &mut App) {
    let payload = serde_json::json!({"snapshots":[{
        "provider":"codex","accountId":"default","status":"ok",
        "windows":[{"label":"5 hour","usedPercent":used}],
    }]});
    let rows = alera_gpui_desktop::agent_quota::parse_quota_snapshots(&payload).unwrap();
    bar.update(cx, |bar, cx| {
        bar.quota_snapshots = rows;
        cx.notify();
    });
}

pub(crate) fn advance(
    step: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let bar = entity.read(cx).status_bar.clone();
    match step {
        0 => show_quota(&bar, 10, cx),
        1 => {
            // Starting up and focus changes redraw everything for a while.
            if draw_after_workbench_change(entity, window, cx) != (1, 0) {
                return Ok(false);
            }
            show_quota(&bar, 20, cx);
            let (_, built) = draw(window, cx);
            if built != 1 {
                return Err(format!("new quotas built the bar {built} times"));
            }
            entity.update(cx, |view, cx| {
                view.git_action_busy = true;
                cx.notify();
            });
        }
        2 => {
            if !bar.read(cx).inputs.branch_busy {
                return Err("the bar missed a running Git action".into());
            }
            entity.update(cx, |view, cx| {
                view.git_action_busy = false;
                cx.notify();
            });
        }
        3 => {
            // Drawn without a notification of the Workbench.
            entity.update(cx, |view, _| {
                let enabled = &mut view.native_settings.keep_alive_enabled;
                *enabled = !*enabled;
            });
            draw(window, cx);
        }
        4 => {
            let enabled = entity.read(cx).native_settings.keep_alive_enabled;
            if bar.read(cx).inputs.keep_alive.enabled != enabled {
                return Err("the bar missed a change without a notification".into());
            }
            entity.update(cx, |view, cx| {
                view.native_settings.keep_alive_enabled = !enabled;
                cx.notify();
            });
            bar.update(cx, |bar, cx| {
                bar.quota_popover_open = true;
                cx.notify();
            });
            if draw_after_workbench_change(entity, window, cx).1 != 1 {
                return Err("an open panel did not follow the Workbench".into());
            }
            bar.update(cx, |bar, cx| {
                bar.quota_popover_open = false;
                cx.notify();
            });
        }
        5 => {
            if draw_after_workbench_change(entity, window, cx) != (1, 0) {
                return Ok(false);
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
