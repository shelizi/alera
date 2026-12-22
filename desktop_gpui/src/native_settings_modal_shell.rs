//! Layout and navigation of the independent Native Settings modal.
use super::*;
use alera_gpui_desktop::native_i18n::UiLocale;

pub(super) struct NativeSettingsShellSelection {
    pub(super) locale: UiLocale,
    pub(super) query: String,
    pub(super) visible: Vec<&'static SettingsSection>,
    pub(super) selected: Option<&'static SettingsSection>,
}

/// Match Classic Settings section icons rather than the catalog's
/// typography-only search placeholders.
fn classic_settings_category_icon(id: &str) -> UiIcon {
    match id {
        "configurationSync" => UiIcon::Refresh,
        "account" => UiIcon::User,
        "application" => UiIcon::Sliders,
        "agents" | "agentProfiles" => UiIcon::Bot,
        "quotas" => UiIcon::Gauge,
        "aiAssist" => UiIcon::Sparkles,
        "aiDictation" => UiIcon::Mic,
        "textActions" => UiIcon::Text,
        "editor" => UiIcon::Code,
        "terminal" => UiIcon::Terminal,
        "keyboard" => UiIcon::Keyboard,
        "projects" => UiIcon::Folder,
        "mobileDevices" => UiIcon::Smartphone,
        "remoteHosts" => UiIcon::Server,
        "historySync" => UiIcon::History,
        _ => UiIcon::Settings,
    }
}

