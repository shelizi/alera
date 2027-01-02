//! Layout and navigation of the independent Native Settings modal.
use super::native_settings_scrolling::with_scrollbar;
use super::*;
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui_kit::base::ScrollbarAxis;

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
        "peerAccess" => UiIcon::Globe,
        "externalAgents" => UiIcon::Bot,
        "remoteHosts" => UiIcon::Server,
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
            .flex_shrink_0()
            .when(!compact, |row| row.w_full())
            .hover(|style| style.bg(rgb(ACTIVE)))
            .child(div().w(px(2.0)).h(px(16.0)).rounded_md().bg(rgb(if active {
                ACCENT
            } else {
                PANEL
            })))
            .child(icon(
                classic_settings_category_icon(id),
                16.0,
                if active { TEXT } else { MUTED },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(TEXT))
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
                    view.model.set_status(format!(
                        "{} {code}",
                        tr(view.settings_menu_locale, "Settings are unavailable.")
                    ));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn render_native_settings_shell(
        &self,
        viewport: (f32, f32),
        selection: NativeSettingsShellSelection,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (viewport_width, viewport_height) = viewport;
        let rem_size = f32::from(gpui_kit::component::Theme::global(cx).font_size);
        let NativeSettingsShellSelection {
            locale,
            query,
            visible,
            selected,
        } = selection;
        let section = selected.map(|selected| selected.id).unwrap_or("");
        let metrics = NativeModalSize::Settings.resolve(viewport_width, viewport_height);
        let compact = metrics.stacked_navigation;
        let navigation = div()
            .id("native-settings-sidebar")
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .when(compact, |sidebar| {
                sidebar
                    .w_full()
                    .h(px(108.0))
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
                with_scrollbar(
                    div()
                        .id("native-settings-nav")
                        .track_scroll(&self.settings_nav_scroll)
                        .flex()
                        .gap_1()
                        .p_2()
                        .when(compact, |nav| {
                            nav.flex_row().items_center().overflow_x_scroll()
                        })
                        .when(!compact, |nav| {
                            nav.flex_col()
                                .flex_1()
                                .min_h_0()
                                .pr(px(16.0))
                                .overflow_y_scroll()
                        })
                        // One flat list, so a page can be scrolled to by its index.
                        .children(
                            [SettingsNavGroup::Preferences, SettingsNavGroup::Resources]
                                .into_iter()
                                .flat_map(|group| {
                                    let items = visible
                                        .iter()
                                        .copied()
                                        .filter(|item| item.nav_group == group)
                                        .collect::<Vec<_>>();
                                    let title = (!items.is_empty()).then(|| {
                                        div()
                                            .flex_shrink_0()
                                            .px_3()
                                            .py_1()
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .child(tr(locale, group.title()))
                                            .into_any_element()
                                    });
                                    let pages = items.into_iter().map(|item| {
                                        self.native_settings_nav_item(
                                            item.id,
                                            item.title,
                                            matching_row_count_localized(item, &query, locale),
                                            section == item.id,
                                            compact,
                                            cx,
                                        )
                                    });
                                    title.into_iter().chain(pages).collect::<Vec<_>>()
                                }),
                        )
                        .when(visible.is_empty(), |nav| {
                            nav.child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .text_sm()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "No matching settings.")),
                            )
                        }),
                    "native-settings-nav-scrollbar",
                    &self.settings_nav_scroll,
                    if compact {
                        ScrollbarAxis::Horizontal
                    } else {
                        ScrollbarAxis::Vertical
                    },
                )
                .flex_1(),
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
                    .child(tr(locale, "No settings found."))
                    .into_any_element()]
            });

        // Give the catalog its own bounded viewport. Otherwise GPUI Kit's
        // outer dialog scrolls the entire sidebar/header and the group's
        // ScrollHandle never receives a scrollable viewport.
        // The Kit title and margins use the remaining 72 px. Its content
        // builder does not add the extra scrollbar used by Dialog.child().
        let modal_body_height = (metrics.height - 72.0).max(0.0);
        // In a short window the description and the jump buttons would leave
        // the rows themselves no room at all.
        let short = modal_body_height - if compact { 108.0 } else { 0.0 } < rem_size * 22.0;
        let dictation_transport = self.render_dictation_test_transport(cx);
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
                    .pt(px(20.0))
                    .pr(px(24.0))
                    .pb(px(16.0))
                    .pl(px(24.0))
                    .flex_shrink_0()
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
                                            .text_xl()
                                            .child(heading.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(native_settings_reset_ui::can_reset(section), |actions| {
                                        let ready = self.settings_section_reset_ready(section);
                                        actions.child(
                                            native_components::compact_action(
                                                "native-settings-reset-section",
                                                tr(locale, "Reset {section}")
                                                    .replace("{section}", &heading),
                                                ready,
                                            )
                                            .on_click(
                                                cx.listener(move |view, _, _, cx| {
                                                    view.reset_settings_section(section, cx);
                                                }),
                                            ),
                                        )
                                    })
                                    .child(
                                        icon_button(
                                            "native-settings-close",
                                            UiIcon::Close,
                                            tr(locale, "Close"),
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(|view, _, window, cx| {
                                                view.dismiss_native_settings(window, cx);
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .children(selected.filter(|_| !short).map(|selected| {
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, selected.description))
                    }))
                    .children(dictation_transport)
                    .children(
                        selected
                            .filter(|selected| selected.show_group_chips && !short)
                            .map(|selected| {
                                div().flex().flex_wrap().gap_2().children(
                                    selected.groups.iter().enumerate().filter_map(
                                        |(index, group)| {
                                            Some(
                                                native_components::choice_button(
                                                    ("native-settings-group-chip", index),
                                                    tr(locale, group.chip?),
                                                    false,
                                                    true,
                                                )
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    let position = view
                                                        .catalog_group_position(selected.id, index);
                                                    view.settings_catalog_scroll
                                                        .scroll_to_item(position);
                                                    cx.notify();
                                                })),
                                            )
                                        },
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                with_scrollbar(
                    div()
                        .id("native-settings-rows")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.settings_catalog_scroll)
                        .p(px(24.0))
                        .flex()
                        .flex_col()
                        .gap_4()
                        .children(preview),
                    "native-settings-rows-scrollbar",
                    &self.settings_catalog_scroll,
                    ScrollbarAxis::Vertical,
                )
                .flex_1(),
            )
            .children(self.render_peer_save_footer(section, cx))
            .children(self.native_settings_error.clone().map(|error| {
                div().px_4().text_sm().text_color(rgb(MUTED)).child(format!(
                    "{} {error}",
                    tr(locale, "Settings could not be loaded.")
                ))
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
                            .child(format!(
                                "{} {error}",
                                tr(locale, "Settings are unavailable.")
                            )),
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
            }));
        let body = div()
            .id("native-settings-panel")
            .flex()
            // A definite height, never a flexible one: the Kit shell grows with
            // its content, so a flexible body would leave the rows no viewport.
            .flex_none()
            .h(px(modal_body_height))
            .overflow_hidden()
            .key_context("AleraNativeModal")
            .track_focus(&self.settings_modal_focus)
            .on_key_down(cx.listener(|view, event, _, cx| view.settings_key_down(event, cx)))
            .when(compact, |body| body.flex_col())
            .when(!compact, |body| body.flex_row())
            .child(navigation)
            .child(content);
        body.into_any_element()
    }
}
