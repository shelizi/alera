use alera_gpui_desktop::{
    git_branch_compare::{BranchFileComparison, ComparedFile},
    native_i18n::{tr, UiLocale},
    visual_tokens::{MUTED, TEXT},
};
use crate::native_components::{icon, icon_button, UiIcon};
use gpui::{div, prelude::*, px, rgb, App, Window};
use gpui_kit::component::list::ListItem;
use std::{rc::Rc, sync::Arc};

/// Keep the virtual file list beside the patch until it would starve
/// the comparison controls or leave too little readable code.
pub(super) fn committed_files_inline(pane_width: f32) -> bool {
    pane_width.is_finite() && pane_width >= 320.
}

/// Classic status vocabulary, with an explicit type-change entry because
/// Git also reports changes to the file's mode/type in this inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ComparedFileStatus {
    #[default]
    All,
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

impl ComparedFileStatus {
    pub(super) const OPTIONS: [Self; 7] = [
        Self::All, Self::Added, Self::Modified, Self::Deleted,
        Self::Renamed, Self::Copied, Self::TypeChanged,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All statuses",
            Self::Added => "Added (A)",
            Self::Modified => "Modified (M)",
            Self::Deleted => "Deleted (D)",
            Self::Renamed => "Renamed (R)",
            Self::Copied => "Copied (C)",
            Self::TypeChanged => "Type changed (T)",
        }
    }

    fn matches(self, file: &ComparedFile) -> bool {
        match self {
            Self::All => true,
            Self::Added => file.status == "A",
            Self::Modified => file.status == "M",
            Self::Deleted => file.status == "D",
            Self::Renamed => file.status == "R",
            Self::Copied => file.status == "C",
            Self::TypeChanged => file.status == "T",
        }
    }
}

/// Immutable snapshot indices rather than duplicated file rows. A narrower
/// query or status can only match a subset of its previous results.
#[derive(Default)]
pub(super) struct CommittedFilePickerResults {
    query: Option<String>,
    needle: String,
    status: ComparedFileStatus,
    pub(super) indices: Arc<Vec<usize>>,
    cursor: usize,
}

impl CommittedFilePickerResults {
    #[cfg(test)]
    pub(super) fn sync(&mut self, files: &[ComparedFile], raw: &str, initial: Option<usize>) -> bool {
        self.sync_filtered(files, raw, ComparedFileStatus::All, initial)
    }

    pub(super) fn sync_filtered(&mut self, files: &[ComparedFile], raw: &str, status: ComparedFileStatus, initial: Option<usize>) -> bool {
        if self.is_displayed_filtered(raw, status) { return false; }
        let needle = raw.trim().to_lowercase();
        let first = self.query.is_none();
        self.query = Some(raw.to_owned());
        if !first && self.needle == needle && self.status == status { return false; }
        let matches = |index: usize| {
            status.matches(&files[index]) &&
                (needle.is_empty() || files[index].display_path().to_lowercase().contains(&needle))
        };
        let narrower = !first && needle.starts_with(&self.needle)
            && (self.status == status || self.status == ComparedFileStatus::All);
        self.indices = Arc::new(if narrower {
            self.indices.iter().copied().filter(|&index| matches(index)).collect()
        } else {
            (0..files.len()).filter(|&index| matches(index)).collect()
        });
        self.needle = needle;
        self.status = status;
        self.cursor = if first {
            initial.and_then(|index| self.indices.binary_search(&index).ok()).unwrap_or(0)
        } else { 0 };
        true
    }

    #[cfg(test)]
    pub(super) fn is_displayed(&self, raw: &str) -> bool {
        self.is_displayed_filtered(raw, ComparedFileStatus::All)
    }

    pub(super) fn is_displayed_filtered(&self, raw: &str, status: ComparedFileStatus) -> bool {
        self.query.as_deref() == Some(raw) && self.status == status
    }

    pub(super) fn selected(&self) -> Option<usize> {
        self.indices.get(self.cursor).copied()
    }

