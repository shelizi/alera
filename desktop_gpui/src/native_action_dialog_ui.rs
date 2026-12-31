//! Explorer create/rename/delete prompts use the same reusable Native modal
//! component as Settings. Destructive delete remains a deliberately explicit
//! TWO-click confirmation, never a silent file-system operation.

use super::*;
use alera_gpui_desktop::{native_i18n::tr, quick_open_path::absolute_query_path};
use native_components::action_button;
use gpui_kit::component::{checkbox::Checkbox, list::ListItem};

const QUICK_OPEN_ROW_HEIGHT: f32 = 28.0;

/// The dialog is as tall as its content and a virtual list has no height of
/// its own, so a flexible list would shrink to nothing and show no result.
fn quick_open_list_height(count: usize, window_height: gpui::Pixels) -> gpui::Pixels {
    let available = (f32::from(window_height) - 260.0).max(QUICK_OPEN_ROW_HEIGHT * 3.0);
    px((count as f32 * QUICK_OPEN_ROW_HEIGHT).min(available))
}

/// Keep filename and directory independently readable in narrow Quick Open
/// dialogs. The full relative path remains available in the row tooltip.
fn quick_open_display_parts(path: &Path, workspace: &Path) -> (String, String, String) {
    let relative = path.strip_prefix(workspace).unwrap_or(path);
    let full = relative.display().to_string();
    let filename = relative
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| full.clone());
    let parent = relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.display().to_string())
        .unwrap_or_default();
    (filename, parent, full)
}

pub(super) fn git_patch_line_color(line: &str) -> u32 {
    if line.starts_with("@@ ") || line.starts_with("@@@ ") {
        0x83b7ed
    } else if line.starts_with('+') && !line.starts_with("+++") {
        0x84c59a
    } else if line.starts_with('-') && !line.starts_with("---") {
        0xeb9a9a
    } else if line.starts_with("diff --git ")
        || line.starts_with("+++")
        || line.starts_with("---")
        || line.starts_with("… diff preview truncated")
    {
        0xe9bd80
    } else {
        TEXT
    }
}

/// Git's old/new coordinates for a visible unified-diff record. A bounded
/// page may begin inside a hunk: until its first valid @@ header, leave both
/// coordinates blank rather than inventing the previous page's line numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GitDiffDisplayRow<'a> {
    pub(super) text: &'a str,
    pub(super) old: Option<usize>,
    pub(super) new: Option<usize>,
    pub(super) hunk: Option<(usize, usize)>,
}

fn parse_unified_hunk_header(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ ")?;
    let (old, rest) = rest.split_once(' ')?;
    let (new, tail) = rest.split_once(' ')?;
    if !tail.starts_with("@@") {
        return None;
    }
    let parse_start = |token: &str, sign: char| {
        token
            .strip_prefix(sign)?
            .split(',')
            .next()?
            .parse::<usize>()
            .ok()
    };
    Some((parse_start(old, '-')?, parse_start(new, '+')?))
}

pub(super) fn parse_git_diff_rows(patch: &str, limit: usize) -> Vec<GitDiffDisplayRow<'_>> {
    let mut old = None;
    let mut new = None;
    patch
        .lines()
        .take(limit)
        .map(|line| {
            if let Some((from, to)) = parse_unified_hunk_header(line) {
                old = Some(from);
                new = Some(to);
                return GitDiffDisplayRow {
                    text: line,
                    old: None,
                    new: None,
                    hunk: Some((from, to)),
                };
            }
            let mut row = GitDiffDisplayRow {
                text: line,
                old: None,
                new: None,
                hunk: None,
            };
            if line.starts_with("diff --git ")
                || line.starts_with("@@@ ")
                || line.starts_with("index ")
            {
                // Combined diffs need their own multi-parent line model.
                old = None;
                new = None;
            } else if line.starts_with("---") || line.starts_with("+++") {
                // Git file markers are metadata, not deleted/added lines.
            } else if line.starts_with(' ') {
                row.old = old;
                row.new = new;
                old = old.and_then(|line| line.checked_add(1));
                new = new.and_then(|line| line.checked_add(1));
            } else if line.starts_with('-') {
                row.old = old;
                old = old.and_then(|line| line.checked_add(1));
            } else if line.starts_with('+') {
                row.new = new;
                new = new.and_then(|line| line.checked_add(1));
            }
            row
        })
        .collect()
}

