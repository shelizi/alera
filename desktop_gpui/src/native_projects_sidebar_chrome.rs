//! Collapsed Projects rail and resize affordance. Workbench owns sidebar state.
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

    pub(super) fn render_projects_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("projects-sidebar-rail")
            .w(px(PROJECTS_COLLAPSED_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .when(!self.projects_sidebar_collapsed, |rail| rail.hidden())
            .items_center()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .h(px(SECTION_HEADER_HEIGHT))
                    .flex()
                    .items_center()
                    .child(icon_button(
                        "projects-sidebar-expand", UiIcon::PanelLeft, "Expand Sidebar", false,
                    ).on_click(cx.listener(|this, _, _, cx| {
                        this.set_projects_sidebar_collapsed(false, cx);
                    }))),
            )
            .child(icon_button(
                "projects-sidebar-rail-open", UiIcon::NewFolder, "Open project folder", false,
            ).on_click(cx.listener(|this, _, _, cx| {
                this.pick_workspace(cx);
            })))
            .child(div().flex_1())
            .child(
                div()
                    .id("projects-sidebar-rail-footer")
                    .w_full()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .py_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        icon_button(
                            "projects-sidebar-rail-agents", UiIcon::Bot, "Global Agents", self.global_agent_maximized,
                        ).on_click(cx.listener(|view, _, _, cx| {
                            view.open_global_agent_dashboard(cx);
                        })),
                    )
                    .child(
                        icon_button("native-automations-open-collapsed", UiIcon::History, "Automations", false)
                            .on_click(cx.listener(|view, _, window, cx| view.open_automations(window, cx))),
                    )
                    .child(
                        icon_button("native-command-palette-open-collapsed", UiIcon::Keyboard, tr(self.settings_menu_locale, "Command Palette"), false)
                            .on_click(cx.listener(|view, _, window, cx| view.open_command_palette(window, cx))),
                    )
                    .child(
                        icon_button("native-settings-open-collapsed", UiIcon::Settings, "Settings", self.settings_section.is_some())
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
