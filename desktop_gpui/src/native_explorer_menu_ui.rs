//! Classic's Explorer context menus for files, folders and empty space.

use super::*;
use crate::native_external_editor_ui::SelectedExternalEditorTarget;
use crate::native_ui_icons::menu_icon;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

fn file_manager_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Reveal in File Explorer"
    } else {
        "Reveal in File Manager"
    }
}

/// `None` is a separator. Folders have no document actions.
fn entry_actions(is_file: bool) -> Vec<Option<ExplorerMenuAction>> {
    use ExplorerMenuAction as Menu;
    let mut actions = vec![
        Some(Menu::File(ExplorerAction::NewFile)),
        Some(Menu::File(ExplorerAction::NewFolder)),
        Some(Menu::Clipboard(ExplorerClipboardMode::Copy)),
        Some(Menu::Clipboard(ExplorerClipboardMode::Cut)),
        Some(Menu::Paste),
        Some(Menu::CopyAbsolutePath),
        Some(Menu::CopyRelativePath),
        Some(Menu::File(ExplorerAction::Duplicate)),
        Some(Menu::RevealInFileManager),
    ];
    if is_file {
        actions.extend([
            Some(Menu::OpenDefaultApplication),
            Some(Menu::OpenInAlera),
            Some(Menu::OpenInOtherPane),
            None,
            Some(Menu::ViewCurrentGitDiff),
            Some(Menu::GitHistory),
            Some(Menu::CompareLatestRevision),
            Some(Menu::CompareWithBranch),
        ]);
    }
    actions.extend([None, Some(Menu::File(ExplorerAction::Rename)), None]);
    if !is_file {
        actions.push(Some(Menu::CollapseFolder));
    }
    actions.extend([Some(Menu::Refresh), None, Some(Menu::File(ExplorerAction::Delete))]);
    actions
}

fn action_icon(action: ExplorerMenuAction) -> UiIcon {
    use ExplorerMenuAction as Menu;
    match action {
        Menu::File(ExplorerAction::NewFile) => UiIcon::NewFile,
        Menu::File(ExplorerAction::NewFolder) => UiIcon::NewFolder,
        Menu::File(ExplorerAction::Rename) | Menu::OpenInAlera => UiIcon::Edit,
        Menu::File(ExplorerAction::Delete) => UiIcon::Delete,
        Menu::File(ExplorerAction::Duplicate)
        | Menu::Clipboard(ExplorerClipboardMode::Copy)
        | Menu::CopyAbsolutePath
        | Menu::CopyRelativePath => UiIcon::Copy,
        Menu::Clipboard(ExplorerClipboardMode::Cut) => UiIcon::Cut,
        Menu::Paste => UiIcon::Paste,
        Menu::OpenInOtherPane => UiIcon::PanelRight,
        Menu::OpenDefaultApplication | Menu::RevealInFileManager => UiIcon::External,
        Menu::ViewCurrentGitDiff | Menu::CompareLatestRevision => UiIcon::GitCompare,
        Menu::GitHistory => UiIcon::Graph,
        Menu::CompareWithBranch => UiIcon::Branch,
        Menu::CollapseFolder => UiIcon::ChevronRight,
        Menu::Refresh => UiIcon::Refresh,
    }
}

fn leaves_quick_open(action: ExplorerMenuAction) -> bool {
    use ExplorerMenuAction as Menu;
    !matches!(
        action,
        Menu::Clipboard(_) | Menu::Paste | Menu::CopyAbsolutePath | Menu::CopyRelativePath
            | Menu::RevealInFileManager | Menu::OpenDefaultApplication | Menu::Refresh
            | Menu::File(ExplorerAction::Duplicate)
    )
}

fn action_label(action: ExplorerMenuAction) -> &'static str {
    match action {
        ExplorerMenuAction::RevealInFileManager => file_manager_label(),
        other => other.label(),
    }
}

impl Workbench {
    pub(super) fn kit_explorer_context_menu(
        owner: gpui::WeakEntity<Self>,
        path: Option<PathBuf>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        Self::kit_file_context_menu(owner, path, None)
    }

    /// A Quick Open result offers the same file actions as its Explorer row.
    pub(super) fn kit_quick_open_context_menu(
        owner: gpui::WeakEntity<Self>,
        path: PathBuf,
        external: Option<SelectedExternalEditorTarget>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        Self::kit_file_context_menu(owner, Some(path), external)
    }