impl Workbench {
    pub(super) fn open_kit_quick_open_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let Some(input) = self.quick_open.clone() else {
            return;
        };
        let owner = cx.entity().downgrade();
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
            let content = owner
                .upgrade()
                .and_then(|entity| entity.update(cx, |view, cx| {
                    // A dialog that is still closing must not show the search
                    // field of the one opened after it.
                    if view.quick_open.as_ref() != Some(&input) {
                        return None;
                    }
                    view.render_quick_open_dialog(window.viewport_size().height, cx)
                }))
                .unwrap_or_else(|| div().into_any_element());
            let for_cancel = owner.clone();
            dialog
                .title(tr(locale, "Open file"))
                .w(px(730.))
                .centered()
                .close_button(false)
                .on_cancel(move |_, _, cx| {
                    let _ = for_cancel.update(cx, |view, cx| {
                        view.cancel_implicit_code_open();
                        view.quick_open = None;
                        cx.notify();
                    });
                    true
                })
                // The focused search input owns navigation and composition.
                // Default dialog Escape/Enter must not consume IME candidates.
                .keyboard(false)
                .on_ok(|_, _, _| false)
                .child(content)
        });
    }

    pub(super) fn open_kit_explorer_action_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = self.explorer_action else {
            return;
        };
        let owner = cx.entity().downgrade();
        let first_focus = std::cell::Cell::new(true);
        let input = self.explorer_action_input.clone();
        let fallback_focus = self.explorer_action_modal_focus.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_else(|| UiLocale::from_preference("system"));
            if first_focus.replace(false) {
                if let Some(input) = input.as_ref() {
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                } else {
                    window.focus(&fallback_focus, cx);
                }
            }
            let content = owner
                .upgrade()
                .and_then(|entity| {
                    entity.update(cx, |view, cx| view.render_explorer_action_dialog(cx))
                })
                .unwrap_or_else(|| div().into_any_element());
            let for_cancel = owner.clone();
            let for_submit = owner.clone();
            dialog
                .title(tr(locale, action.label()))
                .w(px(420.))
                .centered()
                .close_button(false)
                .on_cancel(move |_, _, cx| {
                    let _ = for_cancel.update(cx, |view, cx| view.cancel_explorer_action(cx));
                    true
                })
                .on_ok(move |_, _, cx| {
                    for_submit
                        .update(cx, |view, cx| {
                            view.apply_explorer_action(cx);
                            view.explorer_action.is_none()
                        })
                        .unwrap_or(true)
                })
                .child(content)
        });
    }

    pub(super) fn quick_open_excluded_directories(&self) -> Vec<String> {
        self
            .settings_extra_values
            .get("editor.quickOpenExcludedDirectories")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                alera_core::desktop_settings_contract::QUICK_OPEN_DEFAULT_EXCLUDED_DIRECTORIES
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect()
            })
    }

    pub(super) fn quick_open_matches(&self, query: &str) -> Vec<PathBuf> {
        if absolute_query_path(query).is_some() {
            return Vec::new();
        }
        self.quick_open_active_index()
            .map(|index| index.search_with_exclusions(query, 18, &self.quick_open_excluded_directories()))
            .unwrap_or_default()
    }

    pub(super) fn quick_open_input_is_current(
        &self,
        input_id: gpui::EntityId,
        generation: u64,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.workspace_generation == generation
            && self.settings_section.is_none()
            && self.explorer_action.is_none()
            && window.has_active_dialog(cx)
            && self.quick_open.as_ref().is_some_and(|input| {
                input.entity_id() == input_id
                    && input.read(cx).query() == query
                    && input.update(cx, |input, cx| input.navigation_ready(window, cx))
                    && input.read(cx).query() == query
            })
    }

    pub(super) fn choose_quick_open_result_with_mode(
        &mut self,
        input_id: gpui::EntityId,
        generation: u64,
        query: &str,
        path: &Path,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quick_open_input_is_current(input_id, generation, query, window, cx)
            && self.quick_open_matches(query).iter().any(|candidate| candidate == path)
        {
            if beside {
                if self.open_file_preview_beside(path, window, cx) {
                    self.quick_open = None;
                    self.persist_session();
                    window.close_dialog(cx);
                    cx.notify();
                }
                return;
            }
            let source = crate::native_external_editor_ui::CodeOpenSource::QuickOpen {
                input: input_id, query: query.to_owned(),
            };
            if !self.request_default_code_open(path, source, true, window, cx) {
                self.choose_quick_open_path_internal(path, window, cx);
            }
        }
    }

    pub(super) fn handle_quick_open_beside_enter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(input) = self.quick_open.as_ref() else { return false; };
        let input_id = input.entity_id();
        let generation = self.workspace_generation;
        let query = input.read(cx).query().to_owned();
        if !self.quick_open_input_is_current(input_id, generation, &query, window, cx) {
            return false;
        }
        if absolute_query_path(&query).is_some() {
            self.open_quick_open_path(query, window, cx);
            return true;
        }
        let matches = self.quick_open_matches(&query);
        if let Some(path) = matches.get(self.quick_open_selected_index.min(matches.len().saturating_sub(1))) {
            self.choose_quick_open_result_with_mode(input_id, generation, &query, path, true, window, cx);
        }
        true
    }

    pub(super) fn handle_quick_open_navigation(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(input) = self.quick_open.as_ref() else { return false; };
        let input_id = input.entity_id();
        let generation = self.workspace_generation;
        let query = input.read(cx).query().to_owned();
        if !self.quick_open_input_is_current(input_id, generation, &query, window, cx) {
            return false;
        }
        if key == "escape" {
            self.close_quick_open_dialog(window, cx);
            return true;
        }
        if !matches!(key, "up" | "down" | "enter") {
            return false;
        }
        if absolute_query_path(&query).is_some() {
            if key == "enter" {
                self.open_quick_open_path(query, window, cx);
            }
            return true;
        }
        if self.quick_open_selection_query != query {
            self.quick_open_query_changed(query, window, cx);
            cx.notify();
            return true;
        }
        let matches = self.quick_open_matches(&query);
        let count = matches.len();
        if let Some(next) = crate::quick_open_ui::quick_open_move_selection(
            key, false, self.quick_open_selected_index, count,
        ) {
            self.quick_open_selected_index = next;
            self.quick_open_results_scroll.scroll_to_item(next, gpui::ScrollStrategy::Nearest);
            cx.notify();
        } else if crate::quick_open_ui::quick_open_enter_accepts_match(key, false, count > 0) {
            if let Some(path) = matches.get(self.quick_open_selected_index.min(count.saturating_sub(1))) {
                self.choose_quick_open_result_with_mode(input_id, generation, &query, path, false, window, cx);
            }
        }
        true
    }

    pub(super) fn render_quick_open_dialog(
        &self,
        window_height: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let input = self.quick_open.clone()?;
        if self.settings_section.is_some() || self.explorer_action.is_some() {
            return None;
        }
        let query = input.read(cx).query().to_owned();
        let input_id = input.entity_id();
        let generation = self.workspace_generation;
        let matches = self.quick_open_matches(&query);
        let count = matches.len();
        let selected_index = self.quick_open_selected_index.min(count.saturating_sub(1));
        let total = self
            .quick_open_active_index()
            .map(|index| index.total())
            .unwrap_or_default();
        let path_row = self.render_quick_open_path(&query, cx);
        let indexed = if self.quick_open_index_loading() {
            "Indexing workspace files…".to_owned()
        } else {
            format!("{total} files scanned · {count} matches (Quick Open exclusions applied)")
        };
        let workspace = self.model.root().to_path_buf();
        let locale = self.settings_menu_locale;
        let beside_hint = format!(
            "{}: {}",
            if cfg!(target_os = "macos") {
                "Cmd+Option+Click"
            } else {
                "Ctrl+Alt+Click"
            },
            tr(locale, "Open in Other Pane")
        );
        let content = div()
            .id("native-quick-open-content")
            .flex_1()
            .flex()
            .flex_col()
            .min_h_0()
            .p_3()
            .gap_2()
            .child(div().child(input))
            .child(
                Checkbox::new("native-quick-open-include-ignored")
                    .label(tr(locale, "Include Git-ignored files"))
                    .checked(self.quick_open_include_ignored)
                    .on_change(cx.listener(|view, checked: &bool, window, cx| {
                        view.set_quick_open_include_ignored(*checked, window, cx);
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(div().min_w_0().truncate().child(indexed))
                    .child(div().flex_shrink_0().child(beside_hint)),
            )
            .children(path_row)
            .child(
                gpui::uniform_list(
                    "native-quick-open-results", count,
                    cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                        range.map(|index| {
                            let path = matches[index].clone();
                        let (filename, parent, full_path) =
                            quick_open_display_parts(&path, &workspace);
                        let displayed_query = query.clone();
                        let external_target = path.strip_prefix(&workspace).ok().map(|relative| {
                            crate::native_external_editor_ui::SelectedExternalEditorTarget::QuickOpen {
                                input: input_id, query: displayed_query.clone(), relative: relative.to_path_buf(),
                            }
                        });
                        let row = ListItem::new(("native-quick-open-result", index))
                            .w_full().min_w_0().h(px(QUICK_OPEN_ROW_HEIGHT)).px_2().py_0().rounded_sm().text_sm()
                            .selected(index == selected_index)
                            .accessibility_label(full_path.clone())
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(full_path.clone())
                                    .build(window, cx)
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().min_w_0().flex_1().truncate().child(filename))
                                    .when(!parent.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .min_w_0()
                                                .max_w(px(220.0))
                                                .truncate()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(parent),
                                        )
                                    }),
                            )
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                window.prevent_default();
                            })
                            .on_click(cx.listener({
                                let displayed_query = displayed_query.clone();
                                let path = path.clone();
                                move |view, event: &gpui::ClickEvent, window, cx| {
                                    view.choose_quick_open_result_with_mode(
                                        input_id,
                                        generation,
                                        &displayed_query,
                                        &path,
                                        Self::is_open_beside_modifier(&event.modifiers()),
                                        window,
                                        cx,
                                    );
                                }
                            }));
                        div()
                            .id(("quick-open-external-menu", index))
                            .w_full()
                            .child(row)
                            .context_menu(Self::kit_quick_open_context_menu(
                                cx.entity().downgrade(),
                                path,
                                external_target,
                            ))
                            .into_any_element()
                        }).collect::<Vec<_>>()
                    }),
                ).track_scroll(&self.quick_open_results_scroll).flex_none()
                    .h(quick_open_list_height(count, window_height)).w_full(),
            );
        Some(content.into_any_element())
    }

    pub(super) fn choose_quick_open_path_internal(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(opened) = self.focus_detached_editor_path(path, None, cx) {
            if opened {
                self.quick_open = None;
                window.close_dialog(cx);
                cx.notify();
            }
            return opened;
        }
        // Documents and pictures have preview tabs, not editor buffers;
        // `open_path` refuses them.
        #[cfg(windows)]
        if alera_gpui_desktop::model::external_document_format(path) {
            self.close_quick_open_dialog(window, cx);
            if !self.try_open_native_document_preview(path, window, cx) {
                self.model.set_status("Cannot open this file; refresh the workspace index");
                cx.notify();
            }
            return true;
        }
        if self.model.open_path(path) {
            self.open_editor(cx);
            let opened_correct_file = self.focused_editor().is_some_and(|editor| {
                crate::quick_open_ui::quick_open_target_is_active(
                    path,
                    editor.read(cx).document().path(),
                )
            });
            if !opened_correct_file {
                // Keep the dialog open. A failed Native Editor open must not
                // pretend that the requested file was actually activated.
                self.model
                    .set_status("Quick Open could not activate this file; check the editor status");
                cx.notify();
                return false;
            }
            self.quick_open = None;
            self.persist_session();
            window.close_dialog(cx);
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            }
            cx.notify();
            return true;
        }
        self.model.set_status("Cannot open this file; refresh the workspace index");
        cx.notify();
        false
    }

    pub(super) fn close_quick_open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_implicit_code_open();
        self.quick_open = None;
        window.close_dialog(cx);
        if let Some(editor) = self.focused_editor() {
            window.focus(&editor.read(cx).focus_handle(cx), cx);
        } else {
            window.focus(&self.explorer_keyboard_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn render_explorer_action_dialog(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let action = self.explorer_action?;
        if self.settings_section.is_some() {
            return None;
        }
        let locale = self.settings_menu_locale;
        let input = self.explorer_action_input.clone();
        let body = div()
            .id("explorer-action-modal-body")
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .children(input.map(|input| div().child(input)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .child(
                        action_button("explorer-action-cancel", tr(locale, "Cancel"), false, false).on_click(
                            cx.listener(|view, _, window, cx| {
                                view.cancel_explorer_action(cx);
                                window.close_dialog(cx);
                            }),
                        ),
                    )
                    .child(
                        action_button(
                            "explorer-action-apply",
                            tr(locale, if action == ExplorerAction::Rename { "Rename" } else { "Create" }),
                            true,
                            false,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.apply_explorer_action(cx);
                            if view.explorer_action.is_none() {
                                window.close_dialog(cx);
                            }
                        })),
                    ),
            );
        // GPUI Kit Dialog owns the backdrop, key focus, Escape and viewport
        // clamping. The Workbench only renders the guarded action content.
        Some(body.into_any_element())
    }
}

