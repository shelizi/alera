//! Classic-equivalent, read-only file revision and branch comparison dialogs.
//! GPUI Kit owns dialog behavior; Git2 comparison runs only on a worker.
use super::*;
use crate::native_branch_picker_ui::{BranchPickerRow, BranchPickerViewport, render_branch_picker_results};
use std::rc::Rc;
use crate::native_git_compare_find_ui::{CompareFindUi, render_compare_find_toolbar, bind_compare_find_actions};
use alera_gpui_desktop::git_compare_search::{CompareFindLane, CompareSearchDocument};
use crate::native_git_compare_viewport::{CompareViewport, CompareViewportKey, CompareViewportOwner, COMPARE_ROW_HEIGHT, COMPARE_DIVIDER, measure_compare_code_width, render_compare_body_with_navigation, render_compare_fold_row, render_active_compare_row, render_searchable_compare_cell};
use alera_gpui_desktop::git_file_revision_compare::{
    compare_file_with_git_reference, list_local_git_branches,
};
use alera_gpui_desktop::git_file_split_diff::{
    align_git_file_patch, flatten_full_file_rows, split_change_starts, unified_change_starts, split_context_folds, unified_context_folds, split_overview_kinds, unified_overview_kinds, CompareOverviewKind, CompareDisplayRow, GitDiffCell, GitSplitDiffRow, GitUnifiedPatchRow, project_unified_patch, patch_change_starts, patch_overview_kinds,
};
use alera_gpui_desktop::native_i18n::tr;

pub(super) struct ComparePageRestore {
    focus: gpui::FocusHandle,
    selected: Option<usize>,
}

impl Workbench {
    fn paged_compare_navigation(&self, key: CompareViewportKey) -> Option<(Arc<native_git_graph_compare_ui::CenterBranchPatch>, bool)> {
        if !key.full { return None; }
        match key.owner {
            CompareViewportOwner::Graph(ticket) if self.git_history_tab_open && self.git_graph_compare_center
                && ticket == self.git_diff_request && !self.git_diff_loading
                && self.git_graph_compare_full && self.git_graph_compare_split == key.split => {
                let patch = self.git_graph_compare_patch.clone();
                patch.full_page?;
                patch.full_index.as_ref()?;
                Some((patch, self.git_graph_preview_queue.manual_page_pending(ticket)))
            }
            CompareViewportOwner::BranchRange(instance, ticket) => self.branch_range_navigation(instance, ticket, key.split),
            _ => None,
        }
    }

    /// A page owns new rows and search indices, but can retain the focus handle.
    /// Reuse it without calling focus on completion: another tab may be active.
    pub(super) fn restore_compare_page(&mut self, owner: CompareViewportOwner, ordinal: Option<usize>,
        patch: &native_git_graph_compare_ui::CenterBranchPatch, split: bool) {
        let selected = ordinal.and_then(|ordinal| {
            let page = patch.full_page?;
            let (target, local) = patch.full_index.as_ref()?.change_target(ordinal)?;
            (target == page.page).then_some(local)
        });
        let focus = self.git_compare_viewports.get(&CompareViewportKey { owner, full: true, split })
            .or_else(|| self.git_compare_viewports.get(&CompareViewportKey { owner, full: true, split: !split }))
            .map(|viewport| viewport.focus.clone());
        if let Some(focus) = focus {
            self.git_compare_page_restore.insert(owner, ComparePageRestore { focus, selected });
        }
        self.git_compare_viewports.retain(|key, _| !(key.owner == owner && key.full));
    }

    fn navigate_compare(&mut self, key: CompareViewportKey, viewport: &CompareViewport, forward: bool,
        window: &mut Window, cx: &mut Context<Self>) {
        // Old-frame listeners cannot select or navigate a retired page.
        if !self.git_compare_viewports.get(&key).is_some_and(|current| Rc::ptr_eq(&current.selected, &viewport.selected)) {
            return;
        }
        if let Some((patch, busy)) = self.paged_compare_navigation(key) {
            if busy { return; }
            let (Some(page), Some(index)) = (patch.full_page, patch.full_index.as_ref()) else { return; };
            let Some(ordinal) = index.adjacent_page_change(page.page, viewport.selected.get(), forward) else { return; };
            let Some((target_page, local)) = index.change_target(ordinal) else { return; };
            // Explicit navigation wins over a pending automatic search jump.
            if let Some(find) = self.git_compare_find.get(&key.owner) { find.suspend_page_jump(); }
            match key.owner {
                CompareViewportOwner::Graph(ticket) => {
                    self.git_graph_preview_queue.cancel_search_page_except(ticket, None);
                }
                CompareViewportOwner::BranchRange(instance, ticket) => {
                    self.cancel_branch_range_search_page(instance, ticket);
                }
                _ => return,
            }
            window.focus(&viewport.focus, cx);
            if target_page == page.page {
                // Keep already-created alternate full layout in sync.
                for (candidate, view) in &self.git_compare_viewports {
                    if candidate.owner == key.owner && candidate.full { view.select_change(local); }
                }
            } else {
                match key.owner {
                    CompareViewportOwner::Graph(ticket) => self.request_graph_page(
                        target_page, &patch, self.workspace_generation, ticket, false, Some(ordinal), cx),
                    CompareViewportOwner::BranchRange(instance, ticket) => self.request_branch_range_page_with_change(
                        instance, ticket, &patch, target_page, false, Some(ordinal), cx),
                    _ => {}
                }
            }
        } else {
            window.focus(&viewport.focus, cx);
            viewport.navigate(forward);
        }
        cx.notify();
    }

