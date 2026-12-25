//! Not Active and Archived group headers of the Projects sidebar.
use super::*;
use alera_gpui_desktop::workspace_sidebar_activity::{SidebarFold, SidebarFoldHeader};

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_sidebar_fold_smoke.rs"]
pub(crate) mod smoke;

impl Workbench {
    pub(super) fn render_sidebar_fold_header(
        &self,
        index: usize,
        root: &std::path::Path,
        header: SidebarFoldHeader,
        height: f32,
        searching: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let label = tr(self.settings_menu_locale, header.fold.label());
        let key = (root.to_path_buf(), header.fold);
        let (glyph, id) = match header.fold {
            SidebarFold::NotActive => (UiIcon::Inactive, "project-fold-not-active"),
            SidebarFold::Archived => (UiIcon::Archive, "project-fold-archived"),
        };
        let row = gpui_kit::component::list::ListItem::new((id, index))
            .w_full().min_w_0().h(px(height)).pl(px(10.0)).pr_1().py_0()
            .cursor_pointer()
            .accessibility_label(format!("{label} ({})", header.count))
            .child(div().w_full().min_w_0().flex().items_center().gap_2()
                .child(icon(glyph, 14.0, MUTED))
                .child(div().flex_1().min_w_0().truncate().text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(MUTED))
                    .child(label))
                .child(div().text_xs().text_color(rgb(MUTED)).child(header.count.to_string()))
                .child(icon(if header.expanded { UiIcon::ChevronUp } else { UiIcon::ChevronDown }, 14.0, MUTED)))
            // A search opens every group without changing what the user chose.
            .on_click(cx.listener(move |view, _, _, cx| {
                if !searching && !view.expanded_sidebar_folds.remove(&key) {
                    view.expanded_sidebar_folds.insert(key.clone());
                }
                cx.notify();
            }));
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let row = div().relative().w_full().h(px(height)).child(row).child(smoke::probe(header));
        row.into_any_element()
    }
}
