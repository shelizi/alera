//! The pinned messages above the others: one line until it is opened.
use super::*;
use alera_gpui_desktop::management_rooms::RoomMessage;

const NOT_PINNED: &str = "The message could not be pinned. Try again.";
const NOT_UNPINNED: &str = "The message could not be unpinned. Try again.";

impl NativeManagementPanel {
    /// Whether this message is pinned, or none where nothing can be.
    pub(super) fn pinned(&self, message: &RoomMessage) -> Option<bool> {
        let state = self.rooms.state.as_ref()?;
        let known = state.can("pins") && message.confirmed();
        known.then(|| state.pins.iter().any(|pin| pin.id == message.id))
    }

    pub(super) fn pin_message(&mut self, id: &str, pinned: bool, cx: &mut Context<Self>) {
        let request = json!({"messageId":id,"pinned":pinned});
        let failure = if pinned { NOT_PINNED } else { NOT_UNPINNED };
        self.change_room("pinRoomMessage", request, failure, |_, _, _| {}, cx);
    }

    pub(super) fn room_pins(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let state = self.rooms.state.as_ref().filter(|state| state.can("pins"))?;
        let newest = state.pins.first()?;
        let open = self.rooms.pins_open;
        let line = if open {
            self.t("Pinned Messages")
        } else {
            rooms_view::first_line(&super::rooms_close_question::host_words(self.locale, &newest.text))
        };
        let count = (state.pins.len() > 1).then(|| state.pins.len().to_string());
        let chevron = if open {
            UiIcon::ChevronUp
        } else {
            UiIcon::ChevronDown
        };
        let head = div()
            .id("management-room-pins")
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .px_3()
            .py(px(5.))
            .text_xs()
            .cursor_pointer()
            .hover(|style| style.bg(rgb(ELEVATED)))
            .child(icon(UiIcon::Pin, 14., rooms_view::LINK).flex_shrink_0())
            .child(div().flex_1().min_w_0().truncate().child(line))
            .children(count.map(|count| div().text_color(rgb(MUTED)).child(count)))
            .child(icon(chevron, 14., MUTED).flex_shrink_0())
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.rooms.pins_open = !panel.rooms.pins_open;
                cx.notify();
            }));
        let list = open.then(|| {
            let rows = state.pins.iter().enumerate().map(|(index, pin)| {
                let (id, gone) = (pin.id.clone(), pin.id.clone());
                let line = self.message_line(("room-pin", index), pin, 2);
                let line = line.on_click(cx.listener(move |panel, _, _, cx| {
                    panel.rooms.pins_open = false;
                    panel.go_to_message(id.clone(), cx);
                }));
                let remove = icon_button(
                    gpui::SharedString::from(format!("room-unpin-{index}")),
                    UiIcon::PinOff,
                    self.t("Unpin Message"),
                    false,
                )
                .disabled(self.rooms.busy)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.pin_message(&gone, false, cx);
                }));
                div().flex().min_w_0().items_center().gap_1().child(line).child(remove)
            });
            div()
                .id("management-room-pins-list")
                .max_h(px(200.))
                .overflow_y_scroll()
                .px_3()
                .pb(px(6.))
                .flex()
                .flex_col()
                .gap_1()
                .children(rows.collect::<Vec<_>>())
        });
        Some(
            div()
                .flex_shrink_0()
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(head)
                .children(list),
        )
    }
}
