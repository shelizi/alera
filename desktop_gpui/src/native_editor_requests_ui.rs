//! Workbench side of the editor file bar, and the one place that asks before
//! a tab with unsaved text closes.
use super::*;
use crate::editor_ui::{EditorFileAction, EditorFileRequest};
use alera_gpui_desktop::git_inspect::GitChangeArea;
use alera_gpui_desktop::git_working_diff_tabs::WorkingDiffTarget;

impl Workbench {
    /// Editors among `ids` whose text exists only in memory, with their titles.
    fn unsaved_editor_tabs(&self, ids: &[WorkbenchTabIdentity], cx: &App) -> Vec<(WorkbenchTabIdentity, String)> {
        ids.iter()
            .filter_map(|id| {
                let WorkbenchTabIdentity::Editor { instance, .. } = id else { return None };
                let (_, editor) = self.editor_for_instance(*instance, cx)?;
                let (_, label) = editor.read(cx).tab_instances().into_iter()
                    .find(|(candidate, _)| candidate == instance)?;
                label.dirty.then(|| (id.clone(), label.title))
            })
            .collect()
    }

    /// Close exactly these tabs. Unsaved editors are named first, then busy
    /// terminals get their own review.
    pub(super) fn request_close_tabs(&mut self, ids: Vec<WorkbenchTabIdentity>, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if ids.is_empty() || self.host_tab_close_review_pending || window.has_active_dialog(cx) {
            return;
        }
        for id in &ids {
            self.shown_places.wish_close(id);
        }
        let unsaved = self.unsaved_editor_tabs(&ids, cx);
        if unsaved.is_empty() {
            self.review_and_close_tabs(ids, Vec::new(), window, cx);
            return;
        }
        let locale = self.settings_menu_locale;
        let (title, message) = match unsaved.as_slice() {
            [(_, name)] => (
                tr(locale, "Close Unsaved Editor?"),
                tr(locale, "{title} has unsaved changes.").replace("{title}", name),
            ),
            many => (
                tr(locale, "Close Unsaved Editors?"),
                tr(locale, "{count} editor tabs have unsaved changes.").replace("{count}", &many.len().to_string()),
            ),
        };
        let confirmed = unsaved.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        let generation = self.workspace_generation;
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, ids, confirmed) = (owner.clone(), ids.clone(), confirmed.clone());
            dialog
                .title(title.clone())
                .width(px(420.))
                .description(div().text_sm().child(message.clone()))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Close"),
                    true,
                    std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                    let (owner, ids, confirmed) = (owner.clone(), ids.clone(), confirmed.clone());
                    let handle = window.window_handle();
                    // This dialog closes before the terminal review may open its own.
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.workspace_generation == generation {
                                    view.review_and_close_tabs(ids, confirmed, window, cx);
                                }
                            });
                        });
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
        cx.notify();
    }

    /// Work asked for by an editor's own file bar or menu.
    pub(super) fn run_editor_file_request(&mut self, request: EditorFileRequest, window: &mut Window, cx: &mut Context<Self>) {
        let id = WorkbenchTabIdentity::Editor { editor_epoch: self.editor_epoch, instance: request.instance };
        if !self.mixed_tab_is_current(&id, cx) {
            return;
        }
        match request.action {
            EditorFileAction::Close => self.request_close_mixed_tab(&id, window, cx),
            EditorFileAction::CompareLatestRevision => {
                self.run_mixed_tab_file_action(&id, MixedContextAction::CompareLatestRevision, window, cx)
            }
            EditorFileAction::CompareWithBranch => {
                self.run_mixed_tab_file_action(&id, MixedContextAction::CompareWithBranch, window, cx)
            }
            EditorFileAction::ViewDiff | EditorFileAction::OpenPreview => {
                let Some(relative) = self.mixed_editor_file(&id, cx)
                    .and_then(|path| path.strip_prefix(self.model.root()).ok().map(Path::to_path_buf))
                else {
                    return;
                };
                if request.action == EditorFileAction::OpenPreview {
                    let file = self.model.root().join(&relative);
                    if self.open_web_preview_file(&file, self.mixed_panes.focused_pane(), cx) {
                        return;
                    }
                    self.open_markdown_preview(relative, None, false, window, cx);
                } else {
                    self.view_editor_diff(&relative, cx);
                }
            }
        }
    }

    fn view_editor_diff(&mut self, relative: &Path, cx: &mut Context<Self>) {
        let (root, relative) = self.git_file_owner(relative);
        let areas = if root == self.git_root() {
            self.git_snapshot.iter()
                .flat_map(|snapshot| snapshot.visible_rows(""))
                .filter(|row| row.relative == relative)
                .map(|row| row.area)
                .collect::<Vec<GitChangeArea>>()
        } else {
            Vec::new()
        };
        let area = match areas.as_slice() {
            [] => {
                self.model.set_info_status(tr(self.settings_menu_locale, "No Git diff for this file"));
                cx.notify();
                return;
            }
            [area] => Some(*area),
            _ => None,
        };
        self.open_working_diff(WorkingDiffTarget::File { relative, area }, false, false, cx);
    }
}
