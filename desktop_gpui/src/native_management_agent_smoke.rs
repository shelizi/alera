//! Opt-in hidden-window acceptance of the production Management Agent panel.
//! No production settings, relay, provider process, or system input is used.
use super::*;
use gpui::{
    point, size, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, Point, WindowBounds, WindowOptions,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

const SESSION: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const GENERATION: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const GROUP_START: u64 = 3992;
const CODE: &str = "### Result\n\n~~~rust\nlet name = \"你好 😀\";\n~~~";
const OTHER_SESSION: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

/// Started only by the isolated Host conformance harness. Exercise the real
/// desktop-authenticated CLI bridge, actual button click and worker result.
#[test]
#[ignore = "requires the isolated Windows management history Host fixture"]
fn native_management_older_history_real_host() {
    let runtime = std::path::PathBuf::from(
        std::env::var_os("ALERA_MANAGEMENT_TEST_RUNTIME").expect("isolated runtime path"),
    );
    let executable = std::path::PathBuf::from(
        std::env::var_os("ALERA_MANAGEMENT_TEST_CLI").expect("isolated CLI executable"),
    );
    assert_eq!(
        std::fs::read_to_string(runtime.join("management-history-fixture.marker")).unwrap(),
        "isolated-host-conformance"
    );
    let relay = ManagementRelay::new(executable, runtime);
    let initial = management_center::poll(
        &relay,
        Some(SESSION.into()),
        false,
        true,
        ManagementCache::default(),
        true,
    )
    .unwrap();
    assert!(!initial.history_failed && !initial.list_failed);
    let cache = initial.cache.unwrap();
    let original = cache.message_snapshot();
    assert_eq!(original.len(), 64);
    assert_eq!(original[0].key, key(97));
    assert_eq!(original[63].key, key(160));
    assert!(cache.has_older);
    let before = cache.before().unwrap();
    // The real Host rejects invalid cursors. Its bridge disconnects on an
    // error, so a subsequent named read must connect afresh.
    assert!(relay
        .request(
            "sessionHistory",
            json!({"managementSessionId":SESSION,
        "beforeSequence":0,"limit":64})
        )
        .is_err());
    let other = relay
        .request(
            "sessionHistory",
            json!({"managementSessionId":OTHER_SESSION,
        "limit":64}),
        )
        .unwrap();
    assert_eq!(other["items"].as_array().unwrap().len(), 3);
    assert!(cache
        .clone()
        .prepare_older_page(SESSION, &other, before)
        .is_err());
    assert!(std::sync::Arc::ptr_eq(&original, &cache.message_snapshot()));
    println!("real Host invalid cursor, reconnect and wrong-session page rejection: PASS");
    let view = initial.view.unwrap();
    let sessions = initial.sessions.unwrap();
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let done = result.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        super::super::native_ui_theme::install_alera_dark_theme(cx);
        let bounds = Bounds::centered(None, size(px(720.), px(680.)), cx);
        let (handle, root) = gpui_kit::open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)), show: false, focus: false,
            ..Default::default()
        }, cx, |_, cx| {
            let panel = cx.new(|cx| {
                let mut panel = NativeManagementPanel::new_inner(relay, UiLocale::English, false, cx);
                panel.open = true;
                panel.fresh = true;
                panel.selected = Some(SESSION.into());
                panel.ensure_local(SESSION, cx);
                panel.set_view(view);
                panel.sessions = sessions;
                panel.messages = cache.message_snapshot();
                panel.caches.put(SESSION.into(), cache);
                panel.sync_markdown(cx);
                panel
            });
            cx.new(|_| Root { panel })
        }).expect("create isolated native history window");
        handle.update(cx, |_, window, _| window.resize(size(px(720.), px(680.))))
            .expect("resize isolated native history window");
        cx.spawn(async move |cx| {
            let mut step = 0;
            let deadline = Instant::now() + Duration::from_secs(45);
            while Instant::now() < deadline {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let outcome = handle.update(cx, |_, window, cx| {
                    let panel = root.read(cx).panel.clone();
                    window.draw(cx).clear(cx);
                    let click_at = panel.update(cx, |p, cx| -> Result<Option<Point<gpui::Pixels>>, String> {
                        if p.busy || p.polling { return Ok(None); }
                        require(p.fresh && p.error.is_none() && p.sync_warning.is_none(), "native history request failed")?;
                        let local = &p.local[SESSION];
                        let cache = p.caches.get(SESSION).ok_or("missing named cache")?;
                        match step {
                            0 | 3 => {
                                require(cache.has_older, "expected an older history page")?;
                                local.history_list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: px(0.) });
                            }
                            1 | 4 => {
                                let b = local.history_list.bounds_for_item(0).ok_or("missing older-history button")?;
                                require(b.size.height > px(16.) && b.size.width > px(100.), "invalid history button geometry")?;
                                return Ok(Some(point(b.left()+b.size.width/2., b.top()+px(14.))));
                            }
                            2 | 5 => {
                                let (count, first, anchor) = if step == 2 { (128, 33, 100) } else { (160, 1, 50) };
                                require(p.messages.len() == count, "older RPC returned unexpected row count")?;
                                require(p.messages[0].key == key(first), "unexpected earliest event")?;
                                require(p.messages.last().unwrap().key == key(160), "newest event lost")?;
                                require(p.messages.iter().enumerate().all(|(i,m)| m.key == key(first+i as u64)),
                                    "missing, duplicated or unrelated history event")?;
                                require(std::sync::Arc::ptr_eq(&cache.message_snapshot(), &p.messages), "panel did not reuse prepared snapshot")?;
                                require(cache.has_older == (step == 2), "incorrect final page flag")?;
                                current_anchor(local, anchor)?;
                                println!("real Host page: {count} messages, retained cursor {anchor}, offset 8px: PASS");
                            }
                            _ => unreachable!(),
                        }
                        step += 1;
                        cx.notify();
                        Ok(None)
                    })?;
                    if let Some(position) = click_at {
                        click(window, cx, position);
                        panel.update(cx, |p, cx| -> Result<(), String> {
                            require(p.busy, "older-history click did not start the RPC worker")?;
                            let local = &p.local[SESSION];
                            // Read a different visible message while the RPC
                            // is in flight, before its result can be installed.
                            let anchor = if step == 1 { 100 } else { 50 };
                            local.history_list.scroll_to(gpui::ListOffset {
                                item_ix: row_index(local, anchor)?, offset_in_item: px(8.) });
                            step += 1;
                            cx.notify();
                            Ok(())
                        })?;
                    }
                    Ok::<(), String>(())
                });
                match outcome {
                    Ok(Ok(())) if step == 6 => {
                        *done.borrow_mut() = Some(Ok(()));
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        *done.borrow_mut() = Some(Err(format!("step {step}: {error}")));
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                    Err(error) => {
                        *done.borrow_mut() = Some(Err(format!("window update: {error}")));
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                }
            }
            *done.borrow_mut() = Some(Err(format!("private history RPC timed out at step {step}")));
            let _ = cx.update(|cx| cx.quit());
        }).detach();
    });
    result
        .borrow_mut()
        .take()
        .expect("native history fixture exited without result")
        .expect("real Host history acceptance");
    println!("MANAGEMENT_REAL_HOST_HISTORY PASS");
}

