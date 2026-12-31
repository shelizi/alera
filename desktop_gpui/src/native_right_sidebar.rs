//! The right sidebar as a view of its own: its header, the panel of the chosen
//! view, and the narrow rail that stands in for it while it is closed. Terminal
//! output and a blinking cursor reuse what the sidebar painted.
//!
//! The Agent Context panel belongs to the sidebar. The other panels show state
//! that commands, menus, dialogs and MCP share, so that state stays in the
//! Workbench, and every notification of the Workbench also rebuilds the
//! sidebar. What only changes the terminals, the cursor or a spinner asks for
//! `Workbench::redraw_outside_panels` instead.
//!
//! The sidebar enters the Workbench while it is drawn. Code of the Workbench
//! that runs there must not touch the `RightSidebar` entity, or GPUI panics.

use super::*;
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui::WeakEntity;

mod explorer;
mod git;
mod references;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) mod smoke;

/// What decides the shape of the sidebar, or can change without a notification
/// of the Workbench, such as the width while the window is resized.
#[derive(Clone, PartialEq)]
struct RightSidebarInputs {
    locale: UiLocale,
    view: RightSidebarView,
    width: f32,
    expanded: bool,
    workspace_generation: u64,
    agent_context: Option<native_agent_context_ui::SelectedContext>,
    /// The history shows how long ago a commit was made.
    minute: u64,
}

pub(super) struct RightSidebar {
    pub(super) workbench: WeakEntity<Workbench>,
    inputs: Option<RightSidebarInputs>,
    pub(super) agent_context: native_agent_context_ui::PanelState,
}

impl RightSidebar {
    pub(super) fn new(workbench: WeakEntity<Workbench>) -> Self {
        Self {
            workbench,
            inputs: None,
            agent_context: Default::default(),
        }
    }

    fn follow(&mut self, inputs: Option<RightSidebarInputs>) {
        let before = self.agent_context_identity().cloned();
        self.inputs = inputs;
        if self.agent_context_identity() != before.as_ref() {
            self.agent_context = Default::default();
        }
    }

    pub(super) fn agent_context_identity(
        &self,
    ) -> Option<&native_agent_context_ui::ContextIdentity> {
        let context = self.inputs.as_ref()?.agent_context.as_ref()?;
        Some(&context.identity)
    }
}

impl Render for RightSidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let _render_timer =
            native_render_metrics::timer(native_render_metrics::Cost::RightSidebarRender);
        let inputs = self.inputs.clone();
        let content = inputs.and_then(|inputs| {
            let agent_context = (inputs.view == RightSidebarView::AgentContext).then(|| {
                native_agent_context_ui::panel(
                    inputs.agent_context.as_ref(),
                    &self.agent_context,
                    cx,
                )
            });
            self.workbench
                .update(cx, |view, cx| {
                    view.build_right_sidebar(&inputs, agent_context, window, cx)
                })
                .ok()
        });
        div().size_full().children(content)
    }
}

impl Workbench {
    /// Keeps the sidebar in step with the Workbench from here on.
    pub(super) fn follow_with_right_sidebar(&mut self, cx: &mut Context<Self>) {
        cx.observe_self(|view, cx| view.right_sidebar.update(cx, |_, cx| cx.notify()))
            .detach();
        let redraw = self.terminal_redraw.entity_id();
        self.terminal_cursor_blink.redraw_through(redraw);
        native_spinner::redraw_through(cx.entity_id(), redraw, cx);
    }

    /// Draws the Workbench again for a change that no panel of the right
    /// sidebar shows. Observers of the Workbench are not told.
    pub(super) fn redraw_outside_panels(&self, cx: &mut Context<Self>) {
        self.terminal_redraw.update(cx, |_, cx| cx.notify());
    }

    pub(super) fn render_right_sidebar(
        &self,
        width: f32,
        expanded: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let inputs = Some(RightSidebarInputs {
            locale: crate::native_ui_language::ui_locale(cx),
            view: self.right_sidebar_view,
            width,
            expanded,
            workspace_generation: self.workspace_generation,
            agent_context: self.selected_agent_context(),
            minute: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |time| time.as_secs() / 60),
        });
        let sidebar = self.right_sidebar.clone();
        // A notification during drawing would come too late for this frame.
        let changed = sidebar.read(cx).inputs != inputs;
        if changed {
            sidebar.update(cx, |sidebar, _| sidebar.follow(inputs));
        }
        div()
            .w(px(width))
            .h_full()
            .min_h_0()
            .min_w_0()
            .flex_shrink_0()
            .overflow_hidden()
            .child(self.terminal_redraw.clone())
            .child(if changed {
                sidebar.into_any_element()
            } else {
                sidebar
                    .cached(gpui::StyleRefinement::default().size_full())
                    .into_any_element()
            })
            .into_any_element()
    }

    fn build_right_sidebar(
        &mut self,
        inputs: &RightSidebarInputs,
        agent_context: Option<gpui::AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = inputs.locale;
        let context_width = inputs.width;
        let context_expanded = inputs.expanded;
        let search_generation = inputs.workspace_generation;
        div()
            .size_full()
            .min_h_0()
            .min_w_0()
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
                                            .children(agent_context),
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
