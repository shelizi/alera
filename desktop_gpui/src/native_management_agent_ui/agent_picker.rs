//! The setup hint in the Agent menu of the chat composer for an Agent whose
//! ACP adapter is not installed.
use super::*;
use alera_gpui_desktop::management_bot_chats::{agent_choices, MissingAdapter};

const LOOK_AGAIN: Duration = Duration::from_secs(10);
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

/// What the command against a problem is for.
pub(super) fn command_text(problem: &Value) -> &'static str {
    match problem["problem"].as_str() {
        Some("outdated") => "Update it with: {command}",
        Some("broken") => "Install it again with: {command}",
        _ => "Install it with: {command}",
    }
}

impl NativeManagementPanel {
    /// Agents that cannot start yet, each with the command that fixes it.
    /// Alera never installs or updates a program by itself.
    pub(super) fn missing_agents(&self, cx: &Context<Self>) -> Option<gpui::Div> {
        if self.missing_adapters.is_empty() {
            return None;
        }
        let only_adapters = self
            .missing_adapters
            .iter()
            .all(|adapter| adapter.problem.is_null());
        let heading = match only_adapters {
            true => "Needs an ACP Adapter",
            false => "Not Ready",
        };
        let mut rows = div()
            .flex()
            .flex_col()
            .child(menu_heading(chat_text(self.locale, heading)));
        for adapter in &self.missing_adapters {
            let copied = self.copied_adapter.as_ref() == Some(&adapter.provider);
            let provider = adapter.provider.clone();
            let mut detail = match self.native_problem(&provider, &adapter.problem) {
                Some(why) => vec![why],
                None => Vec::new(),
            };
            if adapter.command.is_some() {
                detail.push(chat_text(
                    self.locale,
                    match (copied, adapter.problem["problem"] == "outdated") {
                        (true, _) => "Copied. Run it in a terminal, then open this list again.",
                        (_, true) => "Click to copy the update command.",
                        _ => "Click to copy the install command.",
                    },
                ));
            }
            let row = menu_row(
                gpui::SharedString::from(format!("management-missing-agent-{provider}")),
                Some(agent_icon(&provider, false)),
                provider_label(&provider).to_owned(),
                Some(detail.join(" ")),
                false,
                adapter.command.is_some(),
            );
            rows = rows.child(match adapter.command.clone() {
                Some(command) => row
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
                None => row,
            });
        }
        Some(rows)
    }

    /// Why the program of the vendor cannot be used, in the words of the user.
    pub(super) fn native_problem(&self, provider: &str, problem: &Value) -> Option<String> {
        let text = match problem["problem"].as_str()? {
            "outdated" => "{agent} {found} is too old. Version {needed} or newer is needed.",
            "missing" => "{agent} was not found on this computer.",
            "broken" => "{agent} is installed but does not start.",
            _ => "{agent} did not say its version in time. Alera asks it again by itself.",
        };
        let values = [
            ("agent", provider_label(provider)),
            ("found", problem["found"].as_str().unwrap_or_default()),
            ("needed", problem["needed"].as_str().unwrap_or_default()),
        ];
        Some(self.tf(text, &values))
    }

    pub(super) fn native_problem_lines(&self, provider: &str, problem: &Value) -> Vec<String> {
        let mut lines: Vec<_> = self.native_problem(provider, problem).into_iter().collect();
        if let Some(command) = problem["command"].as_str().filter(|_| !lines.is_empty()) {
            lines.push(self.tf(command_text(problem), &[("command", command)]));
        }
        lines
    }

    pub(super) fn remember_missing(
        &mut self,
        missing: Vec<MissingAdapter>,
        cx: &mut Context<Self>,
    ) {
        self.missing_adapters = missing;
        self.copied_adapter = None;
        self.missing_turn = self.missing_turn.wrapping_add(1);
        if self.missing_adapters.iter().any(MissingAdapter::passing) {
            self.look_for_agents(self.missing_turn, cx);
        }
    }

    /// Asks again while a list of Agents is shown, until every program said
    /// its version.
    fn look_for_agents(&self, turn: u64, cx: &mut Context<Self>) {
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(LOOK_AGAIN).await;
            let shown = owner.read_with(cx, |panel, _| {
                panel.missing_turn == turn && panel.shows_agents()
            });
            if !shown.unwrap_or_default() {
                return;
            }
            let found = cx
                .background_spawn(async move {
                    agent_choices(&|method, payload| relay.request(method, payload))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.missing_turn != turn {
                    return;
                }
                let Ok((agents, missing)) = found else {
                    return panel.look_for_agents(turn, cx);
                };
                let lists = [
                    panel.quick_agent_choices.as_mut(),
                    panel.rooms.lead_agents.as_mut(),
                ];
                let of_bots = panel.bots.agent_lists();
                for list in lists.into_iter().flatten().chain(of_bots) {
                    list.clone_from(&agents);
                }
                panel.remember_missing(missing, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn shows_agents(&self) -> bool {
        self.open
            && (self.config_menu.is_some()
                || self.rooms.lead_menu
                || self.bots.shows_agents())
    }
}
