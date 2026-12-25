//! Real Workbench settings interactions in an isolated native state store.
//! The installed editor is only queried with --version, never opened.
use super::*;
use crate::native_semantic_navigation_ui::smoke::{choose_settings_option, click_settings_action};

fn require(ok: bool, message: impl Into<String>) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(message.into())
    }
}

pub(crate) fn advance(
    step: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let expected =
        dunce::canonicalize(std::env::var_os("ALERA_TEST_ZED").ok_or("ALERA_TEST_ZED required")?)
            .map_err(|error| error.to_string())?;
    let path = expected.to_str().ok_or("Non-Unicode fixture executable")?;
    let state = &view.external_editor_ui;
    match step {
        0 => {
            require(
                view.runtime_bridge.is_none()
                    && view.session_store.is_none()
                    && view.native_settings_store.is_none(),
                "external editor fixture not isolated",
            )?;
            let dir = root.join("external-editor-settings-smoke");
            std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| {
                view.native_settings_store = Some(NativeSettingsStore::new(&dir));
                view.native_settings.external_editor_local = Default::default();
                view.show_native_settings_section("editor", cx).unwrap();
                view.settings_menu_search
                    .update(cx, |input, cx| input.set_query("External Editor", cx));
                view.show_native_settings_section("editor", cx).unwrap();
            });
        }
        1 => {
            if !click_settings_action("external-editor-custom", entity, window, cx) {
                return Ok(false);
            }
        }
        2 => {
            require(
                state.draft == Some("zed"),
                "Configure did not open Zed draft",
            )?;
            require(
                view.native_settings
                    .external_editor_local
                    .executable_paths
                    .is_empty(),
                "Configure persisted an executable",
            )?;
            let input = state.input.clone();
            if input.read(cx).query() != path {
                require(
                    input.update(cx, |input, cx| input.set_query(path, cx)),
                    "could not populate fixture path",
                )?;
                return Ok(false);
            }
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return Ok(false);
            }
            if !click_settings_action("external-editor-save", entity, window, cx) {
                return Ok(false);
            }
        }
        3 => {
            if state.busy {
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
                    .external_editor_local
                    .executable_paths
                    .get("zed")
                    .is_some_and(|value| Path::new(value) == expected)
                    && saved.external_editor_local == view.native_settings.external_editor_local,
                format!("Save/readback failed: {}", state.status),
            )?;
            println!("EXTERNAL_EDITOR_WORKBENCH_PASS reviewed executable persisted via real settings button");
            if !click_settings_action("external-editor-check-zed", entity, window, cx) {
                return Ok(false);
            }
        }
        4 => {
            if state.busy {
                return Ok(false);
            }
            require(
                state.version.to_ascii_lowercase().starts_with("zed: zed")
                    && state.version.chars().any(|ch| ch.is_ascii_digit()),
                format!("Actual Zed version unavailable: {}", state.version),
            )?;
            println!(
                "EXTERNAL_EDITOR_WORKBENCH_PASS actual installed Zed --version: {}",
                state.version
            );
            if !click_settings_action("external-editor-window-mode", entity, window, cx) {
                return Ok(false);
            }
        }
        5 => {
            if state.busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            require(
                !saved.external_editor_local.new_window
                    && saved.external_editor_local == view.native_settings.external_editor_local,
                format!("window mode not persisted: {}", state.status),
            )?;
            let launch=alera_gpui_desktop::git_external_open::prepare_local_workspace_external_editor_launch(&root,"zed",&saved.external_editor_local)?;
            require(
                launch.executable == expected && launch.leading_arguments.is_empty(),
                "workspace plan did not honor custom path/reuse window",
            )?;
            println!("EXTERNAL_EDITOR_WORKBENCH_PASS window mode persists and changes actual prepared workspace argv");
            if !click_settings_action("external-editor-configure-zed", entity, window, cx) {
                return Ok(false);
            }
        }
        6 => {
            require(
                state.draft == Some("zed") && state.input.read(cx).query() == path,
                "reopened path does not match saved override",
            )?;
            if !click_settings_action("external-editor-auto", entity, window, cx) {
                return Ok(false);
            }
        }
        7 => {
            if state.busy {
                return Ok(false);
            }
            let saved = view
                .native_settings_store
                .as_ref()
                .unwrap()
                .read()
                .map_err(|e| e.to_string())?;
            require(
                saved.external_editor_local.executable_paths.is_empty()
                    && !saved.external_editor_local.new_window
                    && saved.external_editor_local == view.native_settings.external_editor_local,
                "Use automatic did not preserve window mode",
            )?;
            println!("EXTERNAL_EDITOR_WORKBENCH_PASS reset override to automatic detection preserves other preference");
            if !choose_settings_option("external-editor-code-target", 1, entity, window, cx) {
                return Ok(false);
            }
        }
        8 => {
            if state.busy {
                return Ok(false);
            }
            let saved = view.native_settings_store.as_ref().unwrap().read().map_err(|e| e.to_string())?;
            require(
                saved.external_editor_local.code_open_target == CodeOpenTarget::External
                    && saved.external_editor_local == view.native_settings.external_editor_local
                    && !saved.external_editor_local.new_window,
                format!("default code target did not persist: {}", state.status),
            )?;
            println!("EXTERNAL_EDITOR_WORKBENCH_PASS external code target persists via real settings action");
            if !choose_settings_option("external-editor-code-target", 0, entity, window, cx) {
                return Ok(false);
            }
        }
        9 => {
            if state.busy {
                return Ok(false);
            }
            let saved = view.native_settings_store.as_ref().unwrap().read().map_err(|e| e.to_string())?;
            require(
                saved.external_editor_local.code_open_target == CodeOpenTarget::Alera
                    && saved.external_editor_local == view.native_settings.external_editor_local
                    && !saved.external_editor_local.new_window
                    && saved.external_editor_local.executable_paths.is_empty(),
                "reverting code target changed another preference",
            )?;
            println!("EXTERNAL_EDITOR_WORKBENCH_PASS reverted code target to Alera");
            entity.update(cx, |view, cx| {
                view.dismiss_native_settings(window, cx);
                view.native_settings_store = None;
                cx.notify();
            });
        }
        _ => return Err("unexpected external editor smoke step".into()),
    }
    Ok(true)
}

