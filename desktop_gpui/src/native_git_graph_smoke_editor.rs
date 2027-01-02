//! Editor and search workbench scenarios run against the owned smoke fixture.
use super::*;

// Exercise the production Workbench, not just the standalone NativeEditor.
// This mode uses the existing isolated debug fixture and never contacts Host.
const EDITOR_SMOKE_NEEDLE: &str = "alera_native_smoke_needle";
const EDITOR_SMOKE_LINE: usize = 701;

const FOLD_SMOKE_SOURCE: &str = "fn paint_probe() {\n    let message = \"alera_fold_needle\";\n    // visible syntax comment\n    println!(\"{}\", message);\n}\n";
const FOLD_SMOKE_TOKEN: &str = "alera_fold_needle";

#[cfg(feature = "terminal-visual-smoke")]
fn verify_kit_syntax_pixels(window: &Window, state: &gpui_kit::component::input::EditorState) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("syntax DirectX readback: {error:#}"))?;
    let palette = alera_gpui_desktop::editor_syntax_theme::palette_for_name("GitHub Dark");
    let scale = window.scale_factor();
    for (token, category) in [("fn", "keyword"), ("\"alera_fold_needle\"", "string"), ("// visible syntax comment", "comment")] {
        let start = FOLD_SMOKE_SOURCE.find(token).unwrap();
        let bounds = state.range_to_bounds(&(start..start + token.len())).ok_or_else(|| format!("no visible bounds for {token}"))?;
        let expected = palette.color(category).ok_or_else(|| format!("no Classic color for {category}"))?;
        let rgb = [((expected >> 16) & 255) as i32, ((expected >> 8) & 255) as i32, (expected & 255) as i32];
        let x0 = (f32::from(bounds.left()) * scale).floor().max(0.) as u32;
        let y0 = (f32::from(bounds.top()) * scale).floor().max(0.) as u32;
        let x1 = (f32::from(bounds.right()) * scale).ceil().max(0.) as u32;
        let y1 = (f32::from(bounds.bottom()) * scale).ceil().max(0.) as u32;
        let mut hits = 0;
        for y in y0..y1.min(image.height()) {
            for x in x0..x1.min(image.width()) {
                let pixel = image.get_pixel(x, y).0;
                if (0..3).all(|c| (pixel[c] as i32 - rgb[c]).abs() <= 28) { hits += 1; }
            }
        }
        require(hits >= 3, &format!("no expected {category} pixels for {token}: hits={hits} bounds={bounds:?} expected=#{expected:06x}"))?;
        println!("EDITOR_SYNTAX_PIXEL_PASS {category} expected=#{expected:06x} pixels={hits}");
    }
    Ok(())
}

fn editor_smoke_text() -> String {
    let mut text = "// preceding fixture row\r\n".repeat(EDITOR_SMOKE_LINE - 1);
    text.push_str(&format!("甲乙 {EDITOR_SMOKE_NEEDLE}\r\n"));
    text.push_str(&"// trailing fixture row\r\n".repeat(100));
    text
}

fn editor_smoke_pass(message: &str) {
    println!("EDITOR_WORKBENCH_PASS {message}");
}

/// Read back the actual D3D scene, never the user's desktop. Only the
/// explicitly enabled debug fixture may emit these synthetic screenshots.
#[cfg(feature = "terminal-visual-smoke")]
pub(super) fn editor_visual_capture(window: &Window, stage: &str) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("DirectX readback: {error:#}"))?;
    let (width, height) = image.dimensions();
    require(width >= 640 && height >= 400, "invalid editor framebuffer dimensions")?;
    let mut colors = std::collections::HashSet::new();
    for pixel in image.pixels() {
        if colors.len() < 256 { colors.insert(pixel.0); }
    }
    require(colors.len() >= 64, "editor framebuffer is blank or lacks rendered text")?;
    if let Some(dir) = std::env::var_os("ALERA_EDITOR_CAPTURE_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        image.save(dir.join(format!("{stage}.png"))).map_err(|error| error.to_string())?;
    }
    println!("EDITOR_VISUAL_PASS {stage} framebuffer={width}x{height} colors>={}", colors.len());
    Ok(())
}