impl Workbench {
    fn native_settings_nav_item(
        &self,
        id: &'static str,
        label: &'static str,
        match_count: usize,
        active: bool,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        div()
            .id(id)
            .cursor_pointer()
            .rounded_md()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_2()
            .bg(rgb(if active {
                alera_gpui_desktop::visual_tokens::ELEVATED
            } else {
                PANEL
            }))
            .when(!compact, |row| row.w_full())
            .hover(|style| style.bg(rgb(ACTIVE)))
            .child(div().w(px(2.0)).h(px(16.0)).rounded_md().bg(rgb(if active {
                ACCENT
            } else {
                PANEL
            })))
            .child(icon(
                classic_settings_category_icon(id),
                18.0,
                if active { TEXT } else { MUTED },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(rgb(if active { TEXT } else { MUTED }))
                    .child(tr(self.settings_menu_locale, label)),
            )
            .children((match_count > 0).then(|| {
                div()
                    .rounded_md()
                    .bg(rgb(TOOLBAR))
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(TEXT))
                    .child(match_count.to_string())
            }))
            .on_click(cx.listener(move |view, _, _window, cx| {
                if let Err(code) = view.show_native_settings_section(id, cx) {
                    view.model
                        .set_status(format!("Native settings unavailable: {code}"));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn render_native_settings_shell(
        &self,
        viewport: (f32, f32),
        selection: NativeSettingsShellSelection,
        rows: gpui::AnyElement,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (viewport_width, viewport_height) = viewport;
        let NativeSettingsShellSelection { locale, query, visible, selected } = selection;
        let section = selected.map(|selected| selected.id).unwrap_or("");
        let metrics = NativeModalSize::Settings.resolve(viewport_width, viewport_height);
        let compact = metrics.stacked_navigation;
        // Existing shared settings are rendered directly through the catalog.
        // The separately Host-owned History Sync and Agent Profile panels
        // remain connected Native controls rather than inert catalog previews.
        let has_native_controls = matches!(section, "agents" | "agentProfiles" | "historySync");
        let navigation = div()
            .id("native-settings-sidebar")
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .when(compact, |sidebar| {
                sidebar
                    .w_full()
                    .h(px(175.0))
                    .border_b_1()
                    .border_color(rgb(BORDER))
            })
            .when(!compact, |sidebar| {
                sidebar
                    .w(px(260.0))
                    .h_full()
                    .border_r_1()
                    .border_color(rgb(BORDER))
            })
            .child(
                div()
                    .h(px(44.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr(locale, "Settings")),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(BORDER))
                            .bg(rgb(TOOLBAR))
                            .px_2()
                            .child(self.settings_menu_search.clone()),
                    ),
            )
            .child(
                div()
                    .id("native-settings-nav")
                    .flex()
                    .gap_1()
                    .p_2()
                    .when(compact, |nav| nav.flex_row().overflow_x_scroll())
                    .when(!compact, |nav| {
                        nav.flex_col().flex_1().min_h_0().overflow_y_scroll()
                    })
                    .children(
                        [SettingsNavGroup::Preferences, SettingsNavGroup::Resources]
                            .into_iter()
                            .enumerate()
                            .filter_map(|(group_index, group)| {
                                let items = visible
                                    .iter()
                                    .copied()
                                    .filter(|item| item.nav_group == group)
                                    .collect::<Vec<_>>();
                                if items.is_empty() {
                                    return None;
                                }
                                Some(
                                    div()
                                        .id(("native-settings-nav-group", group_index))
                                        .flex()
                                        .gap_1()
                                        .when(compact, |panel| panel.flex_row().items_center())
                                        .when(!compact, |panel| panel.flex_col())
                                        .child(
                                            div()
                                                .px_3()
                                                .py_1()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(tr(locale, group.title())),
                                        )
                                        .children(items.into_iter().map(|item| {
                                            self.native_settings_nav_item(
                                                item.id,
                                                item.title,
                                                matching_row_count_localized(item, &query, locale),
                                                section == item.id,
                                                compact,
                                                cx,
                                            )
                                        })),
                                )
                            }),
                    ),
            );
        let heading = selected
            .map(|selected| tr(locale, selected.title))
            .unwrap_or_else(|| tr(locale, "Settings"));
        let preview = selected
            .map(|selected| self.render_settings_catalog_preview(selected, locale, cx))
            .unwrap_or_else(|| {
                vec![div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "No matching settings."))
                    .into_any_element()]
            });
        // Give the catalog its own bounded viewport. Otherwise GPUI Kit's
        // outer dialog scrolls the entire sidebar/header and the group's
        // ScrollHandle never receives a scrollable viewport.
        // The Kit title and margins use the remaining 72 px. Its content
        // builder does not add the extra scrollbar used by Dialog.child().
        let modal_body_height = (metrics.height - 72.0).max(0.0);
        let dictation_transport=self.render_dictation_test_transport(cx);
        let transport_height=if dictation_transport.is_some(){44.0}else{0.0};
        let rows_height = (modal_body_height - if compact { 315.0 } else { 225.0 } - transport_height)
            .max(64.0)
            .min(modal_body_height);
        let content = div()
            .id("native-settings-content")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .children(selected.map(|entry| {
                                        icon(classic_settings_category_icon(entry.id), 18.0, ACCENT)
                                    }))
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_lg()
                                            .child(heading),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(self.settings_shared_error.is_some(), |actions| {
                                        actions.child(
                                            native_components::action_button(
                                                "native-settings-host-retry-header",
                                                tr(locale, "Refresh"),
                                                false,
                                                false,
                                            )
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.refresh_shared_desktop_settings(cx);
                                            })),
                                        )
                                    })
                                    .child(
                                        icon_button(
                                            "native-settings-close",
                                            UiIcon::Close,
                                            "Close settings",
                                            false,
                                        )
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.dismiss_native_settings(window, cx);
                                        })),
                                    ),
                            ),
                    )
                    .children(selected.map(|selected| {
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, selected.description))
                    }))
                    .children(dictation_transport)
                    .children(selected.filter(|selected| selected.show_group_chips).map(
                        |selected| {
                            div().flex().flex_wrap().gap_2().children(
                                selected.groups.iter().enumerate().map(|(index, group)| {
                                    native_components::compact_action(
                                        ("native-settings-group-chip", index), tr(locale, group.title), true,
                                    )
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.settings_catalog_scroll.scroll_to_item(index + 1);
                                            cx.notify();
                                        }))
                                }),
                            )
                        },
                    )),
            )
            .child(
                div()
                    .id("native-settings-rows")
                    .h(px(rows_height))
                    .max_h(px(rows_height))
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_catalog_scroll)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(preview)
                    .children(has_native_controls.then(|| {
                        div()
                            .id("native-settings-connected-controls")
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(tr(locale, "Connected Native Controls")),
                            )
                            .child(rows)
                    })),
            )
            .children(self.native_settings_error.clone().map(|error| {
                div()
                    .px_4()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(format!("Settings load error: {error}"))
            }))
            .children(self.settings_shared_error.clone().map(|error| {
                div()
                    .px_4()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child(format!("Classic / GPUI settings sync unavailable: {error}")),
                    )
                    .child(
                        native_components::action_button(
                            "native-settings-host-retry",
                            tr(locale, "Refresh"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.refresh_shared_desktop_settings(cx);
                        })),
                    )
            }))
            .child(
                div()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .px_4()
                    .py_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(if section == "historySync" {
                        "Agent History Sync is shared through the Runtime Host.".to_owned()
                    } else {
                        tr(locale,
                            "Connected controls save to shared Rust Core · other items are unavailable in GPUI",
                        ).to_string()
                    }),
            );
        let body = div()
            .id("native-settings-panel")
            .flex()
            .flex_1()
            // The Kit shell owns the remaining height (header and margins).
            // Only the bounded rows viewport may scroll within these bounds.
            .h(px(modal_body_height))
            .min_h_0()
            .overflow_hidden()
            .key_context("AleraNativeModal")
            .track_focus(&self.settings_modal_focus)
            .when(compact, |body| body.flex_col())
            .when(!compact, |body| body.flex_row())
            .child(navigation)
            .child(content);
        body.into_any_element()
    }
}