    pub(super) fn position(&self) -> Option<usize> {
        self.selected().map(|_| self.cursor)
    }

    pub(super) fn navigate(&mut self, key: &str) -> Option<usize> {
        self.cursor = crate::quick_open_ui::quick_open_move_selection(key, false, self.cursor, self.indices.len())?;
        Some(self.cursor)
    }
}

#[cfg(test)]
mod layout_tests {
    use super::committed_files_inline;

    #[test]
    fn picker_selection_tracks_snapshot_indices_and_normalized_query() {
        use super::{CommittedFilePickerResults, ComparedFile};
        let files = ["alpha.txt", "beta.rs", "中文.rs", "nested/BETA.txt"].into_iter()
            .map(|path| ComparedFile { old_path: Some(path.into()), new_path: Some(path.into()), status: "M" })
            .collect::<Vec<_>>();
        let mut results = CommittedFilePickerResults::default();
        assert!(results.sync(&files, "", Some(2)));
        assert_eq!(results.selected(), Some(2));
        assert_eq!(results.navigate("down"), Some(3));
        assert_eq!(results.navigate("down"), Some(3));
        assert_eq!(results.navigate("up"), Some(2));
        assert!(results.sync(&files, "be", Some(2)));
        assert_eq!(&*results.indices, &[1, 3]);
        assert_eq!(results.selected(), Some(1));
        assert_eq!(results.navigate("down"), Some(1));
        let cached = results.indices.clone();
        assert!(!results.sync(&files, " BE ", Some(2)));
        assert!(std::sync::Arc::ptr_eq(&cached, &results.indices));
        assert!(results.is_displayed(" BE "));
        assert_eq!(results.selected(), Some(3));
        assert!(results.sync(&files, "beta.rs", Some(2)));
        assert_eq!(&*results.indices, &[1]);
        assert!(results.sync(&files, "中文", Some(2)));
        assert_eq!(results.selected(), Some(2));
        assert!(results.sync(&files, "missing", None));
        assert_eq!(results.selected(), None);
        assert_eq!(results.navigate("down"), None);
        assert!(results.sync(&files, "", None));
        assert_eq!(&*results.indices, &[0, 1, 2, 3]);
    }

    #[test]
    fn incremental_picker_filter_matches_full_scan_in_large_snapshot() {
        use super::{CommittedFilePickerResults, ComparedFile};
        let files = (0..40_000).map(|index| ComparedFile {
            old_path: Some(format!("folder/{index:05}.rs").into()),
            new_path: Some(format!("renamed/{index:05}.rs").into()),
            status: "R",
        }).collect::<Vec<_>>();
        let mut results = CommittedFilePickerResults::default();
        for query in ["", "r", "ren", "renamed/0", "renamed/012", "renamed/0123", "renamed/01", "folder/399", "missing", ""] {
            results.sync(&files, query, None);
            let expected = files.iter().enumerate().filter_map(|(index,file)| file.display_path().to_lowercase().contains(query).then_some(index)).collect::<Vec<_>>();
            assert_eq!(&*results.indices, &expected);
        }
    }

    #[test]
    fn status_and_path_filters_compose_without_losing_snapshot_indices() {
        use super::{CommittedFilePickerResults, ComparedFile, ComparedFileStatus as S};
        let files = [
            ("src/alpha.rs", "A"), ("src/beta.rs", "M"), ("docs/beta.md", "D"),
            ("src/renamed.rs", "R"), ("copy.rs", "C"), ("mode.rs", "T"), ("other", "!"),
        ].into_iter().map(|(path, status)| ComparedFile {
            old_path: (status != "A").then(|| path.into()),
            new_path: (status != "D").then(|| path.into()), status,
        }).collect::<Vec<_>>();
        let mut r = CommittedFilePickerResults::default();
        for (query, status, expected) in [
            ("", S::All, vec![0,1,2,3,4,5,6]),
            ("src", S::All, vec![0,1,3]),
            ("src", S::Modified, vec![1]),
            ("src", S::Added, vec![0]),
            ("src", S::All, vec![0,1,3]),
            ("BETA", S::Deleted, vec![2]),
            ("", S::Renamed, vec![3]),
            ("", S::Copied, vec![4]),
            ("", S::TypeChanged, vec![5]),
            ("missing", S::TypeChanged, vec![]),
            ("", S::All, vec![0,1,2,3,4,5,6]),
        ] {
            r.sync_filtered(&files, query, status, None);
            assert_eq!(&*r.indices, &expected);
            assert!(r.is_displayed_filtered(query,status));
            assert_eq!(r.selected(), expected.first().copied());
            if status != S::All { assert!(!r.is_displayed_filtered(query, S::All)); }
        }
    }