pub(super) fn advance_editor_workbench(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    use gpui::EntityInputHandler;
    let view = entity.read(cx);
    let file = view.model.root().join("editor-smoke.rs");
    let other = view.model.root().join("editor-other.txt");
    let raw = editor_smoke_text();
    let edited = raw.replacen(EDITOR_SMOKE_NEEDLE, &format!("X{EDITOR_SMOKE_NEEDLE}"), 1);
    let reloaded = format!("{edited}// external reload\r\n");
    let editor = view.focused_editor();
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "editor fixture not isolated")?;
            crate::editor_ui::verify_kit_grammar_styles()?;
            std::fs::write(&file, &raw).map_err(|e| e.to_string())?;
            std::fs::write(&other, "second\n").map_err(|e| e.to_string())?;
            std::fs::write(view.model.root().join("external.docx"), "unsupported fixture").map_err(|e| e.to_string())?;
            // Preserve the old system-open fallback test even on machines
            // that have an Office preview handler registered.
            #[cfg(windows)]
            std::fs::write(view.model.root().join("external.docx:Zone.Identifier"), "[ZoneTransfer]\nZoneId=3\n").map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| view.click_explorer_file(&file, false, window, cx));
        }
        1 => {
            let Some(editor) = editor else { return Ok(false); };
            let editor = editor.read(cx);
            require(editor.document().path() == Some(file.as_path()), "Explorer opened wrong file")?;
            if editor.smoke_kit_state().is_none() || !editor.focus_handle(cx).is_focused(window) { return Ok(false); }
            require(!view.explorer_preview_active && editor.tab_count() == 1, "Explorer created preview or duplicate")?;
            editor_smoke_pass("Explorer single click opens editable Kit");
            key("ctrl-shift-f", window, cx);
        }
        2 => {
            require(view.right_sidebar_view == RightSidebarView::Search, "shared Find in Files shortcut did not open Search")?;
            let input = view.content_query.clone().ok_or("search input absent")?;
            require(input.update(cx, |input, cx| input.set_query(EDITOR_SMOKE_NEEDLE, cx)), "search query refused")?;
            window.focus(&input.read(cx).focus_handle(cx), cx);
            editor_smoke_pass("shared Ctrl+Shift+F opens Search panel");
        }
        3 => key("ctrl-enter", window, cx),
        4 => {
            if view.content_loading { return Ok(false); }
            require(view.content_searched_query == EDITOR_SMOKE_NEEDLE, "search shortcut did not run")?;
            require(view.content_error.is_none() && view.content_matches.len() == 1, "search result count or error")?;
            let hit = &view.content_matches[0];
            require(hit.hit.line == EDITOR_SMOKE_LINE && hit.hit.column == 4, "Unicode disk search position differs")?;
            let bounds = view.content_results_scroll.0.borrow().base_handle.bounds();
            if bounds.size.height < px(GROUPED_CONTENT_ROW_HEIGHT * 2.) || bounds.size.width < px(80.) { return Ok(false); }
            editor_smoke_pass("worker returns exact Unicode search result");
            // The first virtual row is the file group, the second its match.
            click(gpui::point(bounds.left() + bounds.size.width / 2.,
                bounds.top() + px(GROUPED_CONTENT_ROW_HEIGHT * 1.5)), window, cx);
        }
        5 => {
            let Some(editor) = editor else { return Ok(false); };
            let editor = editor.read(cx);
            let Some(state) = editor.smoke_kit_state() else { return Ok(false); };
            let raw_offset = raw.find(EDITOR_SMOKE_NEEDLE).unwrap();
            let widget_offset = raw[..raw_offset].replace("\r\n", "\n").len();
            if editor.document().selection() != (raw_offset..raw_offset)
                || state.read(cx).selected_range() != (widget_offset..widget_offset)
                || !state.read(cx).visible_row_range().is_some_and(|rows| rows.contains(&(EDITOR_SMOKE_LINE - 1)))
                || !editor.focus_handle(cx).is_focused(window) { return Ok(false); }
            require(editor.tab_count() == 1, "search opened duplicate writable buffer")?;
            editor_smoke_pass("painted grouped search hit reveals line 701 in existing CRLF Kit document");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "01-search-hit")?;
            key("shift-f12", window, cx);
        }
        6 => {
            if view.references_loading { return Ok(false); }
            require(view.references_symbol.as_deref() == Some(EDITOR_SMOKE_NEEDLE)
                && view.references_error.is_none() && view.references_matches.len() == 1,
                "shared Find References shortcut did not use Kit caret")?;
            editor_smoke_pass("shared Shift+F12 finds exact symbol from Kit caret");
            let editor = editor.ok_or("editor missing")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            window.focus(&state.read(cx).focus_handle(cx), cx);
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "X", window, cx));
        }
        7 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).document().content() == edited
                && editor.read(cx).document().is_dirty()
                && std::fs::read_to_string(&file).map_err(|e| e.to_string())? == raw,
                "native edit did not remain in the exact unsaved buffer")?;
            editor_smoke_pass("native edit changes only unsaved document");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "02-dirty-editor")?;
            key("ctrl-s", window, cx);
        }
        8 => {
            let editor = editor.ok_or("editor missing")?;
            require(!editor.read(cx).document().is_dirty()
                && std::fs::read_to_string(&file).map_err(|e| e.to_string())? == edited,
                "shared Ctrl+S did not save CRLF bytes")?;
            editor_smoke_pass("shared Ctrl+S writes exact CRLF bytes");
            std::fs::write(&file, &reloaded).map_err(|e| e.to_string())?;
            key("f5", window, cx);
        }
        9 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().content() == reloaded, "shared F5 did not reload document")?;
            require(editor.smoke_kit_state().is_some_and(|state|
                state.read(cx).value().as_ref() == reloaded.replace("\r\n", "\n")),
                "reloaded Kit buffer differs from document")?;
            editor_smoke_pass("shared F5 reload synchronizes visible Kit");
            entity.update(cx, |view, cx| view.click_explorer_file(&other, false, window, cx));
        }
        10 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().path() == Some(other.as_path()) && editor.tab_count() == 2, "second file not opened")?;
            if !editor.focus_handle(cx).is_focused(window) || editor.smoke_kit_state().is_none() { return Ok(false); }
            editor_smoke_pass("second file becomes focused native tab");
            key("ctrl-tab", window, cx);
        }
        11 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().path() == Some(file.as_path()), "shared Ctrl+Tab selected wrong file")?;
            if !editor.focus_handle(cx).is_focused(window) || editor.smoke_kit_state().is_none() { return Ok(false); }
            editor_smoke_pass("shared Ctrl+Tab switches exact file and focus");
            key("ctrl-tab", window, cx);
        }
        12 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().path() == Some(other.as_path()), "second Ctrl+Tab selected wrong file")?;
            let Some(state) = editor.smoke_kit_state() else { return Ok(false); };
            if !editor.focus_handle(cx).is_focused(window) { return Ok(false); }
            state.update(cx, |state, cx| EntityInputHandler::replace_and_mark_text_in_range(state, None, "ㄋ", None, window, cx));
        }
        13 => {
            let editor = editor.ok_or("editor missing")?;
            require(!editor.read(cx).can_receive_tab(cx), "composition did not block handoff")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing during marked text")?;
            let (range, candidate, input_bounds, caret) = state.update(cx, |state, cx| {
                let range = EntityInputHandler::marked_text_range(state, window, cx);
                let input_bounds = state.input_bounds();
                let text_bounds = state.text_bounds();
                let caret = state.cursor_layout();
                // ElementInputHandler receives the painted text bounds, not
                // the unshifted scrollbar viewport, during platform paint.
                let candidate = range.clone().zip(text_bounds).and_then(|(range, bounds)|
                    EntityInputHandler::bounds_for_range(state, range, bounds, window, cx));
                (range, candidate, input_bounds, caret)
            });
            let candidate = candidate.ok_or("Kit returned no native IME candidate rectangle")?;
            require(range.is_some_and(|r| !r.is_empty()), "native IME marked range is empty")?;
            let (caret, line_height) = caret.ok_or("Kit returned no painted caret")?;
            let viewport = window.viewport_size();
            require(candidate.size.height > px(0.) && candidate.size.height <= line_height * 2.
                && candidate.left() >= input_bounds.left() && candidate.right() <= input_bounds.right()
                && candidate.top() >= input_bounds.top() && candidate.bottom() <= input_bounds.bottom()
                && candidate.right() <= viewport.width && candidate.bottom() <= viewport.height
                && (f32::from(candidate.bottom() - caret.bottom())).abs() <= f32::from(line_height) * 2.,
                &format!("IME candidate geometry outside painted caret: candidate={candidate:?} caret={caret:?} input={input_bounds:?}"))?;
            editor_smoke_pass("native IME candidate rectangle is anchored to visible caret");
            println!("EDITOR_IME_GEOMETRY candidate={candidate:?} caret={caret:?}");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "03-ime-preedit")?;
            key("ctrl-tab", window, cx);
        }
        14 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            let active = editor.active_tab_instance().ok_or("active instance missing")?;
            require(editor.document().path() == Some(other.as_path())
                && view.mixed_panes.active_in(PaneSlot::Primary) == Some(&WorkbenchTabIdentity::Editor {
                    editor_epoch: view.editor_epoch, instance: active,
                }), "blocked IME changed mixed tab identity")?;
            editor_smoke_pass("IME blocks mixed-tab selection before owner changes");
            let state = editor.smoke_kit_state().ok_or("Kit missing")?;
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "你", window, cx));
        }
        15 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).document().content() == "你second\n", "IME commit lost after blocked tab switch")?;
            editor_smoke_pass("committed IME text survives blocked tab navigation");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "04-ime-committed")?;
            key("ctrl-tab", window, cx);
        }
        16 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).document().path() == Some(file.as_path()), "tab still blocked after IME commit")?;
            editor_smoke_pass("mixed-tab navigation resumes after IME commit");
            let external = view.model.root().join("external.docx");
            entity.update(cx, |view, cx| view.click_explorer_file(&external, false, window, cx));
        }
        17 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).tab_count() == 2 && editor.read(cx).document().path() == Some(file.as_path())
                && window.has_active_dialog(cx), "unsupported document opened inside editor or missing external-app dialog")?;
            require(std::fs::read_to_string(&other).map_err(|e| e.to_string())? == "second\n", "unsaved other buffer wrote to disk")?;
            fixture.verify_untouched()?;
            editor_smoke_pass("unsupported DOCX offers system app without launching or adding editor tab");
            #[cfg(feature = "terminal-visual-smoke")]
            {
                let scale = window.scale_factor();
                let viewport = window.viewport_size();
                let expected_width = 440. * scale;
                let painted = window.painted_quads().into_iter().find(|quad| {
                    let b = quad.bounds;
                    (b.size.width.0 - expected_width).abs() <= 3.
                        && b.size.height.0 >= 60. * scale
                        && b.origin.x.0 >= 0. && b.origin.y.0 >= 0.
                        && b.origin.x.0 + b.size.width.0 <= f32::from(viewport.width) * scale + 1.
                        && b.origin.y.0 + b.size.height.0 <= f32::from(viewport.height) * scale + 1.
                        && (b.origin.x.0 + b.size.width.0 / 2. - f32::from(viewport.width) * scale / 2.).abs() <= 4.
                });
                // Save the real pixels even when the geometry assertion fails,
                // so a missing or clipped dialog can be diagnosed.
                editor_visual_capture(window, "05-external-app-dialog")?;
                require(painted.is_some(), "external application alert surface not painted at expected bounds")?;
                println!("EDITOR_VISUAL_PASS external alert has visible centered 440px surface");
            }
            editor_smoke_pass("isolated Git HEAD, index and original fixture files unchanged");
            window.close_dialog(cx);
        }
        18 => {
            let fold_file = view.model.root().join("fold-smoke.rs");
            std::fs::write(&fold_file, FOLD_SMOKE_SOURCE).map_err(|error| error.to_string())?;
            entity.update(cx, |view, cx| view.click_explorer_file(&fold_file, false, window, cx));
            let editor = entity.read(cx).focused_editor().ok_or("fold editor missing")?;
            editor.update(cx, |editor, cx| editor.set_syntax_theme("GitHub Dark", cx));
        }
        19 => {
            let editor = editor.ok_or("fold editor missing")?;
            let editor = editor.read(cx);
            let Some(state) = editor.smoke_kit_state() else { return Ok(false); };
            let state = state.read(cx);
            if !state.display_map().is_fold_candidate(0) { return Ok(false); }
            require(state.language_name().as_ref() == "rust", "Rust document is not using Rust grammar")?;
            let Some(bounds) = state.range_to_bounds(&(0..2)) else { return Ok(false); };
            #[cfg(feature = "terminal-visual-smoke")]
            {
                editor_visual_capture(window, "06-syntax-highlight")?;
                verify_kit_syntax_pixels(window, state)?;
            }
            // The Kit gutter places its 14px chevron 6px before the text,
            // with the center 15px left of the first character.
            let position = gpui::point(bounds.left() - px(15.), bounds.top() + bounds.size.height / 2.);
            window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position, modifiers: gpui::Modifiers::default(), pressed_button: None,
            }), cx);
        }
        20 => {
            // Hover-only chevrons install their pointer handler during paint.
            // Give the real native frame a chance to paint it before clicking.
            let editor = editor.ok_or("fold editor missing")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            let bounds = state.read(cx).range_to_bounds(&(0..2)).ok_or("fold bounds missing")?;
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "06b-fold-hover")?;
            click(gpui::point(bounds.left() - px(15.), bounds.top() + bounds.size.height / 2.), window, cx);
        }
        21 => {
            let editor = editor.ok_or("fold editor missing")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            require(state.read(cx).display_map().is_folded_at(0), "clicking actual fold gutter did not collapse Rust function")?;
            require(editor.read(cx).document().content() == FOLD_SMOKE_SOURCE && !editor.read(cx).document().is_dirty(),
                "fold changed source document")?;
            editor_smoke_pass("real Kit gutter click folds Rust function without changing source");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "07-folded")?;
            let fold_file = view.model.root().join("fold-smoke.rs");
            let offset = FOLD_SMOKE_SOURCE.find(FOLD_SMOKE_TOKEN).unwrap();
            let line_start = FOLD_SMOKE_SOURCE[..offset].rfind('\n').unwrap() + 1;
            let column = FOLD_SMOKE_SOURCE[line_start..offset].chars().count() + 1;
            editor.update(cx, |editor, cx| editor.navigate_to_content_hit_in_window(&fold_file, 2, column, window, cx))
                .map_err(|error| error.to_string())?;
        }
        22 => {
            let editor = editor.ok_or("fold editor missing")?;
            let editor = editor.read(cx);
            let state = editor.smoke_kit_state().ok_or("Kit missing")?;
            let state = state.read(cx);
            let offset = FOLD_SMOKE_SOURCE.find(FOLD_SMOKE_TOKEN).unwrap();
            require(!state.display_map().is_folded_at(0) && state.selected_range() == (offset..offset)
                && editor.document().selection() == (offset..offset)
                && state.range_to_bounds(&(offset..offset + FOLD_SMOKE_TOKEN.len())).is_some(),
                "navigation into collapsed block did not reveal exact source position")?;
            editor_smoke_pass("search navigation unfolds covering block and preserves exact source caret");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "08-unfolded-search")?;
            fixture.verify_untouched()?;
        }
        _ => return Err("unexpected editor workbench smoke step".into()),
    }
    Ok(true)
}

