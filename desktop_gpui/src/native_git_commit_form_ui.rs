//! Classic's Source Control header: toolbar, merge banner, commit form with its
//! split primary button, and the one-line repository summary.

use super::*;
use crate::native_ui_icons::menu_icon;
use alera_gpui_desktop::git_sidebar_layout::folder_keys;
use alera_gpui_desktop::git_inspect::GitChangeRow;
use alera_gpui_desktop::visual_tokens::{ACCENT, FAINT};
use gpui_kit::component::input::{Textarea, TextareaState};

/// Classic's `onAccent`: text on the light primary button.
const ON_ACCENT: u32 = 0x181818;
const PRIMARY_HEIGHT: f32 = 28.0;

type MenuEntry = (&'static str, UiIcon, GitSourceControlMenuAction, bool);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SourceControlMenuState {
    has_data: bool,
    has_staged: bool,
    has_conflicts: bool,
    merge_in_progress: bool,
    has_head_commit: bool,
    has_upstream: bool,
    can_publish: bool,
    can_stage: bool,
    can_discard: bool,
    can_stash: bool,
    has_stashes: bool,
}

impl SourceControlMenuState {
    fn read(snapshot: Option<&GitSnapshot>, rows: &[GitChangeRow]) -> Self {
        let Some(snapshot) = snapshot else { return Self::default() };
        let any = |area| rows.iter().any(|row| row.area == area);
        Self {
            has_data: true,
            has_staged: any(GitChangeArea::Staged),
            has_conflicts: any(GitChangeArea::Conflicts),
            merge_in_progress: snapshot.merge_in_progress,
            has_head_commit: snapshot.has_head_commit,
            has_upstream: snapshot.upstream_configured,
            can_publish: !snapshot.upstream_configured && snapshot.has_head_commit
                && !snapshot.branch.is_empty() && snapshot.branch != "HEAD" && !snapshot.branch.starts_with('('),
            can_stage: rows.iter().any(|row| row.can_stage()),
            can_discard: any(GitChangeArea::Changes) || any(GitChangeArea::Untracked),
            can_stash: any(GitChangeArea::Changes) || any(GitChangeArea::Staged),
            has_stashes: snapshot.has_stashes,
        }
    }

    /// Same groups, order and labels as Classic Source Control. Unavailable
    /// actions stay visible and disabled.
    fn groups(self) -> Vec<Vec<MenuEntry>> {
        use GitSourceControlMenuAction as Action;
        let commit = if self.merge_in_progress && !self.has_conflicts { "Complete Merge" } else { "Commit" };
        let clean = self.has_data && !self.has_conflicts;
        let staged = self.has_staged && clean;
        vec![
            vec![
                (commit, UiIcon::GitCommit, Action::Commit, (self.has_staged || self.merge_in_progress) && clean),
                ("Commit & Push", UiIcon::GitPush, Action::CommitPush, staged),
                ("Commit & Sync", UiIcon::GitRefresh, Action::CommitSync, staged && self.has_upstream),
                ("Commit Amend", UiIcon::GitCommit, Action::Amend, staged && self.has_head_commit),
            ],
            vec![
                ("Stage All", UiIcon::GitStage, Action::StageAll, self.can_stage),
                ("Unstage All", UiIcon::GitUnstage, Action::UnstageAll, self.has_staged),
                ("Discard All", UiIcon::GitDiscard, Action::DiscardAll, self.can_discard),
            ],
            vec![
                ("Fetch", UiIcon::GitFetch, Action::Fetch, self.has_data),
                ("Pull", UiIcon::GitPull, Action::Pull, self.has_data),
                ("Push", UiIcon::GitPush, Action::Push, clean),
                ("Sync", UiIcon::GitRefresh, Action::Sync, clean && self.has_upstream),
                ("Publish Branch", UiIcon::Publish, Action::PublishBranch, self.can_publish),
            ],
            vec![
                ("Stash", UiIcon::Stash, Action::StashSave, self.can_stash),
                ("Stash Pop", UiIcon::StashPop, Action::StashApply, self.has_stashes),
            ],
        ]
    }
}

