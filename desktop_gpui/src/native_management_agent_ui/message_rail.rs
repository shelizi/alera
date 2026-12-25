//! A thin map of the messages a person wrote, for jumping between them.
use super::*;
use alera_gpui_desktop::visual_tokens::FAINT;

/// Below this the rail would cover text.
const MIN_WIDTH: f32 = 800.;
const MIN_MESSAGES: usize = 3;
const MAX_TICKS: usize = 60;

/// Which messages get a tick. A very long chat shows every n-th one.
fn ticks(count: usize) -> impl Iterator<Item = usize> {
    (0..count).step_by(count.div_ceil(MAX_TICKS).max(1))
}

impl NativeManagementPanel {
    pub(super) fn message_rail(&self, id: &str, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let local = self.local.get(id)?;
        let list = &local.history_list;
        let rows = &local.chat.prompt_rows;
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
        let items = ticks(rows.len()).map(|index| {
            let (row, key) = rows[index].clone();
            let text = local
                .chat
                .rows
                .get(row - 1)
                .and_then(|item| self.messages.get(item.range.start))
                .map(|message| {
                    let text = message.text.trim();
                    let mut preview = text.chars().take(160).collect::<String>();
                    if preview.len() < text.len() {
                        preview.push('…');
                    }
                    match message.attachments.first() {
                        Some(file) if preview.is_empty() => file.name.clone(),
                        _ => preview,
                    }
                })
                .unwrap_or_default();
            let marked = index == current;
            let target = id.to_owned();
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
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |panel, _, _, cx| {
                    if let Some(local) = panel.local.get(&target) {
                        panel.follow = false;
                        local.history_list.pause_following_tail();
                        local.history_list.scroll_to(gpui::ListOffset {
                            item_ix: row,
                            offset_in_item: px(0.),
                        });
                    }
                    cx.notify();
                }))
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
}

#[cfg(test)]
#[test]
fn management_bot_chat_rail_stays_bounded() {
    assert_eq!(ticks(3).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(ticks(MAX_TICKS).count(), MAX_TICKS);
    assert!(ticks(4001).count() <= MAX_TICKS && ticks(4001).next() == Some(0));
}
