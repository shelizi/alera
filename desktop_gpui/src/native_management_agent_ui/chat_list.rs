//! What the list of messages does alike in the chat of a Bot and in the group
//! chat: it keeps the place that is read and leads back to the end.
use super::*;
use gpui::ListState;

type Rows = [management_center::ManagementHistoryRow];

/// Takes the list from one set of rows to the next. Whoever reads further up
/// stays at the same line, whoever is at the end stays there. Returns the rows
/// that have to be measured again.
pub(super) fn keep_place(list: &ListState, old: &Rows, next: &Rows) -> Vec<usize> {
    let anchor = list.logical_scroll_top();
    let following = list.is_following_tail();
    let change = management_center::reconcile_management_history(old, next, anchor.item_ix);
    let order_changed = !change.old_range.is_empty() || change.new_count != 0;
    if order_changed {
        list.splice(change.old_range, change.new_count);
    }
    if order_changed && !following {
        if let Some((item_ix, exact)) = change.anchor {
            list.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item: if exact { anchor.offset_in_item } else { px(0.) },
            });
        }
    }
    change.remeasure
}

/// Adjacent rows need only one update of the list.
pub(super) fn adjacent(rows: impl IntoIterator<Item = usize>) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::<std::ops::Range<usize>>::new();
    for row in rows {
        match ranges.last_mut() {
            Some(range) if range.end == row => range.end += 1,
            _ => ranges.push(row..row + 1),
        }
    }
    ranges
}

/// Whether the last line is on screen. The list alone does not know it while
/// some rows were never measured or all of them fit.
pub(super) fn at_end(list: &ListState) -> bool {
    let last = list.item_count().checked_sub(1);
    list.is_following_tail()
        || list.is_scrolled_to_end() == Some(true)
        // The list keeps no place while the last rows fill the view.
        || last.is_some_and(|last| list.logical_scroll_top().item_ix > last)
        || last
            .and_then(|last| list.bounds_for_item(last))
            .is_some_and(|row| row.bottom() <= list.viewport_bounds().bottom() + px(1.))
}

/// Leads back to the end. Shown only to someone who scrolled up to read.
pub(super) fn jump_button(
    locale: UiLocale,
    list: &ListState,
    news: Option<String>,
    jump: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Option<gpui::Div> {
    if at_end(list) {
        return None;
    }
    let button = icon_button(
        "management-latest",
        UiIcon::ArrowDown,
        chat_text(locale, "Jump to Latest Message"),
        false,
    );
    let button = match news {
        Some(news) => button.h(px(30.)).w_auto().px_3().child(
            div()
                .text_xs()
                .text_color(rgb(rooms_view::LINK))
                .child(news),
        ),
        None => button.size(px(30.)),
    };
    Some(
        div()
            .absolute()
            .bottom(px(12.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .occlude()
                    .rounded_full()
                    .bg(rgb(ELEVATED))
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .shadow_md()
                    .child(button.rounded(px(15.)).on_click(jump)),
            ),
    )
}

#[cfg(test)]
#[test]
fn management_chat_list_updates_adjacent_rows_at_once() {
    assert_eq!(adjacent([1, 2, 3, 7, 9, 10]), [1..4, 7..8, 9..11]);
    assert!(adjacent([]).is_empty());
}
