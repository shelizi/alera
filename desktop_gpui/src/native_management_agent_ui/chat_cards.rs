//! An `alera-card` block of a chat. Nothing on it was checked by Alera, so it
//! must not look like a result of Alera or a question of it: no badges, no
//! filled areas, no buttons and no rows to press.

use super::{selectable_text::selectable, *};
use alera_core::chat_card::{self, Block, Body, State};
use std::cell::RefCell;
use std::collections::HashSet;

/// A table column is never narrower, so a wide table scrolls.
const COLUMN: f32 = 96.;

thread_local! {
    /// The cards whose source was asked for.
    static OPEN: RefCell<HashSet<String>> = RefCell::default();
}

/// `None` leaves the block as code.
pub(super) fn card_part(
    locale: UiLocale,
    source: &str,
    key: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> Option<gpui::AnyElement> {
    let (title, content) = match chat_card::read(source) {
        Block::Code => return None,
        Block::Card { title, body } => (title, content(locale, &body, key)),
        Block::Fallback { title, text } => (title, fallback(locale, text, source, key, cx)),
    };
    Some(
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_2()
            .py_2()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .children(title.map(|title| words(format!("{key}-title"), title))),
                    )
                    .child(muted().child(management_tr(locale, "From the Agent"))),
            )
            .child(content)
            .into_any_element(),
    )
}

fn muted() -> gpui::Div {
    div().text_xs().text_color(rgb(MUTED))
}

/// Plain text that can be selected.
fn words(key: String, text: impl Into<gpui::SharedString>) -> impl IntoElement {
    selectable(key, text, std::iter::empty())
}

fn content(locale: UiLocale, body: &Body, key: &str) -> gpui::AnyElement {
    match body {
        Body::Table { columns, rows } => {
            let mut lines = vec![columns.clone()];
            lines.extend(rows.iter().cloned());
            table(&lines, |_, _| false, key)
        }
        Body::Compare { options, rows } => {
            let mut lines = vec![std::iter::once(String::new())
                .chain(options.iter().cloned())
                .collect::<Vec<_>>()];
            lines.extend(rows.iter().map(|row| {
                std::iter::once(row.label.clone())
                    .chain(row.values.iter().cloned())
                    .collect()
            }));
            let best = |line: usize, column: usize| {
                line > 0 && column > 0 && rows[line - 1].best == Some(column - 1)
            };
            table(&lines, best, key)
        }
        Body::Progress(items) => list(items.iter().enumerate().map(|(i, item)| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .text_xs()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(marked(
                            locale,
                            format!("{key}-state-{i}"),
                            item.state,
                            words(format!("{key}-item-{i}"), item.label.clone()),
                        )))
                        .child(chat_card::percent(item.value)),
                )
                .child(
                    div().h(px(3.)).w_full().bg(rgb(BORDER)).child(
                        div()
                            .h_full()
                            .w(gpui::relative(item.value as f32 / 100.))
                            .bg(rgb(MUTED)),
                    ),
                )
        })),
        Body::Stats(items) => div()
            .flex()
            .flex_wrap()
            .gap_4()
            .children(items.iter().enumerate().map(|(i, item)| {
                div()
                    .min_w_0()
                    .max_w(px(280.))
                    .flex()
                    .flex_col()
                    .child(marked(
                        locale,
                        format!("{key}-state-{i}"),
                        item.state,
                        muted().child(words(format!("{key}-item-{i}"), item.label.clone())),
                    ))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(words(format!("{key}-value-{i}"), item.value.clone())),
                    )
                    .children(
                        item.note
                            .clone()
                            .map(|note| muted().child(words(format!("{key}-note-{i}"), note))),
                    )
            }))
            .into_any_element(),
        Body::Steps(items) => list(items.iter().enumerate().map(|(i, item)| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(muted().w(px(20.)).child(format!("{}.", i + 1)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .text_xs()
                        .child(marked(
                            locale,
                            format!("{key}-state-{i}"),
                            item.state,
                            words(format!("{key}-item-{i}"), item.label.clone()),
                        ))
                        .children(item.detail.clone().map(|detail| {
                            muted().child(words(format!("{key}-detail-{i}"), detail))
                        })),
                )
        })),
    }
}

fn list(items: impl Iterator<Item = gpui::Div>) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(items)
        .into_any_element()
}

/// The first line names the columns.
fn table(
    lines: &[Vec<String>],
    best: impl Fn(usize, usize) -> bool,
    key: &str,
) -> gpui::AnyElement {
    let columns = lines.first().map_or(1, Vec::len);
    let rows = lines.iter().enumerate().map(|(line, cells)| {
        div()
            .flex()
            .gap_3()
            .py_1()
            .when(line > 0, |row| row.border_t_1().border_color(rgb(BORDER)))
            .children(cells.iter().enumerate().map(|(column, cell)| {
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .when(line == 0, |cell| cell.text_color(rgb(MUTED)))
                    .when(best(line, column), |cell| {
                        cell.font_weight(gpui::FontWeight::BOLD)
                    })
                    .child(words(format!("{key}-cell-{line}-{column}"), cell.clone()))
            }))
    });
    div()
        .id(gpui::SharedString::from(format!("{key}-table")))
        .min_w_0()
        .overflow_x_scroll()
        .text_xs()
        .child(
            div()
                .w_full()
                .min_w(px(columns as f32 * COLUMN))
                .flex()
                .flex_col()
                .children(rows),
        )
        .into_any_element()
}

/// A small dot in the color of the state before `words`.
fn marked(locale: UiLocale, id: String, state: State, words: impl IntoElement) -> gpui::AnyElement {
    let color = match state {
        State::Ok => Some((0x22c55e, "OK")),
        State::Warn => Some((0xf59e0b, "Warning")),
        State::Error => Some((0xf87171, "Error")),
        State::None => None,
    };
    div()
        .flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .children(color.map(|(color, name)| {
            div()
                .id(gpui::SharedString::from(id))
                .role(gpui::Role::Image)
                .aria_label(management_tr(locale, name))
                .flex_shrink_0()
                .size(px(7.))
                .rounded_full()
                .bg(rgb(color))
        }))
        .child(div().min_w_0().child(words))
        .into_any_element()
}

fn fallback(
    locale: UiLocale,
    text: Option<String>,
    source: &str,
    key: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> gpui::AnyElement {
    let open = OPEN.with_borrow(|open| open.contains(key));
    let toggled = key.to_owned();
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_xs()
        .children(text.map(|text| words(format!("{key}-text"), text)))
        .child(
            muted()
                .id(gpui::SharedString::from(format!("{key}-source")))
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    OPEN.with_borrow_mut(|open| {
                        if !open.remove(&toggled) {
                            open.insert(toggled.clone());
                        }
                    });
                    cx.notify();
                }))
                .child(management_tr(
                    locale,
                    if open { "Hide Source" } else { "Show Source" },
                )),
        )
        .when(open, |content| {
            let copy = source.to_owned();
            content
                .child(
                    muted()
                        .id(gpui::SharedString::from(format!("{key}-copy")))
                        .cursor_pointer()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        }))
                        .child(management_tr(locale, "Copy source")),
                )
                .child(
                    div()
                        .font_family("JetBrains Mono")
                        .child(words(format!("{key}-raw"), source.to_owned())),
                )
        })
        .into_any_element()
}
