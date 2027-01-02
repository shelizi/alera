//! Inspector presentation; PTY polling and input validation stay in the controller.

use super::*;

/// Overlay above the center Dashboard. This is a real, separately polled VT
/// viewer for the original PTY; it never selects a different Workspace/Tab.
/// The 32px exterior gutter is the only outside-dismiss click target.
pub(crate) fn inspector_overlay(view: &Workbench, cx: &mut Context<Workbench>) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    let Some(state) = view.global_agent_inspector.as_ref() else {
        return div().hidden().into_any_element();
    };
    let target = &state.target;
    let verified =
        !view.terminals.session_list_is_stale() && target.is_live(&view.terminals.sessions);
    let session = view.terminals.sessions.iter().find(|session| {
        session.handle == target.handle
            && session.workspace_id == target.workspace_id
            && session.tab_id == target.tab_id
            && session.agent_type.as_deref() == Some(target.agent_type.as_str())
    });
    let (goal, progress, timeline) = session
        .and_then(|session| session.agent_context.as_ref())
        .map(|context| {
            (
                context.goal.clone(),
                context.progress.clone(),
                context.timeline.clone(),
            )
        })
        .unwrap_or_default();
    let mut summary = div()
        .w(px(300.0))
        .flex_shrink_0()
        .min_h_0()
        .border_l_1()
        .border_color(rgb(BORDER))
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr(locale, "Overall objective")),
        )
        .child(div().text_sm().child(if goal.is_empty() {
            tr(locale, "No verified goal reported")
        } else {
            goal
        }))
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr(locale, "Latest progress")),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(if progress.is_empty() {
                    tr(locale, "No verified progress reported")
                } else {
                    progress
                }),
        );
    if !timeline.is_empty() {
        summary = summary.child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr_message(locale, &format!("Progress timeline ({})", timeline.len()))),
        );
        let mut events = div()
            .id("global-inspector-timeline-events")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        for (index, event) in timeline.iter().take(12).enumerate() {
            events = events.child(
                div()
                    .id(("global-inspector-timeline", index))
                    .p_2()
                    .rounded_md()
                    .bg(rgb(ELEVATED))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(event.at.clone()),
                    )
                    .child(div().text_xs().child(gpui_kit::base::SelectableText::new(("global-inspector-timeline-text", index), event.text.clone()))),
            );
        }
        summary = summary.child(events);
    }

    let mut screen = div()
        .id("global-agent-inspector-terminal")
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_x_scroll()
        .overflow_y_scroll()
        .p_3()
        .font_family("JetBrains Mono")
        .text_size(px(13.5))
        .bg(rgb(BG))
        .key_context("AleraGpuiTerminalRaw")
        .track_focus(&view.global_agent_inspector_focus)
        .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
            // Escape is a PTY key, never a modal close shortcut. Suppress
            // bubbling even on a temporarily stale Host identity.
            let is_escape = event.keystroke.key.eq_ignore_ascii_case("escape");
            if view.send_global_agent_inspector_key(event, cx) || is_escape {
                cx.stop_propagation();
            }
        }))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|view, _, window, cx| {
                window.focus(
                    &view.global_agent_inspector_input.read(cx).focus_handle(cx),
                    cx,
                );
            }),
        )
        .on_mouse_up(
            gpui::MouseButton::Left,
            cx.listener(|view, _, window, cx| {
                window.focus(
                    &view.global_agent_inspector_input.read(cx).focus_handle(cx),
                    cx,
                );
            }),
        )
        .child(
            div()
                .absolute()
                .left(px(1.0))
                .top(px(1.0))
                .w(px(1.0))
                .h(px(1.0))
                .child(view.global_agent_inspector_input.clone()),
        );

    for (row_index, row) in state.screen.styled_rows().into_iter().enumerate() {
        let text =
            gpui::StyledText::new(row.text).with_highlights(row.spans.into_iter().map(|span| {
                let style = span.style;
                (
                    span.range,
                    gpui::HighlightStyle {
                        color: Some(rgb(style.fg).into()),
                        background_color: Some(rgb(style.bg).into()),
                        font_weight: style.bold.then_some(gpui::FontWeight::BOLD),
                        font_style: style.italic.then_some(gpui::FontStyle::Italic),
                        underline: style.underline.then_some(gpui::UnderlineStyle {
                            thickness: px(1.0),
                            color: Some(rgb(style.fg).into()),
                            wavy: false,
                        }),
                        ..Default::default()
                    },
                )
            }));
        screen = screen.child(
            div()
                .id(("global-agent-inspector-row", row_index))
                .whitespace_nowrap()
                .line_height(px(17.5))
                .child(text),
        );
    }

    let status = state.status.clone();
    let target_label = format!(
        "{} / {} · {}",
        target.workspace_id, target.tab_id, target.agent_type
    );
    div()
        .id("global-agent-inspector-backdrop")
        .absolute()
        .inset_0()
        .p_8()
        .bg(rgb(PANEL))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|view, _, _, cx| {
            view.close_global_agent_inspector(cx);
        }))
        .child(
            div()
                .id("global-agent-inspector-dialog")
                .w_full()
                .h_full()
                .min_h_0()
                .rounded_lg()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(BG))
                .flex()
                .flex_col()
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .h(px(54.0))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_3()
                        .border_b_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(tr_message(locale, &format!("Live Agent Terminal · {target_label}"))),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if verified { TEXT } else { MUTED }))
                                .child(if verified {
                                    tr(locale, "Verified Host session")
                                } else {
                                    tr(locale, "Stale · read-only")
                                }),
                        )
                        .child(
                            native_components::compact_action("global-agent-inspector-close", tr(locale, "× Close"), true)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.close_global_agent_inspector(cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(screen)
                        .child(summary),
                )
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr_message(locale, &status)),
                ),
        )
        .into_any_element()
}