    #[test]
    fn status_filters_reuse_indices_for_equivalent_query_and_rescan_when_broadened() {
        use super::{CommittedFilePickerResults, ComparedFile, ComparedFileStatus as S};
        let files = (0..40_000).map(|i| {
            let path = format!("folder/{i:05}.rs");
            ComparedFile { old_path: Some(path.clone().into()), new_path: Some(path.into()), status: if i%2==0 {"M"}else{"R"} }
        }).collect::<Vec<_>>();
        let mut r = CommittedFilePickerResults::default();
        for (query, status) in [("",S::All),("folder/0",S::All),("folder/0",S::Modified),
            (" FOLDER/0 ",S::Modified),("folder/0",S::Renamed),("folder/0",S::All),("",S::All)] {
            r.sync_filtered(&files, query, status, None);
            let needle = query.trim().to_lowercase();
            let expected = files.iter().enumerate().filter_map(|(i,f)|
                (status.matches(f) && f.display_path().to_lowercase().contains(&needle)).then_some(i)
            ).collect::<Vec<_>>();
            assert_eq!(&*r.indices,&expected);
        }
        let indices=r.indices.clone();
        assert!(!r.sync_filtered(&files, " ", S::All, None));
        assert!(std::sync::Arc::ptr_eq(&indices,&r.indices));
    }

    #[test]
    fn changed_files_use_picker_only_when_pane_is_narrow() {
        assert!(!committed_files_inline(f32::NAN));
        assert!(!committed_files_inline(0.));
        assert!(!committed_files_inline(180.));
        assert!(!committed_files_inline(319.9));
        assert!(committed_files_inline(320.));
        assert!(committed_files_inline(720.));
    }
}

pub(super) const COMPARED_FILE_ROW_HEIGHT: f32 = 28.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ComparedFileAction {
    Preview,
    Original,
}

pub(super) fn matches_comparison_snapshot(
    current: Option<&Arc<BranchFileComparison>>,
    expected: &Arc<BranchFileComparison>,
) -> bool {
    current.is_some_and(|current| Arc::ptr_eq(current, expected))
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
thread_local! {
    static PICKER_ORIGINAL_BOUNDS: std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) fn smoke_picker_original_bounds(index: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
    PICKER_ORIGINAL_BOUNDS.with(|recorded| recorded.borrow().get(&format!("committed-picker-row-{index}")).copied())
}

/// Top entry of the committed comparison file switcher for viewing all changed
/// files together in one diff or AI review pass.
pub(super) fn compared_all_files_row(
    id: impl Into<gpui::ElementId>,
    count: usize,
    selected: bool,
    locale: UiLocale,
    on_select: impl Fn(&mut Window, &mut App) + 'static,
) -> ListItem {
    let label = format!("{} ({count})", tr(locale, "All changes"));
    ListItem::new(id)
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .h(px(COMPARED_FILE_ROW_HEIGHT))
        .px_2()
        .py_0()
        .selected(selected)
        .accessibility_label(label.clone())
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(icon(UiIcon::GitCompare, 14., if selected { TEXT } else { MUTED }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(if selected { TEXT } else { MUTED }))
                        .child(label),
                ),
        )
        .on_click(move |_, window, cx| on_select(window, cx))
}

