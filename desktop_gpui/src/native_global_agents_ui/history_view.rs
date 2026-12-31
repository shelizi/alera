//! Dashboard search controls and virtualized result cards.

use super::*;

fn history_filter_badge(
    provider: Option<&str>,
    fields: [&str; 3],
    expanded: bool,
) -> (usize, String) {
    let count = usize::from(provider.is_some())
        + fields
            .into_iter()
            .filter(|value| !value.trim().is_empty())
            .count();
    let arrow = if expanded { "▴" } else { "▾" };
    let label = if count == 0 {
        format!("Filters {arrow}")
    } else {
        format!("Filters ({count}) {arrow}")
    };
    (count, label)
}

/// The Host names the matching part of a session by a fixed code.
fn history_match_label(field: &str) -> &'static str {
    match field {
        "title" => "Title",
        "goal" => "Goal",
        "progress" => "Progress",
        "milestone" => "Milestone",
        _ => "History",
    }
}

#[cfg(test)]
mod compact_history_filter_tests {
    use super::{history_filter_badge, history_match_label};
    use alera_gpui_desktop::native_i18n::{tr_message, UiLocale};

    #[test]
    fn matches_are_translated_with_the_part_they_were_found_in() {
        let locale = UiLocale::TraditionalChinese;
        for (field, shown) in [("title", "標題"), ("progress", "進度"), ("milestone", "里程碑")] {
            assert_eq!(
                tr_message(locale, &format!("Matched: {} · preview only", history_match_label(field))),
                format!("相符：{shown} · 僅供預覽"),
            );
        }
        assert_eq!(
            tr_message(locale, "3 preview-only matches · scan capped, may be incomplete"),
            "3 筆僅供預覽的相符結果 · 掃描已達上限，結果可能不完整",
        );
        assert_eq!(tr_message(locale, "3 preview-only matches"), "3 筆僅供預覽的相符結果");
    }

    #[test]
    fn empty_and_whitespace_fields_do_not_count_as_filters() {
        assert_eq!(
            history_filter_badge(None, ["", " \t", "\u{3000}"], false),
            (0, "Filters ▾".into())
        );
        assert_eq!(
            history_filter_badge(None, ["", "", ""], true),
            (0, "Filters ▴".into())
        );
    }

    #[test]
    fn collapsed_badge_retains_provider_and_field_counts() {
        for (provider, fields, count) in [
            (Some("claude"), ["", "", ""], 1),
            (None, ["project", "worktree", ""], 2),
            (None, ["project", "worktree", "account"], 3),
            (Some("codex"), ["project", "worktree", "account"], 4),
        ] {
            assert_eq!(
                history_filter_badge(provider, fields, false),
                (count, format!("Filters ({count}) ▾"))
            );
            assert_eq!(
                history_filter_badge(provider, fields, true),
                (count, format!("Filters ({count}) ▴"))
            );
        }
    }
}