    fn kit_file_context_menu(
        owner: gpui::WeakEntity<Self>,
        path: Option<PathBuf>,
        quick_open_external: Option<SelectedExternalEditorTarget>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |mut menu, window, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let Some(entity) = owner.upgrade() else { return menu };
            let view = entity.read(cx);
            let locale = view.settings_menu_locale;
            let generation = view.workspace_generation;
            let root = view.model.root().to_path_buf();
            let is_file = path.as_ref().is_some_and(|path| path.is_file());
            let is_folder = path.as_ref().is_some_and(|path| path.is_dir());
            let is_source_root = is_folder
                && path.as_deref().is_some_and(|path| view.is_source_control_root(path));
            let item = |action: ExplorerMenuAction| {
                let owner = owner.clone();
                let path = path.clone();
                PopupMenuItem::new(tr(locale, action_label(action))).icon(menu_icon(action_icon(action)))
                    .on_click(move |_, window, cx| {
                        let owner = owner.clone();
                        let path = path.clone();
                        // Dialogs must open after the menu has given focus back.
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.workspace_generation == generation {
                                    view.run_kit_explorer_menu_action(path, action, window, cx);
                                }
                            });
                        });
                    })
            };
            let Some(target) = path.clone() else {
                return menu
                    .item(item(ExplorerMenuAction::File(ExplorerAction::NewFile)))
                    .item(item(ExplorerMenuAction::File(ExplorerAction::NewFolder)))
                    .item(item(ExplorerMenuAction::Paste));
            };
            let external = quick_open_external.clone().or_else(|| {
                let relative = target.strip_prefix(&root).ok()?.to_path_buf();
                Some(if is_file { SelectedExternalEditorTarget::File(relative) } else { SelectedExternalEditorTarget::Directory(relative) })
            });
            for action in entry_actions(is_file) {
                let Some(action) = action else {
                    menu = menu.separator();
                    continue;
                };
                menu = menu.item(item(action));
                let anchor = if is_file { ExplorerMenuAction::OpenDefaultApplication } else { ExplorerMenuAction::RevealInFileManager };
                if action == anchor {
                    if let Some(external) = external.clone() {
                        menu = Self::append_selected_external_editor_items(
                            menu, &owner, external, generation, locale, window, cx,
                        );
                    }
                }
                if is_folder && action == ExplorerMenuAction::File(ExplorerAction::Rename) {
                    let (owner, folder) = (owner.clone(), target.clone());
                    let (label, icon) = if is_source_root {
                        ("Clear Source Control Root", UiIcon::Close)
                    } else {
                        ("Use As Source Control Root", UiIcon::Branch)
                    };
                    menu = menu.separator().item(
                        PopupMenuItem::new(tr(locale, label)).icon(menu_icon(icon)).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.workspace_generation != generation {
                                    return;
                                }
                                match (is_source_root, view.is_source_control_root(&folder)) {
                                    (true, true) => view.select_git_repository(None, true, cx),
                                    (true, false) => {}
                                    (false, _) => view.choose_git_repository_folder(&folder, cx),
                                }
                            });
                        }),
                    );
                }
            }
            menu
        }
    }

    fn run_kit_explorer_menu_action(
        &mut self, path: Option<PathBuf>, action: ExplorerMenuAction, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.settings_section.is_some() {
            return;
        }
        if let Some(path) = &path {
            if !path.starts_with(self.model.root()) || !path.exists() {
                self.model.set_info_status(tr(
                    self.settings_menu_locale, "Explorer item changed; refresh the folder",
                ));
                cx.notify();
                return;
            }
            self.explorer_multi_selection.context_target(path);
        } else {
            self.explorer_multi_selection.clear();
        }
        // Quick Open stays for actions that leave the main window as it is.
        if self.quick_open.is_some() && leaves_quick_open(action) {
            self.close_quick_open_dialog(window, cx);
        }
        self.explorer_selection = path.clone();
        self.explorer_context_menu = Some(ExplorerContextMenu { path });
        self.run_explorer_menu_action(action, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_open_closes_before_actions_that_show_something_else() {
        assert!(leaves_quick_open(ExplorerMenuAction::OpenInAlera));
        assert!(leaves_quick_open(ExplorerMenuAction::CompareWithBranch));
        assert!(leaves_quick_open(ExplorerMenuAction::File(ExplorerAction::Rename)));
        assert!(!leaves_quick_open(ExplorerMenuAction::CopyRelativePath));
        assert!(!leaves_quick_open(ExplorerMenuAction::File(ExplorerAction::Duplicate)));
    }

    #[test]
    fn explorer_menu_labels_are_translated_and_files_have_document_actions() {
        for is_file in [true, false] {
            let actions = entry_actions(is_file);
            assert_eq!(actions.contains(&Some(ExplorerMenuAction::GitHistory)), is_file);
            assert_eq!(actions.contains(&Some(ExplorerMenuAction::CollapseFolder)), !is_file);
            assert_eq!(actions.last(), Some(&Some(ExplorerMenuAction::File(ExplorerAction::Delete))));
            assert!(actions.windows(2).all(|pair| pair != [None, None]), "no doubled separator");
            for action in actions.into_iter().flatten() {
                let label = action_label(action);
                for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                    assert_ne!(tr(locale, label), label, "{label} / {}", locale.tag());
                }
            }
        }
    }
}
