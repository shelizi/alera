//! A thin map of the messages a person wrote, for jumping between them.
use super::*;
use alera_gpui_desktop::{management_rooms::RoomAuthor, visual_tokens::FAINT};

/// Below this the rail would cover text.
const MIN_WIDTH: f32 = 800.;
const MIN_MESSAGES: usize = 3;
const MAX_TICKS: usize = 60;

/// Which messages get a tick. A very long chat shows every n-th one.
fn ticks(count: usize) -> impl Iterator<Item = usize> {
    (0..count).step_by(count.div_ceil(MAX_TICKS).max(1))
}

/// How a message begins, for the hint of its tick.
fn preview(text: &str) -> String {
    let text = alera_core::chat_card::words(text);
    let text = text.trim();
    let mut preview = text.chars().take(160).collect::<String>();
    if preview.len() < text.len() {
        preview.push('…');
    }
    preview
}

/// `rows` are the messages of the person with their place in the list, and
/// `hint` tells what the n-th of them says.
fn rail(
    list: &gpui::ListState,
    rows: &[(usize, String)],
    hint: impl Fn(usize) -> String,
    jump: impl Fn(&gpui::ListOffset, &mut Window, &mut gpui::App) + 'static,
) -> Option<gpui::Div> {
    if rows.len() < MIN_MESSAGES || list.viewport_bounds().size.width < px(MIN_WIDTH) {
        return None;
    }
    let top = list.logical_scroll_top().item_ix;
    let reading = if list.is_following_tail() {
        rows.len() - 1
    } else {
        rows.partition_point(|(row, _)| *row <= top)
            .saturating_sub(1)
    };
    let current = ticks(rows.len())
        .take_while(|index| *index <= reading)
        .last()?;
    let jump = std::rc::Rc::new(jump);
    let items = ticks(rows.len()).map(|index| {
        let (row, key) = rows[index].clone();
        let text = hint(index);
        let marked = index == current;
        let jump = jump.clone();
        div()
            .id(gpui::SharedString::from(format!("management-rail-{key}")))
            .group("management-rail-tick")
            .w(px(24.))
            .flex_1()
            .min_h(px(4.))
            .max_h(px(14.))
            .flex()
            .items_center()
            .justify_end()
            .cursor_pointer()
            .occlude()
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
            })
            .on_click(move |_, window, cx| {
                let to = gpui::ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                };
                jump(&to, window, cx);
            })
            .child(
                div()
                    .h(px(2.))
                    .w(px(if marked { 18. } else { 10. }))
                    .rounded_full()
                    .bg(rgb(if marked { TEXT } else { FAINT }))
                    .group_hover("management-rail-tick", |style| style.bg(rgb(TEXT))),
            )
    });
    Some(
        div()
            .absolute()
            .right(px(6.))
            // Below the options of a Bot page.
            .top(px(48.))
            .bottom(px(24.))
            .flex()
            .flex_col()
            .justify_center()
            .children(items.collect::<Vec<_>>()),
    )
}

impl NativeManagementPanel {
    pub(super) fn message_rail(&self, id: &str, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let local = self.local.get(id)?;
        let rows = &local.chat.prompt_rows;
        let hint = |index: usize| {
            let item = local.chat.rows.get(rows[index].0 - 1);
            let message = item.and_then(|item| self.messages.get(item.range.start));
            message.map_or_else(String::new, |message| {
                let text = preview(&super::rooms_close_question::own_answer_words(
                    self.locale,
                    &message.text,
                ));
                match message.attachments.first() {
                    Some(file) if text.is_empty() => file.name.clone(),
                    _ => text,
                }
            })
        };
        let target = id.to_owned();
        let jump = cx.listener(move |panel, to: &gpui::ListOffset, _, cx| {
            if let Some(local) = panel.local.get(&target) {
                panel.follow = false;
                local.history_list.pause_following_tail();
                local.history_list.scroll_to(*to);
            }
            cx.notify();
        });
        rail(&local.history_list, rows, hint, jump).map(|rail| rail.right(px(18.)))
    }

    /// The same for the group chat.
    pub(super) fn room_rail(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let messages = &self.rooms.page.messages;
        let rows = messages.iter().enumerate();
        let rows = rows
            .filter(|(_, message)| message.author == RoomAuthor::User)
            .map(|(index, message)| (index, message.id.clone()))
            .collect::<Vec<_>>();
        let hint = |index: usize| {
            let message = &messages[rows[index].0];
            let id = Some(message.id.as_str());
            let chosen = super::rooms_close_question::card_choice_words(
                self.locale,
                messages,
                id,
                &message.text,
            );
            preview(&chosen.unwrap_or_else(|| {
                super::rooms_close_question::own_answer_words(self.locale, &message.text)
            }))
        };
        let jump = cx.listener(|panel, to: &gpui::ListOffset, _, cx| {
            panel.rooms.rows.pause_following_tail();
            panel.rooms.rows.scroll_to(*to);
            cx.notify();
        });
        // The scrollbar of the group chat is at the edge.
        rail(&self.rooms.rows, &rows, hint, jump).map(|rail| rail.right(px(18.)))
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_rail_stays_bounded() {
    assert_eq!(ticks(3).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(ticks(MAX_TICKS).count(), MAX_TICKS);
    assert!(ticks(4001).count() <= MAX_TICKS && ticks(4001).next() == Some(0));
}