pub(super) fn history_panel(view: &Workbench, cx: &mut Context<Workbench>) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    let busy = view.global_agent_history_busy;
    let consented = view.global_agent_history_consent;
    let (filter_count, filter_label) = history_filter_badge(
        view.global_agent_history_provider.as_deref(),
        [
            view.global_agent_history_project_input.read(cx).query(),
            view.global_agent_history_workspace_input.read(cx).query(),
            view.global_agent_history_account_input.read(cx).query(),
        ],
        view.global_agent_history_filters_expanded,
    );
    // Keep search and consent visible while results scroll independently.
    let mut chips = div()
        .id("global-history-provider-chips")
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2();
    for (index, (choice, label)) in [
        (None, "All"),
        (Some("claude"), "Claude"),
        (Some("codex"), "Codex"),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = view.global_agent_history_provider.as_deref() == choice;
        let next = choice.map(str::to_owned);
        chips = chips.child(
            native_components::choice_button(
                ("global-history-provider-chip", index), tr(locale, label), selected, !busy,
            )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.global_agent_history_busy || view.global_agent_history_provider == next
                    {
                        return;
                    }
                    view.global_agent_history_provider = next.clone();
                    view.replace_global_agent_history_results(Vec::new());
                    view.global_agent_history_clear_armed = false;
                    view.global_agent_history_status =
                        "Provider changed. Search again to refresh previews.".into();
                    cx.notify();
                })),
        );
    }
    let list = div()
        .id("global-agent-history-panel")
        .when(view.global_agent_maximized, |panel| panel.flex_1().min_h_0())
        .when(!view.global_agent_maximized, |panel| panel.h(px(590.0)).flex_shrink_0())
        .px_3()
        .py_2()
        .flex()
        .flex_col()
        .gap_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(
            div().w_full().flex().items_center().gap_3()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_sm().child(tr(locale, "History")))
                .child(div().flex_1())
                .child(
                    native_components::compact_action("global-history-return-to-live", tr(locale, "← Agents"), true)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.agent_navigation.cancel();
                            view.global_agent_history_open = false;
                            view.global_agent_history_filters_expanded = false;
                            view.clear_dashboard_popup_state();
                            cx.notify();
                        })),
                ),
        )
        .child(
            gpui_kit::component::collapsible::Collapsible::new()
                .open(view.global_agent_history_filters_expanded)
                .gap_2()
                .child(
            div().w_full().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().child(view.global_agent_history_input.clone()))
                .child(
                    native_components::action_button("global-history-search", tr(locale, "Search"), true, false)
                        .loading(busy)
                        .disabled(busy || !consented)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.search_global_agent_history(cx);
                        })),
                )
                .child(
                    native_components::choice_button(
                        "global-history-advanced-toggle", tr_message(view.settings_menu_locale, &filter_label),
                        view.global_agent_history_filters_expanded || filter_count > 0, true,
                    ).flex_shrink_0()
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.global_agent_history_filters_expanded =
                                !view.global_agent_history_filters_expanded;
                            if !view.global_agent_history_filters_expanded {
                                window.focus(
                                    &view.global_agent_history_input.read(cx).focus_handle(cx),
                                    cx,
                                );
                            }
                            cx.notify();
                        })),
                ),
                )
                .content(
                div().id("global-history-advanced-filters")
                    .w_full().p_2().rounded_md().bg(rgb(PANEL))
                    .flex().flex_col().gap_2()
                    .child(
                        div().w_full().flex().items_center().gap_2()
                            .child(chips)
                            .child(
                                native_components::compact_action("global-history-reset-filters", tr(locale, "Reset Filters"), !busy)
                                    .flex_shrink_0()
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        if view.global_agent_history_busy {
                                            return;
                                        }
                                        view.global_agent_history_provider = None;
                                        for input in [
                                            view.global_agent_history_project_input.clone(),
                                            view.global_agent_history_workspace_input.clone(),
                                            view.global_agent_history_account_input.clone(),
                                        ] {
                                            input.update(cx, |input, cx| input.clear(cx));
                                        }
                                        view.replace_global_agent_history_results(Vec::new());
                                        view.global_agent_history_clear_armed = false;
                                        view.global_agent_history_status =
                                            "Filters reset. Search again to refresh previews.".into();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div().w_full().flex().items_center().gap_2()
                            .child(div().flex_1().min_w_0().child(view.global_agent_history_project_input.clone()))
                            .child(div().flex_1().min_w_0().child(view.global_agent_history_workspace_input.clone()))
                            .child(div().flex_1().min_w_0().child(view.global_agent_history_account_input.clone())),
                    ),
                ),
        )
        .child(
            Checkbox::new("global-history-consent")
                .label(if consented {
                    tr(locale, "Local index on · private SQLite, not encrypted")
                } else {
                    tr(locale, "Enable local index · private SQLite, not encrypted")
                })
                .checked(consented)
                .disabled(busy)
                .on_change(cx.listener(|view, checked: &bool, _, cx| {
                    if view.global_agent_history_busy { return; }
                    view.global_agent_history_consent = *checked;
                    if !view.global_agent_history_consent {
                        view.replace_global_agent_history_results(Vec::new());
                    }
                    cx.notify();
                })),
        )
        .child(
            div().w_full().flex().items_center().gap_3()
                .child(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr_message(locale, &format!("{} results", view.global_agent_history_results.len()))))
                .child(div().flex_1())
                .child(
                    native_components::action_button(
                        "global-history-clear",
                        if view.global_agent_history_clear_armed { tr(locale, "Confirm clear · originals kept") } else { tr(locale, "Clear cache…") },
                        false, view.global_agent_history_clear_armed,
                    ).disabled(busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if view.global_agent_history_busy { return; }
                            if !view.global_agent_history_clear_armed {
                                view.global_agent_history_clear_armed = true;
                                view.global_agent_history_status =
                                    "Confirm cache deletion by clicking Clear again. Native Claude/Codex transcripts remain untouched.".into();
                                cx.notify();
                            } else {
                                view.global_agent_history_clear_armed = false;
                                view.clear_global_agent_history(cx);
                            }
                        })),
                ),
        )
        .when(!view.global_agent_history_status.is_empty(), |panel| {
            panel.child(
                div()
                    .max_w(px(700.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &view.global_agent_history_status)),
            )
        });
    let revision = view.global_agent_history_results_revision;
    let results = gpui::list(
        view.global_agent_history_results_list.clone(),
        cx.processor(move |view, index: usize, _, cx| {
            if revision != view.global_agent_history_results_revision {
                return div().into_any_element();
            }
            render_history_result_card(view, revision, index, cx)
        }),
    ).flex_1().min_h_0().w_full().py_2();
    list.child(results).into_any_element()
}