pub(super) fn click_replace_control(scope: &str, control: &str, window: &mut Window, cx: &mut App) -> Result<bool, String> {
    let Some(bounds) = native_git_compare_viewport::smoke_toolbar_bounds(scope, control) else { return Ok(false); };
    if bounds.size.width < px(10.) || bounds.size.height < px(10.)
        || bounds.left() < px(0.) || bounds.top() < px(0.)
        || bounds.right() > window.viewport_size().width || bounds.bottom() > window.viewport_size().height
    { return Ok(false); }
    click(gpui::point(bounds.left() + bounds.size.width / 2., bounds.top() + bounds.size.height / 2.), window, cx);
    Ok(true)
}

#[cfg(feature = "terminal-visual-smoke")]
fn verify_search_highlight_pixels(window: &Window, bounds: gpui::Bounds<gpui::Pixels>) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("search DirectX readback: {error:#}"))?;
    let scale = window.scale_factor();
    let color = alera_gpui_desktop::visual_tokens::ACCENT;
    let expected = [((color >> 16) & 255) as i32, ((color >> 8) & 255) as i32, (color & 255) as i32];
    let x0 = (f32::from(bounds.left()) * scale).max(0.) as u32;
    let x1 = (f32::from(bounds.right()) * scale).max(0.) as u32;
    let y0 = (f32::from(bounds.top() + px(3. * GROUPED_CONTENT_ROW_HEIGHT)) * scale).max(0.) as u32;
    let y1 = (f32::from(bounds.top() + px(4. * GROUPED_CONTENT_ROW_HEIGHT)) * scale).max(0.) as u32;
    let mut longest = 0usize;
    for y in y0..y1.min(image.height()) {
        let mut run = 0;
        for x in x0..x1.min(image.width()) {
            let pixel = image.get_pixel(x, y).0;
            if (0..3).all(|c| (pixel[c] as i32 - expected[c]).abs() <= 8) {
                run += 1;
                longest = longest.max(run);
            } else { run = 0; }
        }
    }
    require(longest >= (20. * scale) as usize, &format!("search match highlight was not painted: longest accent run={longest}"))?;
    println!("SEARCH_WORKBENCH_PASS actual highlight pixels longest_run={longest}");
    editor_visual_capture(window, "search-highlight")?;
    Ok(())
}

