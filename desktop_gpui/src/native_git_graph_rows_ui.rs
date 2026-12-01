//! Viewport-only central Git Graph row rendering. Header and commits share
//! identical logical column geometry, including sparse search results.
use super::*;

const ROW_HEIGHT: f32 = 28.0;
const AUTHOR_WIDTH: f32 = 140.0;
const DATE_WIDTH: f32 = 88.0;
const HASH_WIDTH: f32 = 76.0;

pub(super) struct GitGraphViewCache {
    pub workspace_generation: u64,
    pub history_request: u64,
    pub visibility: GitMergedBranchVisibility,
    pub sparse_search: bool,
    pub prepared: Arc<PreparedGitGraph>,
}

fn relative_commit_time(timestamp: i64, now: i64) -> String {
    let age = now.saturating_sub(timestamp).max(0);
    match age {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m ago", age / 60),
        3600..=86399 => format!("{}h ago", age / 3600),
        86400..=604799 => format!("{}d ago", age / 86400),
        _ => chrono::DateTime::<chrono::Utc>::from_timestamp(timestamp, 0)
            .map(|date| date.format("%Y-%m-%d").to_string()).unwrap_or_else(|| "—".into()),
    }
}

fn meta_cell(label: impl Into<gpui::SharedString>, width: f32) -> impl IntoElement {
    div().w(px(width)).flex_shrink_0().min_w_0().truncate().text_xs()
        .text_color(rgb(MUTED)).child(label.into())
}

pub(super) fn graph_column_header(lanes: usize, compact: bool) -> gpui::AnyElement {
    div().id("git-center-graph-column-header").h(px(26.)).flex_shrink_0().w_full()
        .flex().items_center().gap_2().px_2()
        .bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER))
        .child(meta_cell("Graph", native_git_graph_ui::center_graph_lane_width(lanes, compact)))
        .child(div().flex_1().min_w_0().text_xs().text_color(rgb(MUTED)).child("Commit"))
        .when(!compact, |row| row.child(meta_cell("Author", AUTHOR_WIDTH)).child(meta_cell("Date", DATE_WIDTH)))
        .child(meta_cell("Hash", HASH_WIDTH)).into_any_element()
}