fn key(cursor: u64) -> String {
    format!("{GENERATION}:{cursor}")
}

fn message(cursor: u64) -> ManagementMessage {
    let tool = (GROUP_START..GROUP_START + 3).contains(&cursor);
    ManagementMessage {
        key: key(cursor),
        kind: if tool {
            "Tool"
        } else if cursor == 3996 {
            "Agent"
        } else {
            "You"
        },
        text: if tool {
            format!("Completed tool {cursor}")
        } else if cursor == 3996 {
            CODE.into()
        } else {
            format!(
                "Message {cursor} {}",
                "variable-height text ".repeat((cursor % 5 + 1) as usize)
            )
        },
        tool: tool.then(|| management_center::ManagementToolCall {
            key: key(cursor),
            id: Some(format!("call-{cursor}")),
            statuses: vec!["pending".into(), "completed".into()],
            updates: 2,
            tool_kind: Some("read".into()),
            result_summary: Some([1, 0, 0, 0]),
            raw_output_reported: false,
        }),
        elapsed_ms: None,
    }
}

struct Root {
    panel: Entity<NativeManagementPanel>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(rgb(BG))
            .child(self.panel.clone())
    }
}

fn require(ok: bool, reason: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(reason.into())
    }
}

fn click(window: &mut Window, cx: &mut gpui::App, position: Point<gpui::Pixels>) {
    let modifiers = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            modifiers,
            pressed_button: None,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
        cx,
    );
}

