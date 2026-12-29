//! What the main window does for its editors: language support for their menu
//! and following outside changes of open files.
use super::*;
use alera_gpui_desktop::native_language_providers::language_for_path;
use std::rc::Rc;

/// One background comparison at a time; changes during it start one more.
#[derive(Default)]
pub(super) struct OpenFileRefresh {
    pub(super) pending: bool,
    loading: bool,
    outside_checked: Option<Instant>,
}

/// The project watcher does not see files outside the project.
const OUTSIDE_FILE_CHECK: Duration = Duration::from_secs(2);

impl Workbench {
    pub(super) fn language_navigation_check(&self, cx: &mut Context<Self>) -> Rc<dyn Fn(&Path, &App) -> bool> {
        let owner = cx.entity().downgrade();
        Rc::new(move |path, cx| {
            owner.upgrade().zip(language_for_path(path)).is_some_and(|(owner, language)| {
                owner.read(cx).native_settings.language_servers.contains_key(language.settings_id)
            })
        })
    }

    /// Show the newest text of open files that have no unsaved edits, as
    /// Classic does when an agent or another program rewrites them.
    pub(super) fn refresh_open_files(&mut self, cx: &mut Context<Self>) {
        let outside_due = self.open_file_refresh.outside_checked.is_none_or(|at| at.elapsed() >= OUTSIDE_FILE_CHECK);
        if !(self.open_file_refresh.pending || outside_due) || self.open_file_refresh.loading {
            return;
        }
        let project_changed = std::mem::take(&mut self.open_file_refresh.pending);
        self.open_file_refresh.outside_checked = Some(Instant::now());
        let files = self.all_editor_owners()
            .flat_map(|owner| {
                let id = owner.entity_id();
                owner.read(cx).clean_file_tabs().into_iter()
                    .filter(|(_, path, _)| project_changed || !path.starts_with(self.model.root()))
                    .map(move |file| (id, file))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let previews = if project_changed { self.model.text_previews() } else { Vec::new() };
        if files.is_empty() && previews.is_empty() {
            return;
        }
        self.open_file_refresh.loading = true;
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let (files, previews) = cx.background_spawn(async move {
                let files = files.into_iter().filter_map(|(owner, (instance, path, encoding))| {
                    let text = alera_gpui_desktop::editor::read_editor_text(&path, encoding).ok()?;
                    Some((owner, instance, text))
                }).collect::<Vec<_>>();
                let previews = previews.into_iter().filter_map(|(ticket, path)| {
                    let text = alera_gpui_desktop::model::read_preview(&path).ok()?;
                    Some((ticket, path, text))
                }).collect::<Vec<_>>();
                (files, previews)
            }).await;
            view.update(cx, |view, cx| {
                view.open_file_refresh.loading = false;
                if view.workspace_generation != generation {
                    return;
                }
                for (id, instance, text) in files {
                    let Some(owner) = view.all_editor_owners().find(|owner| owner.entity_id() == id) else { continue };
                    // A save may have finished since the read, so the tab reads
                    // the file again itself instead of taking this text.
                    if !owner.read(cx).shows_text(instance, &text) {
                        owner.update(cx, |editor, cx| editor.refresh_clean_tab(instance, cx));
                    }
                }
                let mut changed = false;
                for (ticket, path, text) in previews {
                    changed |= view.model.update_preview_text(ticket, &path, text);
                }
                if changed {
                    cx.notify();
                }
            }).ok();
        }).detach();
    }
}
