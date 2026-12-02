use alera_gpui_desktop::{
    git_branch_compare::{BranchFileComparison, ComparedFile},
    visual_tokens::{MUTED, TEXT},
};
use crate::native_components::{icon_button, UiIcon};
use gpui::{div, prelude::*, px, rgb, App, Window};
use gpui_kit::component::list::ListItem;
use std::{rc::Rc, sync::Arc};

/// Keep the virtual file list beside the patch until it would starve
/// the comparison controls or leave too little readable code.
pub(super) fn committed_files_inline(pane_width: f32) -> bool {
    pane_width.is_finite() && pane_width >= 320.
}

#[cfg(test)]
mod layout_tests {
    use super::committed_files_inline;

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

/// Shared Kit row; the enclosing viewport revalidates the snapshot on every
/// action. Nested controls must not also invoke the parent row preview.
pub(super) fn compared_file_row(
    index: usize, file: &ComparedFile, selected: bool, center: bool,
    action: impl Fn(ComparedFileAction, &mut Window, &mut App) + 'static,
) -> ListItem {
    let status = file.status;
    let path = file.display_path();
    let action = Rc::new(action);
    let preview = action.clone();
    let original = action.clone();
    ListItem::new(("git-compare-file", index))
        .w_full().min_w_0().flex_shrink_0().h(px(COMPARED_FILE_ROW_HEIGHT)).px_2().py_0()
        .selected(selected)
        .accessibility_label(format!("{status} · {path}"))
        .child(div().w_full().min_w_0().flex().items_center().gap_2()
            .child(div().w(px(18.)).flex_shrink_0().text_xs().text_color(rgb(TEXT)).child(status))
            .child(div().flex_1().min_w_0().truncate().text_xs()
                .text_color(rgb(if selected { TEXT } else { MUTED })).child(path))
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