#[cfg(test)]
mod git_preview_tests {
    use super::{git_patch_line_color, parse_git_diff_rows, parse_unified_hunk_header, quick_open_display_parts};
    use std::path::Path;

    #[test]
    fn quick_open_results_have_a_height_in_an_auto_sized_dialog() {
        assert_eq!(super::quick_open_list_height(0, gpui::px(900.)), gpui::px(0.));
        assert_eq!(super::quick_open_list_height(3, gpui::px(900.)), gpui::px(84.));
        assert_eq!(super::quick_open_list_height(18, gpui::px(500.)), gpui::px(240.));
        assert_eq!(super::quick_open_list_height(18, gpui::px(200.)), gpui::px(84.));
    }

    #[test]
    fn u02_quick_open_labels_keep_filename_and_avoid_duplicate_directory() {
        let workspace = Path::new("repo");
        let file = Path::new("repo/src/deeply/nested/README.md");
        let (filename, parent, full) = quick_open_display_parts(file, workspace);
        assert_eq!(filename, "README.md");
        assert_eq!(parent, Path::new("src/deeply/nested").display().to_string());
        assert_eq!(
            full,
            Path::new("src/deeply/nested/README.md")
                .display()
                .to_string()
        );
        let (root_filename, root_parent, _) =
            quick_open_display_parts(Path::new("repo/Cargo.toml"), workspace);
        assert_eq!(root_filename, "Cargo.toml");
        assert!(root_parent.is_empty());
    }