fn primary_face(action: Option<GitPrimaryAction>, completing_merge: bool) -> (&'static str, UiIcon) {
    match action {
        Some(GitPrimaryAction::Commit) if completing_merge => ("Complete Merge", UiIcon::GitCommit),
        Some(GitPrimaryAction::Commit) => ("Commit", UiIcon::GitCommit),
        Some(GitPrimaryAction::StageAll) => ("Stage All", UiIcon::GitStage),
        Some(GitPrimaryAction::PublishBranch) => ("Publish Branch", UiIcon::Publish),
        Some(GitPrimaryAction::Pull) => ("Pull", UiIcon::GitPull),
        Some(GitPrimaryAction::Push) => ("Push", UiIcon::GitPush),
        Some(GitPrimaryAction::Sync) => ("Sync", UiIcon::GitRefresh),
        Some(GitPrimaryAction::Fetch) | None => ("Fetch", UiIcon::GitFetch),
    }
}

impl GitUiAction {
    /// The last part of Classic's summary line while this action runs.
    pub(super) fn progress_label(&self) -> Option<&'static str> {
        Some(match self {
            Self::StageMany(_) => "staging",
            Self::UnstageMany(_) => "unstaging",
            Self::Discard(_) => "discarding",
            Self::Commit(_) => "committing",
            Self::CommitPush(_) => "committing and pushing",
            Self::CommitSync(_) => "committing and syncing",
            Self::Amend(_) => "amending",
            Self::Fetch => "fetching",
            Self::Pull | Self::PullSelected(_) => "pulling",
            Self::PushUpstream | Self::PushSelected(_) | Self::PublishBranch => "pushing",
            Self::Sync => "syncing",
            Self::StashSave => "stashing",
            Self::StashReviewed(..) => "popping stash",
            Self::SwitchBranch(_) => "checking out",
            Self::Graph { operation, .. } => operation.progress_label(),
            _ => return None,
        })
    }
}

impl Workbench {
    /// A background refresh keeps the list usable; only the first read and a
    /// running Git action block it.
    pub(super) fn git_panel_busy(&self) -> bool {
        self.git_action_busy || self.git_loading && self.git_snapshot.is_none()
    }