/// Shared Kit row; the enclosing viewport revalidates the snapshot on every
/// action. Nested controls must not also invoke the parent row preview.
pub(super) fn compared_file_row(
    index: usize, file: &ComparedFile, selected: bool, center: bool,
    action: impl Fn(ComparedFileAction, &mut Window, &mut App) + 'static,
) -> ListItem {
    compared_file_row_impl(index, file, selected, center, false, None, action)
}

pub(super) fn compared_file_picker_row(
    index: usize, file: &ComparedFile, selected: bool,
    action: impl Fn(ComparedFileAction, &mut Window, &mut App) + 'static,
) -> ListItem {
    compared_file_row_impl(index, file, selected, true, true, None, action)
}

pub(super) fn compared_file_row_with_stats(
    index: usize, file: &ComparedFile,
    stats: Option<alera_gpui_desktop::git_branch_compare::CommitFileLineStats>,
    action: impl Fn(ComparedFileAction, &mut Window, &mut App) + 'static,
) -> ListItem {
    compared_file_row_impl(index, file, false, true, false, Some(stats), action)
}

fn compared_file_row_impl(
    index: usize, file: &ComparedFile, selected: bool, center: bool, picker: bool,
    stats: Option<Option<alera_gpui_desktop::git_branch_compare::CommitFileLineStats>>,
    action: impl Fn(ComparedFileAction, &mut Window, &mut App) + 'static,
) -> ListItem {
    let status = file.status;
    let path = file.display_path();
    let action = Rc::new(action);
    let preview = action.clone();
    let original = action.clone();
    let row = div();
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let row = if picker && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref() == Ok("1") {
        let scope = format!("committed-picker-row-{index}");
        // Keep this module usable by the standalone Kit smoke examples.
        // Observe the native child layout without replacing a row or button.
        row.on_children_prepainted(move |bounds, _, _| {
            if status != "A" {
                if let Some(bound) = bounds.get(2) {
                    PICKER_ORIGINAL_BOUNDS.with(|recorded| recorded.borrow_mut().insert(scope.clone(), *bound));
                }
            }
        })
    } else { row };
    let _ = picker;
    ListItem::new(("git-compare-file", index))
        .w_full().min_w_0().flex_shrink_0().h(px(COMPARED_FILE_ROW_HEIGHT)).px_2().py_0()
        .selected(selected)
        .accessibility_label(match stats {
            Some(Some(stat)) => format!("{status} · {path} · +{} -{}",stat.additions,stat.deletions),
            Some(None) => format!("{status} · {path} · line counts unavailable"),
            None => format!("{status} · {path}"),
        })
        .child(row.w_full().min_w_0().flex().items_center().gap_2()
            .child(div().w(px(18.)).flex_shrink_0().text_xs().text_color(rgb(TEXT)).child(status))
            .child(div().flex_1().min_w_0().truncate().text_xs()
                .text_color(rgb(if selected { TEXT } else { MUTED })).child(path))
            .when_some(stats,|item,stat|item.child(
                div().flex().items_center().gap_1().flex_shrink_0().text_xs()
                    .when_some(stat,|row,stat|row
                        .child(div().text_color(rgb(alera_gpui_desktop::visual_tokens::AGENT_DONE)).child(format!("+{}",stat.additions)))
                        .child(div().text_color(rgb(alera_gpui_desktop::visual_tokens::AGENT_BLOCKED)).child(format!("-{}",stat.deletions))))
                    .when(stat.is_none(),|row|row.child(div().text_color(rgb(MUTED)).child("N/A")))
            ))
            .when(!center, |item| item.child(
                icon_button(("git-compare-preview", index), UiIcon::Edit, "Preview committed file differences", false)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        preview(ComparedFileAction::Preview, window, cx);
                    })
            ))
            .when(status != "A", |item| item.child(
                icon_button(("git-compare-original", index), UiIcon::Open, "Open committed source-side original as a read-only tab", false)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        original(ComparedFileAction::Original, window, cx);
                    })
            )))
        .on_click(move |_, window, cx| action(ComparedFileAction::Preview, window, cx))
}
