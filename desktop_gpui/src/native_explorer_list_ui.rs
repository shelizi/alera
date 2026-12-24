//! Classic's Explorer rows, shared by the tree, the flat list and the filter
//! results: one drag source, one drop target, one click and one menu.

use super::*;
use alera_gpui_desktop::file_search::ExplorerSearchHit;
use alera_gpui_desktop::git_sidebar_layout::filter_match_ranges;
use alera_gpui_desktop::model::ExplorerEntry;
use alera_gpui_desktop::visual_tokens::FAINT;
use alera_gpui_desktop::workspace_tree::TreeRow;

const ROW_HEIGHT: f32 = 32.0;
const RESULT_HEIGHT: f32 = 48.0;
const INDENT: f32 = 16.0;
const EXPANDER: f32 = 24.0;
/// Classic's `accentSubtle`.
const MATCH_BACKGROUND: u32 = 0xE0E0E01A;

/// What one row shows, taken from whichever list is active.
#[derive(Clone)]
struct ExplorerRowItem {
    path: PathBuf,
    is_directory: bool,
    expanded: bool,
    depth: usize,
    is_symlink: bool,
    has_children: bool,
}

/// Everything the lazy row renderer needs, captured once per frame.
#[derive(Clone)]
pub(super) struct ExplorerListContext {
    pub(super) root: PathBuf,
    pub(super) generation: u64,
    pub(super) visible: Arc<Vec<PathBuf>>,
    pub(super) drag_paths: Arc<Vec<PathBuf>>,
    pub(super) selection: ExplorerMultiSelection,
    pub(super) badges: ExplorerGitBadges,
    pub(super) filter: String,
}

pub(super) enum ExplorerListRows {
    Filter(Vec<ExplorerSearchHit>),
    Tree(Vec<TreeRow>),
    Flat(Vec<ExplorerEntry>),
}

fn highlighted(text: &str, filter: &str, weight: gpui::FontWeight) -> gpui::StyledText {
    let style = gpui::HighlightStyle {
        color: Some(rgb(TEXT).into()),
        background_color: Some(gpui::rgba(MATCH_BACKGROUND).into()),
        font_weight: Some(weight),
        ..Default::default()
    };
    let ranges = filter_match_ranges(text, filter).unwrap_or_default();
    gpui::StyledText::new(text.to_owned()).with_highlights(ranges.into_iter().map(|range| (range, style)))
}

impl Workbench {
    pub(super) fn active_explorer_scroll(&self, cx: &gpui::App) -> &UniformListScrollHandle {
        if self.explorer_filter_input.read(cx).query().trim().is_empty() {
            &self.explorer_scroll
        } else {
            &self.explorer_filter_scroll
        }
    }