/// Isolated end-to-end routing: the fixture editor records actual process
/// arguments instead of touching an installed editor or the user's files.
pub(crate) fn advance_routing(
    step: usize, tools: &Path, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    use gpui::EntityInputHandler;
    const NEEDLE: &str = "routing_find_needle";
    const FALLBACK: &str = "routing_fallback_needle";
    const BODY: &str = "first\nprefix ";
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let explorer = root.join("routing-explorer.rs");
    let quick = root.join("routing-quick.rs");
    let search = root.join("routing-search.rs");
    let explicit = root.join("routing-explicit.rs");
    let stale = root.join("routing-stale.rs");
    let fallback = root.join("routing-fallback.rs");
    let exe = tools.join(if cfg!(windows) { "fixture.exe" } else { "fixture" });
    let log = std::fs::read_to_string(root.join("external-open-argv.txt")).unwrap_or_default();
    let lines = log.lines().collect::<Vec<_>>();
    let hit_click = |window: &mut Window, cx: &mut App| -> bool {
        let bounds = entity.read(cx).content_results_scroll.0.borrow().base_handle.bounds();
        let y = px(GROUPED_CONTENT_ROW_HEIGHT * 1.5);
        if bounds.size.height < px(GROUPED_CONTENT_ROW_HEIGHT * 2.) || bounds.size.width < px(80.) {
            return false;
        }
        let position = gpui::point(bounds.left() + bounds.size.width / 2., bounds.top() + y);
        let modifiers = gpui::Modifiers::default();
        window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position, button: gpui::MouseButton::Left, modifiers, click_count: 1, first_mouse: false,
        }), cx);
        window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position, button: gpui::MouseButton::Left, modifiers, click_count: 1,
        }), cx);
        true
    };
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "routing fixture not isolated")?;
            for file in [&explorer, &quick, &explicit, &stale] {
                std::fs::write(file, "fn fixture() {}\n").map_err(|e| e.to_string())?;
            }
            std::fs::write(&search, format!("{BODY}{NEEDLE}\n")).map_err(|e| e.to_string())?;
            std::fs::write(&fallback, format!("{BODY}{FALLBACK}\n")).map_err(|e| e.to_string())?;
            let dir = tools.join("settings");
            std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
            let store = NativeSettingsStore::new(&dir);
            let old = store.read().map_err(|e| e.to_string())?;
            let mut prefs = old.external_editor_local.clone();
            prefs.code_open_target = CodeOpenTarget::External;
            prefs.executable_paths.insert("zed".into(), dunce::canonicalize(&exe)
                .map_err(|e| e.to_string())?.to_string_lossy().into_owned());
            let saved = store.compare_and_set_external_editor(&old.external_editor_local, &prefs, &root)
                .map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| {
                view.native_settings_store = Some(store);
                view.native_settings.external_editor_local = saved.external_editor_local;
                view.settings_extra_values.insert("editor.externalEditor".into(), serde_json::json!("zed"));
                view.right_sidebar_view = RightSidebarView::Explorer;
                view.right_sidebar_visible = true;
                view.model.refresh_directory();
                if let Some(tree) = &mut view.tree { let _ = tree.refresh(); }
                view.click_explorer_file(&explorer, false, window, cx);
                // A second activation before the worker returns is coalesced.
                view.click_explorer_file(&explorer, true, window, cx);
            });
        }
        1 => {
            if lines.is_empty() { return Ok(false); }
            require(lines == [explorer.to_string_lossy().as_ref()] && view.focused_editor().is_none(),
                format!("Explorer launched incorrectly: {lines:?}"))?;
            println!("EXTERNAL_ROUTING_PASS Explorer actual process, duplicate coalesced, no internal tab");
            entity.update(cx, |view, cx| view.toggle_file_search(window, cx));
            let input = entity.read(cx).quick_open.clone().ok_or("Quick Open absent")?;
            require(input.update(cx, |input, cx| input.set_query("routing-quick.rs", cx)), "Quick Open query refused")?;
        }
        2 => {
            if view.file_index_loading || view.quick_open_selection_query != "routing-quick.rs"
                || view.quick_open_matches("routing-quick.rs").first() != Some(&quick) { return Ok(false); }
            let Some(input) = view.quick_open.clone() else { return Err("Quick Open closed before activation".into()); };
            if !input.read(cx).focus_handle(cx).is_focused(window) { return Ok(false); }
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
        }
        3 => {
            if lines.len() < 2 || view.quick_open.is_some() { return Ok(false); }
            require(lines.len() == 2 && lines[1] == quick.to_string_lossy() && view.focused_editor().is_none(),
                format!("Quick Open launched incorrectly: {lines:?}"))?;
            println!("EXTERNAL_ROUTING_PASS real Quick Open Enter launches and dismisses only after success");
            entity.update(cx, |view, cx| {
                view.open_content_search_panel(window, cx);
                view.content_view_as_tree = false;
            });
            let input = entity.read(cx).content_query.clone().ok_or("content input absent")?;
            input.update(cx, |input, cx| input.set_query(NEEDLE, cx));
        }
        4 => {
            if view.content_loading || view.content_searched_query != NEEDLE { return Ok(false); }
            require(view.content_matches.len() == 1 && view.content_matches[0].hit.path == Path::new("routing-search.rs")
                && view.content_matches[0].hit.line == 2 && view.content_matches[0].hit.column == 8,
                "search did not return exact expected location")?;
            if !hit_click(window, cx) { return Ok(false); }
        }
        5 => {
            if lines.len() < 3 { return Ok(false); }
            require(lines.len() == 3 && lines[2] == format!("{}:2:8", search.display())
                && view.focused_editor().is_none(), format!("positioned external launch failed: {lines:?}"))?;
            println!("EXTERNAL_ROUTING_PASS painted search result opens exact line and column without duplicate tab");
            entity.update(cx, |view, cx| {
                view.right_sidebar_view = RightSidebarView::Explorer;
                view.explorer_selection = Some(explicit.clone());
                view.run_explorer_menu_action(ExplorerMenuAction::OpenInAlera, window, cx);
            });
        }
        6 => {
            let Some(editor) = view.focused_editor() else { return Ok(false); };
            require(editor.read(cx).document().path() == Some(explicit.as_path()) && lines.len() == 3,
                "explicit Open in Alera ignored explicit destination")?;
            let Some(input) = editor.read(cx).smoke_kit_state() else { return Ok(false); };
            input.update(cx, |input, cx| EntityInputHandler::replace_text_in_range(input, None, "unsaved_", window, cx));
        }
        7 => {
            let Some(editor) = view.focused_editor() else { return Ok(false); };
            if !editor.read(cx).document().content().contains("unsaved_") { return Ok(false); }
            require(editor.read(cx).has_unsaved_changes(cx), "fixture edit is not dirty")?;
            entity.update(cx, |view, cx| view.click_explorer_file(&explicit, false, window, cx));
            let current = entity.read(cx).focused_editor().ok_or("existing editor lost")?;
            require(current.entity_id() == editor.entity_id() && current.read(cx).tab_count() == 1
                && current.read(cx).document().content().contains("unsaved_") && lines.len() == 3,
                "existing dirty editor was replaced")?;
            println!("EXTERNAL_ROUTING_PASS explicit internal open and live dirty buffer preserved");
            entity.update(cx, |view, cx| view.toggle_file_search(window, cx));
            let input = entity.read(cx).quick_open.clone().ok_or("Quick Open absent")?;
            input.update(cx, |input, cx| input.set_query("routing-stale.rs", cx));
        }
        8 => {
            if view.file_index_loading || view.quick_open_selection_query != "routing-stale.rs"
                || view.quick_open_matches("routing-stale.rs").first() != Some(&stale) { return Ok(false); }
            let Some(input) = view.quick_open.clone() else { return Err("stale test Quick Open closed".into()); };
            if !input.read(cx).focus_handle(cx).is_focused(window) { return Ok(false); }
            // Worker completion cannot run during this UI callback.
            let pending = entity.update(cx, |view, cx| {
                view.handle_quick_open_navigation("enter", window, cx);
                let pending = view.external_editor_ui.implicit_pending.is_some();
                if pending { view.close_quick_open_dialog(window, cx); }
                pending
            });
            if !pending { return Ok(false); }
            require(entity.read(cx).external_editor_ui.implicit_pending.is_none(), "closing Quick Open kept an active request")?;
            println!("EXTERNAL_ROUTING_PASS closing Quick Open invalidates pending launch");
        }
        9 => {
            require(lines.len() == 3, format!("cancelled request launched: {lines:?}"))?;
            // A subsequent real launch ensures the fixture process still works
            // and keeps the missing-executable test independent of cancellation.
            entity.update(cx, |view, cx| view.click_explorer_file(&quick, false, window, cx));
        }
        10 => {
            if lines.len() < 4 { return Ok(false); }
            require(lines.len() == 4 && lines[3] == quick.to_string_lossy(), format!("unexpected stale launch: {lines:?}"))?;
            std::fs::remove_file(&exe).map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| view.open_content_search_panel(window, cx));
            let input = entity.read(cx).content_query.clone().ok_or("content input absent")?;
            input.update(cx, |input, cx| input.set_query(FALLBACK, cx));
        }
        11 => {
            if view.content_loading || view.content_searched_query != FALLBACK { return Ok(false); }
            require(view.content_matches.len() == 1 && view.content_matches[0].hit.path == Path::new("routing-fallback.rs"),
                "fallback search result missing")?;
            if !hit_click(window, cx) { return Ok(false); }
        }
        12 => {
            let Some(editor) = view.focused_editor() else { return Ok(false); };
            let editor = editor.read(cx);
            if editor.document().path() != Some(fallback.as_path()) { return Ok(false); }
            require(editor.document().selection() == (BODY.len()..BODY.len())
                && editor.tab_count() == 2 && lines.len() == 4 && editor.has_unsaved_changes(cx),
                "fallback lost the exact location or existing unsaved buffer")?;
            require(view.model.status().contains("Opened in Alera instead"), "fallback status missing")?;
            println!("EXTERNAL_ROUTING_PASS missing external executable falls back to native exact caret");
        }
        13 => {
            require(std::fs::read_to_string(&explicit).map_err(|e| e.to_string())? == "fn fixture() {}\n"
                && lines.len() == 4, "dirty file was saved or stale request launched")?;
            println!("EXTERNAL_ROUTING_PASS no unexpected writes or launches");
            entity.update(cx, |view, cx| {
                view.native_settings_store = None;
                cx.notify();
            });
        }
        _ => return Err("unexpected external routing smoke step".into()),
    }
    Ok(true)
}

