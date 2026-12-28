//! Render management transcript Markdown without changing its parsed content.

use super::{
    selectable_text::{selectable, SelectableStyledText},
    transcript_view::TEXT_SIZE,
    *,
};

/// `key` names the place of the text in what is shown.
fn markdown_inline(
    key: String,
    value: &MarkdownInline,
    cx: &mut Context<NativeManagementPanel>,
) -> SelectableStyledText {
    let highlights = value.spans.iter().map(|(range, style)| {
            (
                range.clone(),
                gpui::HighlightStyle {
                    font_weight: style.bold.then_some(gpui::FontWeight::SEMIBOLD),
                    font_style: style.italic.then_some(gpui::FontStyle::Italic),
                    background_color: style.code.then_some(rgb(ELEVATED).into()),
                    color: style.link.then_some(rgb(0x8bb5ed).into()),
                    underline: style.link.then_some(gpui::UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(rgb(0x8bb5ed).into()),
                        wavy: false,
                    }),
                    strikethrough: style.strike.then_some(gpui::StrikethroughStyle {
                        thickness: px(1.0),
                        color: None,
                    }),
                    ..Default::default()
                },
            )
    });
    let text = selectable(key, value.text.clone(), highlights);
    if value.messages.is_empty() {
        return text;
    }
    let owner = cx.entity().downgrade();
    text.with_links(value.messages.clone(), move |id, cx| {
        let _ = owner.update(cx, |panel, cx| panel.open_message_link(id, cx));
    })
}

pub(super) fn markdown_blocks(
    locale: UiLocale,
    blocks: &[MarkdownBlock],
    prefix: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> gpui::AnyElement {
    let mut body = div().flex().flex_col().min_w_0().gap(px(10.));
    for (i, block) in blocks.iter().enumerate() {
        let key = format!("{prefix}-{i}");
        let element = match block {
            MarkdownBlock::Text { inline, heading } => div()
                .min_w_0()
                .when(*heading > 0, |d| {
                    let scale = match heading {
                        1 => 1.286,
                        2 => 1.143,
                        3 => 1.071,
                        _ => 1.,
                    };
                    d.font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(px(TEXT_SIZE * scale))
                        .line_height(gpui::relative(1.4))
                })
                .child(markdown_inline(format!("{key}-text"), inline, cx))
                .into_any_element(),
            MarkdownBlock::Code {
                language,
                text,
                spans,
            } => {
                let copy = text.clone();
                // The frame ends with the last line; copying keeps the exact text.
                let shown = text.trim_end_matches(['\r', '\n']);
                let palette = alera_gpui_desktop::editor_syntax_theme::palette_for_name(
                    management_markdown::CODE_THEME,
                );
                let code = selectable(
                    format!("{key}-code"),
                    shown.to_owned(),
                    spans
                        .iter()
                        .filter(|span| span.range.start < shown.len())
                        .map(|span| {
                            (
                                span.range.start..span.range.end.min(shown.len()),
                                gpui::HighlightStyle {
                                    color: Some(rgb(span.rgb).into()),
                                    font_weight: span.bold.then_some(gpui::FontWeight::SEMIBOLD),
                                    font_style: span.italic.then_some(gpui::FontStyle::Italic),
                                    ..Default::default()
                                },
                            )
                        }),
                );
                div()
                    .min_w_0()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(ELEVATED))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .pl_2()
                            .pr_1()
                            .py_1()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(if language.is_empty() {
                                        management_tr(locale, "Code")
                                    } else {
                                        language.clone()
                                    }),
                            )
                            .child(
                                localized_action(
                                    locale,
                                    gpui::SharedString::from(format!("{key}-copy-code")),
                                    "Copy code",
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("{key}-code-scroll")))
                            .min_w_0()
                            .overflow_x_scroll()
                            .px_2()
                            .pb_2()
                            .text_color(rgb(palette.foreground))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family("JetBrains Mono")
                                    .text_xs()
                                    .child(code),
                            ),
                    )
                    .into_any_element()
            }
            MarkdownBlock::Quote(children) => div()
                .border_l_2()
                .border_color(rgb(BORDER_ACTIVE))
                .pl_3()
                .child(markdown_blocks(locale, children, &key, cx))
                .into_any_element(),
            MarkdownBlock::List { start, items } => {
                let mut list = div().flex().flex_col().gap_1();
                for (j, (checked, children)) in items.iter().enumerate() {
                    let marker = match checked {
                        Some(true) => "☑".to_owned(),
                        Some(false) => "☐".to_owned(),
                        None => start
                            .map(|n| format!("{}.", n.saturating_add(j as u32)))
                            .unwrap_or_else(|| "•".to_owned()),
                    };
                    list = list.child(
                        div()
                            .flex()
                            .gap_1()
                            .items_start()
                            .child(div().flex_shrink_0().child(marker))
                            .child(div().flex_1().min_w_0().child(markdown_blocks(
                                locale,
                                children,
                                &format!("{key}-{j}"),
                                cx,
                            ))),
                    );
                }
                list.into_any_element()
            }
            MarkdownBlock::Table(rows) => {
                let mut table = div().flex().flex_col().flex_shrink_0();
                for (j, row) in rows.iter().enumerate() {
                    let mut line = div().flex().flex_shrink_0();
                    for (k, cell) in row.iter().enumerate() {
                        line = line.child(
                            div()
                                .w(px(160.))
                                .flex_shrink_0()
                                .p_1()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .when(j == 0, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                                .child(markdown_inline(format!("{key}-{j}-{k}"), cell, cx)),
                        );
                    }
                    table = table.child(line);
                }
                div()
                    .id(gpui::SharedString::from(format!("{key}-table-scroll")))
                    .min_w_0()
                    .overflow_x_scroll()
                    .child(table)
                    .into_any_element()
            }
            MarkdownBlock::Rule => div().h(px(1.)).bg(rgb(BORDER)).into_any_element(),
        };
        body = body.child(element);
    }
    body.into_any_element()
}
