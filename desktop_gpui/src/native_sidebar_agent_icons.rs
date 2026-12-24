//! One icon per agent below a workspace row in the Projects sidebar.
use super::*;
use alera_gpui_desktop::workspace_sidebar_order::SIDEBAR_AGENT_ICON_CELL;

const SELECTED_ICON_FILL: u32 = 0x3a3a3a;
const INACTIVE_ICON_OPACITY: f32 = 0.65;

/// Handle, workspace id, tab id, agent type, live state, unread completion, task.
pub(super) type SidebarAgent = (
    String,
    String,
    String,
    String,
    Option<AgentVisualState>,
    bool,
    native_agent_context_ui::AgentTaskPresentation,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentIconBadge {
    Unread,
    State(AgentVisualState),
}

/// A viewed completion needs nothing from the user, so the bare icon is its
/// quiet state.
fn agent_icon_badge(state: Option<AgentVisualState>, unread: bool) -> Option<AgentIconBadge> {
    if unread {
        return Some(AgentIconBadge::Unread);
    }
    state
        .filter(|state| *state != AgentVisualState::Done)
        .map(AgentIconBadge::State)
}

impl Workbench {
    fn sidebar_agent_icon_tooltip(&self, agent: &SidebarAgent) -> String {
        let (handle, workspace_id, tab_id, agent_type, state, unread, task) = agent;
        let locale = self.settings_menu_locale;
        let provider = native_agent_quota_ui::sidebar_agent_display_name(agent_type);
        let status = if *unread {
            format!("{provider} · {}", tr(locale, "Done (Unread)"))
        } else {
            state.map_or_else(|| provider.to_string(), |state| state.tooltip(agent_type, locale))
        };
        let mut tooltip = task.tooltip(&status, locale);
        let host_tab = self
            .host_pin_snapshots
            .get(&(workspace_id.clone(), tab_id.clone()))
            .filter(|tab| tab.terminal_session_id.as_deref() == Some(handle.as_str()));
        // The icon has no caption, so its tooltip must carry the tab title.
        if let Some(title) = host_tab
            .and_then(|tab| tab.title.as_deref())
            .map(str::trim)
            .filter(|title| !title.is_empty() && !tooltip.contains(title))
        {
            tooltip.push('\n');
            tooltip.push_str(title);
        }
        if let Some(status) = host_tab
            .and_then(|tab| tab.title_generation.as_ref())
            .and_then(|generation| generation.status_label())
        {
            tooltip.push('\n');
            tooltip.push_str(&tr(locale, status));
        }
        tooltip
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_sidebar_agent_icon_line(
        &self,
        project_index: usize,
        workspace_path: &Path,
        agents: &[SidebarAgent],
        line: std::ops::Range<usize>,
        indent: f32,
        height: f32,
        active_session: Option<&(String, String, String)>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let first_line = line.start == 0;
        let expanded = self.sidebar_view_options.expanded_agents.contains(workspace_path);
        let toggle_path = workspace_path.to_path_buf();
        div()
            .w_full()
            .min_w_0()
            .h(px(height))
            .pl(px(indent))
            .flex()
            .items_center()
            .children(agents[line].iter().map(|agent| {
                self.render_sidebar_agent_icon(project_index, agent, active_session, cx)
            }))
            .child(div().flex_1())
            .when(first_line, |row| {
                row.child(
                    icon_button(
                        gpui::SharedString::from(format!(
                            "project-tree-agents-toggle:{project_index}:{}",
                            workspace_path.display()
                        )),
                        if expanded { UiIcon::ChevronDown } else { UiIcon::ChevronRight },
                        tr(
                            self.settings_menu_locale,
                            if expanded { "Hide Agent Runs" } else { "Show Agent Runs" },
                        ),
                        false,
                    )
                    .w(px(SIDEBAR_AGENT_ICON_CELL))
                    .h(px(SIDEBAR_AGENT_ICON_CELL))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let expanded = &mut view.sidebar_view_options.expanded_agents;
                        if !expanded.remove(&toggle_path) {
                            expanded.insert(toggle_path.clone());
                        }
                        cx.notify();
                    })),
                )
            })
            .into_any_element()
    }

    fn render_sidebar_agent_icon(
        &self,
        project_index: usize,
        agent: &SidebarAgent,
        active_session: Option<&(String, String, String)>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (handle, workspace_id, tab_id, agent_type, state, unread, _) = agent.clone();
        let selected = active_session.is_some_and(|(active_handle, workspace, tab)| {
            *active_handle == handle && *workspace == workspace_id && *tab == tab_id
        });
        let tooltip = self.sidebar_agent_icon_tooltip(agent);
        let has_title_menu = agent_type != "terminal"
            && self
                .agent_title_snapshot(&handle, &workspace_id, &tab_id)
                .is_some_and(|tab| tab.title_generation.is_some());
        let menu = (handle.clone(), workspace_id.clone(), tab_id.clone());
        let icon = div()
            .id(gpui::SharedString::from(format!(
                "project-tree-agent-icon:{project_index}:{workspace_id}:{tab_id}:{handle}"
            )))
            .relative()
            .w(px(SIDEBAR_AGENT_ICON_CELL))
            .h(px(SIDEBAR_AGENT_ICON_CELL))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .border_color(if selected { rgb(alera_gpui_desktop::visual_tokens::ACCENT) } else { gpui::rgba(0) })
            .when(selected, |icon| icon.bg(rgb(SELECTED_ICON_FILL)))
            .hover(|style| style.bg(rgb(SELECTED_ICON_FILL)))
            .tooltip(move |window, cx| {
                native_agent_context_ui::build_agent_tooltip(tooltip.clone(), window, cx)
            })
            // Brand colors ignore the text color, so the other icons are dimmed.
            .child(
                div()
                    .when(!selected, |icon| icon.opacity(INACTIVE_ICON_OPACITY))
                    .child(native_agent_quota_ui::sidebar_agent_identity_icon(&agent_type, selected)),
            )
            .children(agent_icon_badge(state, unread).map(|badge| {
                div()
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .p(px(1.0))
                    .rounded_full()
                    .bg(rgb(if selected { SELECTED_ICON_FILL } else { PANEL }))
                    .child(match badge {
                        AgentIconBadge::Unread => div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded_full()
                            .bg(rgb(AGENT_WAITING))
                            .into_any_element(),
                        AgentIconBadge::State(state) => {
                            native_agent_quota_ui::agent_run_indicator(state, 8.0)
                        }
                    })
            }))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.open_sidebar_agent_tab(
                    handle.clone(),
                    workspace_id.clone(),
                    tab_id.clone(),
                    agent_type.clone(),
                    cx,
                );
            }));
        if has_title_menu {
            icon.context_menu(Self::kit_sidebar_agent_title_menu(
                cx.entity().downgrade(),
                menu.0,
                menu.1,
                menu.2,
            ))
            .into_any_element()
        } else {
            icon.into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_mark_live_and_unread_agents_but_not_viewed_or_unknown_ones() {
        assert_eq!(agent_icon_badge(None, false), None);
        assert_eq!(agent_icon_badge(Some(AgentVisualState::Done), false), None);
        assert_eq!(
            agent_icon_badge(Some(AgentVisualState::Done), true),
            Some(AgentIconBadge::Unread)
        );
        for state in [
            AgentVisualState::Working,
            AgentVisualState::Waiting,
            AgentVisualState::Blocked,
            AgentVisualState::Interrupted,
        ] {
            assert_eq!(agent_icon_badge(Some(state), false), Some(AgentIconBadge::State(state)));
        }
    }
}