impl Workbench {
    pub(super) fn render_git_graph_viewport_row(
        &mut self, index: usize, row: &PreparedGitGraphRow, lane_count: usize,
        compact_graph: bool, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let oid = row.commit.oid.clone();
        let menu_subject = row.commit.subject.clone();
        let menu_oid = oid.clone();
        let is_merge = row.commit.parent_ids.len() > 1;
        let selected = self.git_graph_selected_commit.as_deref() == Some(oid.as_str());
        let generation = self.workspace_generation;
        let history_request = self.git_history_request;
        let badge_limit = if compact_graph { 1 } else { 3 };
        let hidden_labels = row.labels.len().saturating_sub(badge_limit);
        let overflow_menu = (hidden_labels > 0).then(|| Self::kit_git_graph_ref_overflow_menu(cx.entity().downgrade(), oid.clone(), row.labels[badge_limit..].to_vec(), generation, self.git_history_request));
        let badges = row.labels.iter().take(badge_limit).enumerate().map(|(label_index, label)| {
            let color = if label.starts_with("refs/remotes/") {
                native_git_graph_ui::REF_REMOTE_COLOR
            } else if label.starts_with("refs/tags/") {
                native_git_graph_ui::REF_TAG_COLOR
            } else { native_git_graph_ui::REF_LOCAL_COLOR };
            let display = label.strip_prefix("refs/tags/").or_else(|| label.strip_prefix("refs/remotes/"))
                .or_else(|| label.strip_prefix("refs/heads/")).unwrap_or(label);
            let limit = if compact_graph { 12 } else { 24 };
            let display = if display.chars().count() > limit {
                format!("{}…", display.chars().take(limit - 1).collect::<String>())
            } else { display.to_owned() };
            let remote = label.starts_with("refs/remotes/");
            let key = label.strip_prefix("refs/heads/").unwrap_or(label).to_owned();
            let ref_target = GraphRefTarget::from_label(self, label, &row.commit.oid);
            let can_star = !label.starts_with("refs/tags/") && ref_target.is_some();
            let favorite = self.git_history_options.favorites.contains(&key);
            let star_enabled = !self.git_favorites_busy && !self.git_history_loading && self.runtime_bridge.is_some();
            let badge = div().id(("git-center-ref-badge", label_index)).flex().items_center().gap_1()
                .max_w(px(if compact_graph { 116. } else { 164. })).min_w_0()
                .px_1().rounded_sm().bg(rgb(ELEVATED)).text_xs().text_color(rgb(color))
                .child(div().min_w_0().truncate().child(display))
                .when(can_star, |badge| badge.child(
                    Button::new(("git-center-ref-star", label_index)).small().ghost()
                        .label(if favorite { "★" } else { "☆" }).selected(favorite)
                        .disabled(!star_enabled).tooltip(if favorite { "Remove From Favorites" } else { "Add To Favorites" })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            cx.stop_propagation();
                            if view.workspace_generation == generation && !view.git_history_loading
                                && view.git_history_options.favorites.contains(&key) == favorite
                                && view.git_history.as_ref().is_some_and(|history|
                                    history.branches.iter().any(|branch| {
                                        let exact = if branch.remote { format!("refs/remotes/{}", branch.name) } else { branch.name.clone() };
                                        exact == key && branch.remote == remote
                                    })) {
                                view.persist_shared_git_favorite(key.clone(), cx);
                            }
                        }))
                ));
            if let Some(target) = ref_target {
                badge.context_menu(Self::kit_git_graph_ref_menu(cx.entity().downgrade(), target)).into_any_element()
            } else { badge.into_any_element() }
        }).collect::<Vec<_>>();
        div().id(("git-center-graph-commit", index))
            .h(px(ROW_HEIGHT)).flex_shrink_0().w_full().min_w_0()
            .flex().items_center().gap_2().px_2().cursor_pointer()
            .when(selected, |item| item.bg(rgb(ACTIVE)))
            .when(!selected && row.is_head, |item| item.bg(rgb(ELEVATED)))
            .hover(|style| style.bg(rgb(ACTIVE)))
            .child(native_git_graph_ui::graph_lane_with_density(
                row.topology.clone(), lane_count, is_merge, row.is_head, compact_graph,
            ))
            .child(div().flex_1().min_w_0().flex().items_center().gap_1().overflow_hidden()
                .children(badges)
                .when_some(overflow_menu, |item, menu| item.child(Button::new(("git-center-ref-overflow", index)).small().ghost().label(format!("+{hidden_labels}")).tooltip("Show remaining references").dropdown_menu(menu)))
                .child(div().flex_1().min_w_0().truncate().text_sm().text_color(rgb(TEXT))
                    .when(row.is_head, |subject| subject.font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(row.commit.subject.clone())))
            .when(!compact_graph, |entry| entry
                .child(meta_cell(row.commit.author.clone(), AUTHOR_WIDTH))
                .child(meta_cell(relative_commit_time(row.commit.timestamp, chrono::Utc::now().timestamp()), DATE_WIDTH)))
            .child(meta_cell(row.commit.short.clone(), HASH_WIDTH))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.workspace_generation == generation
                    && this.git_history_request == history_request
                    && !this.git_history_loading
                {
                    this.preview_git_graph_commit(oid.clone(), cx);
                }
            }))
            .context_menu(Self::kit_git_graph_commit_menu(
                cx.entity().downgrade(), GraphCommitTarget::commit(self, menu_oid, menu_subject), row.commit.parents,
            )).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commit_time_uses_stable_compact_units() {
        assert_eq!(relative_commit_time(100, 100), "now");
        assert_eq!(relative_commit_time(100, 220), "2m ago");
        assert_eq!(relative_commit_time(100, 7300), "2h ago");
        assert_eq!(relative_commit_time(100, 172900), "2d ago");
        assert_eq!(relative_commit_time(0, 864000), "1970-01-01");
    }
}
