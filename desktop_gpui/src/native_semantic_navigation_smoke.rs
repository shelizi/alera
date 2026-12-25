//! Opt-in full Workbench test. Uses the installed, explicitly supplied
//! gopls binary and isolated fixture only. No production settings/Host.
use super::*;
use gpui::EntityInputHandler;

const DISK: &str = "package fixture\n\ntype Speaker interface { Speak() string }\ntype Dog struct{}\nfunc (Dog) Speak() string { return \"woof\" }\nfunc Caller() string { return Dog{}.Speak() }\n";
const UNSAVED: &str = "// 未儲存 🦀\n";
const SECOND_EDIT: &str = "// newer document\n";

fn require(ok: bool, message: impl AsRef<str>) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(message.as_ref().to_owned())
    }
}

fn key(chord: &'static str, window: &mut Window, cx: &mut App) {
    window.dispatch_keystroke(gpui::Keystroke::parse(chord).unwrap(), cx);
}

fn position(text: &str, byte: usize) -> (usize, usize) {
    let prefix = &text[..byte];
    (
        prefix.bytes().filter(|b| *b == b'\n').count() + 1,
        prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1,
    )
}

fn place(
    editor: &Entity<NativeEditor>,
    path: &Path,
    text: &str,
    byte: usize,
    window: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    let (line, column) = position(text, byte);
    editor
        .update(cx, |editor, cx| {
            editor.navigate_to_content_hit_in_window(path, line, column, window, cx)
        })
        .map_err(|error| error.to_string())?;
    window.focus(&editor.read(cx).focus_handle(cx), cx);
    Ok(())
}

fn check_caret(
    editor: &Entity<NativeEditor>,
    offset: usize,
    window: &Window,
    cx: &App,
) -> Result<(), String> {
    let editor = editor.read(cx);
    let input = editor.smoke_kit_state().ok_or("Kit editor unavailable")?;
    require(
        editor.document().selection() == (offset..offset)
            && input.read(cx).selected_range() == (offset..offset)
            && editor.focus_handle(cx).is_focused(window),
        format!(
            "wrong semantic caret/focus: document={:?}, widget={:?}, wanted={offset}",
            editor.document().selection(),
            input.read(cx).selected_range()
        ),
    )
}

fn result_point(index: usize, view: &Workbench) -> Option<gpui::Point<gpui::Pixels>> {
    let state = view.semantic_navigation.scroll.0.borrow();
    let bounds = state.base_handle.bounds();
    let y = px(index as f32 * 48. + 24.) + state.base_handle.offset().y;
    drop(state);
    if bounds.size.width < px(80.) || y < px(0.) || y >= bounds.size.height {
        return None;
    }
    Some(gpui::point(
        bounds.left() + bounds.size.width / 2.,
        bounds.top() + y,
    ))
}

fn click_result(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let modifiers = gpui::Modifiers::default();
    window.dispatch_event(
        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position,
            modifiers,
            pressed_button: None,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
        cx,
    );
}

fn pass(message: &str) {
    println!("SEMANTIC_WORKBENCH_PASS {message}");
}

