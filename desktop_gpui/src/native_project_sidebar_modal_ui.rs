//! Project / Workspace options belong in a GPUI Kit dialog, not a tiny
//! inline form which shifts the Classic-style sidebar during editing.
use super::*;
use alera_gpui_desktop::runtime_catalog::RuntimeWorkspace;
use native_components::{action_button, menu_item};
use gpui_kit::component::input::Enter;
use native_project_sidebar_ui::SidebarWorkspaceAction;

fn default_new_workspace_project(groups: &[ProjectTreeGroup], root: &Path) -> Option<PathBuf> {
    let mut git_groups = groups.iter().filter(|group| !group.worktrees.is_empty());
    let active = git_groups.clone().find(|group| {
        group.root == root || group.worktrees.iter().any(|entry| entry.path == root)
    });
    active
        .or_else(|| {
            let first = git_groups.next()?;
            git_groups.next().is_none().then_some(first)
        })
        .map(|group| group.root.clone())
}

#[cfg(test)]
mod new_workspace_tests {
    use super::*;

    fn group(root: &str, paths: &[&str]) -> ProjectTreeGroup {
        ProjectTreeGroup {
            root: PathBuf::from(root),
            label: root.to_owned(),
            is_saved: true,
            is_active: false,
            worktrees: paths
                .iter()
                .map(|path| WorktreeEntry {
                    path: PathBuf::from(path),
                    branch: Some("main".into()),
                    detached: false,
                    locked: false,
                    prunable: false,
                    is_primary: *path == root,
                })
                .collect(),
            error: None,
        }
    }

    #[test]
    fn active_project_or_linked_worktree_selects_its_primary_root() {
        let groups = [group("a", &["a", "a-feature"]), group("b", &["b"])];
        assert_eq!(
            default_new_workspace_project(&groups, Path::new("a")),
            Some(PathBuf::from("a"))
        );
        assert_eq!(
            default_new_workspace_project(&groups, Path::new("a-feature")),
            Some(PathBuf::from("a"))
        );
        assert_eq!(
            default_new_workspace_project(&groups, Path::new("b")),
            Some(PathBuf::from("b"))
        );
    }

    #[test]
    fn sole_git_project_is_selected_even_with_non_git_folders() {
        let groups = [group("notes", &[]), group("repo", &["repo"])];
        assert_eq!(
            default_new_workspace_project(&groups, Path::new("notes")),
            Some(PathBuf::from("repo"))
        );
    }

    #[test]
    fn ambiguous_or_missing_git_projects_require_explicit_selection() {
        let groups = [
            group("notes", &[]),
            group("a", &["a"]),
            group("b", &["b"]),
        ];
        assert_eq!(
            default_new_workspace_project(&groups, Path::new("notes")),
            None
        );
        assert_eq!(
            default_new_workspace_project(&groups[..1], Path::new("notes")),
            None
        );
        assert_eq!(default_new_workspace_project(&[], Path::new("notes")), None);
    }
}

#[derive(Clone, Debug)]
pub(super) enum SidebarOptionsTarget {
    Project(PathBuf),
    NewWorkspace(PathBuf),
    RemoveProject {
        root: PathBuf,
        id: String,
    },
    Workspace {
        project_root: PathBuf,
        path: PathBuf,
    },
}

impl SidebarOptionsTarget {
    fn title(&self) -> &'static str {
        match self {
            Self::Project(_) => "Project options",
            Self::NewWorkspace(_) => "New Workspace",
            Self::RemoveProject { .. } => "Remove Project?",
            Self::Workspace { .. } => "Workspace options",
        }
    }

    fn path(&self) -> &Path {
        match self {
            Self::Project(path)
            | Self::NewWorkspace(path)
            | Self::RemoveProject { root: path, .. }
            | Self::Workspace { path, .. } => path,
        }
    }
}

