//! The movable toolbar inside a terminal, matching Classic's
//! `terminal_surface_toolbar.dart`.
use super::native_terminal_tools_ui::TerminalToolKind;
use super::*;
use alera_gpui_desktop::visual_tokens::ACTIVE;

pub(super) const TOOLBAR_INSET: f32 = 4.0;
const TOOLBAR_GAP: f32 = 2.0;
/// Handle, Composer and Refresh, 30px each.
pub(super) const TOOLBAR_WIDTH: f32 = 3.0 * 30.0 + 2.0 * TOOLBAR_GAP;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ToolbarCorner {
    pub left: bool,
    pub bottom: bool,
}

impl ToolbarCorner {
    const ALL: [Self; 4] = [
        Self { left: false, bottom: false },
        Self { left: true, bottom: false },
        Self { left: false, bottom: true },
        Self { left: true, bottom: true },
    ];

    fn from_setting(value: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|corner| Some(corner.setting()) == value)
            .unwrap_or(Self::ALL[0])
    }

    fn setting(self) -> &'static str {
        match (self.left, self.bottom) {
            (false, false) => "topRight",
            (true, false) => "topLeft",
            (false, true) => "bottomRight",
            (true, true) => "bottomLeft",
        }
    }

    fn label(self) -> &'static str {
        match (self.left, self.bottom) {
            (false, false) => "Top Right",
            (true, false) => "Top Left",
            (false, true) => "Bottom Right",
            (true, true) => "Bottom Left",
        }
    }

    fn nearest(position: gpui::Point<gpui::Pixels>, bounds: gpui::Bounds<gpui::Pixels>) -> Self {
        let center = bounds.center();
        Self { left: position.x < center.x, bottom: position.y > center.y }
    }
}

/// Dragging the handle of one pane never moves another window's toolbar.
#[derive(Clone)]
struct ToolbarDrag(gpui::EntityId);

impl Render for ToolbarDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().rounded_md().bg(rgb(ELEVATED)).border_1().border_color(rgb(BORDER_ACTIVE)).p_1()
            .child(crate::native_ui_icons::icon(UiIcon::GripVertical, 16.0, TEXT))
    }
}

impl Workbench {
    pub(super) fn terminal_toolbar_corner(&self) -> ToolbarCorner {
        self.terminal_toolbar_moving.unwrap_or_else(|| {
            ToolbarCorner::from_setting(
                self.settings_extra_values.get("terminal.toolbarCorner").and_then(serde_json::Value::as_str),
            )
        })
    }

    fn save_terminal_toolbar_corner(&mut self, corner: ToolbarCorner, cx: &mut Context<Self>) {
        self.terminal_toolbar_moving = None;
        let saved = self.settings_extra_values.get("terminal.toolbarCorner").and_then(serde_json::Value::as_str);
        if ToolbarCorner::from_setting(saved) != corner {
            self.change_shared_desktop_setting("terminal.toolbarCorner", serde_json::json!(corner.setting()), cx);
        }
        cx.notify();
    }

    fn terminal_corner_tools_target(&self, pane: PaneSlot) -> Option<&TerminalTabContextTarget> {
        let WorkbenchTabIdentity::Host(target) = self.mixed_panes.active_in(pane)? else { return None; };
        (self.terminal_panes.secondary.is_none()
            && self.terminals.context_target_is_live(target) && !self.host_tab_is_detached(target))
            .then_some(target)
    }

    /// Left and right space a row at the top of the terminal must leave free,
    /// because the toolbar takes every click where it lies.
    pub(super) fn terminal_top_row_insets(&self, pane: PaneSlot) -> (f32, f32) {
        let corner = self.terminal_toolbar_corner();
        if corner.bottom || self.terminal_corner_tools_target(pane).is_none() { return (0.0, 0.0); }
        let space = TOOLBAR_INSET * 2.0 + TOOLBAR_WIDTH;
        if corner.left { (space, 0.0) } else { (0.0, space) }
    }