pub(crate) fn advance(
    step: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let path = root.join("semantic-smoke.go");
    let text = format!("{UNSAVED}{DISK}");
    let updated = format!("{SECOND_EDIT}{text}");
    let helper = root.join("semantic-helper.go");
    let helper_disk = "package fixture\nfunc Helper() int { return 2 }\n";
    let helper_first = format!("// Dirty helper 中文 🦀\n{helper_disk}");
    let helper_second = format!("// Second helper edit\n{helper_first}");
    let source_multi = format!("{updated}\nfunc Cross() int {{ return Helper() }}\n");
    let cross_call = source_multi.rfind("Helper()").unwrap() + 1;
    let call = text.rfind("Speak()").unwrap() + 1;
    let method = text.find("func (Dog) Speak").unwrap() + "func (Dog) ".len();
    let interface = text.find("Speak()").unwrap() + 1;
    let method_line = position(&text, method).0;
    let call_line = position(&text, call).0;
    let editor = view.focused_editor();
    match step {
        0 => {
            require(
                view.runtime_bridge.is_none()
                    && view.session_store.is_none()
                    && view.native_settings_store.is_none(),
                "semantic fixture not isolated",
            )?;
            let exe = std::env::var("ALERA_TEST_GOPLS").map_err(|_| "ALERA_TEST_GOPLS required")?;
            std::fs::write(
                root.join("go.mod"),
                "module example.invalid/native-fixture\n\ngo 1.21\n",
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(&path, DISK).map_err(|e| e.to_string())?;
            std::fs::write(
                root.join("semantic-helper.go"),
                "package fixture\nfunc Helper() int { return 1 }\n",
            )
            .map_err(|e| e.to_string())?;
            let state = root.join("semantic-local-state");
            std::fs::create_dir(&state).map_err(|e| e.to_string())?;
            let store = NativeSettingsStore::new(&state);
            let config = LocalLanguageServer {
                node_entrypoint: None,
                provider_id: "go.gopls".into(),
                executable: exe,
            };
            let saved = store
                .compare_and_set_language_server("go", None, Some(&config))
                .map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| {
                view.native_settings_store = Some(store);
                view.native_settings.language_servers = saved.language_servers;
                view.click_explorer_file(&path, false, window, cx);
            });
        }
        1 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            let Some(input) = editor.read(cx).smoke_kit_state() else {
                return Ok(false);
            };
            if !editor.read(cx).focus_handle(cx).is_focused(window) {
                return Ok(false);
            }
            require(
                editor.read(cx).document().path() == Some(path.as_path()),
                "opened wrong Go source",
            )?;
            input.update(cx, |input, cx| {
                input.set_selected_range_with_direction(0..0, false, cx);
                EntityInputHandler::replace_text_in_range(input, None, UNSAVED, window, cx);
            });
        }
        2 => {
            let editor = editor.ok_or("Go editor missing")?;
            if editor.read(cx).document().content() != text {
                return Ok(false);
            }
            require(
                editor.read(cx).document().is_dirty()
                    && std::fs::read_to_string(&path).map_err(|e| e.to_string())? == DISK,
                "unsaved Kit edit changed disk",
            )?;
            place(&editor, &path, &text, call, window, cx)?;
        }
        3 => {
            key("f12", window, cx);
            let state = &entity.read(cx).semantic_navigation;
            require(
                state.visible && state.loading && state.kind == NavigationKind::Definition,
                format!(
                    "F12 did not start real semantic definition: {}",
                    state.status
                ),
            )?;
        }
        4 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1 && state.results[0].line == method_line,
                format!(
                    "F12 wrong definition result: {} {:?}",
                    state.status, state.results
                ),
            )?;
            check_caret(
                &editor.ok_or("definition editor missing")?,
                method,
                window,
                cx,
            )?;
            pass("actual F12 jumps to definition in unsaved Unicode Kit buffer");
        }
        5 => place(
            &editor.ok_or("Go editor missing")?,
            &path,
            &text,
            call,
            window,
            cx,
        )?,
        6 => {
            key("shift-f12", window, cx);
            let state = &entity.read(cx).semantic_navigation;
            require(
                state.visible && state.loading && state.kind == NavigationKind::References,
                "Shift+F12 did not start semantic references",
            )?;
        }
        7 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            let index = state
                .results
                .iter()
                .position(|item| item.line == method_line)
                .ok_or_else(|| format!("missing method reference: {}", state.status))?;
            require(
                state.results.iter().any(|item| item.line == call_line),
                "missing caller reference",
            )?;
            let Some(point) = result_point(index, view) else {
                return Ok(false);
            };
            click_result(point, window, cx);
            pass("actual Shift+F12 renders semantic references and dispatches a real result-row click");
        }
        8 => {
            check_caret(
                &editor.clone().ok_or("reference editor missing")?,
                method,
                window,
                cx,
            )?;
            pass("reference-row click restores exact Kit caret and focus");
            place(&editor.unwrap(), &path, &text, interface, window, cx)?;
        }
        9 => {
            key(
                if cfg!(target_os = "macos") {
                    "cmd-f12"
                } else {
                    "ctrl-f12"
                },
                window,
                cx,
            );
            let state = &entity.read(cx).semantic_navigation;
            require(
                state.loading && state.kind == NavigationKind::Implementation,
                "Ctrl+F12 did not request implementations",
            )?;
        }
        10 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1 && state.results[0].line == method_line,
                format!(
                    "wrong interface implementation: {} {:?}",
                    state.status, state.results
                ),
            )?;
            check_caret(
                &editor.ok_or("implementation editor missing")?,
                method,
                window,
                cx,
            )?;
            pass("actual Ctrl+F12 resolves interface implementation in the same server session");
        }
        11 => place(
            &editor.ok_or("Go editor missing")?,
            &path,
            &text,
            call,
            window,
            cx,
        )?,
        12 => {
            let editor = editor.ok_or("Go editor missing")?;
            key("f12", window, cx);
            require(
                entity.read(cx).semantic_navigation.loading,
                "definition request not pending",
            )?;
            // Change the source in the same UI turn before the worker callback
            // can run. A warm server may answer immediately on its own thread.
            place(&editor, &path, &text, 0, window, cx)?;
        }
        13 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.is_empty() && state.status.contains("Editor context changed"),
                format!("stale result not rejected: {}", state.status),
            )?;
            check_caret(&editor.ok_or("Go editor missing")?, 0, window, cx)?;
            pass("in-flight definition is discarded after the source caret moves");
        }
        14 => place(
            &editor.ok_or("Go editor missing")?,
            &path,
            &text,
            call,
            window,
            cx,
        )?,
        15 => key("shift-f12", window, cx),
        16 => {
            if view.semantic_navigation.loading {
                return Ok(false);
            }
            require(
                view.semantic_navigation
                    .results
                    .iter()
                    .any(|item| item.line == method_line),
                format!(
                    "reference refresh failed: {}",
                    view.semantic_navigation.status
                ),
            )?;
            let editor = editor.ok_or("Go editor missing")?;
            let input = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            input.update(cx, |input, cx| {
                input.set_selected_range_with_direction(0..0, false, cx);
                EntityInputHandler::replace_text_in_range(input, None, SECOND_EDIT, window, cx);
            });
        }
        17 => {
            let editor = editor.ok_or("Go editor missing")?;
            if editor.read(cx).document().content() != updated {
                return Ok(false);
            }
            let index = view
                .semantic_navigation
                .results
                .iter()
                .position(|item| item.line == method_line)
                .ok_or("missing stale reference row")?;
            let Some(point) = result_point(index, view) else {
                return Ok(false);
            };
            click_result(point, window, cx);
        }
        18 => {
            let state = &view.semantic_navigation;
            require(
                state.status.contains("Target buffer changed"),
                format!("clicking stale target was not rejected: {}", state.status),
            )?;
            let editor = editor.ok_or("Go editor missing")?;
            require(
                editor.read(cx).document().cursor() == SECOND_EDIT.len(),
                "stale click moved source caret",
            )?;
            pass("real stale reference-row click cannot jump into a changed target buffer");
            place(
                &editor,
                &path,
                &updated,
                call + SECOND_EDIT.len(),
                window,
                cx,
            )?;
        }
        19 => key("f12", window, cx),
        20 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1 && state.results[0].line == method_line + 1,
                format!(
                    "incremental source query returned stale position: {} {:?}",
                    state.status, state.results
                ),
            )?;
            check_caret(
                &editor.clone().ok_or("Go editor missing")?,
                method + SECOND_EDIT.len(),
                window,
                cx,
            )?;
            require(
                std::fs::read_to_string(&path).map_err(|e| e.to_string())? == DISK,
                "semantic queries wrote fixture source",
            )?;
            pass("incremental unsaved change shifts definition to the new line; disk unchanged");
            place(
                &editor.ok_or("Go editor missing")?,
                &path,
                &updated,
                call + SECOND_EDIT.len(),
                window,
                cx,
            )?;
        }
        21 => key("shift-f12", window, cx),
        22 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() >= 2
                    && state
                        .freshness
                        .as_ref()
                        .is_some_and(|stamp| stamp.is_current()),
                format!("missing monitored reference results: {}", state.status),
            )?;
            std::fs::write(
                root.join("semantic-helper.go"),
                "package fixture\nfunc Helper() int { return 2 }\n",
            )
            .map_err(|e| e.to_string())?;
        }
        23 => {
            let state = &view.semantic_navigation;
            if state
                .freshness
                .as_ref()
                .is_some_and(|stamp| stamp.is_current())
            {
                return Ok(false);
            }
            // The existing periodic tick may have cleared rows already.
            // If the old row is still painted, try its actual click before
            // the next repaint, exercising the immediate freshness guard.
            if !state.results.is_empty() {
                let Some(point) = result_point(0, view) else {
                    return Ok(false);
                };
                click_result(point, window, cx);
            }
        }
        24 => {
            let state = &view.semantic_navigation;
            require(
                state.results.is_empty() && state.status.contains("Workspace files changed"),
                format!(
                    "external edit did not clear semantic rows: {}",
                    state.status
                ),
            )?;
            check_caret(
                &editor.ok_or("Go editor missing")?,
                call + SECOND_EDIT.len(),
                window,
                cx,
            )?;
            pass("external workspace file edit invalidates painted reference rows without moving the Kit caret");
            key("f12", window, cx);
        }
        25 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1
                    && state.results[0].line == method_line + 1
                    && state
                        .freshness
                        .as_ref()
                        .is_some_and(|stamp| stamp.is_current()),
                format!(
                    "fresh navigation after external edit failed: {}",
                    state.status
                ),
            )?;
            check_caret(
                &editor.ok_or("Go editor missing")?,
                method + SECOND_EDIT.len(),
                window,
                cx,
            )?;
            require(
                std::fs::read_to_string(&path).map_err(|e| e.to_string())? == DISK,
                "external invalidation wrote editor source",
            )?;
            pass("new F12 after observed external change restores fresh monitored results");
            entity.update(cx, |view, cx| {
                view.click_explorer_file(&helper, false, window, cx)
            });
        }
        26 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            if editor.read(cx).document().path() != Some(helper.as_path())
                || !editor.read(cx).focus_handle(cx).is_focused(window)
            {
                return Ok(false);
            }
            let Some(input) = editor.read(cx).smoke_kit_state() else {
                return Ok(false);
            };
            input.update(cx, |input, cx| {
                input.set_selected_range_with_direction(0..0, false, cx);
                EntityInputHandler::replace_text_in_range(
                    input,
                    None,
                    "// Dirty helper 中文 🦀\n",
                    window,
                    cx,
                );
            });
        }
        27 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            if editor.read(cx).document().content() != helper_first {
                return Ok(false);
            }
            let instance = editor
                .read(cx)
                .active_tab_instance()
                .ok_or("helper tab missing")?;
            let id = WorkbenchTabIdentity::Editor {
                editor_epoch: view.editor_epoch,
                instance,
            };
            let moved = entity.update(cx, |view, cx| {
                let moved = view.transfer_editor_to_pane(&id, PaneSlot::Secondary, cx);
                view.click_explorer_file(&path, false, window, cx);
                moved
            });
            require(
                moved,
                "could not move unsaved helper to secondary editor pane",
            )?;
        }
        28 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            if editor.read(cx).document().path() != Some(path.as_path())
                || !editor.read(cx).focus_handle(cx).is_focused(window)
            {
                return Ok(false);
            }
            let Some(input) = editor.read(cx).smoke_kit_state() else {
                return Ok(false);
            };
            require(
                editor.read(cx).document().content() == updated,
                "source buffer lost after split",
            )?;
            let end = updated.len();
            input.update(cx, |input, cx| {
                input.set_selected_range_with_direction(end..end, false, cx);
                EntityInputHandler::replace_text_in_range(
                    input,
                    None,
                    "\nfunc Cross() int { return Helper() }\n",
                    window,
                    cx,
                );
            });
        }
        29 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            if editor.read(cx).document().content() != source_multi {
                return Ok(false);
            }
            require(
                view.editor_for_pane(PaneSlot::Secondary)
                    .is_some_and(|owner| {
                        owner
                            .read(cx)
                            .file_backed_tab_instances()
                            .iter()
                            .any(|(_, path)| path == &helper)
                    }),
                "helper is not in secondary pane",
            )?;
            place(&editor, &path, &source_multi, cross_call, window, cx)?;
        }
        30 => key("f12", window, cx),
        31 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1
                    && state.results[0].path == helper
                    && state.results[0].line == 3,
                format!(
                    "cross-pane unsaved definition failed: {} {:?}",
                    state.status, state.results
                ),
            )?;
            let editor = editor.ok_or("secondary helper editor missing")?;
            require(
                editor.read(cx).document().content() == helper_first,
                "jump replaced dirty helper",
            )?;
            check_caret(&editor, helper_first.find("Helper").unwrap(), window, cx)?;
            pass("F12 across split panes uses second unsaved Go buffer, exact caret and focus");
            let input = editor
                .read(cx)
                .smoke_kit_state()
                .ok_or("helper Kit missing")?;
            input.update(cx, |input, cx| {
                input.set_selected_range_with_direction(0..0, false, cx);
                EntityInputHandler::replace_text_in_range(
                    input,
                    None,
                    "// Second helper edit\n",
                    window,
                    cx,
                );
            });
        }
        32 => {
            let editor = editor.ok_or("helper editor missing")?;
            if editor.read(cx).document().content() != helper_second {
                return Ok(false);
            }
            let Some(point) = result_point(0, view) else {
                return Ok(false);
            };
            click_result(point, window, cx);
        }
        33 => {
            let state = &view.semantic_navigation;
            require(
                state.results.is_empty() && state.status.contains("Target buffer changed"),
                format!("dirty overlay click not rejected: {}", state.status),
            )?;
            let editor = editor.ok_or("helper editor missing")?;
            require(
                editor.read(cx).document().cursor() == "// Second helper edit\n".len(),
                "stale overlay click moved caret",
            )?;
            pass("real result row refuses changed unsaved cross-pane target");
            entity.update(cx, |view, cx| {
                view.click_explorer_file(&path, false, window, cx)
            });
        }
        34 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            if editor.read(cx).document().path() != Some(path.as_path())
                || !editor.read(cx).focus_handle(cx).is_focused(window)
            {
                return Ok(false);
            }
            place(&editor, &path, &source_multi, cross_call, window, cx)?;
        }
        35 => key("f12", window, cx),
        36 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1
                    && state.results[0].path == helper
                    && state.results[0].line == 4,
                format!("changed overlay definition stale: {}", state.status),
            )?;
            let editor = editor.ok_or("helper editor missing")?;
            check_caret(&editor, helper_second.find("Helper").unwrap(), window, cx)?;
            pass("F12 after second unsaved edit jumps to new cross-pane line");
            let instance = editor
                .read(cx)
                .active_tab_instance()
                .ok_or("helper instance missing")?;
            let id = WorkbenchTabIdentity::Editor {
                editor_epoch: view.editor_epoch,
                instance,
            };
            entity.update(cx, |view, cx| {
                // Explicit discard affects only synthetic fixture.
                view.close_mixed_tab_with_discard(&id, true, cx);
                view.click_explorer_file(&path, false, window, cx);
            });
        }
        37 => {
            let Some(editor) = editor else {
                return Ok(false);
            };
            if editor.read(cx).document().path() != Some(path.as_path())
                || !editor.read(cx).focus_handle(cx).is_focused(window)
            {
                return Ok(false);
            }
            require(
                !view.all_editor_owners().any(|owner| {
                    owner
                        .read(cx)
                        .file_backed_tab_instances()
                        .iter()
                        .any(|(_, path)| path == &helper)
                }),
                "fixture helper tab did not close",
            )?;
            place(&editor, &path, &source_multi, cross_call, window, cx)?;
        }
        38 => key("f12", window, cx),
        39 => {
            let state = &view.semantic_navigation;
            if state.loading {
                return Ok(false);
            }
            require(
                state.results.len() == 1
                    && state.results[0].path == helper
                    && state.results[0].line == 2,
                format!("closed overlay still used: {}", state.status),
            )?;
            let editor = editor.ok_or("reopened helper missing")?;
            require(
                editor.read(cx).document().content() == helper_disk
                    && !editor.read(cx).document().is_dirty(),
                "didClose did not restore disk target",
            )?;
            check_caret(&editor, helper_disk.find("Helper").unwrap(), window, cx)?;
            require(
                std::fs::read_to_string(&path).map_err(|e| e.to_string())? == DISK
                    && std::fs::read_to_string(&helper).map_err(|e| e.to_string())? == helper_disk,
                "multi-buffer semantic navigation modified disk",
            )?;
            pass("closing dirty fixture target sends didClose and F12 reopens disk coordinates; source file unchanged");
            entity.update(cx, |view, cx| {
                view.semantic_navigation.reset();
                view.native_settings_store = None;
                view.native_settings.language_servers.clear();
                cx.notify();
            });
        }
        _ => return Err("unexpected semantic smoke step".into()),
    }
    Ok(true)
}

