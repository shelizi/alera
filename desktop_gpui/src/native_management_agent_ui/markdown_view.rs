//! Render management transcript Markdown without changing its parsed content.

use super::{
    chat_cards, chat_diagrams,
    rooms_file_links::file_link,
    rooms_view::LINK,
    selectable_text::{selectable, SelectableStyledText, TextLink},
    transcript_view::TEXT_SIZE,
    *,
};
use alera_core::chat_card::is_card_fence;
use alera_gpui_desktop::management_citations::{cited_line, CitationState, CitedStyle};
use alera_gpui_desktop::markdown_references::is_diagram_fence;

/// `key` names the place of the text in what is shown.
fn markdown_inline(
    locale: UiLocale,
    key: String,
    value: &MarkdownInline,
    cx: &mut Context<NativeManagementPanel>,
) -> SelectableStyledText {
    let line = cited_line(value, |text| management_tr(locale, text));
    let highlights = line.spans.into_iter().map(|(range, style)| {
        let CitedStyle {
            inline,
            cites,
            state,
        } = style;
        let link = gpui::Hsla::from(rgb(match state {
            Some(CitationState::Gone) if cites => MUTED,
            _ => LINK,
        }));
        let color = match state {
            _ if inline.link => Some(link),
            Some(CitationState::Gone | CitationState::Checking) => Some(rgb(MUTED).into()),
            Some(_) => Some(rgb(AGENT_WAITING).into()),
            None => None,
        };
        let ground = if inline.code {
            // Marked words are painted below it.
            Some(gpui::Hsla::from(rgb(TEXT)).opacity(0.08))
        } else {
            cites.then(|| link.opacity(0.14))
        };
        let look = gpui::HighlightStyle {
            font_weight: inline.bold.then_some(gpui::FontWeight::SEMIBOLD),
            font_style: inline.italic.then_some(gpui::FontStyle::Italic),
            background_color: ground,
            color,
            underline: inline.link.then_some(gpui::UnderlineStyle {
                thickness: px(1.0),
                color: Some(link),
                wavy: false,
            }),
            strikethrough: inline.strike.then_some(gpui::StrikethroughStyle {
                thickness: px(1.0),
                color: None,
            }),
            ..Default::default()
        };
        (range, look)
    });
    let text = selectable(key, line.text, highlights);
    if line.links.is_empty() && line.files.is_empty() {
        return text;
    }
    let messages = line.links.iter().map(|(words, _)| TextLink {
        words: words.clone(),
        tooltip: None,
    });
    let files = line
        .files
        .iter()
        .map(|(words, link)| file_link(locale, words.clone(), link));
    let web_links = line.web_links.iter().map(|(words, _)| TextLink {
        words: words.clone(),
        tooltip: Some(
            tr(
                locale,
                "Click to open in the default browser; Ctrl or Command-click to open in Alera Preview",
            )
            .into(),
        ),
    });
    let links = messages.chain(files).chain(web_links).collect();
    let owner = cx.entity().downgrade();
    text.with_links(links, move |at, position, modifiers, window, cx| {
        let _ = owner.update(cx, |panel, cx| match line.links.get(at) {
            Some((_, id)) => panel.peek_message(id, cx),
            None if at < line.links.len() + line.files.len() => {
                let (_, link) = &line.files[at - line.links.len()];
                panel.follow_file_link(link, position, window, cx)
            }
            None => {
                let (_, url) = &line.web_links[at - line.links.len() - line.files.len()];
                if modifiers.control || modifiers.platform {
                    cx.emit(BotChatEvent::OpenWebPreview(url.clone()));
                } else {
                    cx.open_url(url);
                }
            }
        });
    })
}

/// Shows plain text unchanged while making safe, non-code HTTP(S) addresses
/// clickable in messages sent by a person.
pub(super) fn plain_web_links(
    locale: UiLocale,
    key: String,
    value: String,
    cx: &mut Context<NativeManagementPanel>,
) -> SelectableStyledText {
    let web_links = management_markdown::web_links_in_text(&value);
    let link_color = gpui::Hsla::from(rgb(LINK));
    let underline = gpui::UnderlineStyle {
        thickness: px(1.0),
        color: Some(link_color),
        wavy: false,
    };
    let highlights = web_links.iter().map(|(words, _)| {
        (
            words.clone(),
            gpui::HighlightStyle {
                color: Some(link_color),
                underline: Some(underline),
                ..Default::default()
            },
        )
    });
    let text = selectable(key, value, highlights);
    if web_links.is_empty() {
        return text;
    }
    let shown = web_links
        .iter()
        .map(|(words, _)| TextLink {
            words: words.clone(),
            tooltip: Some(
                tr(
                    locale,
                    "Click to open in the default browser; Ctrl or Command-click to open in Alera Preview",
                )
                .into(),
            ),
        })
        .collect();
    let owner = cx.entity().downgrade();
    text.with_links(shown, move |at, _, modifiers, _window, cx| {
        let Some((_, url)) = web_links.get(at) else {
            return;
        };
        let url = url.clone();
        let _ = owner.update(cx, |_, cx| {
            if modifiers.control || modifiers.platform {
                cx.emit(BotChatEvent::OpenWebPreview(url));
            } else {
                cx.open_url(&url);
            }
        });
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
                .child(markdown_inline(locale, format!("{key}-text"), inline, cx))
                .into_any_element(),
            MarkdownBlock::Code {
                language,
                text,
                spans,
            } => 'code: {
                if is_card_fence(language) {
                    if let Some(card) = chat_cards::card_part(locale, text, &key, cx) {
                        break 'code card;
                    }
                }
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
                let diagram = is_diagram_fence(language)
                    .then(|| chat_diagrams::diagram_part(locale, shown, &key, cx));
                let source_shown = !diagram.as_ref().is_some_and(|part| part.replaces_source);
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
                    .children(diagram.map(|part| part.element))
                    .when(source_shown, |block| {
                        block.child(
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
                    })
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
                                .child(markdown_inline(locale, format!("{key}-{j}-{k}"), cell, cx)),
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