    pub(super) fn render_git_toolbar(&self, rows: &[GitChangeRow], cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let busy = self.git_panel_busy();
        let tree = self.git_sidebar_options.view == GitSidebarViewMode::Tree;
        let by_area = self.git_sidebar_options.grouping == GitSidebarGroupMode::ByArea;
        let collapsed = self.git_sidebar_all_groups_collapsed();
        let state = SourceControlMenuState::read(self.git_snapshot.as_ref(), rows);
        let generating = self.git_ai_generate_loading || self.git_ai_prompt_loading;
        let can_generate = !busy && state.has_staged && !state.has_conflicts;
        let ai_tooltip = tr(locale, if generating {
            "Stop generating commit message"
        } else if state.has_conflicts {
            "Resolve merge conflicts before generating a commit message"
        } else if state.has_data && !state.has_staged {
            "Stage changes before generating a commit message"
        } else {
            "Generate commit message with AI"
        });
        div().px_2().pt_2().pb_1().flex().items_center().flex_shrink_0()
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.0))
                .font_weight(gpui::FontWeight::MEDIUM).child(tr(locale, "Source Control")))
            .child(div().id("git-source-control-actions-scroll").min_w_0().flex().items_center().gap(px(2.0)).overflow_x_scroll()
                .child(icon_button("git-open-all-changes", UiIcon::GitCompare, tr(locale, "All Changes"), false)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.open_git_all_changes_diff(cx))))
                .child(icon_button("git-toggle-view", if tree { UiIcon::List } else { UiIcon::Graph },
                    tr(locale, if tree { "Show Flat List" } else { "Show Tree" }), false)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_git_sidebar_view(cx))))
                .child(icon_button("git-toggle-group", if by_area { UiIcon::GridView } else { UiIcon::Outline },
                    tr(locale, if by_area { "Show All Changes" } else { "Group By Staged State" }), false)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_git_sidebar_group(cx))))
                .child(icon_button("git-collapse-all", if collapsed { UiIcon::ExpandAll } else { UiIcon::CollapseAll },
                    tr(locale, if collapsed { "Expand All" } else { "Collapse All" }), false)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_git_sidebar_collapse_all(cx))))
                // A refresh while Git is busy queues a trailing scan.
                .child(icon_button("git-refresh", UiIcon::GitRefresh, tr(locale, "Refresh"), false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_git(cx);
                        this.refresh_git_histories(cx);
                    })))
                .child(icon_button("git-ai-commit-shortcut", if generating { UiIcon::Stop } else { UiIcon::Sparkles },
                    ai_tooltip, false)
                    .disabled(!generating && !can_generate)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run_git_source_control_menu_action(GitSourceControlMenuAction::AiCommitMessage, window, cx);
                    }))))
            .into_any_element()
    }

    pub(super) fn render_git_merge_banner(&self, rows: &[GitChangeRow], cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let locale = self.settings_menu_locale;
        let conflict = rows.iter().find(|row| row.area == GitChangeArea::Conflicts).map(|row| row.relative.clone());
        let merging = self.git_snapshot.as_ref().is_some_and(|snapshot| snapshot.merge_in_progress);
        if conflict.is_none() && !merging {
            return None;
        }
        let accent = if conflict.is_some() { AGENT_WAITING } else { AGENT_DONE };
        let busy = self.git_panel_busy();
        let button = |id: &'static str, label: &str, primary: bool| {
            native_components::action_button(id, tr(locale, label), primary, false).small().disabled(busy)
        };
        Some(div().id("git-current-merge-conflicts").flex_shrink_0().mx_2().my_1().p_2()
            .rounded_md().border_1().border_color(rgb(accent)).bg(rgb(ELEVATED))
            .flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(icon(UiIcon::GitMerge, 15.0, accent))
                .child(div().min_w_0().flex_1().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr(locale, "Merge in Progress"))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, if conflict.is_some() {
                "Merge conflicts must be resolved before committing."
            } else {
                "All merge conflicts are resolved. Commit to complete the merge."
            })))
            .child(div().flex().flex_wrap().items_center().gap_1()
                .when_some(conflict.clone(), |row, relative| row
                    .child(button("git-open-merge-resolver", "Resolve Merge Conflicts", true)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let target = this.git_snapshot.as_ref().map(|snapshot| snapshot.branch.clone());
                            this.open_merge_conflict_resolution_dialog(None, target, window, cx);
                        })))
                    .child(button("git-compare-conflict-tab", "Compare in Tab", false)
                        .on_click(cx.listener(move |this, _, _, cx| this.open_index_git_conflict(relative.clone(), cx)))))
                .when(conflict.is_none(), |row| row
                    .child(button("git-complete-merge-banner", "Complete Merge", true)
                        .on_click(cx.listener(|this, _, _, cx| this.complete_merge_from_source_control(cx)))))
                .child(button("git-abort-merge-banner", "Abort Merge", false)
                    .on_click(cx.listener(|this, _, window, cx| this.confirm_abort_merge(window, cx)))))
            .into_any_element())
    }

    pub(super) fn render_git_commit_form(&self, rows: &[GitChangeRow], cx: &mut Context<Self>) -> gpui::AnyElement {
        let generating = self.git_ai_generate_loading || self.git_ai_prompt_loading;
        let locale = self.settings_menu_locale;
        div().id("git-commit-controls").flex_shrink_0().px_2().pt_1().pb_2().flex().flex_col().gap_2()
            .child(div().id("git-commit-message-field").relative().w_full().min_w_0()
                .child(self.git_commit_input.clone())
                .when(generating, |field| field.child(
                    div().id("git-commit-generating").absolute().inset_0().occlude().rounded_md()
                        .bg(gpui::rgba(0x00000099)).flex().items_center().justify_center()
                        .child(div().px_3().py_2().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(ELEVATED))
                            .flex().items_center().gap_2().text_xs().text_color(rgb(MUTED))
                            .child(crate::native_spinner::Spinner::new().small())
                            .child(tr(locale, "Generating with AI")))
                )))
            .children(self.render_local_dictation(native_local_dictation_ui::DictationOwner::CommitMessage, cx))
            .child(self.render_git_primary_button(rows, cx))
            .children(self.git_repository_summary().map(|summary| {
                let detail = summary.clone();
                div().id("git-repository-status").min_w_0().pt_1().text_size(px(11.0)).text_color(rgb(FAINT)).truncate()
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window, cx))
                    .child(summary)
            }))
            .into_any_element()
    }

    /// `branch · upstream · ahead N · behind N · conflicts · running action`.
    fn git_repository_summary(&self) -> Option<String> {
        let locale = self.settings_menu_locale;
        let Some(snapshot) = &self.git_snapshot else {
            return self.git_error.as_ref().map(|error| error.replace(['\r', '\n'], " "));
        };
        let count = |label: &str, count: usize| tr(locale, label).replace("{count}", &count.to_string());
        let mut parts = vec![snapshot.branch.clone()];
        if let Some(upstream) = &snapshot.upstream {
            parts.push(upstream.name.clone());
            if upstream.ahead > 0 { parts.push(count("ahead {count}", upstream.ahead)); }
            if upstream.behind > 0 { parts.push(count("behind {count}", upstream.behind)); }
        }
        if snapshot.visible_rows("").iter().any(|row| row.area == GitChangeArea::Conflicts) {
            parts.push(tr(locale, "conflicts"));
        } else if snapshot.merge_in_progress {
            parts.push(tr(locale, "merging"));
        }
        if snapshot.truncated {
            parts.push(count("first {count} files", snapshot.changed_files.len()));
        }
        if let Some(action) = self.git_action_progress.filter(|_| self.git_action_busy) {
            parts.push(tr(locale, action));
        }
        Some(parts.join(" · "))
    }

    fn render_git_primary_button(&self, rows: &[GitChangeRow], cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let busy = self.git_panel_busy();
        let state = SourceControlMenuState::read(self.git_snapshot.as_ref(), rows);
        // The previous metadata stays on screen until a refresh replaces it,
        // so the label does not flicker. A click always checks it again.
        let action = status_first_primary_action(
            self.git_snapshot.as_ref(), self.git_commit_input.read(cx).query(), busy,
            self.git_metadata_queue.ready() || state.has_upstream,
        );
        let (label, glyph) = primary_face(action, state.merge_in_progress && !state.has_conflicts);
        let label = tr(locale, label);
        let editor = self.settings_extra_values.get("editor.externalEditor").and_then(serde_json::Value::as_str)
            .and_then(|editor| match editor { "zed" => Some("Zed"), "vscode" => Some("VS Code"), _ => None });
        let can_open = rows.iter().any(|row| row.area != GitChangeArea::Conflicts);
        let owner = cx.entity().downgrade();
        let light = |color: u32| gpui::Hsla::from(rgb(color));
        let face = gpui_kit::component::button::ButtonCustomVariant::new(cx)
            .color(light(ACCENT)).foreground(light(ON_ACCENT)).hover(light(0xF0F0F0)).active(light(0xD0D0D0));
        div().w_full().h(px(PRIMARY_HEIGHT)).flex().items_center().rounded_md().overflow_hidden().bg(rgb(ACCENT))
            .when(busy, |row| row.opacity(0.38))
            .child(Button::new("git-primary-action").custom(face).compact()
                .rounded(gpui_kit::component::button::ButtonRounded::None)
                .flex_1().min_w_0().h(px(PRIMARY_HEIGHT))
                .accessibility_label(label.clone())
                .child(div().min_w_0().flex().items_center().justify_center().gap_2()
                    .child(icon(glyph, 15.0, ON_ACCENT))
                    .child(div().min_w_0().truncate().text_size(px(13.0)).child(label)))
                .on_click(cx.listener(move |this, _, _, cx| if !busy { this.run_classic_primary_git_action(cx) })))
            .child(div().w(px(1.0)).h(px(18.0)).flex_shrink_0().bg(gpui::rgba(0x1818182E)))
            .child(Button::new("git-commit-options").custom(face).compact()
                .rounded(gpui_kit::component::button::ButtonRounded::None)
                .w(px(34.0)).h(px(PRIMARY_HEIGHT)).flex_shrink_0()
                .tooltip(tr(locale, "Source Control Actions"))
                .child(icon(UiIcon::ChevronDown, 17.0, ON_ACCENT))
                .dropdown_menu(move |mut menu, _, _| {
                    let item = |label: String, glyph: UiIcon, action: GitSourceControlMenuAction, available: bool| {
                        let owner = owner.clone();
                        PopupMenuItem::new(label).icon(menu_icon(glyph)).disabled(busy || !available)
                            .on_click(move |_, window, cx| {
                                let owner = owner.clone();
                                window.defer(cx, move |window, cx| {
                                    let _ = owner.update(cx, |view, cx| {
                                        view.run_git_source_control_menu_action(action, window, cx);
                                    });
                                });
                            })
                    };
                    for (index, group) in state.groups().into_iter().enumerate() {
                        if index > 0 { menu = menu.separator(); }
                        if let (2, Some(editor)) = (index, editor) {
                            menu = menu.item(item(tr(locale, &format!("Open Changes in {editor}")), UiIcon::External,
                                GitSourceControlMenuAction::OpenChangesExternally, can_open)).separator();
                        }
                        for (label, glyph, action, available) in group {
                            menu = menu.item(item(tr(locale, label), glyph, action, available));
                        }
                    }
                    menu
                })
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.native_popup_menu_open = *open;
                    cx.notify();
                })))
            .into_any_element()
    }

    pub(super) fn confirm_abort_merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.git_action_busy || window.has_active_dialog(cx) {
            return;
        }
        let locale = self.settings_menu_locale;
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            dialog.title(tr(locale, "Abort Merge?")).width(px(420.))
                .description(tr(locale, "Aborting restores the repository to its pre-merge state."))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Abort Merge"),
                    true,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation == generation { view.abort_merge_from_source_control(cx); }
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    /// Classic edits the message of the last commit in its own dialog.
    pub(super) fn open_git_amend_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.git_action_busy || window.has_active_dialog(cx) {
            return;
        }
        let message = match GitActions::open(self.git_root()).and_then(|git| git.head_message()) {
            Ok(message) => message,
            Err(error) => {
                self.git_action_status = format!("Git operation refused: {error}");
                cx.notify();
                return;
            }
        };
        let locale = self.settings_menu_locale;
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let field = cx.new(|cx| TextareaState::new(window, cx)
            .placeholder(tr(locale, "Message")).default_value(message.trim().to_owned()).rows(6));
        field.update(cx, |field, cx| field.focus(window, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            let submit_owner = owner.clone();
            let submit_field = field.clone();
            dialog.title(tr(locale, "Amend Commit")).width(px(460.))
                .child(Textarea::new(&field))
                .footer(div().flex().justify_end().gap_2()
                    .child(native_components::action_button("git-amend-cancel", tr(locale, "Cancel"), false, false)
                        .on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(native_components::action_button("git-amend-submit", tr(locale, "Amend"), true, false)
                        .on_click(move |_, window, cx| {
                            let message = submit_field.read(cx).value().trim().to_owned();
                            let _ = submit_owner.update(cx, |view, cx| {
                                if view.workspace_generation == generation { view.amend_git_head(message, cx); }
                            });
                            window.close_dialog(cx);
                        })))
        });
    }

    fn amend_git_head(&mut self, message: String, cx: &mut Context<Self>) {
        match GitActions::open(self.git_root()).and_then(|git| git.preview_amend_commit(&message)) {
            Ok(plan) => self.run_git_action(GitUiAction::Amend(plan), cx),
            Err(error) => {
                self.git_action_status = format!("Git operation refused: {error}");
                cx.notify();
            }
        }
    }

    /// Everything a full Collapse All closes, for the current grouping.
    pub(super) fn git_collapsible_groups(&self) -> (Vec<SectionKey>, std::collections::BTreeSet<FolderKey>) {
        let all = self.git_snapshot.as_ref().map(|snapshot| snapshot.visible_rows("")).unwrap_or_default();
        let grouping = self.git_sidebar_options.grouping;
        (section_keys(grouping, &all), folder_keys(grouping, &all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(state: SourceControlMenuState) -> Vec<(&'static str, bool)> {
        state.groups().into_iter().flatten().map(|(label, _, _, available)| (label, available)).collect()
    }

    #[test]
    fn the_action_menu_follows_classic_order() {
        let classic = include_str!("../../lib/src/features/workbench/presentation/workspace_git_diff_panel_toolbar.dart");
        let menu = classic.split_once("List<PopupMenuEntry<_SourceControlMenuAction>> _menuEntries(").unwrap().1;
        let mut offset = 0;
        for (label, _) in labels(SourceControlMenuState::default()) {
            let found = menu[offset..].find(&format!("'{label}'"))
                .unwrap_or_else(|| panic!("Classic does not list {label} in this order"));
            offset += found + 1;
        }
    }

    #[test]
    fn unavailable_actions_are_disabled_as_in_classic() {
        assert!(labels(SourceControlMenuState::default()).iter().all(|(_, available)| !available));
        let conflicted = SourceControlMenuState {
            has_data: true, has_staged: true, has_conflicts: true, has_upstream: true, ..Default::default()
        };
        let available = |state, wanted: &str| labels(state).iter().any(|(label, on)| *label == wanted && *on);
        for blocked in ["Commit", "Commit & Push", "Push", "Sync"] {
            assert!(!available(conflicted, blocked), "{blocked}");
        }
        assert!(available(conflicted, "Pull") && available(conflicted, "Fetch"));
        let merged = SourceControlMenuState { has_data: true, merge_in_progress: true, ..Default::default() };
        assert!(available(merged, "Complete Merge"));
    }

    #[test]
    fn an_unknown_primary_action_reads_as_fetch() {
        assert_eq!(primary_face(None, false).0, "Fetch");
        assert_eq!(primary_face(Some(GitPrimaryAction::Commit), true).0, "Complete Merge");
        assert_eq!(primary_face(Some(GitPrimaryAction::Pull), false).0, "Pull");
    }
}