fn row_index(local: &LocalSession, cursor: u64) -> Result<usize, String> {
    let key = format!("message:{}", key(cursor));
    local
        .history_rows
        .iter()
        .position(|row| row.key == key)
        .ok_or_else(|| format!("missing row {cursor}"))
}

fn current_anchor(local: &LocalSession, cursor: u64) -> Result<(), String> {
    let top = local.history_list.logical_scroll_top();
    require(
        top.item_ix == row_index(local, cursor)?,
        "reading anchor moved to another row",
    )?;
    require(
        (f32::from(top.offset_in_item) - 8.).abs() <= 1.,
        "reading offset moved",
    )
}

#[test]
#[ignore = "requires Windows native GUI; run alone with kit-interaction-smoke"]
fn native_management_transcript_hidden_window() {
    let dir = tempfile::tempdir().expect("owned isolated fixture directory");
    let runtime = dir.path().to_path_buf();
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let done = result.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        super::super::native_ui_theme::install_alera_dark_theme(cx);
        let bounds = Bounds::centered(None, size(px(720.), px(680.)), cx);
        let (handle, root) = gpui_kit::open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)), show: false, focus: false,
            ..Default::default()
        }, cx, |_, cx| {
            let panel = cx.new(|cx| {
                let relay = ManagementRelay::new(runtime.join("not-a-real-provider.exe"), runtime.clone());
                let mut panel = NativeManagementPanel::new_inner(relay, UiLocale::English, false, cx);
                panel.open = true;
                panel.fresh = true;
                panel.selected = Some(SESSION.into());
                panel.ensure_local(SESSION, cx);
                panel.set_view(json!({
                    "record":{"id":SESSION,"title":"Isolated transcript","provider":"claude","revision":1,
                        "nativeSessionBound":true,"nativeSessionId":"fixture","launchAttempted":true},
                    "live":{"phase":"ready","generation":GENERATION,"managementSessionId":SESSION},
                    "canResume":true
                }));
                panel.sessions = vec![panel.view.clone()];
                panel.messages = std::sync::Arc::new((1..=4000).map(message).collect());
                panel.smoke_rendered = Some(RefCell::new(Vec::new()));
                panel.sync_markdown(cx);
                panel
            });
            cx.new(|_| Root { panel })
        }).expect("create hidden management acceptance window");
        // Match the existing hidden native smoke harnesses. The initial
        // WindowOptions alone may not establish the final client bounds.
        handle.update(cx, |_, window, _| window.resize(size(px(720.), px(680.))))
            .expect("resize hidden management window");
        cx.spawn(async move |cx| {
            let mut collapsed_height = px(0.);
            let mut measurements = 0usize;
            for step in 0..12 {
                cx.background_executor().timer(Duration::from_millis(220)).await;
                let outcome = handle.update(cx, |_, window, cx| {
                    let panel = root.read(cx).panel.clone();
                    // Actual layout and paint, not an estimated row count.
                    // The hidden window may already have rendered since the
                    // previous step. Keep that evidence until we inspect it;
                    // an explicit draw can legitimately reuse cached elements.
                    let started = Instant::now();
                    window.draw(cx).clear(cx);
                    let elapsed = started.elapsed();
                    let click_at = panel.update(cx, |p, cx| -> Result<Option<Point<gpui::Pixels>>, String> {
                        let mut calls = p.smoke_rendered.as_ref().unwrap().borrow_mut();
                        let unique = calls.iter().copied().collect::<HashSet<_>>();
                        let rendered_count = unique.len();
                        let local = &p.local[SESSION];
                        println!("step {step}: {} virtual rows, {rendered_count} built, {} calls, draw {:.2}ms",
                            local.history_rows.len(), calls.len(), elapsed.as_secs_f64() * 1000.);
                        println!("window {:?}, list {:?}", window.viewport_size(), local.history_list.viewport_bounds());
                        require(rendered_count < 120 && (step >= 8 || rendered_count > 0), "history rendering was not bounded to visible rows")?;
                        let expected_rebuilds = match step { 0 | 1 => 1, 2 => 2, _ => 3 };
                        require(local.history_rebuilds == expected_rebuilds, "ordinary redraw rebuilt the history projection")?;
                        println!("projection rebuilds {}, measurement calls {}", local.history_rebuilds, local.history_remeasure_calls);
                        calls.clear();
                        drop(calls);
                        match step {
                            0 => {
                                require(local.history_rows.len() == 4000, "unexpected grouping row count")?;
                                require(unique.contains(&row_index(local, 4000)?), "tail did not render newest message")?;
                                require(!unique.contains(&row_index(local, 1000)?), "offscreen row was eagerly rendered")?;
                                require(local.history_list.is_following_tail(), "initial list not following tail")?;
                                local.history_list.scroll_to(gpui::ListOffset { item_ix: row_index(local, 2000)?, offset_in_item: px(8.) });
                            }
                            1 => {
                                current_anchor(local, 2000)?;
                                require(unique.contains(&row_index(local, 2000)?), "target message was not laid out")?;
                                require(!local.history_list.is_following_tail(), "reading old messages did not pause follow")?;
                                std::sync::Arc::make_mut(&mut p.messages).push(message(4001));
                                p.sync_markdown(cx);
                            }
                            2 => {
                                current_anchor(local, 2000)?;
                                require(!unique.contains(&row_index(local, 4001)?), "incoming row forced tail jump")?;
                                // Older fixture uses distinct generation and cursor identity.
                                let older = (1..=64).map(|i| ManagementMessage {
                                    key: format!("older:{i}"), kind: "You", text: format!("Older message {i}"), tool: None, elapsed_ms: None,
                                });
                                std::sync::Arc::make_mut(&mut p.messages).splice(0..0, older);
                                p.sync_markdown(cx);
                            }
                            3 => {
                                current_anchor(local, 2000)?;
                                require(local.history_rows.len() == 4065, "older page changed expected row count")?;
                                local.history_list.scroll_to(gpui::ListOffset { item_ix: row_index(local, GROUP_START)?, offset_in_item: px(0.) });
                            }
                            4 => {
                                let index = row_index(local, GROUP_START)?;
                                require(unique.contains(&index), "tool group not rendered")?;
                                require(!local.expanded_tool_groups.contains(&key(GROUP_START)), "completed group not initially collapsed")?;
                                let b = local.history_list.bounds_for_item(index).ok_or("missing group geometry")?;
                                println!("collapsed group bounds {b:?}");
                                require(b.size.width > px(100.) && b.size.height > px(16.), "invalid collapsed group bounds")?;
                                collapsed_height = b.size.height;
                                require(p.markdown.get(CODE).is_some_and(|(_, complete)| *complete), "code grammar work did not finish before group measurement")?;
                                measurements = local.history_remeasure_calls;
                                return Ok(Some(point(b.left() + b.size.width / 2., b.top() + px(14.))));
                            }
                            5 => {
                                require(local.expanded_tool_groups.contains(&key(GROUP_START)), "actual click did not expand group")?;
                                let b = local.history_list.bounds_for_item(row_index(local, GROUP_START)?).ok_or("missing expanded group geometry")?;
                                println!("expanded group bounds {b:?}");
                                require(b.size.height > collapsed_height + px(50.), "expanded group not remeasured")?;
                                require(local.history_remeasure_calls == measurements + 1, "group expansion must invalidate one row")?;
                                measurements = local.history_remeasure_calls;
                                require(p.markdown.get(CODE).is_some_and(|(_, complete)| *complete), "code grammar work did not finish")?;
                                p.set_locale(UiLocale::TraditionalChinese, cx);
                                window.resize(size(px(360.), px(620.)));
                            }
                            6 => {
                                require(local.expanded_tool_groups.contains(&key(GROUP_START)), "locale or resize collapsed group")?;
                                let b = local.history_list.bounds_for_item(row_index(local, GROUP_START)?).ok_or("missing narrow group geometry")?;
                                require(b.size.width > px(100.) && b.size.width < px(360.), "narrow layout did not resize transcript")?;
                                require(local.history_remeasure_calls == measurements + 1, "locale change must invalidate one contiguous range")?;
                                measurements = local.history_remeasure_calls;
                                return Ok(Some(point(b.left() + b.size.width / 2., b.top() + px(14.))));
                            }
                            7 => {
                                require(!local.expanded_tool_groups.contains(&key(GROUP_START)), "actual narrow group click did not collapse")?;
                                require(local.history_remeasure_calls == measurements + 1, "collapse must invalidate one row")?;
                                measurements = local.history_remeasure_calls;
                                local.draft.clone().update(cx, |input, cx| input.set_query("Unsent fixture draft", cx));
                            }
                            8 => {
                                require(local.draft.read(cx).query() == "Unsent fixture draft", "draft update not retained")?;
                                require(local.history_remeasure_calls == measurements, "draft edit invalidated history geometry")?;
                                let started = Instant::now();
                                for _ in 0..200 { p.sync_history_rows(); }
                                let local = &p.local[SESSION];
                                require(local.history_rebuilds == 3 && local.history_remeasure_calls == measurements, "unchanged sync rebuilt or remeasured transcript")?;
                                println!("200 unchanged history sync calls: {:.3}ms, zero projection rebuilds and zero remeasurements", started.elapsed().as_secs_f64() * 1000.);
                                let mut view = p.view.clone();
                                view["receiptArchiveVersion"] = json!(1);
                                p.set_view(view);
                            }
                            9 => {
                                require(local.history_remeasure_calls == measurements + 1, "review-only update must invalidate only footer")?;
                                measurements = local.history_remeasure_calls;
                                let mut view = p.view.clone();
                                view["live"]["latestCursor"] = json!(99);
                                p.set_view(view);
                            }
                            10 => {
                                require(local.history_remeasure_calls == measurements, "unchanged review state invalidated measurements")?;
                                window.resize(size(px(720.), px(680.)));
                            }
                            11 => {
                                require(local.history_remeasure_calls == measurements, "resize requested a redundant history projection measurement")?;
                                require(local.history_list.viewport_bounds().size.width > px(360.), "wide resize did not reach transcript")?;
                                println!("MANAGEMENT_TRANSCRIPT_NATIVE_SMOKE PASS");
                            }
                            _ => unreachable!(),
                        }
                        cx.notify();
                        Ok(None)
                    })?;
                    if let Some(position) = click_at {
                        click(window, cx, position);
                    }
                    Ok::<(), String>(())
                });
                match outcome {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        *done.borrow_mut() = Some(Err(format!("step {step}: {error}")));
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                    Err(error) => {
                        *done.borrow_mut() = Some(Err(format!("window update: {error}")));
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                }
            }
            *done.borrow_mut() = Some(Ok(()));
            let _ = cx.update(|cx| cx.quit());
        }).detach();
    });
    result
        .borrow_mut()
        .take()
        .expect("native smoke exited without result")
        .expect("native smoke");
}