    fn render_workbench_compare_body(&self, list: gpui::UniformList, key: CompareViewportKey, viewport: &CompareViewport,
        scope: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        let owner = cx.entity().downgrade();
        let navigator = viewport.clone();
        render_compare_body_with_navigation(list, viewport, scope, cx.entity_id(), move |forward, window, cx| {
            let _ = owner.update(cx, |view, cx| view.navigate_compare(key, &navigator, forward, window, cx));
        })
    }

    fn compare_viewport<'a>(
        &mut self,
        key: CompareViewportKey,
        changes: impl FnOnce() -> Vec<usize>,
        source_len: usize,
        folds: impl FnOnce() -> Vec<std::ops::Range<usize>>,
        kinds: impl FnOnce() -> Vec<CompareOverviewKind>,
        document: CompareSearchDocument,
        cells: impl Iterator<Item = &'a GitDiffCell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CompareViewport {
        if let Some(viewport) = self.git_compare_viewports.get(&key) {
            return viewport.clone();
        }
        let restore = if self.paged_compare_navigation(key).is_some() {
            self.git_compare_page_restore.remove(&key.owner).or_else(|| {
                self.git_compare_viewports.get(&CompareViewportKey { split: !key.split, ..key })
                    .map(|viewport| ComparePageRestore { focus: viewport.focus.clone(), selected: viewport.selected.get() })
            })
        } else { None };
        let focus = restore.as_ref().map_or_else(|| cx.focus_handle(), |restore| restore.focus.clone());
        let viewport = CompareViewport::new(key, changes(), measure_compare_code_width(cells, window), source_len,
            folds(), kinds(), focus).with_search_document(document);
        if let Some(selected) = restore.and_then(|restore| restore.selected) { viewport.select_change(selected); }
        self.git_compare_viewports.insert(key, viewport.clone());
        viewport
    }

    fn compare_find(&mut self, key: CompareViewportKey, viewport: &CompareViewport, window: &mut Window, cx: &mut Context<Self>) -> CompareFindUi {
        let find = self.git_compare_find.entry(key.owner).or_insert_with(|| CompareFindUi::new(self.settings_menu_locale, cx)).clone();
        if let CompareViewportOwner::Graph(ticket) = key.owner {
            let patch = self.git_graph_compare_patch.clone();
            if key.full && self.git_graph_compare_full && ticket == self.git_diff_request {
                if let (Some(page), Some(index)) = (patch.full_page, patch.full_index.as_ref()) {
                    let target = find.refresh_paged(index.clone(), page.page, viewport, window, cx);
                    self.request_graph_search_page(target, &patch, self.workspace_generation, ticket, cx);
                    return find;
                }
            }
        }
        if let CompareViewportOwner::BranchRange(instance, ticket) = key.owner {
            if key.full && self.refresh_branch_range_paged_find(instance, ticket, &find, viewport, window, cx) {
                return find;
            }
        }
        find.refresh(viewport, window, cx);
        find
    }

    fn render_compare_navigation(
        &self,
        key: CompareViewportKey,
        viewport: &CompareViewport,
        find: &CompareFindUi,
        scope: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut count = viewport.changes.len();
        let mut selected = viewport.selected.get().map_or(0, |index| index + 1);
        let mut can_previous = viewport.target(false).is_some();
        let mut can_next = viewport.target(true).is_some();
        if let Some((patch, busy)) = self.paged_compare_navigation(key) {
            if let (Some(page), Some(index)) = (patch.full_page, patch.full_index.as_ref()) {
                count = index.change_count();
                let visible = index.page_changes(page.page);
                selected = viewport.selected.get().filter(|&local| local < visible.len()).map_or(0, |local| visible.start + local + 1);
                can_previous = !busy && index.adjacent_page_change(page.page, viewport.selected.get(), false).is_some();
                can_next = !busy && index.adjacent_page_change(page.page, viewport.selected.get(), true).is_some();
            }
        }
        let previous = viewport.clone();
        let next = viewport.clone();
        let all_folds = viewport.clone();
        let show_find = find.clone();
        native_git_compare_viewport::compare_toolbar_row(&format!("{scope}-nav"), &["count", "prev", "next", "find", "fold"])
            .h(px(28.)).min_w_0().flex_shrink_0().flex().items_center().gap_1().px_1()
            .bg(rgb(TOOLBAR)).border_b_1().border_color(rgb(BORDER))
            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED))
                .child(format!("{} {selected}/{count}", tr(locale, "Difference"))))
            .child(icon_button(format!("compare-prev-{scope}"), UiIcon::ChevronUp,
                tr(locale, "Previous difference"), false).w(px(24.)).h(px(24.)).flex_shrink_0().disabled(!can_previous).on_click(cx.listener(move |view, _, window, cx| {
                view.navigate_compare(key, &previous, false, window, cx);
            })))
            .child(icon_button(format!("compare-next-{scope}"), UiIcon::ChevronDown,
                tr(locale, "Next difference"), false).w(px(24.)).h(px(24.)).flex_shrink_0().disabled(!can_next).on_click(cx.listener(move |view, _, window, cx| {
                view.navigate_compare(key, &next, true, window, cx);
            })))
            .child(icon_button(format!("compare-find-show-{scope}"), UiIcon::Search,
                tr(locale, "Find in comparison"), false).w(px(24.)).h(px(24.)).flex_shrink_0().on_click(cx.listener(move |_, _, window, cx| {
                show_find.show(window, cx);
                cx.notify();
            })))
            .when(viewport.has_folds(), |bar| bar.child(icon_button(format!("compare-fold-all-{scope}"),
                if all_folds.all_expanded() { UiIcon::CollapseAll } else { UiIcon::ExpandAll },
                tr(locale, if all_folds.all_expanded() { "Collapse all unchanged" } else { "Expand all unchanged" }),
                false).w(px(24.)).h(px(24.)).flex_shrink_0().on_click(cx.listener(move |_, _, _, cx| {
                all_folds.toggle_all_folds();
                cx.notify();
            }))))
            .into_any_element()
    }

    fn render_git_file_split_table(
        &mut self,
        full: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let rows = if full {
            self.git_file_compare_full_rows.clone()
        } else {
            self.git_file_compare_rows.clone()
        };
        self.render_git_file_split_rows(
            rows, full, false, CompareViewportOwner::Dialog(self.git_file_compare_ticket), false, window, cx,
        )
    }

    pub(super) fn render_git_file_split_rows(
        &mut self,
        rows: Arc<Vec<GitSplitDiffRow>>,
        full: bool,
        embedded: bool,
        owner: CompareViewportOwner,
        compact_code: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = CompareViewportKey { owner, full, split: true };
        let scope = key.scope();
        let viewport = self.compare_viewport(
            key,
            || split_change_starts(&rows),
            rows.len(),
            || if full { split_context_folds(&rows) } else { Vec::new() },
            || split_overview_kinds(&rows),
            CompareSearchDocument::Split(rows.clone()),
            rows.iter().flat_map(|row| [&row.old, &row.new].into_iter().flatten()),
            window,
            cx,
        );
        viewport.horizontal.set_compact(compact_code);
        let find = self.compare_find(key, &viewport, window, cx);
        if !full {
            self.apply_review_finding_jump(owner, |anchor| {
                alera_gpui_desktop::reading_diff::finding_split_row(&rows, anchor)
                    .is_some_and(|row| viewport.reveal_review_source(row))
            }, cx);
        }
        let navigation = self.render_compare_navigation(key, &viewport, &find, &scope, cx);
        let find_bar = render_compare_find_toolbar(&find, &viewport, &scope, self.settings_menu_locale, window, cx);
        let horizontal = viewport.horizontal.clone();
        let display_rows = viewport.rows();
        let fold_view = viewport.clone();
        let active_viewport = viewport.clone();
        let fold_scope = scope.clone();
        let locale = self.settings_menu_locale;
        let list = gpui::uniform_list(
            format!("git-compare-{scope}-split"),
            display_rows.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| display_rows.get(index)).map(|display| {
                    let (source, row) = match *display {
                        CompareDisplayRow::Source(index) => (index, &rows[index]),
                        CompareDisplayRow::Fold { start, len, expanded } => {
                            let fold_view = fold_view.clone();
                            return render_compare_fold_row(
                                format!("compare-fold-{fold_scope}-{start}"),
                                tr(locale, if expanded { "Hide unchanged lines" } else { "Show unchanged lines" }),
                                len, expanded,
                                cx.listener(move |_, _, _, cx| {
                                    fold_view.toggle_fold(start);
                                    cx.notify();
                                }),
                            );
                        }
                    };
                    if let Some(label) = row.label.as_ref() {
                        div().h(px(COMPARE_ROW_HEIGHT)).bg(rgb(0x28364a))
                            .flex().items_center().px_3().text_xs().text_color(rgb(TEXT))
                            .min_w_0().truncate().child(label.clone()).into_any_element()
                    } else {
                        let content = div().h(px(COMPARE_ROW_HEIGHT)).flex().flex_1().min_w_0().items_center()
                            .child(render_searchable_compare_cell(row.old.as_ref(), &horizontal, false, &active_viewport.search_ranges(source, CompareFindLane::Left)))
                            .child(div().w(px(COMPARE_DIVIDER)).h_full().flex_shrink_0().bg(rgb(BORDER)))
                            .child(render_searchable_compare_cell(row.new.as_ref(), &horizontal, false, &active_viewport.search_ranges(source, CompareFindLane::Right)))
                            .into_any_element();
                        render_active_compare_row(content, active_viewport.source_is_selected(source))
                    }
                }).collect::<Vec<_>>()
            }),
        );
        let root = div().id(format!("git-file-compare-split-table-{scope}"))
            .when(embedded, |node| node.flex_1().min_h_0())
            .when(!embedded, |node| node.h(px(418.)))
            .flex().flex_col().min_w_0().bg(rgb(BG))
            .child(navigation)
            .child(find_bar)
            .child(
                div().h(px(24.)).min_w_0().flex_shrink_0().flex().items_center()
                    .border_b_1().border_color(rgb(BORDER)).bg(rgb(TOOLBAR))
                    .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).px_1()
                        .child(if matches!(owner, CompareViewportOwner::Graph(_) | CompareViewportOwner::BranchRange(_, _)) {
                            tr(locale, "Source (old)")
                        } else { tr(locale, "Committed reference \u{00b7} old") }))
                    .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).px_1()
                        .border_l_1().border_color(rgb(BORDER))
                        .child(if matches!(owner, CompareViewportOwner::Graph(_) | CompareViewportOwner::BranchRange(_, _)) {
                            tr(locale, "Target (new)")
                        } else { tr(locale, "Current working file \u{00b7} new") })),
            )
            .child(self.render_workbench_compare_body(list, key, &viewport, &scope, cx));
        bind_compare_find_actions(root, &find, &viewport, cx).into_any_element()
    }

    fn render_git_file_full_unified(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.render_git_file_full_unified_rows(
            self.git_file_compare_full_unified_rows.clone(), false,
            CompareViewportOwner::Dialog(self.git_file_compare_ticket), false, window, cx,
        )
    }

    pub(super) fn render_git_file_full_unified_rows(
        &mut self,
        rows: Arc<Vec<GitDiffCell>>,
        embedded: bool,
        owner: CompareViewportOwner,
        compact_code: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let key = CompareViewportKey { owner, full: true, split: false };
        let scope = key.scope();
        if rows.is_empty() {
            return div().id(format!("git-file-full-unified-empty-{scope}"))
                .when(embedded, |node| node.flex_1().min_h_0())
                .when(!embedded, |node| node.h(px(418.)))
                .p_3().text_color(rgb(MUTED)).child(tr(locale, "Both files are empty")).into_any_element();
        }
        let viewport = self.compare_viewport(key, || unified_change_starts(&rows), rows.len(), || unified_context_folds(&rows), || unified_overview_kinds(&rows), CompareSearchDocument::Unified(rows.clone()), rows.iter(), window, cx);
        viewport.horizontal.set_compact(compact_code);
        let find = self.compare_find(key, &viewport, window, cx);
        let navigation = self.render_compare_navigation(key, &viewport, &find, &scope, cx);
        let find_bar = render_compare_find_toolbar(&find, &viewport, &scope, self.settings_menu_locale, window, cx);
        let horizontal = viewport.horizontal.clone();
        let display_rows = viewport.rows();
        let fold_view = viewport.clone();
        let active_viewport = viewport.clone();
        let fold_scope = scope.clone();
        let locale = self.settings_menu_locale;
        let list = gpui::uniform_list(
            format!("git-compare-{scope}-unified"),
            display_rows.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| display_rows.get(index)).map(|display| match *display {
                    CompareDisplayRow::Source(index) => render_active_compare_row(render_searchable_compare_cell(Some(&rows[index]), &horizontal, true, &active_viewport.search_ranges(index, CompareFindLane::Unified)), active_viewport.source_is_selected(index)),
                    CompareDisplayRow::Fold { start, len, expanded } => {
                        let fold_view = fold_view.clone();
                        render_compare_fold_row(
                            format!("compare-fold-{fold_scope}-{start}"),
                            tr(locale, if expanded { "Hide unchanged lines" } else { "Show unchanged lines" }),
                            len, expanded,
                            cx.listener(move |_, _, _, cx| {
                                fold_view.toggle_fold(start);
                                cx.notify();
                            }),
                        )
                    }
                }).collect::<Vec<_>>()
            }),
        );
        let root = div().id(format!("git-file-full-unified-table-{scope}"))
            .when(embedded, |node| node.flex_1().min_h_0())
            .when(!embedded, |node| node.h(px(418.)))
            .flex().flex_col().min_w_0().bg(rgb(BG))
            .child(navigation)
            .child(find_bar)
            .child(div().h(px(28.)).flex_shrink_0().flex().items_center().px_3()
                .bg(rgb(TOOLBAR)).border_b_1().border_color(rgb(BORDER))
                .text_xs().text_color(rgb(MUTED))
                .child(tr(locale, "Complete file \u{00b7} old deletions and new additions \u{00b7} read-only")))
            .child(self.render_workbench_compare_body(list, key, &viewport, &scope, cx));
        bind_compare_find_actions(root, &find, &viewport, cx).into_any_element()
    }

    pub(super) fn render_git_file_patch_unified_rows(
        &mut self,
        rows: Arc<Vec<GitUnifiedPatchRow>>,
        embedded: bool,
        owner: CompareViewportOwner,
        compact_code: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = CompareViewportKey { owner, full: false, split: false };
        let scope = key.scope();
        let viewport = self.compare_viewport(
            key, || patch_change_starts(&rows), rows.len(), Vec::new,
            || patch_overview_kinds(&rows), CompareSearchDocument::Patch(rows.clone()), rows.iter().map(|row| &row.cell), window, cx,
        );
        viewport.horizontal.set_compact(compact_code);
        let find = self.compare_find(key, &viewport, window, cx);
        self.apply_review_finding_jump(owner, |anchor| {
            alera_gpui_desktop::reading_diff::finding_unified_row(&rows, anchor)
                .is_some_and(|row| viewport.reveal_review_source(row))
        }, cx);
        let navigation = self.render_compare_navigation(key, &viewport, &find, &scope, cx);
        let find_bar = render_compare_find_toolbar(&find, &viewport, &scope, self.settings_menu_locale, window, cx);
        let horizontal = viewport.horizontal.clone();
        let active_viewport = viewport.clone();
        let list = gpui::uniform_list(
            format!("git-compare-{scope}-patch"),
            rows.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                range.filter_map(|index| rows.get(index).map(|row| {
                    let content = render_searchable_compare_cell(Some(&row.cell), &horizontal, true, &active_viewport.search_ranges(index, CompareFindLane::Unified));
                    render_active_compare_row(content, active_viewport.source_is_selected(index))
                })).collect::<Vec<_>>()
            }),
        );
        let root = div().id(format!("git-file-unified-patch-table-{scope}"))
            .when(embedded, |node| node.flex_1().min_h_0())
            .when(!embedded, |node| node.h(px(418.)))
            .flex().flex_col().min_w_0().bg(rgb(BG))
            .child(navigation)
            .child(find_bar)
            .child(self.render_workbench_compare_body(list, key, &viewport, &scope, cx));
        bind_compare_find_actions(root, &find, &viewport, cx).into_any_element()
    }

    /// A pinned comparison is a snapshot, not the live transient dialog.
    /// Switching another tab cannot make this read a different Git revision
    /// or silently change the file contents behind the user's inspection.
    pub(super) fn render_git_file_compare_center_tab(
        &mut self,
        instance: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let Some(tab) = self.git_compare_tabs.get(instance).cloned() else {
            return div()
                .flex_1()
                .min_h_0()
                .p_4()
                .text_color(rgb(MUTED))
                .child(tr(locale, "Git comparison was closed"))
                .into_any_element();
        };
        let generation = self.workspace_generation;
        let full = tab.displayed_full();
        let split = tab.split;
        let owner = CompareViewportOwner::Pinned(instance);
        let content = if split {
            self.render_git_file_split_rows(
                if full {
                    tab.full_rows.clone()
                } else {
                    tab.diff_rows.clone()
                },
                full,
                true,
                owner,
                false,
                window,
                cx,
            )
        } else if full {
            self.render_git_file_full_unified_rows(tab.full_unified_rows.clone(), true, owner, false, window, cx)
        } else if let Some(rows) = tab.unified_patch_rows.clone() {
            self.render_git_file_patch_unified_rows(rows, true, owner, false, window, cx)
        } else {
            div()
                .id("pinned-git-compare-unified-patch")
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_y_scroll()
                .overflow_x_scroll()
                .whitespace_nowrap()
                .bg(rgb(BG))
                .p_3()
                .font_family("Consolas")
                .text_sm()
                .text_color(rgb(TEXT))
                .child(tab.comparison.patch.clone())
                .into_any_element()
        };
        let locale = self.settings_menu_locale;
        let ref_name = &tab.comparison.reference;
        let reference = &tab.comparison.revision_oid;
        let details = format!(
            "{} · {} @ {} → worktree · +{} / -{} · {} · read-only{}",
            tab.comparison.relative.display(),
            ref_name,
            &reference[..reference.len().min(10)],
            tab.additions,
            tab.deletions,
            if full {
                "Full file"
            } else {
                "Differences only"
            },
            if tab.diff_clipped { " · clipped" } else { "" },
        );
        div()
            .id(format!("pinned-git-file-comparison-{instance}"))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(
                div()
                    .h(px(42.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .bg(rgb(TOOLBAR))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child(format!(
                                "{} · {}",
                                tr(locale, "Git file comparison"),
                                tab.title()
                            )),
                    )
                    .child(
                        native_components::compact_action(format!("pinned-compare-content-toggle-{instance}"), tr(locale, if full { "Differences only" } else { "Full file" }), tab.full_available())
                            .when(tab.full_available(), |button| {
                                button.on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        if view.workspace_generation == generation {
                                            if let Some(tab) =
                                                view.git_compare_tabs.get_mut(instance)
                                            {
                                                tab.set_full(!full);
                                                cx.notify();
                                            }
                                        }
                                    },
                                ))
                            }),
                    )
                    .child(
                        native_components::compact_action(format!("pinned-compare-layout-toggle-{instance}"), tr(locale, if split { "Unified view" } else { "Side-by-side view" }), true)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if view.workspace_generation == generation {
                                    if let Some(tab) = view.git_compare_tabs.get_mut(instance) {
                                        tab.split = !tab.split;
                                        cx.notify();
                                    }
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px_3()
                    .py_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &details)),
            )
            .when(tab.full_error.is_some(), |view| {
                view.child(
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr_message(locale, &format!(
                            "Full file unavailable: {} · showing bounded diff only",
                            tab.full_error.as_deref().unwrap_or("unknown")
                        ))),
                )
            })
            .child(content)
            .into_any_element()
    }

    /// Opening a pinned tab uses the exact successful dialog snapshot. It
    /// never re-runs Git, stage, checkout, save or edits a NativeEditor buffer.
    fn pin_git_file_comparison_snapshot(
        &mut self,
        generation: u64,
        ticket: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation || self.git_file_compare_ticket != ticket {
            return;
        }
        let Some((_, Ok(diff))) = self
            .git_file_compare_result
            .as_ref()
            .filter(|(current, _)| *current == ticket)
        else {
            return;
        };
        let comparison = diff.clone();
        let id = match self.git_compare_tabs.open(comparison) {
            Ok(id) => id,
            Err(error) => {
                self.model.set_status(error);
                cx.notify();
                return;
            }
        };
        if let Some(tab) = self.git_compare_tabs.get_mut(id) {
            tab.split = self.git_file_compare_split;
            tab.set_full(self.git_file_compare_full);
        }
        let identity = WorkbenchTabIdentity::GitFileCompare(id);
        self.uncover_workspace();
        self.active_git_compare_tab = Some(id);
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.active_pinned_conflict = None;
        self.git_graph_center_open = false;
        self.git_original_active = false;
        self.explorer_preview_active = false;
        self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
        self.center_git_conflict = None;
        self.sync_mixed_tabs(cx);
        self.mixed_tabs.select(&identity);
        self.mixed_tabs.set_pinned(&identity, true);
        self.mixed_panes.activate(&identity);
        self.model
            .set_status("Pinned an immutable Git comparison in the workbench; no files changed");
        self.save_mixed_pane_layout(cx);
        window.close_all_dialogs(cx);
        cx.notify();
    }

    fn render_git_file_compare_dialog(
        &mut self,
        generation: u64,
        ticket: u64,
        requested_path: &str,
        requested_ref: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        if self.workspace_generation != generation || self.git_file_compare_ticket != ticket {
            return div()
                .p_4()
                .text_color(rgb(MUTED))
                .child(tr(locale, "Workspace or comparison changed. Close this dialog and select again."))
                .into_any_element();
        }
        let result = self
            .git_file_compare_result
            .as_ref()
            .filter(|(current, _)| *current == ticket);
        let (title, detail, patch, valid) = match result {
            Some((_, Ok(diff))) => (
                "Read-only Git comparison",
                format!(
                    "{}  ·  {} @ {}  →  worktree  ·  +{} / -{}{}",
                    diff.relative.display(),
                    diff.reference,
                    &diff.revision_oid[..diff.revision_oid.len().min(10)],
                    self.git_file_compare_additions,
                    self.git_file_compare_deletions,
                    if self.git_file_compare_clipped {
                        " · preview clipped"
                    } else {
                        ""
                    }
                ),
                diff.patch.clone(),
                true,
            ),
            Some((_, Err(error))) => (
                "Git comparison unavailable",
                format!("{requested_path} · {requested_ref}"),
                error.clone(),
                false,
            ),
            _ => (
                "Reading Git comparison",
                format!("{requested_path} · {requested_ref} → worktree · read-only"),
                "Loading committed file revision and working file…".to_owned(),
                false,
            ),
        };
        let split = self.git_file_compare_split;
        let full_available = valid && self.git_file_compare_full_error.is_none();
        let full = self.git_file_compare_full && full_available;
        let full_error = self.git_file_compare_full_error.clone();
        let locale = self.settings_menu_locale;
        let displayed = if valid && split {
            self.render_git_file_split_table(full, window, cx)
        } else if valid && full {
            self.render_git_file_full_unified(window, cx)
        } else if let Some(rows) = self.git_file_compare_patch_rows.clone().filter(|_| valid) {
            self.render_git_file_patch_unified_rows(rows, false, CompareViewportOwner::Dialog(ticket), false, window, cx)
        } else {
            div()
                .id("git-file-compare-unified-patch")
                .h(px(418.0))
                .min_w_0()
                .overflow_y_scroll()
                .overflow_x_scroll()
                .whitespace_nowrap()
                .bg(rgb(BG))
                .p_3()
                .font_family("Consolas")
                .text_sm()
                .text_color(rgb(TEXT))
                .child(if valid { patch } else { tr_message(locale, &patch) })
                .into_any_element()
        };
        div()
            .id("git-file-revision-compare-dialog")
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child(tr(locale, title)),
                    )
                    .when(valid, |bar| {
                        bar.child(
                            native_components::compact_action("git-file-compare-pin-to-workbench", tr(locale, "Pin comparison in workbench"), true)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.pin_git_file_comparison_snapshot(
                                        generation, ticket, window, cx,
                                    );
                                })),
                        )
                    })
                    .when(valid, |bar| {
                        bar.child(
                            native_components::compact_action("git-file-compare-content-toggle", tr(locale, if full { "Differences only" } else { "Full file" }), full_available)
                                .when(full_available, |toggle| {
                                    toggle.on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            if view.workspace_generation == generation
                                                && view.git_file_compare_ticket == ticket
                                            {
                                                view.git_file_compare_full =
                                                    !view.git_file_compare_full;
                                                cx.notify();
                                            }
                                        },
                                    ))
                                }),
                        )
                    })
                    .when(valid, |bar| {
                        bar.child(
                            native_components::compact_action("git-file-compare-layout-toggle", tr(locale, if split { "Unified view" } else { "Side-by-side view" }), true)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if view.workspace_generation == generation
                                        && view.git_file_compare_ticket == ticket
                                    {
                                        view.git_file_compare_split = !view.git_file_compare_split;
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                "{detail} · {} · no Git writes",
                if full {
                    tr(locale, "Complete file")
                } else {
                    tr(locale, "Changed sections only")
                }
            ))))
            .when(valid && !full_available, |panel| {
                panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                    "Full file unavailable: {}. Differences preview remains available.",
                    full_error.unwrap_or_else(|| "Source unavailable".to_owned())
                ))))
            })
            .child(displayed)
            .into_any_element()
    }

    pub(super) fn open_git_file_revision_comparison(
        &mut self,
        relative: PathBuf,
        branch: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_compare_viewports.retain(|key, _| !matches!(key.owner, CompareViewportOwner::Dialog(_)));
        self.git_compare_find.retain(|owner, _| !matches!(owner, CompareViewportOwner::Dialog(_)));
        self.git_file_compare_ticket = self.git_file_compare_ticket.wrapping_add(1);
        let ticket = self.git_file_compare_ticket;
        let generation = self.workspace_generation;
        let (root, relative) = self.git_file_owner(&relative);
        let label = branch.clone().unwrap_or_else(|| "HEAD".to_owned());
        self.git_file_compare_result = None;
        self.git_file_compare_split = true;
        self.git_file_compare_full = true;
        self.git_file_compare_rows = Arc::new(Vec::new());
        self.git_file_compare_full_rows = Arc::new(Vec::new());
        self.git_file_compare_patch_rows = None;
        self.git_file_compare_full_unified_rows = Arc::new(Vec::new());
        self.git_file_compare_full_error = None;
        self.git_file_compare_additions = 0;
        self.git_file_compare_deletions = 0;
        self.git_file_compare_clipped = false;
        self.model.set_status(format!(
            "Comparing {} with {label} (read-only)…",
            relative.display()
        ));
        let owner = cx.entity().downgrade();
        let dialog_path = relative.display().to_string();
        let locale = self.settings_menu_locale;
        window.open_dialog(cx, move |dialog, window, cx| {
            let content = owner
                .upgrade()
                .map(|entity| {
                    entity.update(cx, |view, cx| {
                        view.render_git_file_compare_dialog(
                            generation,
                            ticket,
                            &dialog_path,
                            &label,
                            window,
                            cx,
                        )
                    })
                })
                .unwrap_or_else(|| div().p_4().child(tr(locale, "Workspace closed")).into_any_element());
            dialog
                .title(tr(locale, "Git file comparison"))
                .w(px(1050.))
                .centered()
                .on_cancel(|_, _, _| true)
                .on_ok(|_, _, _| true)
                .child(content)
        });
        cx.spawn(async move |view, cx| {
            let (result, aligned, full_flat, patch_rows) = cx
                .background_spawn(async move {
                    let result =
                        compare_file_with_git_reference(&root, &relative, branch.as_deref());
                    let aligned = result
                        .as_ref()
                        .ok()
                        .map(|diff| align_git_file_patch(&diff.patch));
                    let full_flat = result
                        .as_ref()
                        .ok()
                        .and_then(|diff| diff.full_file.as_ref().ok())
                        .map(flatten_full_file_rows);
                    let patch_rows = result.as_ref().ok().zip(aligned.as_ref())
                        .and_then(|(diff, aligned)| project_unified_patch(&diff.patch, &aligned.rows));
                    (result, aligned, full_flat, patch_rows)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_file_compare_ticket != ticket
                {
                    return;
                }
                view.git_file_compare_patch_rows = patch_rows.map(Arc::new);
                if let Some(aligned) = aligned {
                    view.git_file_compare_additions = aligned.additions;
                    view.git_file_compare_deletions = aligned.deletions;
                    view.git_file_compare_clipped = aligned.clipped;
                    view.git_file_compare_rows = Arc::new(aligned.rows);
                }
                if let Ok(diff) = &result {
                    match &diff.full_file {
                        Ok(full) => {
                            view.git_file_compare_full_rows = Arc::new(full.rows.clone());
                            view.git_file_compare_full_unified_rows =
                                Arc::new(full_flat.unwrap_or_default());
                        }
                        Err(error) => {
                            view.git_file_compare_full_error = Some(error.clone());
                            view.git_file_compare_full = false;
                        }
                    }
                }
                view.model.set_status(match &result {
                    Ok(diff) => format!(
                        "Compared {} with {} without editing files",
                        diff.relative.display(),
                        diff.reference
                    ),
                    Err(error) => format!("File revision comparison refused: {error}"),
                });
                view.git_file_compare_result = Some((ticket, result));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Local branch selection is an inert, searchable list of names returned
    /// by Git2. A typed query never becomes a revspec or shell argument.
    pub(super) fn open_git_file_branch_picker(
        &mut self,
        relative: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_git_file_branch_picker_for_target(relative, None, window, cx);
    }

    pub(super) fn open_git_file_branch_picker_for_target(
        &mut self,
        relative: PathBuf,
        preview_ticket: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) { return; }
        let branches = match list_local_git_branches(&self.git_file_owner(&relative).0) {
            Ok(branches) => branches,
            Err(error) => {
                self.model
                    .set_status(format!("Branch search refused: {error}"));
                cx.notify();
                return;
            }
        };
        if branches.is_empty() {
            self.model
                .set_status("No local branches available for file comparison");
            cx.notify();
            return;
        }
        let input = cx.new(|cx| QuickOpenInput::with_placeholder("Search local branches…", cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let first_focus = std::cell::Cell::new(true);
        let locale = self.settings_menu_locale;
        let viewport = Rc::new(BranchPickerViewport::new());
        // Normalize each enumerated branch once; never turn typed text into
        // a Git reference or shell argument.
        let branches = branches.into_iter().map(|name| (name.to_lowercase(), name)).collect::<Vec<_>>();
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
            let current = viewport.is_active() && owner.upgrade().is_some_and(|entity| {
                let view = entity.read(cx);
                view.workspace_generation == generation
                    && preview_ticket.is_none_or(|ticket| {
                        view.model.preview_tab_for_ticket(ticket).is_some()
                    })
            });
            let raw_query = input.read(cx).query().to_owned();
            viewport.sync_query(&raw_query);
            let query = raw_query.trim().to_lowercase();
            let mut matching = 0usize;
            let mut rows = Vec::new();
            if current {
                for (normalized, name) in &branches {
                    if normalized.contains(&query) {
                        matching += 1;
                        if rows.len() < 60 {
                            rows.push(BranchPickerRow { name: name.clone(), remote: false, label: name.clone() });
                        }
                    }
                }
            }
            let select_owner = owner.clone();
            let select_input = input.clone();
            let select_viewport = viewport.clone();
            let selected_path = relative.clone();
            let content = if !current {
                div().text_sm().child(tr(locale, "Workspace changed. Close and reopen branch search.")).into_any_element()
            } else if rows.is_empty() {
                div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "No matching local branches")).into_any_element()
            } else {
                render_branch_picker_results("git-file-branch-results", Rc::new(rows), &viewport,
                    move |row, window, cx| {
                        if !select_input.update(cx, |input, cx| input.form_action_ready(window, cx))
                            || !select_viewport.can_select(&raw_query, select_input.read(cx).query())
                        {
                            return;
                        }
                        let Some(entity) = select_owner.upgrade() else { return; };
                        if entity.read(cx).workspace_generation != generation { return; }
                        select_viewport.close();
                        window.close_dialog(cx);
                        entity.update(cx, |view, cx| {
                            if view.workspace_generation != generation {
                                return;
                            }
                            if let Some(ticket) = preview_ticket {
                                let current = view.legacy_preview_git_relative(generation, ticket);
                                if current.as_ref().ok() != Some(&selected_path) {
                                    view.legacy_preview_action_cancelled(cx);
                                    return;
                                }
                            }
                            view.open_git_file_revision_comparison(
                                selected_path.clone(), Some(row.name.clone()), window, cx,
                            );
                        });
                    })
            };
            let cancel_viewport = viewport.clone();
            let close_viewport = viewport.clone();
            let cancel_input = input.clone();
            dialog
                .title(tr(locale, "Compare With Branch"))
                .w(px(540.))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .on_cancel(move |_, window, cx| {
                    if cancel_viewport.is_active() && !cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                        return false;
                    }
                    cancel_viewport.close();
                    true
                })
                .on_close(move |_, _, _| close_viewport.close())
                .on_ok(|_, _, _| false)
                .child(
                    div()
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().child(input.clone()))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                            "{matching} matching local branch(es); showing up to 60"
                        ))))
                        .child(
                            div()
                                .id("git-file-branch-results-container")
                                .h(px(300.0)).w_full().flex().flex_col().min_h_0()
                                .child(content),
                        ),
                )
        });
    }
}