/// Create actual Git worktrees via the interactive creation handler. The
/// external process is isolated, and both the setting and workspace switch
/// are verified against exact paths. No production Host or settings used.
pub(crate) fn advance_workspace(
    step: usize, fixture_root: &Path, tools: &Path, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    let root = dunce::canonicalize(fixture_root).map_err(|e| e.to_string())?;
    let on = root.join(".worktrees").join("auto-open-on");
    let off = root.join(".worktrees").join("auto-open-off");
    let failed = root.join(".worktrees").join("auto-open-failed");
    let exe = tools.join(if cfg!(windows) { "fixture.exe" } else { "fixture" });
    let record = |path: &Path| std::fs::read_to_string(path.join("external-open-argv.txt")).unwrap_or_default();
    let create = |branch: &'static str, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App| -> Result<(), String> {
        require(entity.read(cx).runtime_bridge.is_none(), "workspace fixture must not discover production CLI")?;
        entity.update(cx, |view, cx| view.begin_worktree_for_project(root.clone(), cx));
        let input = entity.read(cx).worktree_create_input.clone().ok_or("worktree form unavailable")?;
        require(input.update(cx, |input, cx| input.set_query(branch, cx)), "branch input refused")?;
        entity.update(cx, |view, cx| view.create_worktree_in_window(window, cx));
        require(entity.read(cx).worktree_busy, "creation handler did not start")?;
        Ok(())
    };
    let show_settings = |entity: &Entity<Workbench>, cx: &mut App| {
        entity.update(cx, |view, cx| {
            // The local setting's UI needs no Host discovery. Hold the
            // fixture's shared snapshot during actual settings navigation.
            assert!(view.runtime_bridge.is_none() && !view.settings_shared_busy);
            view.settings_shared_busy = true;
            view.show_native_settings_section("editor", cx).unwrap();
            view.settings_menu_search.update(cx, |input, cx| input.set_query("External Editor", cx));
            view.show_native_settings_section("editor", cx).unwrap();
            view.settings_shared_busy = false;
            cx.notify();
        });
    };
    let persisted = |view: &Workbench, enabled: bool| -> Result<(), String> {
        let settings = view.native_settings_store.as_ref().unwrap().read().map_err(|e| e.to_string())?;
        require(settings.external_editor_local == view.native_settings.external_editor_local
            && settings.external_editor_local.auto_open_new_workspaces == enabled
            && settings.external_editor_local.new_window
            && settings.external_editor_local.code_open_target == CodeOpenTarget::Alera
            && settings.external_editor_local.executable_paths.len() == 1,
            format!("auto-open setting not persisted: {}", view.external_editor_ui.status))
    };
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "workspace fixture not isolated")?;
            let dir = tools.join("settings");
            std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
            let store = NativeSettingsStore::new(&dir);
            let old = store.read().map_err(|e| e.to_string())?;
            require(!old.external_editor_local.auto_open_new_workspaces, "auto-open must default off")?;
            let mut prefs = old.external_editor_local.clone();
            prefs.executable_paths.insert("zed".into(), dunce::canonicalize(&exe)
                .map_err(|e| e.to_string())?.to_string_lossy().into_owned());
            let saved = store.compare_and_set_external_editor(&old.external_editor_local, &prefs, &root)
                .map_err(|e| e.to_string())?;
            entity.update(cx, |view, _| {
                view.native_settings_store = Some(store);
                view.native_settings.external_editor_local = saved.external_editor_local;
                view.settings_extra_values.insert("editor.externalEditor".into(), serde_json::json!("zed"));
            });
            show_settings(entity, cx);
        }
        1 => {
            if !click_settings_action("external-editor-auto-workspace", entity, window, cx) { return Ok(false); }
        }
        2 => {
            if view.external_editor_ui.busy { return Ok(false); }
            persisted(view, true)?;
            println!("AUTO_WORKSPACE_PASS actual settings enable persisted without changing other preferences");
            entity.update(cx, |view, cx| view.dismiss_native_settings(window, cx));
            create("auto-open-on", entity, window, cx)?;
        }
        3 => {
            if view.worktree_busy || view.external_workspace_launch_busy || record(&on).is_empty() { return Ok(false); }
            require(view.model.root() == on && record(&on).trim() == format!("--new|{}", on.display())
                && record(&root).is_empty(), format!("wrong workspace or launch argv: {}", record(&on)))?;
            let repo = git2::Repository::open(&on).map_err(|e| e.to_string())?;
            require(repo.head().map_err(|e|e.to_string())?.shorthand().ok() == Some("auto-open-on"),
                "creation selected wrong branch")?;
            println!("AUTO_WORKSPACE_PASS real Git worktree creation auto-launches exact workspace in new window");
            entity.update(cx, |view, cx| view.switch_workspace(root.clone(), cx));
        }
        4 => {
            require(view.model.root() == root && record(&root).is_empty(), "switch to existing workspace launched editor")?;
            entity.update(cx, |view, cx| view.switch_workspace(on.clone(), cx));
        }
        5 => {
            require(view.model.root() == on && record(&on).lines().count() == 1
                && !view.external_workspace_launch_busy, "ordinary switch relaunched editor")?;
            println!("AUTO_WORKSPACE_PASS ordinary workspace switching never triggers auto-open");
            entity.update(cx, |view, cx| view.switch_workspace(root.clone(), cx));
            show_settings(entity, cx);
        }
        6 => {
            if !click_settings_action("external-editor-auto-workspace", entity, window, cx) { return Ok(false); }
        }
        7 => {
            if view.external_editor_ui.busy { return Ok(false); }
            persisted(view, false)?;
            entity.update(cx, |view, cx| view.dismiss_native_settings(window, cx));
            create("auto-open-off", entity, window, cx)?;
        }
        8 => {
            if view.worktree_busy { return Ok(false); }
            require(view.model.root() == off && off.is_dir() && record(&off).is_empty()
                && !view.external_workspace_launch_busy, "disabled auto-open launched or creation failed")?;
            println!("AUTO_WORKSPACE_PASS disabled preference creates real workspace without external process");
            entity.update(cx, |view, cx| view.switch_workspace(root.clone(), cx));
            // Re-enable via the actual settings control.
            show_settings(entity, cx);
        }
        9 => {
            if !click_settings_action("external-editor-auto-workspace", entity, window, cx) { return Ok(false); }
        }
        10 => {
            if view.external_editor_ui.busy { return Ok(false); }
            persisted(view, true)?;
            // A reviewed override now becomes unavailable. Never fall back
            // to the user's installed editor in this isolated test.
            std::fs::remove_file(&exe).map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| view.dismiss_native_settings(window, cx));
            create("auto-open-failed", entity, window, cx)?;
        }
        11 => {
            if view.worktree_busy || view.external_workspace_launch_busy { return Ok(false); }
            require(view.model.root() == failed && failed.is_dir() && record(&failed).is_empty()
                && view.model.status().contains("Workspace created, but external editor could not be opened"),
                format!("failed external process affected workspace creation or status: {}", view.model.status()))?;
            require(record(&on).lines().count() == 1 && record(&off).is_empty()
                && record(&root).is_empty(), "unexpected additional launch")?;
            println!("AUTO_WORKSPACE_PASS missing editor preserves successful new worktree and reports warning");
            entity.update(cx, |view, cx| {
                view.native_settings_store = None;
                cx.notify();
            });
        }
        _ => return Err("unexpected workspace auto-open smoke step".into()),
    }
    Ok(true)
}

pub(crate) fn routing_diagnostic(view: &Workbench) -> String {
    format!("status={} pending={} quick_open={} search_loading={} searched={}",
        view.model.status(), view.external_editor_ui.implicit_pending.is_some(),
        view.quick_open.is_some(), view.content_loading, view.content_searched_query)
}

pub(crate) fn diagnostic(view: &Workbench) -> String {
    let state = &view.external_editor_ui;
    format!(
        "draft={:?} busy={} status={} version={}",
        state.draft, state.busy, state.status, state.version
    )
}