    #[test]
    fn diff_rows_are_colored_by_hunk_and_change() {
        assert_ne!(git_patch_line_color("+new"), git_patch_line_color("-old"));
        assert_ne!(
            git_patch_line_color("@@ -1 +1 @@"),
            git_patch_line_color(" unchanged")
        );
        assert_ne!(
            git_patch_line_color("+++ b/one.rs"),
            git_patch_line_color("+new")
        );
    }

    #[test]
    fn git_diff_gutter_tracks_old_and_new_line_numbers_through_multiple_hunks() {
        let patch = concat!(
            "diff --git a/main.rs b/main.rs\n",
            "--- a/main.rs\n",
            "+++ b/main.rs\n",
            "@@ -10,3 +20,4 @@ fn run()\n",
            " context\n",
            "-removed\n",
            "+added\n",
            "+another\n",
            " context after\n",
            "\\ No newline at end of file\n",
            "@@ -100,1 +111,2 @@\n",
            "-previous\n",
            "+replaced\n",
            "+additional\n"
        );
        let rows = parse_git_diff_rows(patch, 400);
        let coords = rows
            .iter()
            .map(|row| (row.old, row.new))
            .collect::<Vec<_>>();
        assert_eq!(coords[1], (None, None));
        assert_eq!(coords[2], (None, None));
        assert_eq!(rows[3].hunk, Some((10, 20)));
        assert_eq!(coords[4], (Some(10), Some(20)));
        assert_eq!(coords[5], (Some(11), None));
        assert_eq!(coords[6], (None, Some(21)));
        assert_eq!(coords[7], (None, Some(22)));
        assert_eq!(coords[8], (Some(12), Some(23)));
        assert_eq!(coords[9], (None, None));
        assert_eq!(rows[10].hunk, Some((100, 111)));
        assert_eq!(coords[11], (Some(100), None));
        assert_eq!(coords[12], (None, Some(111)));
        assert_eq!(coords[13], (None, Some(112)));
    }

