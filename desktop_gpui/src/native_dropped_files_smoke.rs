//! Files dropped from the computer on the real Workbench, delivered as the
//! platform delivers them.
use super::*;
use gpui::{point, px, ExternalPaths, FileDropEvent, PlatformInput};

pub(crate) const STEPS: usize = 9;

fn require(ok: bool, message: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| message.to_owned())
}

fn enter(paths: &[PathBuf], at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let paths = ExternalPaths(paths.iter().cloned().collect());
    window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position: at, paths }), cx);
    window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Pending { position: at }), cx);
}

fn release(at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Submit { position: at }), cx);
}

fn outside_folder(root: &Path) -> Result<PathBuf, String> {
    let folder = dunce::canonicalize(root).ok().and_then(|root| Some(root.parent()?.join("dropped-files")))
        .ok_or("no folder")?;
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    Ok(folder)
}

pub(crate) fn advance(
    step: usize, root: &Path, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    let text = |error: std::io::Error| error.to_string();
    let folder = outside_folder(root)?;
    let (todo, notes) = (folder.join("todo.txt"), folder.join("notes.md"));
    let project = dunce::canonicalize(root).map_err(text)?;
    let inside = project.join("dropped-smoke/one.rs");
    let size = window.viewport_size();
    let content = point(size.width * 0.5, size.height * 0.5);
    let open = |cx: &App| {
        entity.read(cx).all_editor_owners()
            .flat_map(|owner| owner.read(cx).file_backed_tab_instances())
            .map(|(_, path)| path).collect::<Vec<_>>()
    };
    let active = |cx: &App| {
        let view = entity.read(cx);
        view.focused_editor().and_then(|editor| editor.read(cx).document().path().map(Path::to_path_buf))
    };
    match step {
        0 => {
            std::fs::create_dir_all(project.join(".git/info")).map_err(text)?;
            std::fs::write(project.join(".git/info/exclude"), "dropped-smoke/\n").map_err(text)?;
            std::fs::create_dir_all(inside.parent().unwrap()).map_err(text)?;
            std::fs::write(&inside, "fn one() {}\n").map_err(text)?;
            std::fs::write(&todo, "buy milk\n").map_err(text)?;
            std::fs::write(&notes, "# Outside\n").map_err(text)?;
            // The chat tab marks the row of tabs; it is drawn with a Host set.
            entity.update(cx, |view, _| {
                let missing = project.join("dropped-smoke/no-such-cli.exe");
                view.runtime_bridge = Some(RuntimeCliBridge::new(missing, project.join("dropped-smoke/runtime")));
            });
        }
        1 => {
            // Several files on the tabs, one of them from the project.
            let Ok(row) = native_chat_cover_smoke::chat_tab_at() else { return Ok(false) };
            let at = point(size.width * 0.6, row.y);
            enter(&[inside.clone(), todo.clone()], at, window, cx);
            release(at, window, cx);
        }
        2 => {
            if open(cx).len() < 2 { return Ok(false); }
            require(open(cx).contains(&inside) && open(cx).contains(&todo), "a dropped file is not open")?;
            require(active(cx).as_ref() == Some(&todo), "the last file is not in front")?;
            enter(&[notes.clone(), todo.clone(), folder.clone(), folder.join("gone.txt")], content, window, cx);
        }
        3 => {
            native_management_agent_ui::capture_window(window, "dropped-files-hint");
            release(content, window, cx);
        }
        4 => {
            if open(cx).len() < 3 { return Ok(false); }
            require(open(cx).len() == 3, "an open file was opened twice")?;
            let status = entity.read(cx).model.status().to_owned();
            require(status.contains("gone.txt") && status.lines().count() == 2, &format!("no summary: {status}"))?;
            entity.update(cx, |view, cx| {
                let owner = view.focused_editor().ok_or("no editor")?;
                let instance = owner.read(cx).active_tab_instance().ok_or("no tab")?;
                let id = WorkbenchTabIdentity::Editor { editor_epoch: view.editor_epoch, instance };
                require(view.outside_editor_file(&id, cx).as_ref() == Some(&todo), "the file is not marked as outside")?;
                require(view.is_private_editor(instance, cx), "agents may read the file")?;
                require(view.mixed_editor_file(&id, cx).is_none(), "the project's file actions accept it")?;
                let keys = view.editor_layout_keys(cx);
                let key = outside_layout_key(&todo).ok_or("no key")?;
                require(keys.iter().any(|(_, saved)| *saved == key), "the tab is not saved in the layout")?;
                owner.update(cx, |editor, cx| editor.smoke_type("eggs\n", cx));
                require(owner.update(cx, |editor, cx| editor.save(cx)), "saving was refused")
            })?;
            require(std::fs::read_to_string(&todo).map_err(text)? == "eggs\nbuy milk\n", "the original was not written")?;
            // Another program changes the file.
            std::fs::write(&todo, "buy bread and tea\n").map_err(text)?;
        }
        5 => {
            entity.update(cx, |view, cx| view.refresh_open_files(cx));
            let shown = entity.read(cx).focused_editor().map(|editor| editor.read(cx).document().content().to_owned());
            if shown.as_deref() != Some("buy bread and tea\n") { return Ok(false); }
        }
        6 => {
            native_management_agent_ui::capture_window(window, "dropped-files-tabs");
            // As after a restart: the layout opens the outside files again.
            entity.update(cx, |view, cx| {
                let keys = view.editor_layout_keys(cx).into_iter().map(|(_, key)| key).collect::<Vec<_>>();
                view.editor = None;
                let saved = serde_json::json!({
                    "version": WORKBENCH_LAYOUT_VERSION, "split_enabled": false, "axis": "horizontal",
                    "focused_pane": "primary", "primary_editors": keys, "secondary_editors": [],
                    "primary_active_editor": null, "secondary_active_editor": null,
                });
                view.mixed_layout_restore = SavedWorkbenchLayoutV1::from_json(&saved.to_string()).ok();
                view.restore_file_tabs_from_pane_layout(cx);
                view.mixed_layout_restore = None;
                view.sync_mixed_tabs(cx);
                cx.notify();
            });
            require(open(cx).len() == 3 && open(cx).contains(&notes), "outside files are not restored")?;
        }
        7 => {
            entity.update(cx, |view, cx| {
                let owner = view.focused_editor().ok_or("no editor")?;
                let scratch = view.model.root().to_path_buf();
                let folder = todo.parent().ok_or("no folder")?.to_path_buf();
                owner.update(cx, |editor, cx| editor.open_from_folder(&folder, &todo, cx)).map_err(text)?;
                require(owner.read(cx).project_folder() == scratch, "new files would leave the project")
            })?;
        }
        _ => println!("DROPPED_FILES_PASS"),
    }
    cx.refresh_windows();
    Ok(true)
}
