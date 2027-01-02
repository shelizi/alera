//! Classic editor Tab file actions target the clicked live tab, not Explorer selection.
use super::*;

impl MixedContextAction {
    pub(super) fn is_file_action(self) -> bool {
        matches!(
            self,
            Self::ReloadDocument
                | Self::OpenDefaultApplication
                | Self::RevealFile
                | Self::ViewFileHistory
                | Self::CompareLatestRevision
                | Self::CompareWithBranch
        )
    }
}

impl Workbench {
    pub(super) fn mixed_tab_menu_target_is_current(
        &self,
        id: &WorkbenchTabIdentity,
        pane: PaneSlot,
        generation: u64,
        cx: &App,
    ) -> bool {
        self.workspace_generation == generation
            && self.mixed_tab_is_current(id, cx)
            && self.mixed_tabs.contains(id)
            && self.mixed_panes.tabs_in(pane).contains(id)
    }

    /// Resolve only a current file-backed Editor in this workspace. Scratch
    /// tabs and immutable Git snapshots must not act on an unrelated disk file.
    pub(super) fn mixed_editor_file(&self, id: &WorkbenchTabIdentity, cx: &App) -> Option<PathBuf> {
        let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = id
        else {
            return None;
        };
        if *editor_epoch != self.editor_epoch {
            return None;
        }
        let (_, editor) = self.editor_for_instance(*instance, cx)?;
        let path = editor.read(cx).file_path_for_instance(*instance)?;
        let relative = path.strip_prefix(self.model.root()).ok()?;
        if relative.as_os_str().is_empty()
            || !relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        Some(path.to_path_buf())
    }

