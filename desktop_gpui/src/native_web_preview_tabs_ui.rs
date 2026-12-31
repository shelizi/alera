//! Workbench presentation for persisted system web-preview tabs.
use super::*;
use alera_core::web_preview::WebPreviewTarget;

impl Workbench {
    pub(super) fn native_web_preview_overlay_is_open(&self, window: &mut Window, cx: &mut App) -> bool {
        self.settings_section.is_some()
            || self.quick_open.is_some()
            || self.web_preview_prompt_open
            || self.explorer_action.is_some()
            || self.explorer_context_menu.is_some()
            || self.sidebar_options_modal_open
            || self.global_agent_inspector.is_some()
            || self.global_agent_maximized
            || self.bot_chat_visible()
            || self.mixed_tab_context.is_some()
            || self.native_context_menu_open
            || self.native_popup_menu_open
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).popup_menu_open)
            || self
                .secondary_editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).popup_menu_open)
            || self.status_branch_row_menu.is_some()
            || self.git_branch_picker_mode.is_some()
            || self.management_panel.as_ref().is_some_and(|panel| !panel.read(cx).is_floating())
            || self.execution_plans.is_open()
            || self.toasts.read(cx).has_visible_toast()
            || window.has_active_dialog(cx)
            || window.has_active_sheet(cx)
            || self.status_bar.read(cx).has_visible_overlay()
    }

    pub(super) fn prepare_native_web_preview(
        &self,
        window: &mut Window,
        cx: &mut App,
        primary_visible: bool,
        secondary_visible: bool,
    ) {
        let target_for = |slot| {
            self.mixed_panes.active_in(slot).and_then(|active| match active {
                WorkbenchTabIdentity::WebPreview(id) => self.web_preview_native_target(id),
                _ => None,
            })
        };
        let primary = primary_visible.then(|| target_for(PaneSlot::Primary)).flatten();
        let secondary = if secondary_visible && self.mixed_panes.has_secondary() {
            target_for(PaneSlot::Secondary)
        } else {
            None
        };
        let blocked = self.native_web_preview_overlay_is_open(window, cx);
        self.native_web_preview
            .borrow_mut()
            .prepare(primary, secondary, blocked);
    }

    pub(super) fn render_native_web_preview_pane(
        &mut self,
        pane: PaneSlot,
        record: HostWorkspaceTabRecord,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let workbench_id = cx.entity_id();
        let locale = self.settings_menu_locale;
        let id = record.id.clone();
        let target = self.web_preview_native_target(&id);
        self.sync_web_preview_address(pane, &id, cx);
        let index = match pane {
            PaneSlot::Primary => 0,
            PaneSlot::Secondary => 1,
        };
        let input = self.web_preview_address_inputs[index].clone();
        input.update(cx, |input, cx| {
            input.set_placeholder(tr(locale, "Web address or workspace HTML file"), cx)
        });
        let surface = self.native_web_preview.clone();
        let native_error = surface.borrow().error(pane).map(str::to_owned);
        let status = if target.is_none() {
            Some(tr(locale, "This saved web preview is invalid or unsupported"))
        } else if native_error.is_some() {
            Some(tr(locale, "Could not display the system web preview"))
        } else if cfg!(target_os = "linux") {
            Some(tr(locale, "System web previews are not available on Linux; use the default browser"))
        } else {
            None
        };
        let canvas_target = target.clone();
        let back_surface = surface.clone();
        let forward_surface = surface.clone();
        let retry_surface = surface.clone();
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(native_components::compact_action(
                "web-preview-back",
                tr(locale, "Back"),
                true,
            ).on_click(move |_, _, _| back_surface.borrow().go_back(pane)))
            .child(native_components::compact_action(
                "web-preview-forward",
                tr(locale, "Forward"),
                true,
            ).on_click(move |_, _, _| forward_surface.borrow().go_forward(pane)))
            .child(native_components::compact_action(
                "web-preview-reload",
                tr(locale, "Reload"),
                true,
            ).on_click(move |_, _, cx| {
                retry_surface.borrow_mut().retry(pane);
                cx.notify(workbench_id);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "return") {
                            this.submit_web_preview_address(pane, window, cx);
                        }
                    }))
                    .child(input),
            )
            .child(native_components::compact_action(
                "web-preview-go",
                tr(locale, "Go"),
                true,
            ).on_click(cx.listener(move |this, _, window, cx| {
                this.submit_web_preview_address(pane, window, cx);
            })));
        let toolbar = if let Some(target) = target.clone() {
            let default_url = self
                .native_web_preview
                .borrow()
                .current_default_browser_url(pane)
                .or_else(|| match &target.page {
                WebPreviewTarget::Url(url) => Some(url.clone()),
                WebPreviewTarget::File(path) => {
                    web_preview_tabs::file_default_browser_url(&target.root, path)
                }
            });
            let default_surface = surface.clone();
            let default_target = target.clone();
            let source_target = target.clone();
            let mut toolbar = toolbar.when(matches!(&target.page, WebPreviewTarget::File(_)), |toolbar| {
                toolbar.child(native_components::compact_action(
                    "web-preview-source",
                    tr(locale, "Source"),
                    true,
                ).on_click(cx.listener(move |this, _, window, cx| {
                    if let WebPreviewTarget::File(path) = &source_target.page {
                        this.open_file_beside(&this.model.root().join(path), window, cx);
                    }
                })))
            });
            toolbar = toolbar.child(native_components::compact_action(
                "web-preview-open-default-browser",
                tr(locale, "Open in Default Browser"),
                default_url.is_some(),
            ).on_click(move |_, _, cx| {
                let current = default_surface
                    .borrow()
                    .current_default_browser_url(pane)
                    .or_else(|| match &default_target.page {
                        WebPreviewTarget::Url(url) => Some(url.clone()),
                        WebPreviewTarget::File(path) => {
                            web_preview_tabs::file_default_browser_url(&default_target.root, path)
                        }
                    });
                if let Some(url) = current {
                    cx.open_url(&url);
                }
            }));
            toolbar
        } else {
            toolbar
        };
        let status_text = status.clone();
        let body = div()
            .id(match pane {
                PaneSlot::Primary => "native-web-preview-primary",
                PaneSlot::Secondary => "native-web-preview-secondary",
            })
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(toolbar);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let body = body.child(
            div()
                .id(match pane {
                    PaneSlot::Primary => "native-web-preview-primary-canvas",
                    PaneSlot::Secondary => "native-web-preview-secondary-canvas",
                })
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .when_some(status_text, |body, status| {
                    body.child(
                        div()
                            .absolute()
                            .top_3()
                            .left_3()
                            .right_3()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(PANEL))
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child(status),
                    )
                })
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            if let Some(target) = &canvas_target {
                                surface.borrow_mut().place(pane, target, bounds, window);
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                ),
        );
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let body = body.child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .px_8()
                .text_sm()
                .text_color(rgb(MUTED))
                .child(status_text.unwrap_or_else(|| tr(locale, "Open this page in the default browser"))),
        );
        body.into_any_element()
    }

    pub(super) fn render_web_preview_prompt(
        &mut self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let index = match pane {
            PaneSlot::Primary => 0,
            PaneSlot::Secondary => 1,
        };
        let input = self.web_preview_address_inputs[index].clone();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(BG))
            .child(
                div()
                    .w(px(520.0))
                    .max_w_full()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(PANEL))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_sm().text_color(rgb(TEXT)).child(tr(locale, "Open a web preview")))
                    .child(
                        div()
                            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "return") {
                                    this.submit_web_preview_address(pane, window, cx);
                                }
                            }))
                            .child(input),
                    )
                    .when(self.web_preview_loading, |dialog| {
                        dialog.child(
                            div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Loading web preview tabs from Alera Host")),
                        )
                    })
                    .when_some(self.web_preview_error.clone(), |dialog, error| {
                        dialog
                            .child(div().text_xs().text_color(rgb(MUTED)).child(error))
                            .child(native_components::compact_action(
                                "web-preview-retry-host",
                                tr(locale, "Reload"),
                                true,
                            ).on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_web_preview_tabs(true, cx);
                            })))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(native_components::compact_action("web-preview-cancel", tr(locale, "Cancel"), true)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.web_preview_prompt_open = false;
                                    cx.notify();
                                })))
                            .child(native_components::compact_action("web-preview-open", tr(locale, "Open"), true)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.submit_web_preview_address(pane, window, cx);
                                }))),
                    ),
            )
            .into_any_element()
    }
}
