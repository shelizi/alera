use super::*;

impl Workbench {
    pub(super) fn open_global_agent_history_action(
        &mut self,
        _: &OpenGlobalAgentHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_global_agent_history(window, cx);
    }

    /// Select the current Agent context in the right sidebar only.
    pub(super) fn open_agent_context_panel(&mut self, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::AgentContext;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    /// Only dismiss transient controls. Keep the search results, drafts and
    /// durable uncertain-launch/Resume request IDs intact across navigation.
    pub(super) fn clear_dashboard_popup_state(&mut self) {
        if self.global_agent_transcript_target.is_some() {
            self.close_original_conversation();
        }
        self.global_agent_create_picker = None;
        self.global_agent_create_ack_armed = false;
        self.global_agent_history_resume_expanded = None;
        self.global_agent_history_resume_armed = None;
        self.global_agent_history_clear_armed = false;
    }

    /// Show the global Dashboard inside the center workspace, preserving
    /// both existing sidebars and the selected Editor/Terminal tabs.
    pub(super) fn open_global_agent_dashboard(&mut self, cx: &mut Context<Self>) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = true;
        self.global_agent_history_open = false;
        self.agent_activity.refresh_soon();
        self.refresh_terminals(cx);
        self.refresh_host_tab_pins(cx);
        cx.notify();
    }

    /// Search historical Agent sessions in the center content area, without
    /// expanding/overwriting the user's right sidebar or starting any Agent.
    fn open_global_agent_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = true;
        self.global_agent_history_open = true;
        self.global_agent_history_filters_expanded = false;
        self.explorer_context_menu = None;
        window.focus(
            &self.global_agent_history_input.read(cx).focus_handle(cx),
            cx,
        );
        cx.notify();
    }
}
