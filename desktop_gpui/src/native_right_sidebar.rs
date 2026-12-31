//! The right sidebar: its header, the panel of the chosen view, and the narrow
//! rail that stands in for it while it is closed.

use super::*;
use alera_gpui_desktop::terminal::AgentContextOverview;

mod explorer;
mod git;
mod references;

impl Workbench {
    pub(super) fn build_right_sidebar(
        &mut self,
        context_width: f32,
        context_expanded: bool,
        agent_context: Option<&AgentContextOverview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let _render_timer =
            native_render_metrics::timer(native_render_metrics::Cost::RightSidebarRender);
        let locale = crate::native_ui_language::ui_locale(cx);
        let search_generation = self.workspace_generation;
        div()
            .w(px(context_width))
            .h_full()
            .min_h_0()
            .min_w_0()
            .flex_shrink_0()
            .overflow_hidden()
            .flex()
            .flex_row_reverse()
            .child(
                div()
                    .id("native-right-sidebar-scroll")
                    .w(px(context_width))
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .when(!context_expanded, |panel| panel.hidden())
                    .bg(rgb(PANEL))
                    .border_l_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .id("right-sidebar-view-switch")
                            // Use the same 44px header baseline as Classic.
                            .h(px(SECTION_HEADER_HEIGHT))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .bg(rgb(PANEL))
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            // Classic uses compact, tooltip-backed icon tabs,
                            // not a large segmented Explorer/Git text control.
                            .child(
                                icon_button(
                                    "right-sidebar-explorer",
                                    UiIcon::Files,
                                    tr(locale, "Explorer"),
                                    self.right_sidebar_view == RightSidebarView::Explorer,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.right_sidebar_view = RightSidebarView::Explorer;
                                        view.save_sidebar_layout(cx);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "right-sidebar-search",
                                    UiIcon::Search,
                                    tr(locale, "Search"),
                                    self.right_sidebar_view == RightSidebarView::Search,
                                )
                                .on_click(cx.listener(
                                    |view, _, window, cx| {
                                        view.open_content_search_panel(window, cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "right-sidebar-references",
                                    UiIcon::List,
                                    tr(locale, "References (textual)"),
                                    self.right_sidebar_view == RightSidebarView::References,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.open_references_panel(cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "right-sidebar-git",
                                    UiIcon::Branch,
                                    tr(locale, "Source Control"),
                                    self.right_sidebar_view == RightSidebarView::Git,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.explorer_context_menu = None;
                                        view.right_sidebar_view = RightSidebarView::Git;
                                        view.save_sidebar_layout(cx);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "right-sidebar-pr",
                                    UiIcon::PullRequest,
                                    tr(self.settings_menu_locale, "Pull Requests"),
                                    self.right_sidebar_view == RightSidebarView::PullRequests,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.open_pull_requests_panel(cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "right-sidebar-agent-context",
                                    UiIcon::Bot,
                                    tr(locale, "Agent Context"),
                                    self.right_sidebar_view == RightSidebarView::AgentContext,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.open_agent_context_panel(cx);
                                    },
                                )),
                            )
                            .child(div().flex_1())
                            .child(
                                icon_button(
                                    "right-sidebar-collapse",
                                    UiIcon::ChevronsRight,
                                    tr(locale, "Collapse panel"),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.right_sidebar_visible = false;
                                        this.save_sidebar_layout(cx);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::AgentContext,
                        |sidebar| {
                            sidebar.child(
                                div()
                                    .id("right-agent-context-panel")
                                    .flex_1()
                                    .min_h_0()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            // This sidebar is for the selected Agent's
                                            // context only. The global Kanban Dashboard
                                            // is always rendered in the central workspace.
                                            .child(native_agent_context_ui::panel(
                                                agent_context,
                                                &self.agent_context_expanded,
                                                self.agent_context_selection.as_ref(),
                                                &self.agent_context_pending,
                                                self.agent_context_feedback.as_deref(),
                                                cx,
                                            )),
                                    ),
                            )
                        },
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::Explorer,
                        |sidebar| sidebar.child(self.render_explorer_panel(context_width, cx)),
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::Search,
                        |sidebar| {
                            sidebar.child(self.render_content_search_panel(search_generation, cx))
                        },
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::References
                            && self.semantic_navigation.visible(),
                        |sidebar| sidebar.child(self.render_semantic_navigation(cx)),
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::References
                            && !self.semantic_navigation.visible(),
                        |sidebar| sidebar.child(self.render_references_panel(cx)),
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::PullRequests,
                        |sidebar| sidebar.child(self.render_pull_request_panel(cx)),
                    )
                    .when(
                        self.right_sidebar_view == RightSidebarView::Git,
                        |sidebar| sidebar.child(self.render_git_panel(context_width, window, cx)),
                    ),
            )
            .child(
                div()
                    .id("right-sidebar-rail")
                    .w(px(PROJECTS_COLLAPSED_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .when(context_expanded, |rail| rail.hidden())
                    .items_center()
                    .bg(rgb(PANEL))
                    .border_l_1()
                    .border_color(rgb(BORDER))
                    .child(div().h(px(8.0)))
                    .child(
                        icon_button(
                            "right-rail-explorer",
                            UiIcon::Files,
                            tr(locale, "Explorer"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.right_sidebar_view = RightSidebarView::Explorer;
                            this.right_sidebar_visible = true;
                            this.save_sidebar_layout(cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_button(
                            "right-rail-search",
                            UiIcon::Search,
                            tr(locale, "Search"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_content_search_panel(window, cx);
                        })),
                    )
                    .child(
                        icon_button(
                            "right-rail-references",
                            UiIcon::List,
                            tr(locale, "References"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_references_panel(cx);
                        })),
                    )
                    .child(
                        icon_button(
                            "right-rail-git",
                            UiIcon::Branch,
                            tr(locale, "Source Control"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.right_sidebar_view = RightSidebarView::Git;
                            this.explorer_context_menu = None;
                            this.right_sidebar_visible = true;
                            this.save_sidebar_layout(cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_button(
                            "right-rail-pr",
                            UiIcon::PullRequest,
                            tr(self.settings_menu_locale, "Pull Requests"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_pull_requests_panel(cx);
                        })),
                    )
                    .child(
                        icon_button(
                            "right-rail-agents",
                            UiIcon::Bot,
                            tr(locale, "Agent Context"),
                            self.right_sidebar_view == RightSidebarView::AgentContext,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_agent_context_panel(cx);
                        })),
                    )
                    .child(div().flex_1())
                    .child(
                        icon_button(
                            "right-rail-expand",
                            UiIcon::ChevronsLeft,
                            tr(locale, "Expand panel"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.right_sidebar_visible = true;
                            this.save_sidebar_layout(cx);
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }
}
