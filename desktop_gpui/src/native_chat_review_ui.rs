//! A worktree looked at from the chat: its changes or its Git Graph in a tab
//! beside the chat. The worktree that is open stays as it is.
//!
//! The Git views belong to a [`Workbench`]. A second one, without a Host, saved
//! state or Terminals, draws them for the other worktree and only shows.
use super::*;
use alera_gpui_desktop::{
    git_working_diff_tabs::WorkingDiffTarget,
    management_runtime_bridge::ManagementRelay,
    native_i18n::{management_template, management_tr},
    worktree_review::{
        place_text, ReviewScope, ReviewState, ReviewTarget, ReviewView, WorkChanges, WorktreeReview,
    },
};
use native_spinner::Spinner;
use std::{cell::Cell, rc::Rc};

/// Below this the header has no room for a button with words.
const NARROW: f32 = 560.;

pub(crate) struct ChatReview {
    owner: gpui::WeakEntity<Workbench>,
    relay: ManagementRelay,
    pub(crate) target: ReviewTarget,
    pub(crate) view: ReviewView,
    pub(crate) scope: ReviewScope,
    pub(crate) review: Option<WorktreeReview>,
    pub(crate) loading: bool,
    failed: bool,
    /// What is drawn was read before the last answer of the Host.
    due: bool,
    /// Draws the Git views, for this folder.
    pub(crate) viewer: Option<(PathBuf, Entity<Workbench>)>,
    pub(crate) branch: Option<u64>,
    pub(crate) working: Option<u64>,
    pub(crate) work: Option<u64>,
    /// The differences of the work, and whether some of them are cut.
    patch: Option<Result<(Arc<str>, bool), ()>>,
    size: Rc<Cell<(f32, f32)>>,
}

/// One text of all files, as Git writes it.
fn join_patches<'a>(files: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    files.fold(String::new(), |mut all, (path, patch)| {
        if !patch.contains("diff --git ") && !patch.starts_with("--- ") {
            all.push_str(&format!("diff --git a/{path} b/{path}\n"));
        }
        all.push_str(patch);
        if !patch.is_empty() && !patch.ends_with('\n') {
            all.push('\n');
        }
        all
    })
}

/// Reads what the report keeps. Runs beside the window.
fn read_work(relay: &ManagementRelay, work: WorkChanges) -> Result<(Arc<str>, bool), ()> {
    let mut cut = false;
    let mut found = Vec::new();
    for file in work.files {
        let patch = match (file.diff, &work.message_id) {
            (Some(patch), _) => patch,
            (None, None) => String::new(),
            (None, Some(message)) => {
                let request = serde_json::json!({"messageId":message,"path":file.path});
                let answer = relay.request("roomChangeDiff", request).map_err(|_| ())?;
                cut |= answer["truncated"] == true;
                answer["diff"].as_str().unwrap_or_default().to_owned()
            }
        };
        cut |= file.truncated;
        found.push((file.path, patch));
    }
    let files = found.iter().map(|(path, patch)| (path.as_str(), patch.as_str()));
    Ok((join_patches(files).into(), cut))
}