#[derive(Clone)]
enum SidebarModalAction {
    Open(PathBuf),
    OpenFolder(PathBuf),
    CopyPath(PathBuf),
    PinProject(PathBuf, bool),
    Rename(&'static str, String),
    ForgetProject(String, PathBuf),
    NewWorktree(PathBuf),
    Create(&'static str, String),
    SelectParent(String, String),
    ChangeParent(String, String, bool),
    PinWorkspaceTree(String, bool),
    Sleep(String),
    Workspace(SidebarWorkspaceAction),
}

struct SidebarModalRow {
    group: &'static str,
    label: String,
    action: SidebarModalAction,
    selected: bool,
    destructive: bool,
}

impl SidebarModalRow {
    fn new(group: &'static str, label: impl Into<String>, action: SidebarModalAction) -> Self {
        Self {
            group,
            label: label.into(),
            action,
            selected: false,
            destructive: false,
        }
    }

    fn selected(mut self, value: bool) -> Self {
        self.selected = value;
        self
    }

    fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
}

impl Workbench {
    pub(super) fn open_sidebar_options_dialog(
        &mut self,
        target: SidebarOptionsTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(target, SidebarOptionsTarget::NewWorkspace(_))
            && !self.project_tree_groups.iter().any(|group| {
                group.root == target.path()
                    || group
                        .worktrees
                        .iter()
                        .any(|item| item.path == target.path())
            })
        {
            self.model
                .set_status("Project or Workspace changed; refresh the sidebar");
            cx.notify();
            return;
        }
        self.cancel_sidebar_options_dialog(cx);
        self.sidebar_options_modal_open = true;
        let generation = self.workspace_generation;
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                if let Some(entity) = owner.upgrade() {
                    let view = entity.read(cx);
                    let focus = view
                        .sidebar_rename_input
                        .as_ref()
                        .or(view.sidebar_create_input.as_ref())
                        .or(view.worktree_create_input.as_ref())
                        .map(|input| input.read(cx).focus_handle(cx))
                        .unwrap_or_else(|| view.sidebar_options_modal_focus.clone());
                    window.focus(&focus, cx);
                }
            }
            let content = owner
                .upgrade()
                .map(|entity| {
                    entity.update(cx, |view, cx| {
                        view.render_sidebar_options_dialog(&target, generation, cx)
                    })
                })
                .unwrap_or_else(|| div().into_any_element());
            let cancel_owner = owner.clone();
            dialog
                .title(tr(locale, target.title()))
                .w(px(580.0))
                .centered()
                .close_button(matches!(target, SidebarOptionsTarget::NewWorkspace(_)))
                .overlay_closable(true)
                .on_cancel(move |_, _, cx| {
                    let _ =
                        cancel_owner.update(cx, |view, cx| view.cancel_sidebar_options_dialog(cx));
                    true
                })
                // Never let the dialog's default Enter invoke an implicit mutation.
                .on_ok(|_, _, _| false)
                .child(content)
        });
    }

    pub(super) fn open_new_sidebar_workspace(
        &mut self,
        project: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.worktree_busy || self.mcp_workspace_create_busy {
            return;
        }
        self.open_sidebar_options_dialog(
            SidebarOptionsTarget::NewWorkspace(self.model.root().to_path_buf()),
            window,
            cx,
        );
        // The common path should open the branch form immediately. Keep
        // explicit project selection available when the current folder is
        // not a registered Git project.
        let project = project.or_else(|| {
            default_new_workspace_project(&self.project_tree_groups, self.model.root())
        });
        if let Some(project) = project {
            self.run_sidebar_modal_action(
                SidebarModalAction::NewWorktree(project),
                self.workspace_generation,
                window,
                cx,
            );
        }
    }

    pub(super) fn open_sidebar_project_removal(
        &mut self,
        id: String,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_active = self.project_tree_groups.iter()
            .any(|group| group.root == root && group.is_active);
        if let Some(reason) = is_active.then(|| self.removal_leave_refusal(cx)).flatten() {
            self.model.set_info_status(reason);
            cx.notify();
            return;
        }
        self.open_sidebar_options_dialog(
            SidebarOptionsTarget::RemoveProject {
                root: root.clone(),
                id: id.clone(),
            },
            window,
            cx,
        );
        self.forget_sidebar_project(id, root, None, cx);
    }

    fn cancel_sidebar_options_dialog(&mut self, cx: &mut Context<Self>) {
        self.sidebar_options_modal_open = false;
        self.sidebar_rename_target = None;
        self.sidebar_rename_input = None;
        self.sidebar_create_target = None;
        self.sidebar_create_input = None;
        self.worktree_create_input = None;
        self.worktree_create_root = None;
        self.sidebar_pending_action = None;
        self.sidebar_project_remove_pending = None;
        cx.notify();
    }

    fn run_sidebar_modal_action(
        &mut self,
        action: SidebarModalAction,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation || self.worktree_busy {
            self.model
                .set_status("Workspace changed or Worktree operation busy; refresh first");
            cx.notify();
            return;
        }
        match action {
            SidebarModalAction::Open(path) => {
                self.cancel_sidebar_options_dialog(cx);
                window.close_dialog(cx);
                self.switch_workspace(path, cx);
            }
            SidebarModalAction::OpenFolder(path) => {
                self.cancel_sidebar_options_dialog(cx);
                self.sidebar_open_folder(&path, cx);
                window.close_dialog(cx);
            }
            SidebarModalAction::CopyPath(path) => self.sidebar_copy_path(&path, cx),
            SidebarModalAction::PinProject(path, pin) => {
                if pin {
                    self.pin_sidebar_project(&path, cx);
                } else {
                    self.unpin_project(&path, cx);
                }
            }
            SidebarModalAction::Rename(kind, id) => {
                let before = self.show_project_management;
                self.begin_sidebar_rename(kind, id, cx);
                self.show_project_management = before;
                if let Some(input) = &self.sidebar_rename_input {
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                }
            }
            SidebarModalAction::ForgetProject(id, path) => {
                self.forget_sidebar_project(id, path, Some(window.window_handle()), cx);
            }
            SidebarModalAction::NewWorktree(root) => {
                let before = self.show_project_management;
                self.begin_worktree_for_project(root, cx);
                self.show_project_management = before;
                if let Some(input) = &self.worktree_create_input {
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                }
            }
            SidebarModalAction::Create(kind, id) => {
                let before = self.show_project_management;
                self.begin_sidebar_create(kind, id, cx);
                self.show_project_management = before;
                if let Some(input) = &self.sidebar_create_input {
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                }
            }
            SidebarModalAction::SelectParent(id, project) => {
                self.select_sidebar_parent(id, project, cx)
            }
            SidebarModalAction::ChangeParent(parent, child, link) => {
                self.change_sidebar_parent(parent, child, link, cx)
            }
            SidebarModalAction::PinWorkspaceTree(id, pinned) => {
                self.pin_sidebar_workspace_tree(id, pinned, cx)
            }
            SidebarModalAction::Sleep(id) => {
                self.cancel_sidebar_options_dialog(cx);
                window.close_dialog(cx);
                self.open_sidebar_workspace_sleep(&id, window, cx);
            }
            SidebarModalAction::Workspace(action) => {
                if matches!(action, SidebarWorkspaceAction::Remove { .. }) {
                    self.cancel_sidebar_options_dialog(cx);
                    window.close_dialog(cx);
                }
                self.begin_sidebar_workspace_action(action, window, cx)
            }
        }
        cx.notify();
    }

    fn sidebar_modal_rows(&self, target: &SidebarOptionsTarget) -> Vec<SidebarModalRow> {
        let mut rows = Vec::new();
        match target {
            SidebarOptionsTarget::RemoveProject { .. } => {}
            SidebarOptionsTarget::NewWorkspace(_) => {
                for group in self
                    .project_tree_groups
                    .iter()
                    .filter(|group| !group.worktrees.is_empty())
                {
                    rows.push(SidebarModalRow::new(
                        "Select a Git Project",
                        self.runtime_catalog
                            .as_ref()
                            .and_then(|catalog| {
                                catalog
                                    .projects
                                    .iter()
                                    .find(|project| project.root == group.root)
                            })
                            .map_or_else(|| group.label.clone(), |project| project.name.clone()),
                        SidebarModalAction::NewWorktree(group.root.clone()),
                    ));
                }
            }
            SidebarOptionsTarget::Project(root) => {
                let pinned = self.saved_projects.iter().any(|path| path == root);
                rows.push(SidebarModalRow::new(
                    "Project",
                    "Open project",
                    SidebarModalAction::Open(root.clone()),
                ));
                rows.push(
                    SidebarModalRow::new(
                        "Project",
                        if pinned {
                            "Unpin project"
                        } else {
                            "Pin project"
                        },
                        SidebarModalAction::PinProject(root.clone(), !pinned),
                    )
                    .selected(pinned),
                );
                rows.push(SidebarModalRow::new(
                    "Manage",
                    "New Worktree",
                    SidebarModalAction::NewWorktree(root.clone()),
                ));
                if let Some(project) = self.runtime_catalog.as_ref().and_then(|catalog| {
                    catalog
                        .projects
                        .iter()
                        .find(|project| project.root == *root)
                }) {
                    rows.push(SidebarModalRow::new(
                        "Manage",
                        "Rename project",
                        SidebarModalAction::Rename("project", project.id.clone()),
                    ));
                    let pending = self
                        .sidebar_project_remove_pending
                        .as_ref()
                        .filter(|(id, _)| id == &project.id);
                    let label = if let Some((_, impact)) = pending {
                        format!(
                            "Confirm forget project ({} workspaces; {} live sessions)",
                            impact.workspace_count, impact.active_session_count
                        )
                    } else {
                        "Forget project (preview impact first)".into()
                    };
                    rows.push(
                        SidebarModalRow::new(
                            "Danger zone",
                            label,
                            SidebarModalAction::ForgetProject(project.id.clone(), root.clone()),
                        )
                        .destructive(),
                    );
                }
                rows.push(SidebarModalRow::new(
                    "Files",
                    "Open project folder",
                    SidebarModalAction::OpenFolder(root.clone()),
                ));
                rows.push(SidebarModalRow::new(
                    "Files",
                    "Copy project path",
                    SidebarModalAction::CopyPath(root.clone()),
                ));
            }
            SidebarOptionsTarget::Workspace { project_root, path } => {
                rows.push(SidebarModalRow::new(
                    "Workspace",
                    "Open Workspace",
                    SidebarModalAction::Open(path.clone()),
                ));
                rows.push(SidebarModalRow::new(
                    "Files",
                    "Open folder",
                    SidebarModalAction::OpenFolder(path.clone()),
                ));
                rows.push(SidebarModalRow::new(
                    "Files",
                    "Copy path",
                    SidebarModalAction::CopyPath(path.clone()),
                ));
                if let Some(workspace) = self.runtime_catalog.as_ref().and_then(|catalog| {
                    catalog
                        .workspaces
                        .iter()
                        .find(|workspace| workspace.path == *path)
                }) {
                    self.add_sidebar_workspace_modal_rows(&mut rows, workspace, project_root, path);
                }
            }
        }
        rows.sort_by_key(|row| match row.group {
            "Project" | "Workspace" | "Actions" => 0,
            "Manage" | "Hierarchy" => 1,
            "Tags & sections" | "Saved projects" => 2,
            "Files" | "Recent workspaces" => 3,
            "Git Worktrees" => 4,
            "Danger zone" => 5,
            _ => 6,
        });
        rows
    }

    fn add_sidebar_workspace_modal_rows(
        &self,
        rows: &mut Vec<SidebarModalRow>,
        workspace: &RuntimeWorkspace,
        project_root: &Path,
        path: &Path,
    ) {
        let id = workspace.id.clone();
        rows.push(SidebarModalRow::new(
            "Workspace",
            "Rename Workspace",
            SidebarModalAction::Rename("workspace", id.clone()),
        ));
        rows.push(
            SidebarModalRow::new(
                "Workspace",
                if workspace.is_pinned {
                    "Unpin Workspace"
                } else {
                    "Pin Workspace"
                },
                SidebarModalAction::Workspace(SidebarWorkspaceAction::Pin {
                    id: id.clone(),
                    pinned: !workspace.is_pinned,
                }),
            )
            .selected(workspace.is_pinned),
        );
        rows.push(
            SidebarModalRow::new(
                "Workspace",
                if workspace.is_archived {
                    "Restore Workspace"
                } else {
                    "Archive Workspace"
                },
                SidebarModalAction::Workspace(SidebarWorkspaceAction::Archive {
                    id: id.clone(),
                    archived: !workspace.is_archived,
                }),
            )
            .selected(workspace.is_archived),
        );
        rows.push(SidebarModalRow::new(
            "Hierarchy",
            "Use as parent",
            SidebarModalAction::SelectParent(id.clone(), workspace.project_id.clone()),
        ));
        if let Some(parent) = &workspace.parent_workspace_id {
            rows.push(SidebarModalRow::new(
                "Hierarchy",
                "Detach parent",
                SidebarModalAction::ChangeParent(parent.clone(), id.clone(), false),
            ));
        } else if let Some((parent, project)) = &self.sidebar_selected_parent {
            if project == &workspace.project_id && parent != &id {
                rows.push(SidebarModalRow::new(
                    "Hierarchy",
                    "Attach to selected parent",
                    SidebarModalAction::ChangeParent(parent.clone(), id.clone(), true),
                ));
            }
        }
        let catalog = self.runtime_catalog.as_ref();
        if catalog.is_some_and(|catalog| {
            alera_gpui_desktop::runtime_catalog::workspace_family_ids(catalog, &id).len() > 1
        }) {
            for pin in [true, false] {
                rows.push(SidebarModalRow::new(
                    "Hierarchy",
                    if pin {
                        "Pin workspace tree"
                    } else {
                        "Unpin workspace tree"
                    },
                    SidebarModalAction::PinWorkspaceTree(id.clone(), pin),
                ));
            }
        }
        rows.push(SidebarModalRow::new(
            "Tags & sections",
            "New shared tag",
            SidebarModalAction::Create("tag", id.clone()),
        ));
        rows.push(SidebarModalRow::new(
            "Tags & sections",
            "New workspace section",
            SidebarModalAction::Create("section", id.clone()),
        ));
        if let Some(catalog) = catalog {
            for tag in catalog.tags.iter().take(12) {
                let selected = workspace.tag_ids.contains(&tag.id);
                rows.push(
                    SidebarModalRow::new(
                        "Tags & sections",
                        format!(
                            "{} {}",
                            if selected { "Remove tag:" } else { "Add tag:" },
                            tag.name
                        ),
                        SidebarModalAction::Workspace(SidebarWorkspaceAction::Tag {
                            id: id.clone(),
                            tag_id: tag.id.clone(),
                            assign: !selected,
                        }),
                    )
                    .selected(selected),
                );
            }
            for section in catalog.sections.iter().take(10) {
                rows.push(
                    SidebarModalRow::new(
                        "Tags & sections",
                        format!("Section: {}", section.name),
                        SidebarModalAction::Workspace(SidebarWorkspaceAction::Section {
                            id: id.clone(),
                            section_id: Some(section.id.clone()),
                        }),
                    )
                    .selected(workspace.section_id.as_ref() == Some(&section.id)),
                );
            }
            if workspace.section_id.is_some() {
                rows.push(SidebarModalRow::new(
                    "Tags & sections",
                    "Move to Others",
                    SidebarModalAction::Workspace(SidebarWorkspaceAction::Section {
                        id: id.clone(),
                        section_id: None,
                    }),
                ));
            }
            if let Some(tag) = catalog
                .tags
                .iter()
                .find(|tag| workspace.tag_ids.contains(&tag.id))
            {
                rows.push(
                    SidebarModalRow::new(
                        "Danger zone",
                        "Delete assigned tag globally…",
                        SidebarModalAction::Workspace(SidebarWorkspaceAction::DeleteTag {
                            id: tag.id.clone(),
                        }),
                    )
                    .destructive(),
                );
            }
            if let Some(section) = &workspace.section_id {
                rows.push(
                    SidebarModalRow::new(
                        "Danger zone",
                        "Delete current section…",
                        SidebarModalAction::Workspace(SidebarWorkspaceAction::DeleteSection {
                            id: section.clone(),
                        }),
                    )
                    .destructive(),
                );
            }
        }
        if !workspace.is_archived {
            rows.push(
                SidebarModalRow::new(
                    "Danger zone",
                    "Sleep Workspace…",
                    SidebarModalAction::Sleep(id.clone()),
                )
                .destructive(),
            );
        }
        if path != project_root {
            rows.push(
                SidebarModalRow::new(
                    "Danger zone",
                    "Remove Worktree…",
                    SidebarModalAction::Workspace(SidebarWorkspaceAction::Remove {
                        id,
                        root: project_root.to_path_buf(),
                        target: path.to_path_buf(),
                    }),
                )
                .destructive(),
            );
        }
    }

    fn render_sidebar_options_dialog(
        &mut self,
        target: &SidebarOptionsTarget,
        generation: u64,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let new_workspace_only = matches!(target, SidebarOptionsTarget::NewWorkspace(_));
        if self.workspace_generation != generation {
            return div()
                .p_3()
                .text_sm()
                .text_color(rgb(MUTED))
                .child(tr(locale, "Workspace changed. Close this dialog and reopen options."))
                .into_any_element();
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!new_workspace_only, |body| {
                body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(target.path().display().to_string()),
                )
            })
            .child(div().border_b_1().border_color(rgb(BORDER)));

        if let SidebarOptionsTarget::RemoveProject { root, id } = target {
            let preview = self
                .sidebar_project_remove_pending
                .as_ref()
                .filter(|(pending_id, _)| pending_id == id);
            let message = preview.map_or_else(
                || if self.worktree_busy { "Checking project removal impact…".into() }
                    else { self.model.status().to_owned() },
                |(_, impact)| format!(
                    "This removes the project and its registrations for {} workspaces, {} tabs, and {} live sessions. Git files and branches are kept.",
                    impact.workspace_count, impact.tab_count, impact.active_session_count,
                ),
            );
            let root = root.clone();
            let id = id.clone();
            return body
                .child(div().text_sm().child(tr_message(locale, &message)))
                .child(
                    div()
                        .pt_2()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(tr(
                            locale,
                            "Removing this project closes its workspaces, terminals, and Agents. Unsaved editor changes may be lost.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            action_button("sidebar-project-remove-cancel", tr(locale, "Cancel"), false, false)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.cancel_sidebar_options_dialog(cx);
                                    window.close_dialog(cx);
                                })),
                        )
                        .child(
                            action_button(
                                "sidebar-project-remove-confirm",
                                tr(locale, "Remove Project"),
                                false,
                                true,
                            )
                            .disabled(preview.is_none() || self.worktree_busy)
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.forget_sidebar_project(
                                        id.clone(),
                                        root.clone(),
                                        Some(window.window_handle()),
                                        cx,
                                    );
                                },
                            )),
                        ),
                )
                .into_any_element();
        }

        if let (Some((kind, _)), Some(input)) = (
            self.sidebar_rename_target.as_ref(),
            self.sidebar_rename_input.clone(),
        ) {
            return body
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(if kind == "project" {
                            tr(locale, "Rename project")
                        } else {
                            tr(locale, "Rename Workspace")
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "Display name only: Git branch and directory stay unchanged.")),
                )
                .child(self.enter_submits(input, cx, |view, _, cx| view.submit_sidebar_rename(cx)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            action_button("sidebar-modal-rename-cancel", tr(locale, "Cancel"), false, false)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.sidebar_rename_target = None;
                                    view.sidebar_rename_input = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            action_button(
                                "sidebar-modal-rename-save",
                                tr(locale, "Save display name"),
                                true,
                                false,
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.submit_sidebar_rename(cx))),
                        ),
                )
                .into_any_element();
        }
        if let (Some((kind, _)), Some(input)) = (
            self.sidebar_create_target.as_ref(),
            self.sidebar_create_input.clone(),
        ) {
            return body
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(if kind == "tag" {
                            tr(locale, "New shared tag")
                        } else {
                            tr(locale, "New workspace section")
                        }),
                )
                .child(self.enter_submits(input, cx, |view, _, cx| view.submit_sidebar_create(cx)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            action_button("sidebar-modal-create-cancel", tr(locale, "Cancel"), false, false)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.sidebar_create_target = None;
                                    view.sidebar_create_input = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            action_button("sidebar-modal-create-save", tr(locale, "Create"), true, false)
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.submit_sidebar_create(cx)),
                                ),
                        ),
                )
                .into_any_element();
        }
        if let Some(input) = self.worktree_create_input.clone() {
            return body
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(tr(locale, "Branch")),
                )
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                        "Project: {}",
                        self.worktree_create_root
                            .as_deref()
                            .unwrap_or(target.path())
                            .display()
                    ))))
                .when(!self.worktree_create_from_existing, |body| {
                    body.child(self.enter_submits(input, cx, |view, window, cx| {
                        view.submit_worktree_form(window, cx)
                    }))
                })
                .children(
                    self.worktree_error
                        .as_ref()
                        .map(|error| div().text_sm().text_color(rgb(MUTED)).child(tr_message(locale, &error))),
                )
                .when(new_workspace_only, |body| {
                    body.child(
                        action_button(
                            "sidebar-modal-new-workspace-project",
                            tr(locale, "Change Project"),
                            false,
                            false,
                        )
                        .disabled(self.worktree_busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.worktree_create_input = None;
                            view.worktree_create_root = None;
                            cx.notify();
                        })),
                    )
                })
                .child(
                    gpui_kit::component::button::ButtonGroup::new("sidebar-modal-branch-mode")
                        .outline()
                        .disabled(self.worktree_busy || self.mcp_workspace_create_busy)
                        .child(Button::new("sidebar-modal-new-branch").label(tr(locale, "Create new branch"))
                            .selected(!self.worktree_create_from_existing))
                        .child(Button::new("sidebar-modal-existing-branch").label(tr(locale, "Use existing branch"))
                            .selected(self.worktree_create_from_existing))
                        .on_click(cx.listener(|view, selected: &Vec<usize>, _, cx| {
                            if view.worktree_busy || view.mcp_workspace_create_busy {
                                return;
                            }
                            match selected.as_slice() {
                                [0] => view.worktree_create_from_existing = false,
                                [1] => view.worktree_create_from_existing = true,
                                _ => return,
                            }
                            cx.notify();
                        })),
                )
                .child(self.render_source_branches(self.worktree_create_from_existing, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            action_button("sidebar-modal-worktree-cancel", tr(locale, "Cancel"), false, false)
                                .disabled(self.worktree_busy || self.mcp_workspace_create_busy)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if new_workspace_only {
                                        view.cancel_sidebar_options_dialog(cx);
                                        window.close_dialog(cx);
                                    } else {
                                        view.worktree_create_input = None;
                                        view.worktree_create_root = None;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            action_button(
                                "sidebar-modal-worktree-create",
                                if self.worktree_busy {
                                    tr(locale, "Creating...")
                                } else {
                                    tr(locale, "Create Workspace")
                                },
                                true,
                                false,
                            )
                            .disabled(self.worktree_busy || self.mcp_workspace_create_busy)
                            .loading(self.worktree_busy)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.submit_worktree_form(window, cx)
                            })),
                        ),
                )
                .into_any_element();
        }

        let rows = self.sidebar_modal_rows(target);
        let mut previous_group: Option<&str> = None;
        for (index, row) in rows.into_iter().enumerate() {
            if previous_group != Some(row.group) {
                previous_group = Some(row.group);
                body = body.child(
                    div()
                        .mt_2()
                        .px_2()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(MUTED))
                        .child(tr(locale, row.group)),
                );
            }
            let action = row.action;
            body = body.child(
                menu_item(
                    ("sidebar-modal-option", index),
                    tr_message(locale, &row.label),
                    row.selected,
                    row.destructive,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.run_sidebar_modal_action(action.clone(), generation, window, cx);
                })),
            );
        }
        body.into_any_element()
    }
}

impl Workbench {
    /// Enter in `input` does what the primary button of its form does. While an
    /// input method is composing it belongs to that and nothing is sent.
    pub(super) fn enter_submits(
        &self,
        input: Entity<QuickOpenInput>,
        cx: &mut Context<Self>,
        submit: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::Div {
        let field = input.clone();
        div()
            .on_action(cx.listener(move |view, action: &Enter, window, cx| {
                if !action.shift
                    && !action.secondary
                    && field.update(cx, |field, cx| field.form_action_ready(window, cx))
                {
                    submit(view, window, cx);
                }
            }))
            .child(input)
    }

    fn submit_worktree_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree_busy || self.mcp_workspace_create_busy {
            return;
        }
        if !self.worktree_create_from_existing
            && self
                .worktree_create_input
                .as_ref()
                .is_none_or(|input| input.read(cx).query().trim().is_empty())
        {
            self.worktree_error = Some("Branch name is required".into());
            cx.notify();
            return;
        }
        self.create_worktree_in_window(window, cx);
    }
}