    pub(super) fn render_terminal_corner_tools(
        &self, pane: PaneSlot, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let target = self.terminal_corner_tools_target(pane)?;
        let corner = self.terminal_toolbar_corner();
        let locale = self.settings_menu_locale;
        let owner_id = cx.entity_id();
        let composer_open = self.terminal_composer_open(pane);
        let surface = |button: gpui_kit::component::button::Button, active: bool| {
            button.border_1().border_color(rgb(BORDER)).bg(rgb(if active { ACTIVE } else { ELEVATED }))
        };
        let handle = div()
            .id(gpui::SharedString::from(format!("terminal-toolbar-move-{pane:?}")))
            .cursor(gpui::CursorStyle::OpenHand)
            .on_drag(ToolbarDrag(owner_id), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
            .w(px(30.0)).h(px(30.0)).rounded_md().flex().items_center().justify_center()
            .border_1().border_color(rgb(BORDER)).bg(rgb(ELEVATED))
            .hover(|style| style.bg(rgb(ACTIVE)))
            .tooltip({
                let label = tr(locale, "Move Toolbar");
                move |window, cx| native_agent_context_ui::build_agent_tooltip(label.clone(), window, cx)
            })
            .child(crate::native_ui_icons::icon(UiIcon::GripVertical, 16.0, MUTED))
            .into_any_element();
        let composer_target = target.clone();
        let composer = surface(icon_button(
            gpui::SharedString::from(format!("terminal-tool-{pane:?}-composer")), UiIcon::Composer,
            tr(locale, if composer_open { "Hide Terminal Composer" } else { "Show Terminal Composer" }), composer_open,
        ), composer_open).on_click(cx.listener(move |view, _, window, cx| {
            if view.activate_terminal_for_tool(pane, &composer_target, window, cx) {
                view.open_terminal_tool(TerminalToolKind::Composer, window, cx);
            }
        })).into_any_element();
        let refresh_target = target.clone();
        let refreshing = self.terminal_read_loading.as_ref() == Some(&target.handle);
        let refresh = surface(icon_button(
            gpui::SharedString::from(format!("terminal-tool-{pane:?}-refresh")), UiIcon::Refresh,
            tr(locale, if refreshing { "Refreshing Terminal" } else { "Refresh Terminal" }), false,
        ), false).disabled(refreshing).on_click(cx.listener(move |view, _, window, cx| {
            if view.activate_terminal_for_tool(pane, &refresh_target, window, cx) {
                view.follow_terminal_input(pane);
                view.refresh_terminal_output(cx);
                cx.notify();
            }
        })).into_any_element();
        let mut buttons = vec![composer, refresh];
        buttons.insert(if corner.left { buttons.len() } else { 0 }, handle);
        let menu_owner = cx.entity().downgrade();
        let cluster = div()
            .id(gpui::SharedString::from(format!("terminal-toolbar-{pane:?}")))
            .absolute()
            .map(|bar| if corner.left { bar.left(px(TOOLBAR_INSET)) } else { bar.right(px(TOOLBAR_INSET)) })
            .map(|bar| if corner.bottom { bar.bottom(px(TOOLBAR_INSET)) } else { bar.top(px(TOOLBAR_INSET)) })
            .occlude()
            .flex()
            .gap(px(TOOLBAR_GAP))
            .children(buttons)
            .context_menu(move |mut menu, _, cx| {
                Workbench::mark_native_context_menu_open(&menu_owner, cx);
                for choice in ToolbarCorner::ALL {
                    let owner = menu_owner.clone();
                    menu = menu.item(PopupMenuItem::new(tr(locale, choice.label())).checked(choice == corner)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |view, cx| view.save_terminal_toolbar_corner(choice, cx));
                        }));
                }
                menu
            });
        // The layer itself has no mouse handler besides the toolbar drag, so
        // the terminal below keeps every other pointer event.
        Some(div().absolute().inset_0()
            .on_drag_move(cx.listener(move |view, event: &gpui::DragMoveEvent<ToolbarDrag>, _, cx| {
                if event.drag(cx).0 != owner_id || !event.bounds.contains(&event.event.position) { return; }
                let corner = ToolbarCorner::nearest(event.event.position, event.bounds);
                if view.terminal_toolbar_moving != Some(corner) {
                    view.terminal_toolbar_moving = Some(corner);
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |view, drag: &ToolbarDrag, _, cx| {
                if drag.0 == owner_id {
                    let corner = view.terminal_toolbar_corner();
                    view.save_terminal_toolbar_corner(corner, cx);
                }
            }))
            .child(cluster)
            .into_any_element())
    }

    /// A toolbar click acts on the pane it belongs to, never on the pane that
    /// happened to have the keyboard before.
    fn activate_terminal_for_tool(
        &mut self, pane: PaneSlot, target: &TerminalTabContextTarget, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool {
        let identity = WorkbenchTabIdentity::Host(target.clone());
        if !self.workbench_shortcut_ready(window, cx)
            || self.mixed_panes.active_in(pane) != Some(&identity)
            || !self.terminals.context_target_is_live(target)
        {
            return false;
        }
        if self.terminal_tool_target(pane).as_ref() != Some(target) {
            self.focus_mixed_tab(&identity, window, cx);
        }
        self.terminal_tool_target(pane).as_ref() == Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size, Bounds};

    #[test]
    fn toolbar_snaps_to_the_nearest_corner_and_survives_its_setting() {
        let bounds = Bounds::new(point(px(100.0), px(50.0)), size(px(400.0), px(200.0)));
        for (x, y, setting) in [
            (110.0, 60.0, "topLeft"), (490.0, 60.0, "topRight"),
            (110.0, 240.0, "bottomLeft"), (490.0, 240.0, "bottomRight"),
        ] {
            let corner = ToolbarCorner::nearest(point(px(x), px(y)), bounds);
            assert_eq!(corner.setting(), setting);
            assert_eq!(ToolbarCorner::from_setting(Some(setting)), corner);
        }
        assert_eq!(ToolbarCorner::from_setting(None).setting(), "topRight");
        assert_eq!(ToolbarCorner::from_setting(Some("middle")).setting(), "topRight");
    }
}
