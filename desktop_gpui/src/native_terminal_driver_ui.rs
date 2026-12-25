//! Classic's mobile driver banner: a phone holds this terminal's viewport, so
//! desktop input pauses until it is taken back or the phone lets go.
use super::*;
use alera_gpui_desktop::visual_tokens::AGENT_WORKING;
use native_components::action_button;
use native_git_compare_viewport::compare_toolbar_row;
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) enum MobileDriverAction {
    TakeBack,
    TakeBackAll,
    SetCollapsed(bool),
}

type MobileDriverHandler = Rc<dyn Fn(MobileDriverAction, &mut Window, &mut App)>;

impl Workbench {
    pub(super) fn terminal_is_mobile_driven(&self, target: &TerminalTabContextTarget) -> bool {
        self.terminal_drivers.is_mobile_driven(&target.handle)
    }

    pub(super) fn apply_terminal_driver_change(
        &mut self,
        session_id: &str,
        mobile_device: Option<String>,
        dims: Option<(u16, u16)>,
    ) {
        self.terminal_drivers.set(session_id, mobile_device);
        // The Host already resized the PTY for the phone, or back for us.
        let target = self
            .terminals
            .tabs
            .iter()
            .position(|tab| tab.handle == session_id)
            .and_then(|index| self.terminals.context_target_at(index));
        if let Some((target, (cols, rows))) = target.zip(dims) {
            if self.terminals.observed_screen_ready(&target) {
                self.terminals.apply_host_accepted_viewport(&target, cols, rows);
            }
        }
    }

    pub(super) fn handle_mobile_driver_action(
        &mut self,
        session_id: &str,
        action: MobileDriverAction,
        cx: &mut Context<Self>,
    ) {
        let sessions = match action {
            MobileDriverAction::SetCollapsed(collapsed) => {
                self.terminal_drivers.set_collapsed(session_id, collapsed);
                cx.notify();
                return;
            }
            MobileDriverAction::TakeBack => vec![session_id.to_owned()],
            MobileDriverAction::TakeBackAll => self.terminal_drivers.driven_sessions(),
        };
        let sent = self.terminal_stream.as_mut().is_some_and(|stream| {
            // Not `all`: one refused request must not skip the others.
            sessions.iter().filter(|id| !stream.reclaim_terminal(id)).count() == 0
        });
        if !sent {
            self.report_reclaim_failure(cx);
        }
    }

    pub(super) fn report_reclaim_failure(&mut self, cx: &mut Context<Self>) {
        let message = tr(self.settings_menu_locale, "Could not take back the terminal. Try again.");
        self.show_toast(alera_gpui_desktop::workbench_toast::ToastTone::Error, message, cx);
    }

    /// `top` clears any pane header the overlay's positioned parent includes.
    pub(super) fn render_mobile_driver_overlay(
        &self,
        pane: PaneSlot,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let target = self.terminals.context_target_at(self.terminal_index_in_pane(pane)?)?;
        if self.host_tab_is_detached(&target) {
            return None;
        }
        let owner = cx.entity().downgrade();
        let session_id = target.handle.clone();
        let handler: MobileDriverHandler = Rc::new(move |action, window, cx| {
            let _ = owner.update(cx, |view, cx| {
                view.handle_mobile_driver_action(&session_id, action, cx);
                if matches!(action, MobileDriverAction::SetCollapsed(_))
                    || view.is_legacy_terminal_preview(pane)
                    || !view.focus_mixed_terminal_pane(pane, cx)
                {
                    return;
                }
                // The click took focus; typing should work once unlocked.
                let input = match pane {
                    PaneSlot::Primary => &view.terminal_input,
                    PaneSlot::Secondary => &view.secondary_terminal_input,
                };
                window.focus(&input.read(cx).focus_handle(cx), cx);
            });
        });
        self.mobile_driver_overlay(&target.handle, &format!("{pane:?}"), top, handler)
    }

    pub(super) fn mobile_driver_overlay(
        &self,
        session_id: &str,
        surface: &str,
        top: f32,
        handler: MobileDriverHandler,
    ) -> Option<gpui::AnyElement> {
        let device = self.terminal_drivers.device(session_id)?;
        let locale = self.settings_menu_locale;
        let id = |control: &str| gpui::SharedString::from(format!("mobile-driver-{surface}-{control}"));
        let on = |action: MobileDriverAction| {
            let handler = handler.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| handler(action, window, cx)
        };
        let phone = |size: f32| native_components::icon(UiIcon::Smartphone, size, AGENT_WORKING).flex_shrink_0();
        let scope = |row: &str| format!("mobile-driver-{surface}-{row}");
        let collapsed = self.terminal_drivers.is_collapsed(session_id);
        let shell = if collapsed {
            compare_toolbar_row(&scope("chip"), &["icon", "label", "take-back", "expand"])
        } else {
            div()
        };
        let panel = shell
            .id(id("panel"))
            // Clicks on the banner must not reach the terminal below it.
            .occlude()
            .max_w_full()
            .min_w_0()
            .bg(rgb(ELEVATED))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .text_sm();
        let panel = if collapsed {
            panel
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .rounded_full()
                .child(phone(12.0))
                .child(div().min_w_0().truncate().text_color(rgb(MUTED)).child(tr(locale, "Phone driving")))
                .child(
                    native_components::compact_action(id("chip-take-back"), tr(locale, "Take Back"), true)
                        .on_click(on(MobileDriverAction::TakeBack)),
                )
                .child(
                    icon_button(id("expand"), UiIcon::ChevronDown, tr(locale, "Expand"), false)
                        .on_click(on(MobileDriverAction::SetCollapsed(false))),
                )
        } else {
            let device = if device.is_empty() { tr(locale, "A Phone") } else { device.to_owned() };
            let title = tr(locale, "{device} is driving this terminal").replace("{device}", &device);
            panel
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded_lg()
                .child(
                    compare_toolbar_row(&scope("header"), &["icon", "label", "collapse"])
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(phone(16.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(TEXT))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            icon_button(id("collapse"), UiIcon::ChevronUp, tr(locale, "Collapse"), false)
                                .on_click(on(MobileDriverAction::SetCollapsed(true))),
                        ),
                )
                .child(div().text_color(rgb(MUTED)).child(tr(locale, "Desktop keyboard is paused")))
                .child(
                    compare_toolbar_row(&scope("actions"), &["take-back", "take-back-all"])
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .pt_2()
                        .child(
                            action_button(id("take-back"), tr(locale, "Take Back This Terminal"), true, false)
                                .on_click(on(MobileDriverAction::TakeBack)),
                        )
                        .when(self.terminal_drivers.driven_count() > 1, |row| {
                            row.child(
                                action_button(id("take-back-all"), tr(locale, "Take Back All Terminals"), false, false)
                                    .on_click(on(MobileDriverAction::TakeBackAll)),
                            )
                        }),
                )
        };
        Some(
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .w_full()
                .px_3()
                .flex()
                .justify_center()
                .child(panel)
                .into_any_element(),
        )
    }
}