fn render_history_result_card(
    view: &Workbench, revision: u64, index: usize, cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    let Some(hit) = view.global_agent_history_results.get(index) else {
        return div().into_any_element();
    };
    let busy = view.global_agent_history_busy;
    let consented = view.global_agent_history_consent;
    let source_key = history_source_identity(hit);
    let target = HistoryResultTarget { revision, index, source: source_key.clone() };
    let mut card = div()
        .id(format!("global-history-preview:{revision}:{index}"))
        .w_full().min_w_0().bg(rgb(ELEVATED))
        .rounded_md()
        .px_2()
        .py_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(hit.title.clone()),
        )
        .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
            "{} · {} · {}",
            hit.provider, hit.account, hit.native_id
        )))
        .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
            "Project {} / Worktree {}",
            hit.project, hit.workspace
        ))))
        .child(div().text_xs().child(hit.goal.clone()))
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(hit.progress.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(tr_message(locale, &format!("Matched: {} · preview only", history_match_label(&hit.match_field)))),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(if hit.account.is_empty() {
                    tr(locale, "Preview only · source account unavailable")
                } else {
                    tr(locale, "Exact Resume available · Host verifies source account, UUID and Worktree")
                }),
        );
    if !hit.account.is_empty() {
        let locate_target = target.clone();
        card = card.child(
            native_components::compact_action(
                ("global-history-locate-existing", index),
                tr(locale, "Find existing verified Tab (read only)"), !busy && consented,
            )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.history_result_is_current(&locate_target) {
                        view.locate_global_agent_history(index, cx);
                    }
                })),
        );
        if view.global_agent_history_located.contains_key(&source_key) {
            let open_target = target.clone();
            card = card.child(
                native_components::compact_action(
                    ("global-history-open-verified", index),
                    tr(locale, "Open verified running Tab"), !busy && consented,
                )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.history_result_is_current(&open_target) {
                            view.open_located_global_agent_history(index, cx);
                        }
                    })),
            );
        }
        let resume_target = target.clone();
        card = card.child(native_components::compact_action(
            ("global-history-resume-toggle", index), tr(locale, "Resume Session…"), !busy && consented,
        ).on_click(cx.listener(move |view, _, window, cx| {
            view.open_history_resume_dialog(resume_target.clone(), window, cx);
        })));
    }
    // Keep the spacing outside each measured card so variable heights
    // and wrapping are accounted for by GPUI, not estimated from text.
    div().w_full().min_w_0().pb_2().child(card).into_any_element()
}
