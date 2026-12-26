//! Real Quick Open dialog in the isolated Workbench fixture. Full paths go to
//! a recorder, never to a program.
use super::*;
use std::sync::Mutex;

pub(crate) const STEPS: usize = 8;
static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

fn open_with_query(entity: &Entity<Workbench>, query: &str, window: &mut Window, cx: &mut App) -> Result<(), String> {
    entity.update(cx, |view, cx| view.toggle_file_search(window, cx));
    let input = entity.read(cx).quick_open.clone().ok_or("Quick Open absent")?;
    require(input.update(cx, |input, cx| input.set_query(query, cx)), "query refused")
}

fn press_enter(window: &mut Window, cx: &mut App) {
    window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
}

pub(crate) fn advance(
    step: usize, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let ignored = root.join("smoke-ignored/smoke-ignored-note.rs");
    let outside = root.join(".git/quick open & 100% (報告).txt");
    let settings = root.join(".git/quick-open-smoke");
    let focused = |cx: &App, window: &Window| entity.read(cx).quick_open.as_ref()
        .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window));
    let opened = || OPENED.lock().unwrap().clone();
    match step {
        0 => {
            require(view.native_settings_store.is_none(), "fixture not isolated")?;
            std::fs::create_dir_all(ignored.parent().unwrap()).map_err(|error| error.to_string())?;
            std::fs::create_dir_all(&settings).map_err(|error| error.to_string())?;
            std::fs::create_dir_all(root.join(".git/info")).map_err(|error| error.to_string())?;
            std::fs::write(root.join(".git/info/exclude"), "smoke-ignored/\n").map_err(|error| error.to_string())?;
            std::fs::write(&ignored, "fn ignored() {}\n").map_err(|error| error.to_string())?;
            std::fs::write(&outside, "x").map_err(|error| error.to_string())?;
            entity.update(cx, |view, _| {
                view.native_settings_store = Some(NativeSettingsStore::new(&settings));
                view.quick_open_path.opener = Arc::new(|path: &Path| {
                    OPENED.lock().unwrap().push(path.to_path_buf());
                    Ok(())
                });
            });
            open_with_query(entity, "smoke-ignored-note", window, cx)?;
        }
        1 => {
            if view.quick_open_index_loading() || view.quick_open_active_index().is_none()
                || view.quick_open_selection_query != "smoke-ignored-note" { return Ok(false); }
            require(view.quick_open_matches("smoke-ignored-note").is_empty(), "ignored file listed by default")?;
            entity.update(cx, |view, cx| {
                view.set_quick_open_include_ignored(true, window, cx);
                require(view.quick_open_active_index().is_none(), "the other mode's index was kept")
            })?;
        }
        2 => {
            if view.quick_open_index_loading() || view.sidebar_save_busy || !focused(cx, window) { return Ok(false); }
            require(view.quick_open_matches("smoke-ignored-note") == [ignored.clone()], "ignored file missing")?;
            let saved = view.native_settings_store.as_ref().unwrap().read().map_err(|error| error.to_string())?;
            require(saved.sidebar_layout.quick_open_include_ignored, "choice was not saved")?;
            press_enter(window, cx);
        }
        3 => {
            let Some(editor) = view.focused_editor() else { return Ok(false) };
            require(view.quick_open.is_none() && editor.read(cx).document().path() == Some(ignored.as_path()),
                "ignored file did not open")?;
            println!("QUICK_OPEN_PASS ignored files are found, remembered and opened");
            open_with_query(entity, &format!("\"{}\"", outside.display()), window, cx)?;
        }
        4 => {
            if view.quick_open_path.state().is_none() || !focused(cx, window) { return Ok(false); }
            press_enter(window, cx);
        }
        5 => {
            if opened().is_empty() { return Ok(false); }
            require(opened() == [outside.clone()] && view.quick_open.is_none(), "pasted file did not open once")?;
            println!("QUICK_OPEN_PASS Enter right after a pasted file path opens that file");
            open_with_query(entity, &root.join("missing-path").display().to_string(), window, cx)?;
        }
        6 => {
            if view.quick_open_path.state() != Some(QuickOpenPathState::Missing) || !focused(cx, window) { return Ok(false); }
            press_enter(window, cx);
            let view = entity.read(cx);
            require(view.quick_open.is_some() && opened().len() == 1, "a missing path did something")?;
            let input = view.quick_open.clone().unwrap();
            input.update(cx, |input, cx| input.set_query(&root.display().to_string(), cx));
        }
        7 => {
            if opened().len() == 1 {
                if entity.read(cx).quick_open_path.state() == Some(QuickOpenPathState::Found(QuickOpenPathKind::Folder))
                    && focused(cx, window) { press_enter(window, cx); }
                return Ok(false);
            }
            require(opened()[1..] == [root.clone()] && entity.read(cx).quick_open.is_none(), "folder did not open once")?;
            println!("QUICK_OPEN_PASS missing path is harmless and a folder opens");
        }
        _ => return Err("unexpected step".into()),
    }
    Ok(true)
}