pub(crate) fn diagnostic(view: &Workbench) -> String {
    let state = &view.semantic_navigation;
    format!(
        "visible={} loading={} kind={:?} status={} results={:?}",
        state.visible, state.loading, state.kind, state.status, state.results
    )
}

// Bounds come from the real painted Kit button in the Settings dialog.
// Scroll its actual viewport, never click a guessed or clipped coordinate.
pub(crate) fn click_settings_action(
    id: &str,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some((bounds, enabled)) = native_components::review_action(id) else {
        return false;
    };
    if !enabled || bounds.size.width < px(12.) || bounds.size.height < px(12.) {
        return false;
    }
    let scroll = entity.read(cx).settings_catalog_scroll.clone();
    let viewport = scroll.bounds();
    if viewport.size.height <= px(20.) {
        return false;
    }
    // A viewport as tall as its content can never scroll.
    assert!(viewport.bottom() <= window.viewport_size().height, "settings rows are not bounded");
    let center = gpui::point(
        bounds.left() + bounds.size.width / 2.,
        bounds.top() + bounds.size.height / 2.,
    );
    if center.y < viewport.top() + px(6.) || center.y >= viewport.bottom() - px(6.) {
        let offset = scroll.offset();
        let target = offset.y + (viewport.top() + viewport.size.height / 2. - center.y);
        scroll.set_offset(gpui::point(offset.x, target));
        entity.update(cx, |_, cx| cx.notify());
        return false;
    }
    if center.x < viewport.left() || center.x >= viewport.right() {
        return false;
    }
    click_result(center, window, cx);
    true
}

