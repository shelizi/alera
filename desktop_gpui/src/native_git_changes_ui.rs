//! Classic's Source Control change list: group headers, folders and files with
//! their inline Stage, Unstage and Discard actions, and the context menus.

use super::*;
use crate::native_ui_icons::menu_icon;
use alera_gpui_desktop::git_sidebar_layout::{
    change_actions, filter_match_ranges, folder_actions, GitChangeActions, GitDiscardSelection,
};
use alera_gpui_desktop::git_inspect::GitChangeRow;
use alera_gpui_desktop::visual_tokens::FAINT;
use crate::native_external_editor_ui::SelectedExternalEditorTarget;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

/// Classic's `accentSubtle`.
const SELECTED_ROW: u32 = 0xE0E0E01A;
const ROW_HEIGHT: f32 = 28.0;
const INDENT: f32 = 12.0;
/// Room for two 28px actions, reserved so that names and counts line up.
const ACTIONS_WIDTH: f32 = 58.0;

/// One rendered projection of the current snapshot and filter.
pub(super) struct GitChangesList {
    pub(super) entries: Vec<GitSidebarEntry>,
    pub(super) visible: Arc<Vec<GitSidebarSelectionItem>>,
    pub(super) all: Vec<GitChangeRow>,
    pub(super) filter: String,
    /// What a drag of the current selection carries.
    pub(super) drag_paths: Arc<Vec<PathBuf>>,
}

pub(super) fn group_label(section: Option<GitChangeArea>) -> &'static str {
    match section {
        None => "Changes",
        Some(GitChangeArea::Conflicts) => "Merge Conflicts",
        Some(GitChangeArea::Staged) => "Staged",
        Some(GitChangeArea::Changes) => "Unstaged",
        Some(GitChangeArea::Untracked) => "Untracked",
    }
}

pub(super) fn status_letter(label: &'static str) -> (&'static str, u32) {
    match label {
        "A" => ("A", AGENT_DONE),
        "?" => ("U", AGENT_DONE),
        "D" => ("D", AGENT_BLOCKED),
        "!" => ("!", AGENT_WAITING),
        label => (label, AGENT_WAITING),
    }
}

fn highlighted_name(text: String, filter: &str) -> gpui::StyledText {
    let ranges = filter_match_ranges(&text, filter).unwrap_or_default();
    let style = gpui::HighlightStyle {
        color: Some(rgb(TEXT).into()),
        background_color: Some(gpui::rgba(SELECTED_ROW).into()),
        font_weight: Some(gpui::FontWeight::BOLD),
        ..Default::default()
    };
    gpui::StyledText::new(text).with_highlights(ranges.into_iter().map(|range| (range, style)))
}

