//! The editor assistant outside of its chat: the permission card in the prompt
//! box, which follows the card of the chat, and the chip of a chat that acts
//! without asking.
use super::{
    permission_view::{exact_text, option_name, selectable},
    *,
};
use gpui_kit::component::button::Button;
use std::rc::Rc;

type Answer = Rc<dyn Fn(Option<String>, &mut Window, &mut gpui::App)>;

/// `item` is one entry of `permissions` of a live conversation. Only what can
/// be read in full may be allowed.
pub(crate) fn assist_permission_card(locale: UiLocale, item: &Value, answer: Answer) -> gpui::Div {
    let t = |source: &str| management_tr(locale, source);
    let review = &item["review"];
    let tool_call = &review["toolCall"];
    let details = review_text(tool_call);
    let complete = details.is_some() && review["reason"] == "ready";
    let title = tool_call["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
        .map_or_else(|| t("Agent permission"), str::to_owned);
    let command = tool_call["rawInput"]["command"]
        .as_str()
        .filter(|command| !command.trim().is_empty() && command.trim() != title.trim())
        .map(str::to_owned);
    let key = field(item, "key");
    let options = item["params"]["options"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let once = options
        .iter()
        .position(|option| option["kind"] == "allow_once")
        .or_else(|| {
            options
                .iter()
                .position(|option| option["kind"] == "allow_always")
        });
    let mut buttons = div().flex().flex_wrap().gap_2();
    for (index, option) in options.iter().enumerate() {
        let id = field(option, "optionId");
        let usable = complete && selectable(review, option);
        let name = option_name(locale, option);
        let button = Button::new(gpui::SharedString::from(format!(
            "editor-assist-permission-{key}-{id}"
        )))
        .small()
        .disabled(!usable)
        .label(name);
        let button = if once == Some(index) && usable {
            button.primary()
        } else {
            button.outline()
        };
        let answer = answer.clone();
        buttons = buttons
            .child(button.on_click(move |_, window, cx| answer(Some(id.clone()), window, cx)));
    }
    let cancel = answer.clone();
    buttons = buttons.child(
        Button::new("editor-assist-permission-cancel")
            .small()
            .outline()
            .label(t("Cancel permission"))
            .on_click(move |_, window, cx| cancel(None, window, cx)),
    );
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_2()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(BORDER_ACTIVE))
        .child(div().font_weight(gpui::FontWeight::MEDIUM).child(title))
        .children(
            command.map(|command| exact_text("editor-assist-permission-command", command, 100.)),
        )
        .children((!complete).then(|| {
            div()
                .text_xs()
                .child(t("Incomplete or changed review. Cancel this permission."))
        }))
        .children(details.map(|text| exact_text("editor-assist-permission-review", text, 120.)))
        .child(buttons)
}

impl NativeManagementPanel {
    /// Says that this conversation acts without asking.
    pub(super) fn unasked_chip(&self) -> Option<gpui::Div> {
        (self.view["live"]["editorAssistant"]["autoAllow"] == true).then(|| {
            div().flex().child(
                div()
                    .px_2()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .text_xs()
                    .text_color(rgb(AGENT_WAITING))
                    .child(alera_gpui_desktop::native_i18n::tr(
                        self.locale,
                        "Without Asking",
                    )),
            )
        })
    }
}