    pub(super) fn run_mixed_tab_file_action(
        &mut self,
        id: &WorkbenchTabIdentity,
        action: MixedContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outside = matches!(action, MixedContextAction::OpenDefaultApplication | MixedContextAction::RevealFile)
            .then(|| self.outside_editor_file(id, cx))
            .flatten();
        let Some(path) = outside.or_else(|| self.mixed_editor_file(id, cx)) else {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Tab changed; action cancelled",
            ));
            cx.notify();
            return;
        };
        let root = alera_gpui_desktop::dropped_files::document_root(self.model.root(), &path);
        let relative = path
            .strip_prefix(&root)
            .expect("validated workspace path")
            .to_path_buf();
        match action {
            MixedContextAction::ReloadDocument => {
                self.request_reload_mixed_editor(id, path, window, cx)
            }
            MixedContextAction::ViewFileHistory => {
                self.right_sidebar_view = RightSidebarView::Git;
                self.right_sidebar_visible = true;
                self.save_sidebar_layout(cx);
                self.open_git_change_file_history(&relative, cx);
            }
            MixedContextAction::CompareLatestRevision => {
                self.open_git_file_revision_comparison(relative, None, window, cx)
            }
            MixedContextAction::CompareWithBranch => {
                self.open_git_file_branch_picker(relative, window, cx)
            }
            MixedContextAction::OpenDefaultApplication | MixedContextAction::RevealFile => {
                let generation = self.workspace_generation;
                cx.spawn(async move |view, cx| {
                    let result = cx.background_spawn(async move {
                        if action == MixedContextAction::OpenDefaultApplication {
                            alera_gpui_desktop::git_external_open::launch_default_application_file(&root, &relative)
                        } else {
                            ExplorerFiles::new(&root)
                                .and_then(|files| files.reveal_in_file_manager(&path))
                                .map_err(|error| error.to_string())
                        }
                    }).await;
                    let _ = view.update(cx, |view, cx| {
                        if view.workspace_generation != generation { return; }
                        match result {
                            Ok(()) if action == MixedContextAction::OpenDefaultApplication => view.model.set_status("Opened file with system default application"),
                            Ok(()) => view.model.set_quiet_status(tr(view.settings_menu_locale, "Opened system file manager")),
                            Err(error) => view.model.set_status(format!("File action refused: {error}")),
                        }
                        cx.notify();
                    });
                }).detach();
            }
            _ => {}
        }
    }

    pub(super) fn legacy_preview_git_relative(
        &self,
        generation: u64,
        ticket: u64,
    ) -> Result<PathBuf, String> {
        let tab = self
            .model
            .preview_tab_for_ticket(ticket)
            .filter(|_| self.workspace_generation == generation)
            .ok_or_else(|| tr(self.settings_menu_locale, "Tab changed; action cancelled"))?;
        let relative = ExplorerFiles::new(self.model.root())
            .map_err(|error| error.to_string())?
            .preview_git_action_relative(&tab.path)?;
        git_history_file_filter(&relative)?;
        Ok(relative)
    }

    pub(super) fn run_legacy_preview_git_action(
        &mut self,
        generation: u64,
        ticket: u64,
        action: MixedContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation
            || self.model.preview_tab_for_ticket(ticket).is_none()
        {
            self.legacy_preview_action_cancelled(cx);
            return;
        }
        let relative = match self.legacy_preview_git_relative(generation, ticket) {
            Ok(relative) => relative,
            Err(error) => {
                self.model.set_error_status(
                    tr(self.settings_menu_locale, "File action refused: {error}").replace("{error}", &error),
                );
                cx.notify();
                return;
            }
        };
        match action {
            MixedContextAction::ViewFileHistory => {
                self.right_sidebar_view = RightSidebarView::Git;
                self.right_sidebar_visible = true;
                self.save_sidebar_layout(cx);
                self.open_git_change_file_history(&relative, cx);
            }
            MixedContextAction::CompareLatestRevision => {
                self.open_git_file_revision_comparison(relative, None, window, cx)
            }
            MixedContextAction::CompareWithBranch => {
                self.open_git_file_branch_picker_for_target(relative, Some(ticket), window, cx)
            }
            _ => {}
        }
    }

    pub(super) fn legacy_preview_action_cancelled(&mut self, cx: &mut Context<Self>) {
        self.model.set_info_status(tr(
            self.settings_menu_locale,
            "Tab changed; action cancelled",
        ));
        cx.notify();
    }

    pub(super) fn run_legacy_preview_file_action(
        &mut self,
        generation: u64,
        ticket: u64,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self
            .model
            .preview_tab_for_ticket(ticket)
            .filter(|_| self.workspace_generation == generation)
            .map(|tab| tab.path.clone())
        else {
            self.legacy_preview_action_cancelled(cx);
            return;
        };
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let files = ExplorerFiles::new(&root).map_err(|error| error.to_string())?;
                let target = files.preview_file_action_target(&path).map_err(|error| error.to_string())?;
                if open {
                    let relative = target.strip_prefix(&root).map_err(|error| error.to_string())?;
                    alera_gpui_desktop::git_external_open::launch_default_application_file(&root, relative)
                } else {
                    files.reveal_in_file_manager(&target).map_err(|error| error.to_string())
                }
            }).await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.model.preview_tab_for_ticket(ticket).is_none()
                {
                    return;
                }
                let locale = view.settings_menu_locale;
                match result {
                    Ok(()) if open => view.model.set_quiet_status(tr(locale, "Opened file with system default application")),
                    Ok(()) => view.model.set_quiet_status(tr(locale, "Opened system file manager")),
                    Err(error) => view.model.set_error_status(tr(locale, "File action refused: {error}").replace("{error}", &error)),
                }
                cx.notify();
            });
        }).detach();
    }

    fn request_reload_mixed_editor(
        &mut self,
        id: &WorkbenchTabIdentity,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let WorkbenchTabIdentity::Editor { instance, .. } = id else {
            return;
        };
        let Some((_, editor)) = self.editor_for_instance(*instance, cx) else {
            return;
        };
        if !editor.read(cx).can_receive_tab(cx) {
            self.model.set_status("Finish editor composition before reloading");
            cx.notify();
            return;
        }
        let dirty = editor
            .read(cx)
            .dirty_content_for_instance(*instance)
            .map(str::to_owned);
        if let Some(content) = dirty {
            let target = id.clone();
            let generation = self.workspace_generation;
            let owner = cx.entity().downgrade();
            let locale = self.settings_menu_locale;
            window.open_alert_dialog(cx, move |dialog, _, _| {
                let owner = owner.clone();
                let target = target.clone();
                let path = path.clone();
                let content = content.clone();
                dialog
                    .title(tr(locale, "Reload Document?"))
                    .width(px(440.))
                    .footer(crate::native_delete_question::question_footer(
                        locale,
                        tr(locale, "Reload Document"),
                        true,
                        std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.workspace_generation == generation {
                                    view.finish_reload_mixed_editor(
                                        &target,
                                        &path,
                                        Some(&content),
                                        cx,
                                    );
                                }
                            });
                        }),
                    ))
                    .on_ok(|_, _, _| false)
                    .description(div().child(tr(
                        locale,
                        "Unsaved changes will be discarded before reloading from disk.",
                    )))
            });
        } else {
            self.finish_reload_mixed_editor(id, &path, None, cx);
        }
    }

    fn finish_reload_mixed_editor(
        &mut self,
        id: &WorkbenchTabIdentity,
        path: &Path,
        confirmed_content: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let WorkbenchTabIdentity::Editor { instance, .. } = id else {
            return;
        };
        if self.mixed_editor_file(id, cx).as_deref() != Some(path) {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Tab changed; action cancelled",
            ));
            cx.notify();
            return;
        }
        let Some((_, editor)) = self.editor_for_instance(*instance, cx) else {
            return;
        };
        let result = editor.update(cx, |editor, cx| {
            editor.reload_file_instance(*instance, path, confirmed_content, None, cx)
        });
        match result {
            Ok(()) => self.model.set_success_status(tr(self.settings_menu_locale, "Document reloaded from disk")),
            Err(error) => self.model.set_status(format!("Reload refused: {error}")),
        }
        self.sync_mixed_tabs(cx);
        cx.notify();
    }
}