fn menu_entry(
    locale: UiLocale, label: &str, icon: UiIcon, enabled: bool,
    run: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> PopupMenuItem {
    PopupMenuItem::new(tr(locale, label)).icon(menu_icon(icon)).disabled(!enabled)
        .on_click(move |_, window, cx| run(window, cx))
}

impl Workbench {
    fn visible_git_items(&self, cx: &gpui::App) -> Vec<GitSidebarSelectionItem> {
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        self.git_snapshot.as_ref()
            .map(|snapshot| layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_items())
            .unwrap_or_default()
    }

    /// The files an action on `row` covers: the whole selection when the row is
    /// part of it, across groups, otherwise only that row.
    fn git_rows_for_action(&self, row: &GitChangeRow, cx: &gpui::App) -> Vec<GitChangeRow> {
        let visible = self.visible_git_items(cx);
        let shown = |row: &GitChangeRow| visible.iter().any(|item| matches!(item, GitSidebarSelectionItem::File(file) if file == row));
        if !shown(row) {
            return Vec::new();
        }
        if !self.git_selected_changes.contains(row) {
            return vec![row.clone()];
        }
        self.git_selected_changes.iter().filter(|row| shown(row)).cloned().collect()
    }

    pub(super) fn run_git_change_actions(
        &mut self, actions: GitChangeActions, action: GitChangeMenuAction, target: String,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        match action {
            GitChangeMenuAction::Stage if !actions.stage.is_empty() => {
                self.run_git_action(GitUiAction::StageMany(actions.stage), cx);
            }
            GitChangeMenuAction::Unstage if !actions.unstage.is_empty() => {
                self.run_git_action(GitUiAction::UnstageMany(actions.unstage), cx);
            }
            GitChangeMenuAction::Discard => self.confirm_git_discard(actions.discard, target, window, cx),
            _ => {
                self.git_action_status = "Git change list changed; refresh before continuing".into();
                cx.notify();
            }
        }
    }

    /// Classic asks once in a dialog. The text also names the Recycle Bin,
    /// because untracked files stay recoverable here.
    pub(super) fn confirm_git_discard(
        &mut self, selection: GitDiscardSelection, target: String, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.git_action_busy || selection.is_empty() || window.has_active_dialog(cx) {
            return;
        }
        let locale = self.settings_menu_locale;
        let title = tr(locale, if target.is_empty() { "Discard All Changes?" } else { "Discard Changes?" });
        let count = selection.len();
        let scope = match (count, target.is_empty()) {
            (_, true) => tr(locale, "This discards {count} unstaged and untracked file(s) in this workspace."),
            (1, _) => tr(locale, "This discards the changes in \"{target}\"."),
            _ => tr(locale, "This discards {count} unstaged and untracked file(s) in \"{target}\"."),
        }.replace("{count}", &count.to_string()).replace("{target}", &target);
        let mut effects = Vec::new();
        if !selection.tracked.is_empty() {
            effects.push(tr(locale, "Edits to tracked files cannot be recovered. Staged changes are kept."));
        }
        if !selection.untracked.is_empty() {
            effects.push(tr(locale, "Untracked files move to the Recycle Bin."));
        }
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let selection = selection.clone();
            dialog
                .title(title.clone())
                .width(px(420.))
                .description(div().min_w_0().flex().flex_col().gap_2().text_sm()
                    .child(scope.clone())
                    .children(effects.iter().map(|effect| div().text_color(rgb(MUTED)).child(effect.clone()))))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Discard"),
                    true,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation == generation {
                            view.run_git_action(GitUiAction::Discard(selection.clone()), cx);
                        }
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    /// Stage or Unstage, then Discard, in fixed slots at the end of a row.
    fn git_inline_actions(
        &self, id: (&'static str, usize), actions: GitChangeActions, target: String, cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        let busy = self.git_action_busy || self.git_loading && self.git_snapshot.is_none();
        let index = if !actions.unstage.is_empty() {
            Some((GitChangeMenuAction::Unstage, UiIcon::GitUnstage, "Unstage"))
        } else if !actions.stage.is_empty() {
            Some((GitChangeMenuAction::Stage, UiIcon::GitStage, "Stage (Git)"))
        } else {
            None
        };
        let discard = (!actions.discard.is_empty()).then_some((GitChangeMenuAction::Discard, UiIcon::GitDiscard, "Discard"));
        div().w(px(ACTIONS_WIDTH)).flex_shrink_0().flex().justify_end().gap(px(2.0))
            .children([index, discard].into_iter().flatten().enumerate().map(|(slot, (action, glyph, label))| {
                let actions = actions.clone();
                let target = target.clone();
                sidebar_icon_button((gpui::ElementId::from(id), slot.to_string()), glyph, tr(locale, label), false)
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if this.workspace_generation == generation {
                            this.run_git_change_actions(actions.clone(), action, target.clone(), window, cx);
                        }
                    }))
            }))
    }

    pub(super) fn render_git_changes_list(&self, list: GitChangesList, cx: &mut Context<Self>) -> gpui::AnyElement {
        let count = list.entries.len();
        let list = Arc::new(list);
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let rows = gpui::uniform_list(
            "git-changes-virtual",
            count,
            // Keep logical selection and bulk operations independent of the
            // viewport. Only construct the requested rows.
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| {
                    Some(match list.entries.get(index)?.clone() {
                        GitSidebarEntry::Section { key, total, expanded, .. } =>
                            this.render_git_group_header(index, key, total, expanded, &list, cx),
                        GitSidebarEntry::Folder { key, depth, matching, expanded, .. } =>
                            this.render_git_folder_row(index, key, depth, matching, expanded, &list, cx),
                        GitSidebarEntry::File { change, depth } =>
                            this.render_git_file_row(index, change, depth, &list, cx),
                        GitSidebarEntry::SubmoduleFile { change, depth } =>
                            this.render_git_submodule_file(index, change, depth, &list, cx),
                        GitSidebarEntry::SubmoduleNote { message, detail, depth } =>
                            this.render_git_submodule_note(index, message, detail, depth),
                    })
                }).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.git_sidebar_scroll)
        .size_full().px_2().pb_2();
        // One menu for the whole list: selecting a row on right-click shows the
        // selection bar, which moves the row away from the pressed position,
        // and a menu that belongs to the row would not open.
        div().id("git-changes-menu-area").flex_1().min_h_0().w_full()
            .capture_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                this.git_context_item = None;
                // The first click may show the selection bar and move another row
                // under the pointer, so a double click belongs to the first row.
                if event.button == gpui::MouseButton::Left && event.click_count > 1 {
                    if let Some(id) = this.git_clicked_diff {
                        this.keep_preview_tab(&WorkbenchTabIdentity::GitWorkingDiff(id), cx);
                        cx.stop_propagation();
                    }
                } else {
                    this.git_clicked_diff = None;
                }
            }))
            .child(rows)
            .context_menu(move |menu, window, cx| {
                let item = owner.upgrade().and_then(|view| view.read(cx).git_context_item.clone());
                match item {
                    Some(GitSidebarSelectionItem::Folder(folder)) => Self::kit_git_folder_menu(owner.clone(), folder, generation)(menu, window, cx),
                    Some(GitSidebarSelectionItem::File(row)) => Self::kit_git_change_menu(owner.clone(), row, generation)(menu, window, cx),
                    None => menu,
                }
            })
            .into_any_element()
    }

    fn render_git_group_header(
        &self, index: usize, section: Option<GitChangeArea>, total: usize, expanded: bool,
        list: &GitChangesList, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let label = tr(self.settings_menu_locale, group_label(section));
        let generation = self.workspace_generation;
        let actions = section_actions(&list.all, section);
        div()
            .id(("git-group-section", index))
            .aria_label(format!("{label} {total}"))
            .w_full().min_w_0().h(px(ROW_HEIGHT)).px_2().flex().items_center().gap(px(6.0))
            .text_xs().text_color(rgb(MUTED)).cursor_pointer()
            .child(icon(if expanded { UiIcon::ChevronDown } else { UiIcon::ChevronRight }, 14.0, MUTED))
            .child(div().flex_1().min_w_0().truncate().font_weight(gpui::FontWeight::MEDIUM).child(label.clone()))
            .child(div().text_color(rgb(FAINT)).child(total.to_string()))
            .child(self.git_inline_actions(("git-section-action", index), actions, label, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.workspace_generation == generation {
                    this.toggle_git_sidebar_section(section, cx);
                }
            }))
            .into_any_element()
    }

    fn render_git_folder_row(
        &self, index: usize, key: FolderKey, depth: usize, count: usize, expanded: bool,
        list: &GitChangesList, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        let name = key.1.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let path = self.git_root().join(&key.1);
        let item = GitSidebarSelectionItem::Folder(key.clone());
        let selected = self.git_selected_folders.contains(&key);
        let actions = folder_actions(&list.all, &key);
        let toggle_key = key.clone();
        let click_item = item.clone();
        let visible = Arc::clone(&list.visible);
        let row = div()
            .id(("git-group-folder", index))
            .aria_label(name.clone())
            .child(sidebar_icon_button(("git-folder-toggle", index),
                if expanded { UiIcon::ChevronDown } else { UiIcon::ChevronRight },
                tr(locale, if expanded { "Collapse" } else { "Expand" }), false)
                .w(px(16.0)).h(px(24.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.workspace_generation == generation {
                        this.toggle_git_sidebar_folder(toggle_key.clone(), cx);
                    }
                })))
            .child(explorer_file_icon_element(&name, true, expanded, 15.0, MUTED))
            .child(div().flex_1().min_w_0().truncate().child(highlighted_name(name.clone(), &list.filter)))
            .child(div().text_color(rgb(FAINT)).child(count.to_string()))
            .child(self.git_inline_actions(("git-folder-action", index), actions, key.1.display().to_string(), cx))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if this.workspace_generation != generation { return; }
                let modifiers = event.modifiers();
                this.select_git_sidebar_item(click_item.clone(), visible.as_ref(),
                    modifiers.control || modifiers.platform, modifiers.shift);
                window.focus(&this.git_keyboard_focus, cx);
                cx.notify();
            }));
        self.git_row_interactions(row, item, name, path.clone(), path, depth, selected, list, cx)
            .into_any_element()
    }

    fn render_git_file_row(
        &self, index: usize, change: GitChangeRow, depth: usize, list: &GitChangesList, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        let tree = self.git_sidebar_options.view == GitSidebarViewMode::Tree;
        let unified = self.git_sidebar_options.grouping == GitSidebarGroupMode::Unified;
        let path_label = change.relative.to_string_lossy().replace('\\', "/");
        let name = if tree {
            change.relative.file_name().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            path_label.clone()
        };
        let path = self.git_root().join(&change.relative);
        let folder = path.parent().unwrap_or(self.git_root()).to_path_buf();
        let (letter, color) = status_letter(change.label);
        let stats = self.git_line_stats.get(&(change.area, change.relative.clone())).copied().unwrap_or_default();
        let selected = self.git_selected_changes.contains(&change);
        let item = GitSidebarSelectionItem::File(change.clone());
        let visible = Arc::clone(&list.visible);
        let clicked = change.clone();
        let tooltip = match &change.previous {
            Some(previous) => format!("{} → {path_label}", previous.to_string_lossy().replace('\\', "/")),
            None => path_label.clone(),
        };
        let expandable = change.submodule.is_some_and(|state| state.expandable())
            .then(|| (self.submodule_expanded(&change), change.clone()));
        let marker = match change.area {
            GitChangeArea::Staged => ("S", AGENT_DONE, "Staged"),
            GitChangeArea::Untracked => ("·", FAINT, "Untracked"),
            _ => ("·", FAINT, "Unstaged"),
        };
        let row = div()
            .id(("git-change-file", index))
            .aria_label(path_label.clone())
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx))
            .map(|row| match expandable {
                Some((expanded, change)) => row.child(sidebar_icon_button(("git-submodule-toggle", index),
                    if expanded { UiIcon::ChevronDown } else { UiIcon::ChevronRight },
                    tr(locale, if expanded { "Collapse" } else { "Expand" }), false)
                    .w(px(16.0)).h(px(24.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if this.workspace_generation == generation { this.toggle_git_submodule(&change, cx); }
                    }))),
                None => row.child(div().w(px(16.0)).flex_shrink_0()),
            })
            .child(explorer_file_icon_element(&name, change.submodule.is_some(), false, 15.0, MUTED))
            .child(div().flex_1().min_w_0().truncate().child(highlighted_name(name.clone(), &list.filter)))
            .child(div().w(px(12.0)).flex_shrink_0().flex().justify_center().text_color(rgb(color)).child(letter))
            .when(unified, |row| row.child(
                div().id(("git-change-area", index)).w(px(10.0)).flex_shrink_0().text_color(rgb(marker.1)).child(marker.0)
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tr(locale, marker.2)).build(window, cx))
            ))
            .child(div().w(px(64.0)).flex_shrink_0().overflow_hidden().flex().justify_end().gap_1().whitespace_nowrap()
                .when(stats.added > 0, |cell| cell.child(div().text_color(rgb(AGENT_DONE)).child(format!("+{}", stats.added))))
                .when(stats.removed > 0, |cell| cell.child(div().text_color(rgb(AGENT_BLOCKED)).child(format!("-{}", stats.removed)))))
            .child(self.git_inline_actions(("git-file-action", index), change_actions([&change]), path_label, cx))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if this.workspace_generation != generation { return; }
                let modifiers = event.modifiers();
                let open_beside = Self::is_open_beside_modifier(&modifiers);
                let multi = !open_beside && (modifiers.control || modifiers.platform);
                this.select_git_sidebar_item(GitSidebarSelectionItem::File(clicked.clone()), visible.as_ref(),
                    multi, !open_beside && modifiers.shift);
                window.focus(&this.git_keyboard_focus, cx);
                if !multi && !modifiers.shift && clicked.submodule_worktree_only() {
                    this.toggle_git_submodule(&clicked, cx);
                } else if !multi && !modifiers.shift {
                    this.open_git_sidebar_file_diff(clicked.relative.clone(), clicked.area, event, cx);
                }
                cx.notify();
            }));
        self.git_row_interactions(row, item, name, path, folder, depth, selected, list, cx)
            .into_any_element()
    }

    /// Files of an expanded submodule open their diff and nothing else: the
    /// parent repository cannot stage or discard them.
    fn render_git_submodule_file(
        &self, index: usize, change: GitChangeRow, depth: usize, list: &GitChangesList, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let generation = self.workspace_generation;
        let path_label = change.relative.to_string_lossy().replace('\\', "/");
        let name = change.relative.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (letter, color) = status_letter(change.label);
        let tooltip = path_label.clone();
        div().id(("git-submodule-file", index)).aria_label(path_label.clone())
            .w_full().min_w_0().h(px(ROW_HEIGHT)).pr_2().pl(px(8.0 + depth as f32 * INDENT))
            .flex().items_center().gap(px(6.0)).rounded_sm().text_xs().text_color(rgb(MUTED)).cursor_pointer()
            .hover(|style| style.bg(rgb(ELEVATED)))
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx))
            .child(div().w(px(16.0)).flex_shrink_0())
            .child(explorer_file_icon_element(&name, false, false, 15.0, MUTED))
            .child(div().flex_1().min_w_0().truncate().child(highlighted_name(path_label, &list.filter)))
            .child(div().w(px(12.0)).flex_shrink_0().flex().justify_center().text_color(rgb(color)).child(letter))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if this.workspace_generation == generation && change.area != GitChangeArea::Conflicts {
                    this.open_git_sidebar_file_diff(change.relative.clone(), change.area, event, cx);
                }
            }))
            .into_any_element()
    }

    fn render_git_submodule_note(&self, index: usize, message: &'static str, detail: Option<String>, depth: usize) -> gpui::AnyElement {
        div().id(("git-submodule-note", index)).w_full().min_w_0().h(px(ROW_HEIGHT)).pr_2()
            .pl(px(8.0 + depth as f32 * INDENT + 22.0)).flex().items_center().text_xs().text_color(rgb(FAINT))
            .when_some(detail, |row, detail| row.tooltip(move |window, cx|
                gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window, cx)))
            .child(div().min_w_0().truncate().child(tr(self.settings_menu_locale, message)))
            .into_any_element()
    }

    /// Row chrome, plus dragging out of and dropping into the row's folder.
    #[allow(clippy::too_many_arguments)]
    fn git_row_interactions(
        &self, row: gpui::Stateful<gpui::Div>, item: GitSidebarSelectionItem, name: String, path: PathBuf,
        drop_folder: PathBuf, depth: usize, selected: bool, list: &GitChangesList, cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        let drag = ExplorerDragBatch::for_row(&root, generation, &path, list.drag_paths.as_ref());
        let caption = if drag.len() > 1 {
            tr(locale, "{count} files").replace("{count}", &drag.len().to_string())
        } else {
            name
        };
        let visible = Arc::clone(&list.visible);
        let external_folder = drop_folder.clone();
        row.w_full().min_w_0().h(px(ROW_HEIGHT)).pr_2().pl(px(8.0 + depth as f32 * INDENT))
            .flex().items_center().gap(px(6.0)).rounded_sm()
            .text_xs().text_color(rgb(MUTED)).cursor_pointer()
            .when(selected, |row| row.bg(gpui::rgba(SELECTED_ROW)))
            .on_drag(drag, move |_, _, _, cx| cx.new(|_| TerminalTabDragPreview { label: caption.clone() }))
            .external_drag_payload(move |drag: &ExplorerDragBatch, _, _| {
                let files = ExplorerFiles::new(&root).ok()?;
                let entries = drag.external_entries(&files, generation).ok()?;
                Some(gpui::ExternalDragPayload::Files(gpui::FileDragPaths::new(entries)))
            })
            .on_drop(cx.listener(move |this, drag: &ExplorerDragBatch, _, cx| {
                cx.stop_propagation();
                if this.workspace_generation == generation { this.drop_explorer_batch(drag, &drop_folder, cx); }
            }))
            .on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
                cx.stop_propagation();
                if this.workspace_generation == generation {
                    this.import_explorer_drop(paths.paths().to_vec(), Some(external_folder.clone()), cx);
                }
            }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, _, window, cx| {
                if this.workspace_generation == generation {
                    this.git_context_item = Some(item.clone());
                    this.focus_git_context_row(item.clone(), visible.as_ref(), window, cx);
                }
            }))
    }

    /// Classic's bar keeps all four buttons and disables what does not apply.
    pub(super) fn render_git_selection_bar(&self, rows: &[GitChangeRow], cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let selected = rows.iter().filter(|row| self.git_selected_changes.contains(row)).cloned().collect::<Vec<_>>();
        if selected.is_empty() {
            return None;
        }
        let locale = self.settings_menu_locale;
        let actions = change_actions(&selected);
        let target = match selected.as_slice() {
            [only] => only.relative.display().to_string(),
            _ => tr(locale, "{count} selected files").replace("{count}", &actions.discard.len().to_string()),
        };
        let busy = self.git_action_busy;
        let buttons = [
            ("git-stage-selected", UiIcon::GitStage, "Stage Selected", GitChangeMenuAction::Stage, !actions.stage.is_empty()),
            ("git-unstage-selected", UiIcon::GitUnstage, "Unstage Selected", GitChangeMenuAction::Unstage, !actions.unstage.is_empty()),
            ("git-discard-selected", UiIcon::GitDiscard, "Discard Selected", GitChangeMenuAction::Discard, !actions.discard.is_empty()),
        ];
        Some(div().px_2().py_1().flex().items_center().text_xs()
            .child(div().flex_1().min_w_0().truncate()
                .child(tr(locale, "{count} Selected").replace("{count}", &selected.len().to_string())))
            .children(buttons.map(|(id, glyph, label, action, enabled)| {
                let actions = actions.clone();
                let target = target.clone();
                icon_button(id, glyph, tr(locale, label), false).disabled(busy || !enabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_git_change_actions(actions.clone(), action, target.clone(), window, cx);
                    }))
            }))
            .child(icon_button("git-clear-selected", UiIcon::Close, tr(locale, "Clear Selection"), false)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clear_git_change_selection();
                    cx.notify();
                })))
            .into_any_element())
    }

    fn git_folder_is_visible(&mut self, folder: &FolderKey, cx: &mut Context<Self>) -> bool {
        let visible = self.visible_git_items(cx).contains(&GitSidebarSelectionItem::Folder(folder.clone()));
        if !visible {
            self.git_action_status = "Git change list changed; refresh before continuing".into();
            cx.notify();
        }
        visible
    }

    pub(super) fn kit_git_folder_menu(
        owner: gpui::WeakEntity<Self>, folder: FolderKey, generation: u64,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |mut menu, _, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let Some(entity) = owner.upgrade() else { return menu; };
            let view = entity.read(cx);
            let locale = view.settings_menu_locale;
            let idle = !view.git_action_busy;
            let all = view.git_snapshot.as_ref().map(|snapshot| snapshot.visible_rows("")).unwrap_or_default();
            let actions = folder_actions(&all, &folder);
            let with_view = |run: fn(&mut Workbench, FolderKey, &mut Window, &mut Context<Workbench>)| {
                let owner = owner.clone();
                let folder = folder.clone();
                move |window: &mut Window, cx: &mut gpui::App| {
                    let owner = owner.clone();
                    let folder = folder.clone();
                    // Dialogs open only after the menu has returned focus.
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            if view.workspace_generation == generation && view.git_folder_is_visible(&folder, cx) {
                                run(view, folder, window, cx);
                            }
                        });
                    });
                }
            };
            menu = menu
                .item(menu_entry(locale, "Copy", UiIcon::Copy, idle, with_view(|view, folder, _, cx|
                    view.set_git_file_clipboard(Some(GitSidebarSelectionItem::Folder(folder)), ExplorerClipboardMode::Copy, cx))))
                .item(menu_entry(locale, "Cut", UiIcon::Cut, idle, with_view(|view, folder, _, cx|
                    view.set_git_file_clipboard(Some(GitSidebarSelectionItem::Folder(folder)), ExplorerClipboardMode::Cut, cx))))
                .item(menu_entry(locale, "Paste into Selected Folder", UiIcon::Paste, idle, with_view(|view, folder, _, cx| {
                    let target = view.git_root().join(folder.1);
                    view.paste_files_at(Some(target), cx);
                })))
                .item(menu_entry(locale, "Copy Relative Path", UiIcon::Link, true, with_view(|view, folder, _, cx|
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(view.git_workspace_path(&folder.1).to_string_lossy().into_owned())))))
                .separator()
                .item(menu_entry(locale, "Reveal in Explorer", UiIcon::Files, true, with_view(|view, folder, window, cx| {
                    let generation = view.workspace_generation;
                    view.reveal_git_item_in_explorer(view.git_workspace_path(&folder.1), true, generation, window, cx);
                })))
                .item(menu_entry(locale, "Add to .gitignore", UiIcon::File, idle, with_view(|view, folder, _, cx|
                    view.add_git_path_to_gitignore(folder.1, true, cx))));
            Self::append_git_index_actions(menu, locale, idle, false, &actions, |action| with_view(match action {
                GitChangeMenuAction::Unstage => |view, folder, window, cx| view.run_git_folder_action(folder, GitChangeMenuAction::Unstage, window, cx),
                GitChangeMenuAction::Stage => |view, folder, window, cx| view.run_git_folder_action(folder, GitChangeMenuAction::Stage, window, cx),
                _ => |view, folder, window, cx| view.run_git_folder_action(folder, GitChangeMenuAction::Discard, window, cx),
            }))
        }
    }

    /// Recomputed at click time, so a file staged meanwhile is not repeated.
    fn run_git_folder_action(&mut self, folder: FolderKey, action: GitChangeMenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.git_snapshot.as_ref().map(|snapshot| snapshot.visible_rows("")).unwrap_or_default();
        let actions = folder_actions(&all, &folder);
        self.run_git_change_actions(actions, action, folder.1.display().to_string(), window, cx);
    }

    fn append_git_index_actions<Run: Fn(&mut Window, &mut gpui::App) + 'static>(
        mut menu: PopupMenu, locale: UiLocale, idle: bool, many: bool, actions: &GitChangeActions,
        run: impl Fn(GitChangeMenuAction) -> Run,
    ) -> PopupMenu {
        let entries = [
            (!actions.unstage.is_empty(), GitChangeMenuAction::Unstage, UiIcon::GitUnstage, "Unstage", "Unstage Selected"),
            (!actions.stage.is_empty(), GitChangeMenuAction::Stage, UiIcon::GitStage, "Stage (Git)", "Stage Selected"),
            (!actions.discard.is_empty(), GitChangeMenuAction::Discard, UiIcon::GitDiscard, "Discard", "Discard Selected"),
        ];
        if entries.iter().any(|(applies, ..)| *applies) {
            menu = menu.separator();
        }
        for (applies, action, glyph, one, selected) in entries {
            if applies {
                menu = menu.item(menu_entry(locale, if many { selected } else { one }, glyph, idle, run(action)));
            }
        }
        menu
    }

    /// Classic's order and groups. The two read-only GPUI additions, Open in
    /// Other Pane and Open Git Original, sit with the other open actions.
    pub(super) fn kit_git_change_menu(
        owner: gpui::WeakEntity<Self>, row: GitChangeRow, generation: u64,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |mut menu, window, cx| {
            let Some(entity) = owner.upgrade() else { return menu; };
            let (locale, idle, shared_editor, rows, workspace_path) = {
                let view = entity.read(cx);
                (
                    view.settings_menu_locale,
                    !view.git_action_busy,
                    view.settings_extra_values.contains_key("editor.externalEditor"),
                    view.git_rows_for_action(&row, cx),
                    view.git_workspace_path(&row.relative),
                )
            };
            let actions = change_actions(&rows);
            let exists = row.label != "D";
            let entry = |label: &str, glyph: UiIcon, enabled: bool, action: GitChangeMenuAction| {
                let owner = owner.clone();
                let row = row.clone();
                menu_entry(locale, label, glyph, enabled, move |window, cx| {
                    let owner = owner.clone();
                    let row = row.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            if view.workspace_generation == generation {
                                view.run_git_change_menu_action(row, action, window, cx);
                            }
                        });
                    });
                })
            };
            menu = menu
                .item(entry("Copy", UiIcon::Copy, idle, GitChangeMenuAction::CopyFiles))
                .item(entry("Cut", UiIcon::Cut, idle, GitChangeMenuAction::CutFiles))
                .item(entry("Paste into Containing Folder", UiIcon::Paste, idle, GitChangeMenuAction::PasteFiles))
                .item(entry("Copy Relative Path", UiIcon::Link, true, GitChangeMenuAction::CopyPath))
                .separator();
            if exists {
                menu = menu
                    .item(entry("Open File", UiIcon::File, true, GitChangeMenuAction::OpenWorkingFile))
                    .item(entry("Open in Other Pane", UiIcon::PanelRight, true, GitChangeMenuAction::OpenWorkingFileBeside));
            }
            if matches!(row.area, GitChangeArea::Staged | GitChangeArea::Changes) {
                menu = menu.item(entry("Open Git Original", UiIcon::History, true, GitChangeMenuAction::Original));
            }
            if exists {
                menu = menu.item(entry("Open with Default Application", UiIcon::External, true, GitChangeMenuAction::OpenDefault));
                menu = Self::append_selected_external_editor_items(
                    menu, &owner, SelectedExternalEditorTarget::GitChange { relative: workspace_path, row: row.clone() }, generation, locale, window, cx,
                );
                if !shared_editor {
                    // Older Hosts have no named editor; keep their own opener.
                    menu = menu.item(entry("Open in External Editor", UiIcon::External, true, GitChangeMenuAction::OpenExternal));
                }
            }
            menu = menu
                .item(entry("Reveal in Explorer", UiIcon::Files, true, GitChangeMenuAction::RevealFile))
                .item(entry("Add to .gitignore", UiIcon::File, idle, GitChangeMenuAction::AddToGitIgnore));
            if row.area != GitChangeArea::Untracked {
                menu = menu
                    .separator()
                    .item(entry("View File History", UiIcon::Graph, true, GitChangeMenuAction::History))
                    .item(entry("Compare With Latest Git Revision", UiIcon::GitCompare, true, GitChangeMenuAction::CompareLatestRevision))
                    .item(entry("Compare With Branch...", UiIcon::Branch, true, GitChangeMenuAction::CompareWithBranch));
            }
            Self::append_git_index_actions(menu, locale, idle, rows.len() > 1, &actions, |action| {
                let owner = owner.clone();
                let row = row.clone();
                move |window: &mut Window, cx: &mut gpui::App| {
                    let owner = owner.clone();
                    let row = row.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            if view.workspace_generation == generation {
                                view.run_git_change_menu_action(row, action, window, cx);
                            }
                        });
                    });
                }
            })
        }
    }

    /// Stage, Unstage and Discard for the clicked row or its whole selection.
    pub(super) fn run_git_row_action(
        &mut self, row: &GitChangeRow, action: GitChangeMenuAction, window: &mut Window, cx: &mut Context<Self>,
    ) {
        let rows = self.git_rows_for_action(row, cx);
        let actions = change_actions(&rows);
        let target = if rows.len() > 1 {
            tr(self.settings_menu_locale, "{count} selected files").replace("{count}", &actions.discard.len().to_string())
        } else {
            row.relative.display().to_string()
        };
        self.run_git_change_actions(actions, action, target, window, cx);
    }

    pub(super) fn add_git_path_to_gitignore(&mut self, relative: PathBuf, is_directory: bool, cx: &mut Context<Self>) {
        let root = self.git_root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                alera_gpui_desktop::git_ignore::add_path_to_gitignore(&root, &relative, is_directory)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation { return; }
                view.git_action_status = match result {
                    Ok(true) => "Added to .gitignore".into(),
                    Ok(false) => "Already in .gitignore".into(),
                    Err(error) => format!("Add to .gitignore refused: {error}"),
                };
                view.refresh_git(cx);
                cx.notify();
            }).ok();
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_use_classic_letters_and_group_names() {
        assert_eq!(status_letter("?"), ("U", AGENT_DONE));
        assert_eq!(status_letter("D"), ("D", AGENT_BLOCKED));
        assert_eq!(status_letter("M"), ("M", AGENT_WAITING));
        assert_eq!(group_label(Some(GitChangeArea::Changes)), "Unstaged");
        assert_eq!(group_label(None), "Changes");
    }

    #[test]
    fn classic_menu_labels_are_offered_in_classic_order() {
        let classic = include_str!("../../lib/src/features/workbench/presentation/workspace_git_diff_panel_context_menu.dart");
        let native = include_str!("native_git_changes_ui.rs");
        let native = &native[native.find("pub(super) fn kit_git_change_menu").unwrap()..];
        let (mut classic_at, mut native_at) = (0, 0);
        for label in [
            "Copy", "Cut", "Copy Relative Path", "Open File", "Open with Default Application", "Reveal in Explorer",
            "Add to .gitignore", "View File History", "Compare With Latest Git Revision", "Compare With Branch...",
        ] {
            classic_at += classic[classic_at..].find(&format!("label: '{label}'")).unwrap_or_else(|| panic!("Classic lacks {label}")) + 1;
            native_at += native[native_at..].find(&format!("entry(\"{label}\"")).unwrap_or_else(|| panic!("GPUI misplaces {label}")) + 1;
        }
    }
}