impl ChatReview {
    pub(crate) fn new(
        owner: gpui::WeakEntity<Workbench>,
        relay: ManagementRelay,
        target: ReviewTarget,
        view: ReviewView,
    ) -> Self {
        Self {
            owner,
            relay,
            target,
            view,
            scope: ReviewScope::default(),
            review: None,
            loading: false,
            failed: false,
            due: false,
            viewer: None,
            branch: None,
            working: None,
            work: None,
            patch: None,
            size: Default::default(),
        }
    }

    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let (relay, request) = (self.relay.clone(), self.target.request());
        cx.spawn(async move |view, cx| {
            let answer = cx
                .background_spawn(async move { relay.request("roomReview", request).ok() })
                .await;
            let _ = view.update(cx, |view, cx| view.take(answer.as_ref(), cx));
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn take(&mut self, answer: Option<&serde_json::Value>, cx: &mut Context<Self>) {
        self.loading = false;
        self.failed = answer.is_none();
        cx.notify();
        let Some(review) = answer.map(WorktreeReview::read) else {
            return;
        };
        if !review.scopes().contains(&self.scope) {
            self.scope = ReviewScope::default();
        }
        if self.review.as_ref().map(|known| &known.work) != Some(&review.work) {
            self.patch = None;
        }
        self.review = Some(review);
        self.due = true;
        self.load_work(cx);
    }

    pub(crate) fn choose(&mut self, scope: ReviewScope, cx: &mut Context<Self>) {
        self.scope = scope;
        self.due = true;
        self.load_work(cx);
        cx.notify();
    }

    fn load_work(&mut self, cx: &mut Context<Self>) {
        let wanted = self.view == ReviewView::Changes && self.scope == ReviewScope::Work;
        if !wanted || matches!(self.patch, Some(Ok(_))) {
            return;
        }
        let Some(work) = self.review.as_ref().and_then(|review| review.work.clone()) else {
            return;
        };
        self.patch = None;
        let (relay, wanted) = (self.relay.clone(), work.clone());
        cx.spawn(async move |view, cx| {
            let patch = cx.background_spawn(async move { read_work(&relay, wanted) }).await;
            let _ = view.update(cx, |view, cx| {
                // The Host may have told of other changes meanwhile.
                if view.review.as_ref().and_then(|review| review.work.as_ref()) == Some(&work) {
                    view.patch = Some(patch);
                    view.due = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn place(&self) -> String {
        let review = self.review.as_ref();
        let known = review.map(|review| review.worktree.as_str()).filter(|name| !name.is_empty());
        place_text(
            None,
            review.map(|review| review.project.as_str()).unwrap_or_default(),
            known.unwrap_or(&self.target.workspace_name),
            review.and_then(|review| review.branch.as_deref()),
        )
    }

    fn view_icon(&self) -> UiIcon {
        match self.view {
            ReviewView::Changes => UiIcon::GitCompare,
            ReviewView::Graph => UiIcon::Graph,
        }
    }

    /// The Git views of the folder. None when it is not known or unreadable.
    fn viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<Workbench>> {
        let owner = self.owner.upgrade()?;
        // The list is empty for a moment when it could not be read. Whether the
        // worktree is still there is for the Host to say.
        let known = self.viewer.as_ref().map(|(root, _)| root.clone());
        let root = owner.read(cx).workspace_folder(&self.target.workspace_id).or(known)?;
        if let Some((_, viewer)) = self.viewer.as_ref().filter(|(known, _)| *known == root) {
            return Some(viewer.clone());
        }
        let model = WorkbenchModel::new(root.clone()).ok()?;
        let settings = owner.read(cx).native_settings.clone();
        let locale = owner.read(cx).settings_menu_locale;
        let terminal_engine_ui = native_terminal_engine_ui::TerminalEngineUi::new(None);
        let start = WorkbenchStart {
            quiet: true,
            model,
            session_store: None,
            runtime_bridge: None,
            recent_workspaces: Vec::new(),
            saved_projects: Vec::new(),
            native_settings_store: None,
            native_settings_error: None,
            initial_review_url: None,
            initial_visibility: Default::default(),
            initial_native_scrollback_lines: settings.terminal_scrollback_lines as usize,
            native_settings: settings,
            initial_terminal_backend: terminal_engine_ui.startup_policy(),
            terminal_engine_ui,
            open_initial_terminal: false,
            startup_started: Instant::now(),
        };
        let viewer = cx.new(|cx| {
            let mut viewer = workbench_state(start, window, cx);
            viewer.read_only_view = true;
            viewer.settings_menu_locale = locale;
            viewer
        });
        cx.observe(&viewer, |_, _, cx| cx.notify()).detach();
        (self.branch, self.working, self.work) = (None, None, None);
        self.due = true;
        self.viewer = Some((root, viewer.clone()));
        Some(viewer)
    }

    /// Lets the Git views read what the tab shows now.
    fn read_git(&mut self, viewer: &Entity<Workbench>, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.due) {
            return;
        }
        let Some(review) = &self.review else {
            return;
        };
        if self.view == ReviewView::Graph {
            return viewer.update(cx, |viewer, cx| {
                if viewer.git_graph_center_open {
                    viewer.refresh_git(cx);
                    viewer.refresh_git_history(cx);
                } else {
                    viewer.open_center_git_graph(cx);
                }
            });
        }
        match self.scope {
            ReviewScope::Branch => {
                let (Some((name, began)), Some(head)) = (review.base.clone(), review.head.clone())
                else {
                    return;
                };
                let short = head.get(..7).unwrap_or(&head).to_owned();
                let names = (name, review.branch.clone().unwrap_or(short));
                let known = self.branch;
                self.branch = Some(viewer.update(cx, |viewer, cx| {
                    viewer.review_commits(known, began, head, names, cx)
                }));
            }
            ReviewScope::Uncommitted => {
                let known = self.working;
                self.working = viewer.update(cx, |viewer, cx| {
                    viewer.review_working_diff(known, WorkingDiffTarget::AllChanges, cx)
                });
            }
            ReviewScope::Work => {
                let Some(Ok((patch, _))) = &self.patch else {
                    return;
                };
                let name = management_tr(viewer.read(cx).settings_menu_locale, "This Work");
                let target = WorkingDiffTarget::Recorded { name, patch: patch.clone() };
                let known = self.work;
                self.work = viewer
                    .update(cx, |viewer, cx| viewer.review_working_diff(known, target, cx));
            }
        }
    }

    /// Whether something the graph opened covers it.
    fn away_from_graph(viewer: &Workbench) -> bool {
        viewer.active_branch_range_tab.is_some() || viewer.active_working_diff.is_some()
    }

    fn git_view(
        &self,
        viewer: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (width, height) = self.size.get();
        let changes = match (self.view, self.scope) {
            (ReviewView::Graph, _) => None,
            (_, ReviewScope::Branch) => Some((true, self.branch?)),
            (_, ReviewScope::Uncommitted) => Some((false, self.working?)),
            (_, ReviewScope::Work) => Some((false, self.work?)),
        };
        Some(viewer.update(cx, |viewer, cx| {
            let opened = viewer.active_branch_range_tab.map(|id| (true, id));
            let opened = opened.or(viewer.active_working_diff.map(|id| (false, id)));
            match changes.or(opened) {
                Some((true, id)) => viewer.render_branch_range_tab(id, width, window, cx),
                Some((false, id)) => viewer.render_working_diff(id, cx),
                None => viewer.render_center_git_graph(width, height, window, cx),
            }
        }))
    }

    fn header(&self, locale: UiLocale, cx: &mut Context<Self>) -> gpui::Div {
        let place = self.place();
        let whole = place.clone();
        let narrow = self.size.get().0 < NARROW;
        let away = self.view == ReviewView::Graph
            && self.viewer.as_ref().is_some_and(|(_, viewer)| Self::away_from_graph(viewer.read(cx)));
        let ready = self.review.as_ref().is_some_and(|review| review.state == ReviewState::Ready);
        let open = native_components::compact_action(
            "chat-review-open",
            if narrow { String::new() } else { management_tr(locale, "Open in This Worktree") },
            ready,
        )
        .icon(crate::native_ui_icons::menu_icon(UiIcon::External))
        .flex_shrink_0()
        .when(narrow, |button| button.tooltip(management_tr(locale, "Open in This Worktree")))
        .on_click(cx.listener(|view, _, _, cx| {
            let id = view.target.workspace_id.clone();
            let _ = view.owner.update(cx, |owner, cx| owner.open_reviewed_worktree(&id, cx));
        }));
        div()
            .h(px(EDITOR_TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(BORDER))
            .when(away, |bar| {
                let label = tr(locale, "Back to the Graph");
                bar.child(
                    native_components::icon_button("chat-review-back", UiIcon::ChevronLeft, label, false)
                        .on_click(cx.listener(|view, _, _, cx| view.back_to_graph(cx))),
                )
            })
            .child(icon(self.view_icon(), 16., MUTED).flex_shrink_0())
            .child(
                div()
                    .id("chat-review-place")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(whole.clone()).build(window, cx)
                    })
                    .child(place),
            )
            .child(
                native_components::icon_button(
                    "chat-review-refresh",
                    UiIcon::Refresh,
                    management_tr(locale, "Refresh"),
                    false,
                )
                .disabled(self.loading)
                .on_click(cx.listener(|view, _, _, cx| view.load(cx))),
            )
            .child(open)
    }

    pub(crate) fn back_to_graph(&mut self, cx: &mut Context<Self>) {
        let Some((_, viewer)) = &self.viewer else {
            return;
        };
        viewer.update(cx, |viewer, cx| {
            if let Some(id) = viewer.active_branch_range_tab {
                viewer.close_mixed_tab(&WorkbenchTabIdentity::GitBranchCompare(id), cx);
            }
            if let Some(id) = viewer.active_working_diff {
                viewer.close_mixed_tab(&WorkbenchTabIdentity::GitWorkingDiff(id), cx);
            }
            viewer.activate_center_git_graph_tab(cx);
            cx.notify();
        });
    }

    fn scopes(&self, review: &WorktreeReview, locale: UiLocale, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let chips = review.scopes().into_iter().map(|scope| {
            let label = match (scope, &review.base) {
                (ReviewScope::Branch, Some((base, _))) => {
                    management_template(locale, "vs {base}", &[("base", base)])
                }
                (ReviewScope::Branch, None) => management_tr(locale, "This Branch"),
                (ReviewScope::Work, _) => management_tr(locale, "This Work"),
                (ReviewScope::Uncommitted, _) => management_tr(locale, "Uncommitted"),
            };
            let id = ("chat-review-scope", scope as usize);
            native_components::choice_button(id, label, self.scope == scope, true)
                .flex_shrink_0()
                .on_click(cx.listener(move |view, _, _, cx| view.choose(scope, cx)))
        });
        div()
            .id("chat-review-scopes")
            .flex_shrink_0()
            .px_3()
            .py(px(6.))
            .flex()
            .gap_1()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(rgb(BORDER))
            .children(chips.collect::<Vec<_>>())
    }

    /// What there is to know about the shown work beside its files.
    fn work_notes(&self, locale: UiLocale) -> Vec<String> {
        let Some(work) = self.review.as_ref().and_then(|review| review.work.as_ref()) else {
            return Vec::new();
        };
        if self.view != ReviewView::Changes || self.scope != ReviewScope::Work {
            return Vec::new();
        }
        let more = work.more.to_string();
        let more = (work.more > 0).then(|| {
            management_template(locale, "{count} more files are not listed.", &[("count", &more)])
        });
        let shared = work.shared.then(|| {
            management_tr(locale, "Another Agent worked in the same worktree, so some changes may not be from this one.")
        });
        let cut = matches!(self.patch, Some(Ok((_, true))));
        let cut = cut.then(|| management_tr(locale, "The rest is too long to show."));
        [more, shared, cut].into_iter().flatten().collect()
    }
}

impl Render for ChatReview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner.upgrade();
        let locale = owner.map_or(UiLocale::English, |owner| owner.read(cx).settings_menu_locale);
        if let Some((_, viewer)) = &self.viewer {
            if viewer.read(cx).settings_menu_locale != locale {
                viewer.update(cx, |viewer, _| viewer.settings_menu_locale = locale);
            }
        }
        let centered = |child: gpui::AnyElement| {
            div()
                .flex_1()
                .min_h_0()
                .p_6()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgb(MUTED))
                .child(child)
                .into_any_element()
        };
        let words = |text: String| centered(div().max_w(px(520.)).child(text).into_any_element());
        let unreadable = || words(management_tr(locale, "The worktree could not be read."));
        let spinner = || {
            centered(Spinner::new().with_size(px(18.)).color(rgb(alera_gpui_desktop::visual_tokens::ACCENT).into()).into_any_element())
        };
        let note = self.review.as_ref().and_then(|review| review.note(self.view, self.scope));
        let note_free = note.is_none();
        let body = if self.review.is_none() {
            if self.failed { unreadable() } else { spinner() }
        } else if let Some((text, key, name)) = note {
            words(management_template(locale, text, &[(key, &name)]))
        } else if self.scope == ReviewScope::Work && matches!(self.patch, Some(Err(()))) {
            words(management_tr(locale, "The difference could not be loaded."))
        } else if let Some(viewer) = self.viewer(window, cx) {
            self.read_git(&viewer, cx);
            self.git_view(&viewer, window, cx).unwrap_or_else(spinner)
        } else {
            unreadable()
        };
        let review = self.review.as_ref().filter(|review| {
            self.view == ReviewView::Changes && review.state == ReviewState::Ready
        });
        let scopes = review.map(|review| self.scopes(review, locale, cx));
        let stale = (self.failed && self.review.is_some())
            .then(|| management_tr(locale, "The worktree could not be read."));
        let shown = note_free && self.review.is_some();
        let notes = if shown { self.work_notes(locale) } else { Vec::new() };
        let notes = notes.into_iter().chain(stale).map(|text| {
            div().flex_shrink_0().px_3().py_1().text_xs().text_color(rgb(MUTED)).child(text)
        });
        let notes = notes.collect::<Vec<_>>();
        let (size, view) = (self.size.clone(), cx.entity().downgrade());
        // The Git views choose their layout by the room they have.
        let measure = gpui::canvas(
            move |bounds, _, cx| {
                let now = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if size.replace(now) != now {
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        );
        div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(self.header(locale, cx))
            .children(scopes)
            .children(notes)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(measure.absolute().top_0().left_0().size_full())
                    .child(body),
            )
    }
}

impl Workbench {
    fn workspace_folder(&self, id: &str) -> Option<PathBuf> {
        let mut known = self.runtime_catalog.iter().flat_map(|catalog| &catalog.workspaces);
        known.find(|one| one.id == id).map(|one| one.path.clone())
    }

    /// A button of a message, from any window with the chat.
    pub(crate) fn open_chat_review(
        &mut self,
        target: ReviewTarget,
        view: ReviewView,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = &self.runtime_bridge else {
            return;
        };
        let workspace = target.workspace_id.clone();
        let mut open = self.chat_files.reviews.iter();
        let known = open.find(|(_, review)| {
            let review = review.read(cx);
            review.view == view && review.target.same(&target)
        });
        let id = match known {
            Some((id, _)) => *id,
            None => {
                let relay = bridge.management_relay();
                let owner = cx.entity().downgrade();
                let id = self.chat_files.next_id();
                let review = cx.new(|_| ChatReview::new(owner, relay, target, view));
                self.chat_files.reviews.push((id, review));
                id
            }
        };
        self.show_chat_file_tab(id, cx);
        // A Bot may have made this worktree after the projects were read.
        if self.workspace_folder(&workspace).is_none() {
            self.refresh_project_tree(cx);
        }
    }

    /// Goes to the worktree itself. The tab stays.
    pub(crate) fn open_reviewed_worktree(&mut self, id: &str, cx: &mut Context<Self>) {
        let folder = self.workspace_folder(id).and_then(|path| dunce::canonicalize(path).ok());
        let Some(folder) = folder else {
            let failed = management_tr(self.settings_menu_locale, "This worktree could not be opened.");
            return self.show_toast(alera_gpui_desktop::workbench_toast::ToastTone::Error, failed, cx);
        };
        if self.model.root() != folder {
            // Says itself why it could not.
            self.switch_workspace_without_terminal(folder.clone(), cx);
        }
        if self.model.root() == folder {
            self.show_workspace(cx);
        }
    }

    pub(crate) fn chat_review_tabs(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let shown = self.shown_chat_file();
        let reviews = self.chat_files.reviews.iter();
        let chips = reviews.map(|(id, review)| {
            let view = review.read(cx);
            let name = view.review.as_ref().map(|review| review.worktree.clone());
            let name = name.filter(|name| !name.is_empty());
            let name = name.unwrap_or_else(|| view.target.workspace_name.clone());
            let kind = match view.view {
                ReviewView::Changes => management_tr(self.settings_menu_locale, "View Changes"),
                ReviewView::Graph => management_tr(self.settings_menu_locale, "Git Graph"),
            };
            let tooltip = format!("{kind}\n{}", view.place());
            (*id, view.view_icon(), name, tooltip)
        });
        let chips = chips.collect::<Vec<_>>().into_iter();
        let chips = chips.map(|(id, kind, name, tooltip)| {
            self.chat_tab_chip(id, shown == Some(id), kind, name, tooltip, cx)
        });
        chips.collect()
    }
}

#[cfg(test)]
#[test]
fn recorded_differences_name_their_file_once() {
    let files = [("a.txt", "@@ -1 +1 @@\n-a\n+b"), ("b.txt", "diff --git a/b.txt b/b.txt\n+c\n"), ("c.bin", "")];
    assert_eq!(
        join_patches(files.into_iter()),
        "diff --git a/a.txt b/a.txt\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/b.txt b/b.txt\n+c\ndiff --git a/c.bin b/c.bin\n"
    );
}