// Separate real-workbench scenario for debounced search and virtual tree
// interaction. It writes only new files in the disposable Git fixture.
pub(super) fn advance_search_workbench(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    const NEEDLE: &str = "alera_search_parity_fixture";
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let sub = root.join("search-parity");
    let target = sub.join("deep/a.rs");
    let query_ready = !view.content_loading && view.content_searched_query == NEEDLE;
    let paths = || view.content_matches.iter().map(|hit|
        hit.hit.path.to_string_lossy().replace('\\', "/")).collect::<std::collections::BTreeSet<_>>();
    let expected = |names: &[&str]| names.iter().map(|name|
        format!("search-parity/{name}")).collect::<std::collections::BTreeSet<_>>();
    let click_row = |row: usize, window: &mut Window, cx: &mut App| -> bool {
        let bounds = entity.read(cx).content_results_scroll.0.borrow().base_handle.bounds();
        let y = px(GROUPED_CONTENT_ROW_HEIGHT * (row as f32 + 0.5));
        if bounds.size.height <= y || bounds.size.width < px(80.) { return false; }
        click(gpui::point(bounds.left() + bounds.size.width / 2., bounds.top() + y), window, cx);
        true
    };
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "search fixture not isolated")?;
            std::fs::create_dir_all(sub.join("deep")).map_err(|e| e.to_string())?;
            std::fs::write(sub.join(".gitignore"), "ignored.rs\n").map_err(|e| e.to_string())?;
            for file in ["deep/a.rs", "deep/omit.rs", "ignored.rs", "plain.txt"] {
                std::fs::write(sub.join(file), format!("prefix {NEEDLE}\n")).map_err(|e| e.to_string())?;
            }
            entity.update(cx, |view, cx| view.open_content_search_panel(window, cx));
            let input = entity.read(cx).content_query.clone().ok_or("search input absent")?;
            // No explicit search invocation and no Enter key.
            require(input.update(cx, |input, cx| input.set_query(NEEDLE, cx)), "query refused")?;
        }
        1 => {
            if !query_ready { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs", "deep/omit.rs", "plain.txt"]),
                "debounced default search must obey .gitignore")?;
            println!("SEARCH_WORKBENCH_PASS automatic query and gitignore");
            let include = view.content_include_input.clone();
            let exclude = view.content_exclude_input.clone();
            entity.update(cx, |view, cx| { view.content_details_visible = true; cx.notify(); });
            include.update(cx, |input, cx| input.set_query("*.rs", cx));
            exclude.update(cx, |input, cx| input.set_query("**/omit.rs", cx));
        }
        2 => {
            if !query_ready || view.content_input_snapshot.1 != "*.rs"
                || view.content_input_snapshot.2 != "**/omit.rs" { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs"]),
                "live include/exclude filters yielded wrong paths")?;
            println!("SEARCH_WORKBENCH_PASS debounced include/exclude");
            entity.update(cx, |view, cx| { view.content_view_as_tree = true; cx.notify(); });
        }
        3 => {
            let rows = content_display_rows(&view.content_matches, &view.content_collapsed_files,
                &view.content_collapsed_dirs, view.content_view_as_tree, false);
            require(rows.len() == 4, "expected two directories, file and match")?;
            #[cfg(feature = "terminal-visual-smoke")]
            {
                let bounds = view.content_results_scroll.0.borrow().base_handle.bounds();
                if bounds.size.height < px(4. * GROUPED_CONTENT_ROW_HEIGHT) { return Ok(false); }
                verify_search_highlight_pixels(window, bounds)?;
            }
            if !click_row(0, window, cx) { return Ok(false); }
        }
        4 => {
            let key = (root.clone(), PathBuf::from("search-parity"));
            require(view.content_collapsed_dirs.contains(&key), "painted directory did not collapse")?;
            let rows = content_display_rows(&view.content_matches, &view.content_collapsed_files,
                &view.content_collapsed_dirs, true, false);
            require(rows.len() == 1, "collapsed directory still shows descendants")?;
            if !click_row(0, window, cx) { return Ok(false); }
        }
        5 => {
            require(view.content_collapsed_dirs.is_empty(), "painted directory did not expand")?;
            println!("SEARCH_WORKBENCH_PASS painted directory collapse/expand");
            if !click_row(3, window, cx) { return Ok(false); }
        }
        6 => {
            let Some(editor) = view.focused_editor() else { return Ok(false); };
            let editor = editor.read(cx);
            if editor.document().path() != Some(target.as_path()) { return Ok(false); }
            require(editor.document().selection() == (7..7), "wrong match caret")?;
            println!("SEARCH_WORKBENCH_PASS painted nested match opens exact file");
            entity.update(cx, |view, cx| {
                view.content_include_ignored = true;
                view.refresh_content_search_options(cx);
            });
        }
        7 => {
            if !query_ready { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs", "ignored.rs"]),
                "ignored file toggle yielded wrong paths")?;
            println!("SEARCH_WORKBENCH_PASS include ignored retains path filters");
            let input = view.content_query.clone().ok_or("query missing")?;
            input.update(cx, |input, cx| input.set_query("no_such_search_parity_word", cx));
            input.update(cx, |input, cx| input.set_query(NEEDLE, cx));
        }
        8 => {
            if !query_ready { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs", "ignored.rs"]),
                "stale search overwrote current results")?;
            println!("SEARCH_WORKBENCH_PASS latest query wins");
            fixture.verify_untouched()?;
        }
        9 => {
            let target = sub.join("replace-check.rs");
            let excluded = sub.join("replace-skip.rs");
            let original = "alera_12 ALERA_34 alera_5x\r\n";
            std::fs::write(&target, original).map_err(|e| e.to_string())?;
            std::fs::write(&excluded, original).map_err(|e| e.to_string())?;
            let query = view.content_query.clone().ok_or("query absent")?;
            let include = view.content_include_input.clone();
            let exclude = view.content_exclude_input.clone();
            query.update(cx, |input, cx| input.set_query(r"(?P<kind>alera)_(\d+)", cx));
            include.update(cx, |input, cx| input.set_query("**/replace-*.rs", cx));
            exclude.update(cx, |input, cx| input.set_query("**/replace-skip.rs", cx));
            entity.update(cx, |view, cx| {
                view.content_search_options = ContentSearchOptions::classic();
                view.open_workspace_replace(window, cx);
            });
            let input = entity.read(cx).smoke_replace_input().ok_or("replace panel not opened")?;
            input.update(cx, |input, cx| input.set_query("replaced$2", cx));
        }
        10 => {
            for control in ["word", "regex", "preserve"] {
                if !click_replace_control("workspace-replace-modes", control, window, cx)? { return Ok(false); }
            }
        }
        11 => {
            require(view.content_search_options.whole_word && view.content_search_options.regex
                && !view.content_search_options.case_sensitive, "actual match-mode buttons did not toggle")?;
            if !click_replace_control("workspace-replace-actions", "preview", window, cx)? { return Ok(false); }
        }
        12 => {
            let Some(plan) = view.smoke_replace_preview() else { return Ok(false); };
            require(plan.match_options().preserve_case && plan.total_matches == 2
                && plan.files.len() == 1 && plan.files[0].relative == Path::new("search-parity/replace-check.rs"),
                "regex/word/case/path preview mismatch")?;
            require(plan.files[0].matches[1].after.contains("REPLACED34"), "uppercase replacement preview incorrect")?;
            require(std::fs::read_to_string(sub.join("replace-check.rs")).map_err(|e|e.to_string())?
                == "alera_12 ALERA_34 alera_5x\r\n", "preview wrote source")?;
            println!("SEARCH_WORKBENCH_PASS actual advanced replace mode buttons and scoped regex preview");
            if !click_replace_control("workspace-replace-modes", "preserve", window, cx)? { return Ok(false); }
        }
        13 => {
            require(view.smoke_replace_preview().is_none(), "mode change retained stale preview")?;
            if !click_replace_control("workspace-replace-actions", "all", window, cx)? { return Ok(false); }
            require(!window.has_active_dialog(cx), "stale preview opened write confirmation")?;
            println!("SEARCH_WORKBENCH_PASS changed matching mode retires stale preview");
            if !click_replace_control("workspace-replace-modes", "preserve", window, cx)? { return Ok(false); }
        }
        14 => {
            if !click_replace_control("workspace-replace-actions", "preview", window, cx)? { return Ok(false); }
        }
        15 => {
            let Some(plan) = view.smoke_replace_preview() else { return Ok(false); };
            require(plan.match_options().preserve_case, "preserve-case preview not restored")?;
            if !click_replace_control("workspace-replace-actions", "all", window, cx)? { return Ok(false); }
        }
        16 => {
            if !window.has_active_dialog(cx) { return Ok(false); }
            key("escape", window, cx);
        }
        17 => {
            require(!window.has_active_dialog(cx), "cancel did not dismiss replace confirmation")?;
            require(std::fs::read_to_string(sub.join("replace-check.rs")).map_err(|e| e.to_string())?
                == "alera_12 ALERA_34 alera_5x\r\n", "cancel changed source")?;
            println!("SEARCH_WORKBENCH_PASS real confirmation cancel preserves source");
            if !click_replace_control("workspace-replace-actions", "all", window, cx)? { return Ok(false); }
        }
        18 => {
            if !window.has_active_dialog(cx) { return Ok(false); }
            if !click_replace_control("question", "confirm", window, cx)? { return Ok(false); }
        }
        19 => {
            let actual = std::fs::read_to_string(sub.join("replace-check.rs")).map_err(|e| e.to_string())?;
            if actual == "alera_12 ALERA_34 alera_5x\r\n" || view.workspace_replace_applying() { return Ok(false); }
            require(actual == "replaced12 REPLACED34 alera_5x\r\n", "confirmed advanced replacement wrote wrong source")?;
            require(std::fs::read_to_string(sub.join("replace-skip.rs")).map_err(|e|e.to_string())?
                == "alera_12 ALERA_34 alera_5x\r\n", "excluded file was written")?;
            require(!window.has_active_dialog(cx), "confirmed replace dialog did not close")?;
            fixture.verify_untouched()?;
            println!("SEARCH_WORKBENCH_PASS confirmed scoped regex replacement and exact excluded-file protection");
        }
        _ => return Err("unexpected search workbench step".into()),
    }
    Ok(true)
}