    #[test]
    fn git_diff_gutter_does_not_invent_positions_without_hunk_or_for_combined_diff() {
        let continuation = parse_git_diff_rows(
            " context from prior page\n-removed\n+added\n@@ -0,0 +1,1 @@\n+created\n",
            400,
        );
        assert!(continuation[..3]
            .iter()
            .all(|row| row.old.is_none() && row.new.is_none()));
        assert_eq!((continuation[4].old, continuation[4].new), (None, Some(1)));
        let combined = parse_git_diff_rows("@@@ -1,3 -2,3 +1,4 @@@\n-removed\n+added\n", 400);
        assert!(combined
            .iter()
            .all(|row| row.old.is_none() && row.new.is_none()));
        assert_eq!(
            parse_unified_hunk_header("@@ -24 +31 @@ context"),
            Some((24, 31))
        );
        assert_eq!(parse_unified_hunk_header("@@@ -1 -2 +3 @@@"), None);
        assert_eq!(parse_unified_hunk_header("@@ broken +31 @@"), None);
    }

    #[test]
    fn git_line_gutter_does_not_leak_line_numbers_across_diff_files() {
        let rows = parse_git_diff_rows(concat!(
            "@@ -2 +9 @@\n",
            " before\n",
            "diff --git a/next.rs b/next.rs\n",
            "+no header yet\n",
            "@@ -10 +12 @@\n",
            "+new file line\n"
        ), 400);
        assert_eq!((rows[1].old, rows[1].new), (Some(2), Some(9)));
        assert_eq!((rows[3].old, rows[3].new), (None, None));
        assert_eq!((rows[5].old, rows[5].new), (None, Some(12)));
    }
}
