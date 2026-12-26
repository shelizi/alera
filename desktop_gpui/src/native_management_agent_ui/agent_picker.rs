//! The setup hint in the Agent menu of the chat composer for an Agent whose
//! ACP adapter is not installed.
use super::*;
use alera_gpui_desktop::management_bot_chats::MissingAdapter;
use alera_gpui_desktop::visual_tokens::ACTIVE;

pub(super) fn menu_row(
    id: impl Into<gpui::ElementId>,
    leading: Option<gpui::AnyElement>,
    label: String,
    note: Option<String>,
    selected: bool,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(32.))
        .px_2()
        .py(px(6.))
        .rounded_md()
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(rgb(if enabled { TEXT } else { MUTED }))
        .when(selected, |row| row.bg(rgb(ACTIVE)))
        .when(enabled, |row| {
            row.cursor_pointer().hover(|style| style.bg(rgb(ACTIVE)))
        })
        .children(leading)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(label))
                .children(note.map(|note| div().text_xs().text_color(rgb(MUTED)).child(note))),
        )
        .when(selected, |row| {
            row.child(crate::native_ui_icons::icon(UiIcon::Check, 14., TEXT))
        })
}

fn menu_heading(label: String) -> gpui::Div {
    div()
        .px_2()
        .pt_2()
        .pb_1()
        .text_xs()
        .text_color(rgb(MUTED))
        .child(label)
}

pub(super) fn agent_icon(provider: &str, selected: bool) -> gpui::AnyElement {
    crate::native_agent_quota_ui::sidebar_agent_identity_icon(provider, selected)
}

impl NativeManagementPanel {
    /// Agents that cannot start yet, each with the command that fixes it.
    /// Alera never installs an adapter by itself.
    pub(super) fn missing_agents(&self, cx: &Context<Self>) -> Option<gpui::Div> {
        if self.missing_adapters.is_empty() {
            return None;
        }
        let mut rows = div()
            .flex()
            .flex_col()
            .child(menu_heading(chat_text(self.locale, "Needs an ACP Adapter")));
        for adapter in &self.missing_adapters {
            let copied = self.copied_adapter.as_ref() == Some(&adapter.provider);
            let command = adapter.install_command();
            let provider = adapter.provider.clone();
            rows = rows.child(
                menu_row(
                    gpui::SharedString::from(format!("management-missing-agent-{provider}")),
                    Some(agent_icon(&provider, false)),
                    provider_label(&provider).to_owned(),
                    Some(chat_text(
                        self.locale,
                        if copied {
                            "Copied. Run it in a terminal, then open this list again."
                        } else {
                            "Click to copy the install command."
                        },
                    )),
                    false,
                    true,
                )
                .tooltip({
                    let command = command.clone();
                    move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(command.clone())
                            .build(window, cx)
                    }
                })
                .on_click(cx.listener(move |panel, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(command.clone()));
                    panel.copied_adapter = Some(provider.clone());
                    cx.notify();
                })),
            );
        }
        Some(rows)
    }

    pub(super) fn remember_missing(&mut self, missing: Vec<MissingAdapter>) {
        self.missing_adapters = missing;
        self.copied_adapter = None;
    }
}