/// Open a settings dropdown with the pointer, then pick its option by
/// keyboard once the menu has taken focus.
pub(crate) fn choose_settings_option(
    id: &'static str,
    index: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    thread_local! {
        static OPENED: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    }
    if OPENED.get() != Some(id) {
        if click_settings_action(id, entity, window, cx) {
            OPENED.set(Some(id));
        }
        return false;
    }
    OPENED.set(None);
    for key in std::iter::repeat_n("down", index + 1).chain(["enter"]) {
        window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
    }
    true
}

pub(crate) fn advance_settings(
    step: usize,
    npm_tools: Option<&Path>,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    let expected = dunce::canonicalize(
        std::env::var_os("ALERA_TEST_GOPLS").ok_or("ALERA_TEST_GOPLS required")?,
    )
    .map_err(|error| error.to_string())?;
    let root = view.model.root().to_path_buf();
    match step {
        0 => {
            require(
                view.runtime_bridge.is_none()
                    && view.session_store.is_none()
                    && view.native_settings_store.is_none(),
                "language settings fixture not isolated",
            )?;
            let path = root.join("language-settings-smoke");
            std::fs::create_dir(&path).map_err(|error| error.to_string())?;
            let store = NativeSettingsStore::new(&path);
            entity.update(cx, |view, cx| {
                view.native_settings_store = Some(store);
                view.native_settings.language_servers.clear();
                view.show_native_settings_section("editor", cx).unwrap();
                view.settings_menu_search.update(cx, |input, cx| {
                    input.set_query("Language Intelligence", cx);
                });
                view.show_native_settings_section("editor", cx).unwrap();
            });
        }
        1 => {
            if !click_settings_action("lsp-configure-go", entity, window, cx) {
                return Ok(false);
            }
        }
        2 => {
            let state = &view.semantic_navigation;
            if state.discovery.is_some() {
                return Ok(false);
            }
            require(
                state
                    .setting_draft
                    .as_ref()
                    .is_some_and(|draft| draft.language == "go"),
                "Configure did not open Go draft",
            )?;
            let first = state
                .discovered
                .first()
                .ok_or_else(|| format!("no detected gopls: {}", state.discovery_status))?;
            require(
                Path::new(&first.server.executable) == expected,
                "detected first gopls differs from reviewed test executable",
            )?;
            require(
                view.native_settings.language_servers.is_empty()
                    && view
                        .native_settings_store
                        .as_ref()
                        .unwrap()
                        .read()
                        .map_err(|e| e.to_string())?
                        .language_servers
                        .is_empty(),
                "discovery modified approved settings",
            )?;
            pass("settings Configure button detects actual installed gopls without enabling it");
            if !click_settings_action("lsp-use-first", entity, window, cx) {
                return Ok(false);
            }
        }
        3 => {
            let state = &view.semantic_navigation;
            require(
                Path::new(state.setting_input.read(cx).query()) == expected,
                "Use did not populate reviewed executable",
            )?;
            require(
                view.native_settings.language_servers.is_empty(),
                "Use enabled without approval",
            )?;
            if !click_settings_action("lsp-enable", entity, window, cx) {
                return Ok(false);
            }
        }
        4 => {
            if view.semantic_navigation.setting_busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            require(
                saved
                    .language_servers
                    .get("go")
                    .is_some_and(|server| Path::new(&server.executable) == expected)
                    && view.native_settings.language_servers == saved.language_servers,
                format!(
                    "Approve & Enable did not persist exact readback: {}",
                    view.semantic_navigation.setting_status
                ),
            )?;
            require(
                view.semantic_navigation.worker.is_none(),
                "approval unexpectedly launched language server",
            )?;
            pass("real candidate Use and Approve & Enable click persists exact device-local readback without starting a server");
            if !click_settings_action("lsp-configure-go", entity, window, cx) {
                return Ok(false);
            }
        }
        5 => {
            require(
                view.semantic_navigation
                    .setting_draft
                    .as_ref()
                    .is_some_and(|draft| draft.expected.is_some()),
                "enabled setting did not reopen",
            )?;
            if !click_settings_action("lsp-disable", entity, window, cx) {
                return Ok(false);
            }
        }
        6 => {
            if view.semantic_navigation.setting_busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            require(
                saved.language_servers.is_empty()
                    && view.native_settings.language_servers.is_empty()
                    && view.semantic_navigation.worker.is_none(),
                format!(
                    "disable did not clear approved setting: {}",
                    view.semantic_navigation.setting_status
                ),
            )?;
            pass("real Disable click clears local approval and cancels discovery");
            // Seed a separate Classic database in the disposable fixture.
            // Keep a preexisting Native Rust approval to test preservation.
            let db_path = root.join("alera.sqlite");
            let classic = serde_json::json!({"editor":{"languageIntelligence":{"languages":{
                "go":{"enabled":true,"semanticProviderId":"go.gopls","executablePath":expected.to_str().unwrap()},
                "rust":{"enabled":true},
                "python":{"enabled":true,"semanticProviderId":"python.ty","extraArgs":["--custom"]},
                "dart":{"enabled":false}
            }}},"unrelated":"never copy this"});
            let db = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
            db.execute_batch(
                "CREATE TABLE app_settings_table(id INTEGER PRIMARY KEY,data_json TEXT NOT NULL);",
            )
            .map_err(|e| e.to_string())?;
            db.execute(
                "INSERT INTO app_settings_table VALUES(1,?1)",
                [classic.to_string()],
            )
            .map_err(|e| e.to_string())?;
            drop(db);
            let rust = LocalLanguageServer {
                node_entrypoint: None,
                provider_id: "rust.rust-analyzer".into(),
                executable: expected.to_str().unwrap().into(),
            };
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .compare_and_set_language_server("rust", None, Some(&rust))
                .map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| {
                view.native_settings.language_servers = saved.language_servers;
                cx.notify();
            });
        }
        7 => {
            if !click_settings_action("lsp-classic-import", entity, window, cx) {
                return Ok(false);
            }
        }
        8 => {
            require(
                view.semantic_navigation.import_open,
                "Classic import did not open",
            )?;
            // Replace default path before the Preview click: the real user
            // Classic database must never be opened by this smoke.
            let path = root.join("alera.sqlite").display().to_string();
            let input = view.semantic_navigation.import_input.clone();
            if input.read(cx).query() != path.as_str() {
                require(
                    input.update(cx, |input, cx| input.set_query(&path, cx)),
                    "could not set isolated database path",
                )?;
                // set_query marks the authoritative Kit input dirty until
                // the next paint; click only once that paint reconciles it.
                return Ok(false);
            }
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return Ok(false);
            }
            if !click_settings_action("lsp-classic-preview", entity, window, cx) {
                return Ok(false);
            }
        }
        9 => {
            let state = &view.semantic_navigation;
            if state.import_busy {
                return Ok(false);
            }
            let Some(preview) = state.import_preview.as_ref() else {
                return Err(format!("missing Classic preview: {}", state.import_status));
            };
            require(
                preview.entries.iter().any(|entry| {
                    entry.language == "go" && entry.disposition == ImportDisposition::Review
                }),
                "missing Go review",
            )?;
            require(
                preview.entries.iter().any(|entry| {
                    entry.language == "rust"
                        && entry.disposition == ImportDisposition::AlreadyConfigured
                }),
                "existing Native Rust was not protected",
            )?;
            require(
                preview.entries.iter().any(|entry| {
                    entry.language == "python"
                        && entry.disposition == ImportDisposition::UnsupportedArguments
                }),
                "custom args were silently imported",
            )?;
            require(
                preview.entries.iter().any(|entry| {
                    entry.language == "dart" && entry.disposition == ImportDisposition::Disabled
                }),
                "disabled Classic provider was imported",
            )?;
            require(
                view.native_settings.language_servers.len() == 1
                    && view.native_settings.language_servers.contains_key("rust"),
                "preview unexpectedly persisted approvals",
            )?;
            pass("real Classic Preview button classifies disabled/custom/approved providers and preserves Native settings");
            if !click_settings_action("lsp-classic-review-go", entity, window, cx) {
                return Ok(false);
            }
        }
        10 => {
            let state = &view.semantic_navigation;
            require(
                !state.import_open
                    && state
                        .setting_draft
                        .as_ref()
                        .is_some_and(|draft| draft.language == "go" && draft.expected.is_none()),
                "Review did not open independent Native approval draft",
            )?;
            require(
                Path::new(state.setting_input.read(cx).query()) == expected
                    && view.native_settings.language_servers.len() == 1,
                "Review mutated approval or wrong executable",
            )?;
            if !click_settings_action("lsp-enable", entity, window, cx) {
                return Ok(false);
            }
        }
        11 => {
            if view.semantic_navigation.setting_busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            require(
                saved.language_servers.len() == 2
                    && saved
                        .language_servers
                        .get("go")
                        .is_some_and(|server| Path::new(&server.executable) == expected)
                    && saved.language_servers.contains_key("rust")
                    && saved.language_servers == view.native_settings.language_servers,
                format!(
                    "import approval readback failed: {}",
                    view.semantic_navigation.setting_status
                ),
            )?;
            require(
                view.semantic_navigation.worker.is_none(),
                "Classic import launched provider without navigation",
            )?;
            let db = rusqlite::Connection::open_with_flags(
                root.join("alera.sqlite"),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .map_err(|e| e.to_string())?;
            let original: String = db
                .query_row(
                    "SELECT data_json FROM app_settings_table WHERE id=1",
                    [],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            let original: serde_json::Value =
                serde_json::from_str(&original).map_err(|e| e.to_string())?;
            require(
                original["unrelated"] == "never copy this"
                    && original["editor"]["languageIntelligence"]["languages"]["go"]["enabled"]
                        == true
                    && original["editor"]["languageIntelligence"]["languages"]["python"]
                        ["extraArgs"][0]
                        == "--custom",
                "Classic database changed during import",
            )?;
            pass("real Classic Review and Approve & Enable saves only chosen provider, keeps existing setting, and leaves source database unchanged");
            if let Some(tools) = npm_tools {
                let node = dunce::canonicalize(
                    std::env::var_os("ALERA_TEST_NODE").ok_or("ALERA_TEST_NODE required")?,
                )
                .map_err(|e| e.to_string())?;
                let node_dir = node.parent().ok_or("Node directory missing")?.to_path_buf();
                entity.update(cx, |view, cx| {
                    view.semantic_navigation.smoke_discovery_dirs =
                        Some(vec![node_dir, tools.to_path_buf()]);
                    cx.notify();
                });
            } else {
                entity.update(cx, |view, cx| {
                    view.dismiss_native_settings(window, cx);
                    view.native_settings_store = None;
                    cx.notify();
                });
            }
        }
        12 => {
            if !click_settings_action("lsp-configure-python", entity, window, cx) {
                return Ok(false);
            }
        }
        13 => {
            let state = &view.semantic_navigation;
            if state.discovery.is_some() {
                return Ok(false);
            }
            let tools = npm_tools.ok_or("npm fixture missing")?;
            let entry = dunce::canonicalize(tools.join("node_modules/pyright/server.cjs"))
                .map_err(|e| e.to_string())?;
            let candidate = state
                .discovered
                .first()
                .ok_or_else(|| format!("npm discovery empty: {}", state.discovery_status))?;
            require(
                state.discovered.len() == 1
                    && candidate.server.provider_id == "python.pyright"
                    && candidate
                        .server
                        .node_entrypoint
                        .as_deref()
                        .is_some_and(|path| Path::new(path) == entry),
                "native Python discovery did not return exact npm package entry",
            )?;
            require(
                !view.native_settings.language_servers.contains_key("python"),
                "npm detection approved without confirmation",
            )?;
            if !click_settings_action("lsp-use-first", entity, window, cx) {
                return Ok(false);
            }
        }
        14 => {
            let state = &view.semantic_navigation;
            require(
                state.setting_draft.as_ref().is_some_and(|draft| {
                    draft.language == "python"
                        && draft.provider == "python.pyright"
                        && draft.node_entrypoint.is_some()
                }),
                "Use did not load Node/script pair",
            )?;
            require(
                !view.native_settings.language_servers.contains_key("python"),
                "npm Use enabled without approval",
            )?;
            if !click_settings_action("lsp-enable", entity, window, cx) {
                return Ok(false);
            }
        }
        15 => {
            if view.semantic_navigation.setting_busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            let node = dunce::canonicalize(
                std::env::var_os("ALERA_TEST_NODE").ok_or("ALERA_TEST_NODE required")?,
            )
            .map_err(|e| e.to_string())?;
            let entry = dunce::canonicalize(
                npm_tools
                    .ok_or("npm fixture missing")?
                    .join("node_modules/pyright/server.cjs"),
            )
            .map_err(|e| e.to_string())?;
            require(
                saved.language_servers.len() == 3
                    && saved.language_servers.get("python").is_some_and(|server| {
                        Path::new(&server.executable) == node
                            && server
                                .node_entrypoint
                                .as_deref()
                                .is_some_and(|path| Path::new(path) == entry)
                    })
                    && saved.language_servers == view.native_settings.language_servers
                    && view.semantic_navigation.worker.is_none(),
                "npm approval did not save exact pair or launched unexpectedly",
            )?;
            pass("real Python Configure, npm detection, Use and Approve & Enable persist exact Node/script pair without launching");
            if !click_settings_action("lsp-configure-python", entity, window, cx) {
                return Ok(false);
            }
        }
        16 => {
            require(
                view.semantic_navigation
                    .setting_draft
                    .as_ref()
                    .is_some_and(|draft| {
                        draft
                            .expected
                            .as_ref()
                            .is_some_and(|server| server.node_entrypoint.is_some())
                            && draft.node_entrypoint.is_some()
                    }),
                "reopened npm config lost exact script",
            )?;
            if !click_settings_action("lsp-disable", entity, window, cx) {
                return Ok(false);
            }
        }
        17 => {
            if view.semantic_navigation.setting_busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            require(
                saved.language_servers.len() == 2
                    && !saved.language_servers.contains_key("python")
                    && saved.language_servers.contains_key("go")
                    && saved.language_servers.contains_key("rust")
                    && saved.language_servers == view.native_settings.language_servers,
                "npm Disable did not preserve other approvals",
            )?;
            pass("reopening and disabling approved npm pair preserves other providers");
            entity.update(cx, |view, cx| {
                view.semantic_navigation.smoke_discovery_dirs = None;
                view.dismiss_native_settings(window, cx);
                view.native_settings_store = None;
                cx.notify();
            });
        }
        _ => return Err("unexpected language settings smoke step".into()),
    }
    Ok(true)
}

pub(crate) fn settings_diagnostic(view: &Workbench) -> String {
    let state = &view.semantic_navigation;
    format!(
        "section={:?} draft={:?} busy={} discovery={} candidates={} status={} scan={}",
        view.settings_section,
        state.setting_draft.as_ref().map(|draft| draft.language),
        state.setting_busy,
        state.discovery.is_some(),
        state.discovered.len(),
        state.setting_status,
        state.discovery_status
    )
}
