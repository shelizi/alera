//! Dialogs and execution of the Git Graph menus, worded and ordered as in
//! Classic: a harmless action runs at once, a destructive one asks first.
use super::*;
use alera_gpui_desktop::git_actions::{GraphOperation, GraphResetMode};
use alera_gpui_desktop::native_i18n::UiLocale;
use std::{cell::Cell, rc::Rc};

/// Where a new workspace takes its branch from.
#[derive(Clone, Debug)]
pub(super) enum WorkspaceBranch {
    /// Without a source only a project the Host does not know starts from HEAD.
    New { source: Option<String> },
    Existing,
    AtCommit(String),
    /// Remote-tracking branch `origin/x`; the new branch follows it.
    Tracking(String),
}

impl WorkspaceBranch {
    /// Create the branch when needed, then report whether it exists already.
    fn prepare(&self, root: &Path, branch: &str) -> Result<bool, String> {
        let failed = |_| format!("The branch {branch} could not be created. Check the name and try again.");
        match self {
            Self::New { .. } => Ok(false),
            Self::Existing => Ok(true),
            Self::AtCommit(oid) => {
                let operation = GraphOperation::CreateBranch { name: branch.to_owned(), commit: oid.clone() };
                GitActions::open(root)?.apply_graph_operation(&operation, None).map(|_| true)
            }
            Self::Tracking(remote) => {
                if branch.is_empty() || branch.starts_with('-') { return Err("This name is not valid in Git.".into()); }
                let start = format!("refs/remotes/{remote}");
                alera_core::git_cli::git_in_dir(root, &["branch", "--track", "--", branch, start.as_str()]).map(|_| true).map_err(failed)
            }
        }
    }
}

/// Where a branch deletion was asked for, so that the second question of an
/// unmerged branch is answered against the same repository and commit.
#[derive(Clone)]
pub(super) enum BranchDeletionOrigin {
    Graph(GraphCommitTarget),
    StatusBar(StatusBranchDeletion),
}

/// A status bar branch pinned to the commit shown when the menu ran.
#[derive(Clone)]
pub(super) struct StatusBranchDeletion {
    pub(super) guard: Option<(String, String)>,
    pub(super) repository: Option<String>,
    pub(super) generation: u64,
}

#[derive(Clone)]
struct Confirmation {
    title: String,
    body: String,
    action: &'static str,
    destructive: bool,
}

fn fill(locale: UiLocale, template: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(tr(locale, template), |text, (name, value)| text.replace(&format!("{{{name}}}"), value))
}

