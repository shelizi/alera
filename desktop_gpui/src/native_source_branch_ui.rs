//! The source branch list of the forms that create a new branch.
use super::*;
use alera_gpui_desktop::source_branch::{
    chosen_source_branch, default_source_branch, matching_source_branches,
};

/// A search narrows longer lists.
const SHOWN: usize = 200;

#[derive(Default)]
pub(super) struct SourceBranches {
    root: Option<PathBuf>,
    branches: Vec<String>,
    selected: Option<String>,
    search: Option<Entity<QuickOpenInput>>,
    loading: bool,
    error: Option<String>,
    request: u64,
}

impl SourceBranches {
    pub(super) fn chosen(&self, cx: &App) -> Option<String> {
        let typed = self
            .search
            .as_ref()
            .map(|input| input.read(cx).query().to_owned());
        chosen_source_branch(
            &self.branches,
            self.selected.as_deref(),
            typed.as_deref().unwrap_or_default(),
        )
    }
}

impl Workbench {
    pub(super) fn load_source_branches(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let search =
            cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Search source branches"), cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let request = self.source_branches.request + 1;
        self.source_branches = SourceBranches {
            root: Some(root.clone()),
            search: Some(search),
            loading: true,
            request,
            ..SourceBranches::default()
        };
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_core::git::list_branches(&root.to_string_lossy())
                        .map_err(|error| error.to_string())
                })
                .await;
            view.update(cx, |view, cx| {
                let state = &mut view.source_branches;
                if state.request != request {
                    return;
                }
                state.loading = false;
                match result {
                    Ok(branches) => {
                        state.selected = default_source_branch(&branches).map(str::to_owned);
                        state.branches = branches;
                    }
                    Err(error) => state.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_source_branches(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.source_branches;
        let Some(search) = state.search.clone() else {
            return div().into_any_element();
        };
        let query = if state.branches.is_empty() {
            String::new()
        } else {
            search.read(cx).query().to_owned()
        };
        let shown = matching_source_branches(&state.branches, &query);
        let nothing = !state.branches.is_empty() && shown.is_empty();
        let rows: Vec<_> = shown
            .into_iter()
            .take(SHOWN)
            .enumerate()
            .map(|(index, branch)| {
                let selected = state.selected.as_deref() == Some(branch);
                let branch = branch.to_owned();
                div()
                    .id(("source-branch", index))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .truncate()
                    .when(selected, |row| row.bg(rgb(ELEVATED)))
                    .text_color(rgb(if selected { TEXT } else { MUTED }))
                    .child(branch.clone())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.worktree_busy {
                            return;
                        }
                        view.source_branches.selected = Some(branch.clone());
                        cx.notify();
                    }))
            })
            .collect();
        let title = match &state.selected {
            Some(selected) => format!("{}: {selected}", tr(locale, "Source Branch")),
            None => tr(locale, "Source Branch"),
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .child(div().truncate().child(title))
            .child(search)
            .when(state.loading, |body| {
                body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "Loading source branches")),
                )
            })
            .when_some(
                state.error.clone().zip(state.root.clone()),
                |body, (error, root)| {
                    body.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr_message(locale, &error)),
                    )
                    .child(
                        native_components::action_button(
                            "source-branch-retry",
                            tr(locale, "Retry"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.load_source_branches(root.clone(), cx)
                        })),
                    )
                },
            )
            .when(nothing, |body| {
                let text =
                    tr(locale, "No source branches match \"{query}\"").replace("{query}", &query);
                body.child(div().text_xs().text_color(rgb(MUTED)).child(text))
            })
            .when(!rows.is_empty(), |body| {
                body.child(
                    div()
                        .id("source-branch-list")
                        .max_h(px(140.))
                        .overflow_y_scroll()
                        .children(rows),
                )
            })
            .into_any_element()
    }
}
