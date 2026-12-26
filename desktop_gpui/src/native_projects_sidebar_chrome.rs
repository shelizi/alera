//! Icon rail at the far left and resize affordance. Workbench owns sidebar state.
use super::*;

impl Workbench {
    pub(super) fn render_projects_resize_handle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("projects-sidebar-resize-handle")
            .relative()
            .when(self.projects_sidebar_collapsed, |handle| handle.hidden())
            .w(px(SIDEBAR_RESIZE_HANDLE_WIDTH))
            .flex_shrink_0()
            .h_full()
            .when(!self.projects_sidebar_collapsed, |divider| divider.child(
                // Kit owns the hit band, cursor and hover/pressed visuals.
                // Keep Workbench's clamped width and Host persistence.
                resize_handle::<(), Workbench>("projects-sidebar-kit-resize-band", gpui::Axis::Horizontal)
                    .inside(HandleEdge::Leading)
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                        this.sidebar_resize_drag = Some(SidebarResizeDrag {
                            side: SidebarResizeSide::Projects,
                            start_x: f32::from(event.position.x),
                            start_width: this.projects_sidebar_width,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    })),
            ))
    }

    /// Pages and tools of the whole app, at the far left. It stays when the
    /// Projects list is collapsed, so nothing in it moves.
    pub(super) fn render_projects_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.settings_menu_locale;
        let collapsed = self.projects_sidebar_collapsed;
        let workspace = !self.global_agent_maximized && !self.bot_chat_visible();
        div()
            .id("projects-sidebar-rail")
            .w(px(PROJECTS_COLLAPSED_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .bg(rgb(TOOLBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .w_full()
                    .h(px(SECTION_HEADER_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(icon_button(
                        "projects-sidebar-toggle",
                        UiIcon::PanelLeft,
                        tr(locale, if collapsed { "Expand Sidebar" } else { "Collapse Sidebar" }),
                        false,
                    ).on_click(cx.listener(|this, _, _, cx| {
                        this.set_projects_sidebar_collapsed(!this.projects_sidebar_collapsed, cx);
                    }))),
            )
            .child(
                icon_button("rail-workspace", UiIcon::Layers, tr(locale, "Workspace"), workspace)
                    .on_click(cx.listener(|view, _, _, cx| view.show_workspace(cx))),
            )
            .child(
                icon_button(
                    "rail-group-chat", UiIcon::Composer,
                    alera_gpui_desktop::native_i18n::management_tr(locale, "Group Chat"),
                    self.group_chat_visible(),
                )
                .disabled(self.management_panel.is_none())
                .on_click(cx.listener(|view, _, _, cx| view.show_group_chat(cx))),
            )
            .child(self.global_agents_button("rail-agents", cx))
            .child(
                icon_button("rail-automations", UiIcon::CalendarClock, tr(locale, "Automations"), false)
                    .on_click(cx.listener(|view, _, window, cx| view.open_automations(window, cx))),
            )
            .child(div().flex_1())
            .when(collapsed, |rail| {
                rail.child(
                    icon_button("rail-add-project", UiIcon::NewFolder, tr(locale, "Add Project"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_workspace(cx))),
                )
            })
            .child(
                icon_button("rail-command-palette", UiIcon::Keyboard, tr(locale, "Command Palette"), false)
                    .on_click(cx.listener(|view, _, window, cx| view.open_command_palette(window, cx))),
            )
            .child(
                div().pb_2().child(
                    icon_button("rail-settings", UiIcon::Settings, tr(locale, "Settings"), self.settings_section.is_some())
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Err(code) = view.show_native_settings_section("application", cx) {
                                view.model.set_status(format!("Native settings unavailable: {code}"));
                                cx.notify();
                            }
                        })),
                ),
            )
    }
}