/// Classic's question before an operation, or None when it runs at once.
fn confirmation(locale: UiLocale, operation: &GraphOperation, subject: &str, current: &str) -> Option<Confirmation> {
    let ask = |title: &str, body: &str, action: &'static str, destructive: bool, values: &[(&str, &str)]| Some(Confirmation {
        title: fill(locale, title, values), body: fill(locale, body, values), action, destructive,
    });
    let short = |oid: &str| oid.get(..7).unwrap_or(oid).to_owned();
    match operation {
        GraphOperation::Checkout { commit } => ask("Checkout Commit?",
            "Detaches HEAD at {commit} \"{subject}\". Commits made in this state do not belong to a branch.", "Checkout", false,
            &[("commit", &short(commit)), ("subject", subject)]),
        GraphOperation::Revert { commit } => ask("Revert Commit?",
            "Creates a new commit that reverts the changes in {commit} \"{subject}\".", "Revert", false,
            &[("commit", &short(commit)), ("subject", subject)]),
        GraphOperation::Drop { commit } => ask("Drop Commit?",
            "Removes {commit} \"{subject}\" from the current branch. This cannot be undone.", "Drop", true,
            &[("commit", &short(commit)), ("subject", subject)]),
        GraphOperation::Reset { commit, mode } => ask("Reset Current Branch?", match mode {
            GraphResetMode::Soft => "Moves the current branch to {commit} \"{subject}\". Staged and working tree changes are kept.",
            GraphResetMode::Mixed => "Moves the current branch to {commit} \"{subject}\". Working tree changes are kept but become unstaged.",
            GraphResetMode::Hard => "Moves the current branch to {commit} \"{subject}\" and discards all working tree changes. This cannot be undone.",
        }, "Reset", *mode == GraphResetMode::Hard, &[("commit", &short(commit)), ("subject", subject)]),
        GraphOperation::Rebase { onto, label } if onto != label && short(onto) == *label => ask("Rebase Current Branch?",
            "Rebase {branch} onto {commit} \"{subject}\". This rewrites the current branch history.", "Rebase", true,
            &[("branch", current), ("commit", label), ("subject", subject)]),
        GraphOperation::Rebase { label, .. } => ask("Rebase Current Branch onto {branch}?",
            "The current branch will be replayed onto \"{branch}\".", "Rebase", false, &[("branch", label)]),
        GraphOperation::Merge { reference, label } if reference != label && short(reference) == *label => ask("Merge Commit?",
            "Merge {commit} into {branch}?", "Merge", false, &[("commit", label), ("branch", current)]),
        GraphOperation::Merge { label, .. } => ask("Merge {branch} into {current}?",
            "This creates a merge or fast-forward on the current branch.", "Merge", false, &[("branch", label), ("current", current)]),
        GraphOperation::DeleteBranch { name, force: false } => ask("Delete Branch?",
            "Delete the local branch \"{branch}\"?", "Delete", true, &[("branch", name)]),
        GraphOperation::DeleteBranch { name, force: true } => ask("Force Delete Branch?",
            "Branch \"{branch}\" was not fully merged. Force deletion removes the branch reference and cannot be undone.",
            "Delete Forcefully", true, &[("branch", name)]),
        GraphOperation::DeleteRemote { name } => {
            let (remote, branch) = name.split_once('/').unwrap_or(("origin", name));
            ask("Delete {branch} on {remote}?", "This deletes the remote branch and cannot be undone.", "Delete", true,
                &[("branch", branch), ("remote", remote)])
        }
        GraphOperation::DeleteTag { name } => ask("Delete Tag?", "Delete the local tag \"{tag}\"?", "Delete", true, &[("tag", name)]),
        GraphOperation::DiscardAll => ask("Discard All Changes?",
            "This permanently discards all staged, unstaged and untracked changes in this workspace.", "Discard", true, &[]),
        _ => None,
    }
}

/// What a name dialog asks for, and what it does with the answer.
pub(super) struct NamePrompt {
    pub(super) title: &'static str,
    pub(super) label: &'static str,
    pub(super) action: &'static str,
    pub(super) initial: String,
    /// Tags may carry a message, which makes them annotated.
    pub(super) message: bool,
}

pub(super) type NameAnswer = Rc<dyn Fn(&mut Workbench, String, String, &mut Context<Workbench>)>;

