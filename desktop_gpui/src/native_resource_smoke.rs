//! Real painted Resource Manager with synthetic readings. The poll is parked,
//! so the fixture never reaches a user's Runtime Host.
use super::*;

fn reading(sessions: usize) -> Snapshot {
    let rows = (0..sessions)
        .map(|index| {
            serde_json::json!({"workspaceId":format!("workspace-{}",index / 4),"sessionId":format!("session-{index}"),
            "tabId":format!("tab-{index}"),"measured":true,"running":true,"shellPid":1000 + index,
            "cpuPercent":4.0,"memoryBytes":80_000_000u64 + index as u64,"processCount":3,"history":[1,3,2]})
        })
        .collect::<Vec<_>>();
    let value = serde_json::json!({"collectedAt":1,"warming":false,
        "host":{"cpuCoreCount":16,"usedMemoryBytes":100,"totalMemoryBytes":200},
        "processes":{"app":{"pid":std::process::id(),"memoryBytes":10,"cpuPercent":2.0,"processCount":1,"history":[1,2]},"host":null},
        "totals":{"cpuPercent":20.0,"memoryBytes":10},"sessions":rows});
    alera_gpui_desktop::resource_monitor::parse(&serde_json::to_vec(&value).unwrap(), std::process::id()).unwrap()
}

/// Without names every row would only say that it is unknown.
fn names() -> ResourceNames {
    alera_gpui_desktop::resource_inventory::ResourceInventory::read(|method, payload| {
        Ok(match method {
            "workspace.listAll" => (0..10)
                .map(|index| {
                    serde_json::json!({"id":format!("workspace-{index}"),"projectId":"project",
                    "name":format!("feat/example-{index}")})
                })
                .collect(),
            "project.list" => serde_json::json!([{"id":"project","name":"example"}]),
            _ => {
                let workspace = payload["workspaceId"].as_str().unwrap();
                let first = 4 * workspace.trim_start_matches("workspace-").parse::<usize>().unwrap();
                (first..first + 4)
                    .map(|index| {
                        serde_json::json!({"id":format!("tab-{index}"),"workspaceId":workspace,
                        "kind":"terminal","title":format!("Example Work {index}"),
                        "payload":{"terminalSessionId":format!("session-{index}")}})
                    })
                    .collect()
            }
        })
    })
    .unwrap()
    .names
}

pub(crate) const STEPS: usize = 4;

pub(crate) fn advance(
    step: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let bar = entity.read(cx).status_bar.clone();
    let handle = bar.read(cx).monitor.scroll.clone();
    let wheel = |lines: f32, window: &mut Window, cx: &mut App| {
        let position = handle.bounds().center();
        window.dispatch_event(
            gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, ..Default::default() }),
            cx,
        );
        window.dispatch_event(
            gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                position,
                delta: gpui::ScrollDelta::Lines(point(0.0, lines)),
                ..Default::default()
            }),
            cx,
        );
    };
    match step {
        0 => bar.update(cx, |view, cx| {
            view.monitor.busy = true;
            view.monitor.names = names();
            view.monitor.sample = Some(reading(40));
            view.show_resources(true, true, cx);
        }),
        1 => {
            if handle.max_offset().y <= px(0.0) {
                return Ok(false);
            }
            if handle.bounds().bottom() > window.viewport_size().height {
                return Err(format!("rows extend below the window: {:?}", handle.bounds()));
            }
            wheel(-6.0, window, cx);
        }
        2 => {
            if handle.offset().y >= px(0.0) {
                return Ok(false);
            }
            // A new reading, and even a moment with none, keep the position.
            bar.update(cx, |view, cx| {
                view.monitor.sample = None;
                cx.notify();
            });
            window.draw(cx).clear(cx);
            bar.update(cx, |view, cx| {
                view.monitor.sample = Some(reading(39));
                cx.notify();
            });
            window.draw(cx).clear(cx);
            if handle.offset().y >= px(0.0) {
                return Err("a new reading reset the scroll position".into());
            }
            for _ in 0..80 {
                wheel(-6.0, window, cx);
            }
        }
        3 => {
            if (handle.offset().y + handle.max_offset().y).abs() > px(1.0) {
                return Ok(false);
            }
            if std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_some() {
                return Ok(false);
            }
            bar.update(cx, |view, cx| view.close_resources(cx));
        }
        _ => return Ok(false),
    }
    Ok(true)
}