    pub(super) fn render_explorer_list(
        &self, rows: ExplorerListRows, list: ExplorerListContext, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (id, count, scroll) = match &rows {
            ExplorerListRows::Filter(hits) => ("explorer-filter-virtual", hits.len(), &self.explorer_filter_scroll),
            ExplorerListRows::Tree(rows) => ("explorer-tree-virtual", rows.len(), &self.explorer_scroll),
            ExplorerListRows::Flat(entries) => ("explorer-flat-virtual", entries.len(), &self.explorer_scroll),
        };
        let item_at = move |list: &ExplorerListContext, index: usize| match &rows {
            ExplorerListRows::Filter(hits) => hits.get(index).map(|hit| ExplorerRowItem {
                path: hit.path.clone(), is_directory: hit.is_directory, expanded: false, depth: 0,
                is_symlink: false, has_children: true,
            }),
            ExplorerListRows::Tree(rows) => rows.get(index).map(|row| ExplorerRowItem {
                path: list.root.join(&row.relative_path), is_directory: row.is_directory,
                expanded: row.expanded, depth: row.depth,
                is_symlink: row.is_symlink, has_children: row.has_children,
            }),
            ExplorerListRows::Flat(entries) => entries.get(index).map(|entry| ExplorerRowItem {
                path: entry.path.clone(), is_directory: entry.is_directory, expanded: false, depth: 0,
                is_symlink: false, has_children: true,
            }),
        };
        gpui::uniform_list(id, count, cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
            range.filter_map(|index| {
                item_at(&list, index).map(|item| view.render_explorer_row(index, item, &list, cx))
            }).collect::<Vec<_>>()
        }))
        .track_scroll(scroll)
        .flex_1().min_h_0().w_full().py_1()
        .into_any_element()
    }

    fn render_explorer_row(
        &self, index: usize, item: ExplorerRowItem, list: &ExplorerListContext, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let generation = list.generation;
        let ExplorerRowItem { path, is_directory, expanded, depth, is_symlink, has_children } = item;
        let filtering = !list.filter.is_empty();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let relative = path.strip_prefix(&list.root).unwrap_or(&path).to_path_buf();
        let relative_label = relative.display().to_string();
        let selected = list.selection.contains(&path);
        let color = if selected { TEXT } else { MUTED };
        let is_source_root = is_directory
            && self.is_source_control_root(&path);

        let drag = ExplorerDragBatch::for_row(&list.root, generation, &path, &list.drag_paths);
        let caption = if drag.len() > 1 {
            tr(locale, "{count} items").replace("{count}", &drag.len().to_string())
        } else {
            name.clone()
        };
        let label = if filtering {
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                .child(div().truncate().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(highlighted(&name, &list.filter, gpui::FontWeight::BOLD)))
                .when(relative_label != name, |label| label.child(
                    div().truncate().text_size(px(11.0)).line_height(px(14.0)).text_color(rgb(FAINT))
                        .child(highlighted(&relative_label, &list.filter, gpui::FontWeight::SEMIBOLD))))
        } else {
            div().flex_1().min_w_0().truncate().child(name.clone())
        };
        let expander = div().w(px(EXPANDER)).h(px(EXPANDER)).flex_shrink_0().flex().items_center().justify_center()
            .when(is_directory && has_children, |slot| slot.child(crate::native_ui_icons::icon(
                if expanded { UiIcon::ChevronDown } else { UiIcon::ChevronRight }, 16.0, MUTED)));

        let tooltip_path = path.clone();
        let tooltip_label = if filtering { relative_label.clone() } else { name.clone() };
        let click_path = path.clone();
        let menu_path = path.clone();
        let drop_path = path.clone();
        let import_path = path.clone();
        let export_root = list.root.clone();
        let visible = Arc::clone(&list.visible);
        div()
            .id(("explorer-row", index))
            .aria_label(relative_label)
            .w_full().min_w_0().h(px(if filtering { RESULT_HEIGHT } else { ROW_HEIGHT }))
            .pr_2().pl(px(if filtering { 12.0 } else { depth as f32 * INDENT }))
            .flex().items_center().text_xs().text_color(rgb(color)).cursor_pointer()
            .map(|row| if selected { row.bg(rgb(ELEVATED)) } else { row.hover(|row| row.bg(rgb(TOOLBAR))) })
            .when(!filtering, |row| row.child(expander))
            .child(if is_symlink {
                crate::native_ui_icons::icon(UiIcon::Link, 15.0, color).into_any_element()
            } else {
                explorer_file_icon_element(&name, is_directory, expanded, 15.0, color).into_any_element()
            })
            .child(div().w(px(6.0)).flex_shrink_0())
            .child(label)
            .children(list.badges.get(&path).map(|badge| {
                div().flex_shrink_0().ml_2().text_size(px(11.0)).font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(badge.color())).child(badge.label())
            }))
            .when(is_source_root, |row| row.child(
                div().id(("explorer-source-root", index)).ml_2().flex_shrink_0()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tr(locale, "Source control root")).build(window, cx)
                    })
                    .child(crate::native_ui_icons::icon(UiIcon::Branch, 14.0, MUTED))))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(native_explorer_tooltip::file_tooltip(
                    &tooltip_label, &tooltip_path, is_directory, &tr(locale, "Last Modified"),
                )).build(window, cx)
            })
            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                if view.workspace_generation == generation {
                    view.click_explorer_row(&click_path, is_directory, &visible, event, window, cx);
                }
            }))
            .on_drag(drag, move |_, _, _, cx| cx.new(|_| TerminalTabDragPreview { label: caption.clone() }))
            .external_drag_payload(move |drag: &ExplorerDragBatch, _, _| {
                let files = ExplorerFiles::new(&export_root).ok()?;
                let entries = drag.external_entries(&files, generation).ok()?;
                Some(gpui::ExternalDragPayload::Files(gpui::FileDragPaths::new(entries)))
            })
            .when(is_directory, |row| {
                row.drag_over::<ExplorerDragBatch>(|style, _, _, _| style.bg(rgb(ELEVATED)))
                    .on_drop(cx.listener(move |view, drag: &ExplorerDragBatch, _, cx| {
                        cx.stop_propagation();
                        view.drop_explorer_batch(drag, &drop_path, cx);
                    }))
            })
            .drag_over::<gpui::ExternalPaths>(|style, _, _, _| style.bg(rgb(ELEVATED)))
            .on_drop(cx.listener(move |view, paths: &gpui::ExternalPaths, _, cx| {
                cx.stop_propagation();
                view.import_explorer_drop(paths.paths().to_vec(), Some(import_path.clone()), cx);
            }))
            .context_menu(Self::kit_explorer_context_menu(cx.entity().downgrade(), Some(menu_path)))
            .into_any_element()
    }

    fn click_explorer_row(
        &mut self, path: &Path, is_directory: bool, visible: &[PathBuf], event: &gpui::ClickEvent,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        self.explorer_context_menu = None;
        let modifiers = event.modifiers();
        // A link opens the file it points to, only while that is in the workspace.
        let target = (!is_directory && std::fs::symlink_metadata(path).is_ok_and(|entry| entry.file_type().is_symlink()))
            .then(|| dunce::canonicalize(path).ok().filter(|target| target.is_file() && target.starts_with(self.model.root())))
            .flatten();
        let file = target.as_deref().unwrap_or(path);
        if !is_directory && Self::is_open_beside_modifier(&modifiers) {
            self.explorer_multi_selection.context_target(path);
            self.explorer_selection = Some(path.to_path_buf());
            self.open_explorer_file_beside(file, window, cx);
            return;
        }
        if self.select_explorer_row(path, visible, modifiers.control || modifiers.platform, modifiers.shift, window, cx) {
            return;
        }
        if is_directory {
            self.open_explorer_folder(path, cx);
        } else {
            self.click_explorer_file(file, event.click_count() >= 2, window, cx);
        }
        cx.notify();
    }

    /// Open or close a folder; a folder found by the filter is shown in the tree.
    pub(super) fn open_explorer_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.explorer_selection = Some(path.to_path_buf());
        let filtering = !self.explorer_filter_input.read(cx).query().trim().is_empty();
        if !filtering && !self.tree_mode {
            if let Some(index) = self.model.entries().iter().position(|entry| entry.path == path) {
                self.model.open_entry(index);
                self.persist_session();
            }
            return;
        }
        let relative = path.strip_prefix(self.model.root()).map(Path::to_path_buf);
        if let (Some(tree), Ok(relative)) = (&mut self.tree, relative) {
            let result = if filtering { tree.reveal_directory(&relative) } else { tree.toggle(&relative) };
            if let Err(error) = result {
                let text = tr(self.settings_menu_locale, "Cannot open folder: {error}");
                self.model.set_error_status(text.replace("{error}", &error.to_string()));
            }
        }
        if filtering {
            self.tree_mode = true;
            self.explorer_filter_input.update(cx, |input, cx| input.clear(cx));
        }
    }

    /// The search box above the list: icon, input, and a button that clears it.
    pub(super) fn render_explorer_filter(&self, active: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .id("explorer-classic-filter")
            .flex_shrink_0().px_2().py_2().flex().items_center().gap_1()
            .border_b_1().border_color(rgb(BORDER))
            .child(crate::native_ui_icons::icon(UiIcon::Search, 14.0, MUTED))
            .child(div().flex_1().min_w_0().child(self.explorer_filter_input.clone()))
            .when(active, |bar| bar.child(
                sidebar_icon_button("explorer-filter-clear", UiIcon::Close, tr(self.settings_menu_locale, "Clear"), false)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.explorer_filter_input.update(cx, |input, cx| input.clear(cx));
                    }))))
            .into_any_element()
    }
}