impl Workbench {
    /// Ask Classic's question if there is one, then run the operation.
    pub(super) fn request_graph_operation(
        &mut self, target: GraphCommitTarget, operation: GraphOperation, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) { return; }
        let head = self.graph_head(target.request());
        let locale = self.settings_menu_locale;
        let current = head.clone().unwrap_or_else(|| tr(locale, "Detached HEAD"));
        let Some(question) = confirmation(locale, &operation, &target.subject, &current) else {
            self.run_graph_operation(target, operation, head, window, cx);
            return;
        };
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, target, operation, head) = (owner.clone(), target.clone(), operation.clone(), head.clone());
            dialog.title(question.title.clone()).width(px(420.))
                .description(div().min_w_0().text_sm().child(question.body.clone()))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, question.action),
                    question.destructive,
                    std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                    let (owner, target, operation, head) = (owner.clone(), target.clone(), operation.clone(), head.clone());
                    // A merge may open the conflict resolver, so this dialog closes first.
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |view, cx| view.run_graph_operation(target, operation, head, window, cx));
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    /// `head` is the branch the question named. The repository checks the ref
    /// itself, so only a switched branch or workspace is refused here.
    fn run_graph_operation(
        &mut self, target: GraphCommitTarget, operation: GraphOperation, head: Option<String>, window: &mut Window, cx: &mut Context<Self>,
    ) {
        let Some(repository) = target.reviewed_repository().filter(|_| target.same_repository(self) && self.graph_head(target.request()) == head) else {
            self.model.set_error_status(tr(self.settings_menu_locale, "The repository changed; refresh commits and try again"));
            cx.notify();
            return;
        };
        if let (true, GraphOperation::Merge { reference, label }) = (repository == self.git_scope(), &operation) {
            self.start_merge_and_open_conflicts(reference.clone(), label.clone(), head, window, cx);
            return;
        }
        self.git_force_delete_pending = match &operation {
            GraphOperation::DeleteBranch { name, force: false } => Some((BranchDeletionOrigin::Graph(target.clone()), name.clone(), false)),
            _ => None,
        };
        self.run_git_action(GitUiAction::Graph { repository, guard: target.source.reference.clone(), operation }, cx);
    }

    pub(super) fn graph_head(&self, request: u64) -> Option<String> {
        let history = self.graph_history(request)?;
        self.exact_git_ref_lookup(history).current_local(history).map(|row| row.name.clone())
    }

    /// Classic's name dialog. Enter confirms; an empty name explains itself.
    pub(super) fn open_graph_name_prompt(&mut self, prompt: NamePrompt, answer: NameAnswer, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) || self.git_action_busy { return; }
        let locale = self.settings_menu_locale;
        let label = tr(locale, prompt.label);
        let name = cx.new(|cx| QuickOpenInput::with_placeholder(label.clone(), cx));
        name.update(cx, |input, cx| input.set_initial_selected(&prompt.initial, cx));
        cx.observe(&name, |_: &mut Workbench, _, cx| cx.notify()).detach();
        let message = prompt.message.then(|| {
            let input = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Message (Optional)"), cx));
            cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify()).detach();
            input
        });
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let first_focus = Cell::new(true);
        let attempted = Rc::new(Cell::new(false));
        let submit: Rc<dyn Fn(&mut Window, &mut App) -> bool> = {
            let (name, message, attempted) = (name.clone(), message.clone(), attempted.clone());
            Rc::new(move |window, cx| {
                // The first Enter may only finish an input-method composition.
                if !name.update(cx, |input, cx| input.form_action_ready(window, cx))
                    || message.as_ref().is_some_and(|input| !input.update(cx, |input, cx| input.form_action_ready(window, cx))) { return false; }
                let value = name.read(cx).query().trim().to_owned();
                let note = message.as_ref().map(|input| input.read(cx).query().trim().to_owned()).unwrap_or_default();
                if value.is_empty() || !GitGraphNamedOperation::Branch.valid_name(&value) {
                    attempted.set(true);
                    let _ = owner.update(cx, |_, cx| cx.notify());
                    return false;
                }
                let _ = owner.update(cx, |view, cx| {
                    if view.workspace_generation == generation { answer(view, value, note, cx); }
                });
                true
            })
        };
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) { window.focus(&name.read(cx).focus_handle(cx), cx); }
            let error = attempted.get().then(|| {
                let value = name.read(cx).query().trim().to_owned();
                if value.is_empty() { Some(tr(locale, "{label} is required").replace("{label}", &label)) }
                else if !GitGraphNamedOperation::Branch.valid_name(&value) { Some(tr(locale, "This name is not valid in Git.")) }
                else { None }
            }).flatten();
            let field = |label: String, input: Entity<QuickOpenInput>| div().flex().flex_col().gap_1()
                .child(div().text_xs().text_color(rgb(MUTED)).child(label)).child(input);
            let cancel_input = name.clone();
            let (enter, click) = (submit.clone(), submit.clone());
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(260., 420.);
            dialog.title(tr(locale, prompt.title)).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(move |_, window, cx| enter(window, cx))
                .on_cancel(move |_, window, cx| cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx)))
                .child(div().id("graph-name-prompt").flex().flex_col().gap_3().p_2()
                    .child(field(label.clone(), name.clone())
                        .children(error.map(|error| div().text_xs().text_color(rgb(AGENT_BLOCKED)).child(error))))
                    .children(message.clone().map(|input| field(tr(locale, "Message (Optional)"), input)))
                    .child(div().flex().justify_end().gap_2()
                        .child(native_components::action_button("graph-name-cancel", tr(locale, "Cancel"), false, false)
                            .on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(native_components::action_button("graph-name-submit", tr(locale, prompt.action), true, false)
                            .on_click(move |_, window, cx| { if click(window, cx) { window.close_dialog(cx); } }))))
        });
        cx.notify();
    }

    pub(super) fn prompt_graph_branch(&mut self, target: GraphCommitTarget, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = NamePrompt { title: "Create Branch Here", label: "Branch Name", action: "Create Branch", initial: String::new(), message: false };
        self.open_graph_name_prompt(prompt, Rc::new(move |view, name, _, cx| {
            view.run_named_graph_operation(&target, GraphOperation::CreateBranch { name, commit: target.source.commit_oid.clone() }, cx);
        }), window, cx);
    }

    pub(super) fn prompt_graph_tag(&mut self, target: GraphCommitTarget, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = NamePrompt { title: "Add Tag", label: "Tag Name", action: "Add Tag", initial: String::new(), message: true };
        self.open_graph_name_prompt(prompt, Rc::new(move |view, name, message, cx| {
            view.run_named_graph_operation(&target, GraphOperation::AddTag { name, message, commit: target.source.commit_oid.clone() }, cx);
        }), window, cx);
    }

    pub(super) fn prompt_graph_rename(&mut self, target: GraphCommitTarget, from: String, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = NamePrompt { title: "Rename Branch", label: "Branch Name", action: "Rename", initial: from.clone(), message: false };
        self.open_graph_name_prompt(prompt, Rc::new(move |view, to, _, cx| {
            if to != from { view.run_named_graph_operation(&target, GraphOperation::RenameBranch { from: from.clone(), to }, cx); }
        }), window, cx);
    }

    /// `name` proposes the local name of a remote branch.
    pub(super) fn prompt_graph_worktree(&mut self, source: WorkspaceBranch, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = NamePrompt { title: "Create Worktree", label: "Branch Name", action: "Create Worktree", initial: name, message: false };
        self.open_graph_name_prompt(prompt, Rc::new(move |view, branch, _, cx| view.open_branch_in_new_workspace(branch, source.clone(), cx)), window, cx);
    }

    fn run_named_graph_operation(&mut self, target: &GraphCommitTarget, operation: GraphOperation, cx: &mut Context<Self>) {
        let Some(repository) = target.reviewed_repository().filter(|_| target.same_repository(self)) else {
            self.model.set_error_status(tr(self.settings_menu_locale, "The repository changed; refresh commits and try again"));
            cx.notify();
            return;
        };
        self.run_git_action(GitUiAction::Graph { repository, guard: target.source.reference.clone(), operation }, cx);
    }

    /// Add a workspace to the project this workspace belongs to.
    pub(super) fn open_branch_in_new_workspace(&mut self, branch: String, source: WorkspaceBranch, cx: &mut Context<Self>) {
        let current = self.model.root().to_path_buf();
        let project = self.runtime_catalog.as_ref().and_then(|catalog| {
            let workspace = catalog.workspaces.iter().find(|workspace| workspace.path == current)?;
            catalog.projects.iter().find(|project| project.id == workspace.project_id).map(|project| project.root.clone())
        });
        self.create_workspace_for_branch(project.unwrap_or(current), branch, source, None, cx);
    }

    pub(super) fn create_workspace_for_branch(
        &mut self, root: PathBuf, branch: String, source: WorkspaceBranch, dialog: Option<gpui::AnyWindowHandle>, cx: &mut Context<Self>,
    ) {
        if self.worktree_busy || self.mcp_workspace_create_busy {
            self.model.set_status("Finish other worktree operations first");
            cx.notify();
            return;
        }
        let registered = self.runtime_catalog.as_ref()
            .and_then(|catalog| catalog.projects.iter().find(|project| project.root == root))
            .map(|project| project.id.clone());
        if self.runtime_bridge.is_some() && self.runtime_catalog.is_none() {
            self.model.set_status("Cannot verify Classic registry; refresh projects before creating a Worktree");
            cx.notify();
            return;
        }
        if registered.is_some() && matches!(source, WorkspaceBranch::New { source: None }) {
            self.model.set_status("Source branch is required");
            self.worktree_error = Some("Source branch is required".into());
            cx.notify();
            return;
        }
        let bridge = self.runtime_bridge.clone();
        let generation = self.workspace_generation;
        self.worktree_busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let existing = source.prepare(&root, &branch)?;
                let start = match &source {
                    WorkspaceBranch::New { source } => source.as_deref(),
                    _ => None,
                };
                if let Some(project_id) = registered {
                    let bridge = bridge.ok_or("Classic Host required for managed worktree")?;
                    bridge.create_managed_workspace(&project_id, &root, &branch, existing, start)
                } else {
                    WorktreeManager::discover(&root)
                        .and_then(|manager| match start {
                            _ if existing => manager.create_existing(&branch),
                            Some(start) => manager.create_from(&branch, start),
                            None => manager.create(&branch),
                        })
                }.map_err(|error| error.to_string())
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation { return; }
                view.worktree_busy = false;
                match result {
                    Ok(path) => {
                        if let Some(dialog) = dialog.filter(|_| view.sidebar_options_modal_open && view.worktree_create_root.is_some()) {
                            view.sidebar_options_modal_open = false;
                            let _ = dialog.update(cx, |_, window, cx| window.close_dialog(cx));
                        }
                        view.worktree_create_input = None;
                        view.worktree_create_root = None;
                        view.worktree_create_from_existing = false;
                        view.switch_workspace(path.clone(), cx);
                        view.refresh_worktrees(cx);
                        view.auto_open_created_workspace(&path, cx);
                    }
                    Err(error) => {
                        view.model.set_status(format!("Could not create the worktree: {error}"));
                        view.worktree_error = Some(error);
                        view.refresh_git_histories(cx);
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    pub(super) fn copy_graph_text(&mut self, label: &'static str, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(value));
        let locale = self.settings_menu_locale;
        self.model.set_success_status(fill(locale, "{label} copied", &[("label", &tr(locale, label))]));
        cx.notify();
    }

    /// The status bar asks the same questions as the Graph, without a Graph row.
    pub(super) fn request_status_branch_deletion(
        &mut self, deletion: StatusBranchDeletion, name: String, force: bool, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) || self.git_action_busy { return; }
        let operation = GraphOperation::DeleteBranch { name: name.clone(), force };
        let locale = self.settings_menu_locale;
        let Some(question) = confirmation(locale, &operation, "", "") else { return; };
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, deletion, name, operation) = (owner.clone(), deletion.clone(), name.clone(), operation.clone());
            dialog.title(question.title.clone()).width(px(420.))
                .description(div().min_w_0().text_sm().child(question.body.clone()))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, question.action),
                    true,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.git_action_busy { return; }
                        if view.workspace_generation != deletion.generation || view.git_scope() != deletion.repository {
                            view.model.set_error_status(tr(view.settings_menu_locale, "The repository changed; refresh commits and try again"));
                            cx.notify();
                            return;
                        }
                        view.git_force_delete_pending = (!force).then(|| (BranchDeletionOrigin::StatusBar(deletion.clone()), name.clone(), false));
                        view.run_git_action(GitUiAction::Graph {
                            repository: deletion.repository.clone(), guard: deletion.guard.clone(), operation: operation.clone(),
                        }, cx);
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
        cx.notify();
    }

    /// Git refused to delete an unmerged branch: offer Classic's second step.
    pub(super) fn ask_forced_branch_deletion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.git_force_delete_pending.as_ref().is_some_and(|(_, _, refused)| *refused) { return; }
        let Some((origin, name, _)) = self.git_force_delete_pending.take() else { return; };
        let owner = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = owner.update(cx, |view, cx| match origin {
                BranchDeletionOrigin::Graph(target) => {
                    view.request_graph_operation(target, GraphOperation::DeleteBranch { name, force: true }, window, cx);
                }
                BranchDeletionOrigin::StatusBar(deletion) => view.request_status_branch_deletion(deletion, name, true, window, cx),
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_actions_classic_confirms_ask_first() {
        let ask = |operation: GraphOperation| confirmation(UiLocale::English, &operation, "Fix it", "main");
        let commit = "0123456789abcdef".to_owned();
        assert!(ask(GraphOperation::CherryPick { commit: commit.clone() }).is_none());
        assert!(ask(GraphOperation::PushBranch { name: "x".into() }).is_none());
        assert!(ask(GraphOperation::PushTag { name: "x".into() }).is_none());
        let drop = ask(GraphOperation::Drop { commit: commit.clone() }).unwrap();
        assert!(drop.destructive && drop.body.starts_with("Removes 0123456 \"Fix it\""));
        let reset = |mode| ask(GraphOperation::Reset { commit: commit.clone(), mode }).unwrap().destructive;
        assert!(reset(GraphResetMode::Hard) && !reset(GraphResetMode::Mixed) && !reset(GraphResetMode::Soft));
    }

    #[test]
    fn merging_names_the_commit_or_the_branch() {
        let ask = |reference: &str, label: &str| {
            confirmation(UiLocale::English, &GraphOperation::Merge { reference: reference.into(), label: label.into() }, "", "main").unwrap()
        };
        assert_eq!(ask("0123456789", "0123456").body, "Merge 0123456 into main?");
        assert_eq!(ask("topic", "topic").title, "Merge topic into main?");
        assert_eq!(confirmation(UiLocale::English, &GraphOperation::DeleteRemote { name: "origin/feat/a".into() }, "", "main").unwrap().title,
            "Delete feat/a on origin?");
    }

    #[test]
    fn every_question_is_translated() {
        let commit = "0123456789".to_owned();
        for operation in [
            GraphOperation::Checkout { commit: commit.clone() }, GraphOperation::Revert { commit: commit.clone() },
            GraphOperation::Drop { commit: commit.clone() },
            GraphOperation::Reset { commit: commit.clone(), mode: GraphResetMode::Soft },
            GraphOperation::Reset { commit: commit.clone(), mode: GraphResetMode::Mixed },
            GraphOperation::Reset { commit: commit.clone(), mode: GraphResetMode::Hard },
            GraphOperation::Rebase { onto: commit.clone(), label: "0123456".into() }, GraphOperation::Rebase { onto: "b".into(), label: "topic".into() },
            GraphOperation::Merge { reference: commit.clone(), label: "0123456".into() }, GraphOperation::Merge { reference: "b".into(), label: "topic".into() },
            GraphOperation::DeleteBranch { name: "b".into(), force: false }, GraphOperation::DeleteBranch { name: "b".into(), force: true },
            GraphOperation::DeleteRemote { name: "origin/b".into() }, GraphOperation::DeleteTag { name: "b".into() }, GraphOperation::DiscardAll,
        ] {
            let english = confirmation(UiLocale::English, &operation, "s", "main").unwrap();
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                let question = confirmation(locale, &operation, "s", "main").unwrap();
                assert_ne!(question.title, english.title, "{operation:?}");
                assert_ne!(question.body, english.body, "{operation:?}");
                // "Rebase" is a Git term that Classic keeps in Chinese.
                assert!(question.action == "Rebase" || tr(locale, question.action) != question.action);
                assert!(!question.body.contains('{') && !question.title.contains('{'));
            }
        }
    }
}
