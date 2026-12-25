//! Lets another Agent continue a chat of a Bot.
use super::*;
use alera_gpui_desktop::management_bot_chats::{agent_choices, change_agent, read_chats};

pub(super) struct AgentChange {
    chat: String,
    agents: Option<Vec<String>>,
}

impl NativeManagementPanel {
    pub(super) fn begin_agent_change(&mut self, chat: String, cx: &mut Context<Self>) {
        self.close_bot_forms();
        self.bots.agent_change = Some(AgentChange { chat, agents: None });
        self.show_bots();
        self.bots_task(
            |relay| agent_choices(&|method, payload| relay.request(method, payload)),
            |view, agents, _| {
                let (agents, missing) = agents.unwrap_or_default();
                view.remember_missing(missing);
                if let Some(change) = view.bots.agent_change.as_mut() {
                    change.agents = Some(agents);
                }
            },
            cx,
        );
    }

    fn change_bot_agent(&mut self, chat: String, provider: String, cx: &mut Context<Self>) {
        if self.bots.busy || !self.current_bots_owner() {
            return;
        }
        self.bots.error = None;
        self.bots_task(
            move |relay| {
                let request = |method: &str, payload| relay.request(method, payload);
                change_agent(&request, &chat, &provider).map(|()| read_chats(&request))
            },
            |view, result, _| match result {
                Ok(chats) => {
                    view.bots.agent_change = None;
                    view.list_due = true;
                    if let Ok(chats) = chats {
                        view.set_bot_chats(chats);
                    }
                }
                Err(error) => view.bots.error = Some(error),
            },
            cx,
        );
    }

    pub(super) fn render_agent_change(
        &self,
        change: &AgentChange,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let caption = |text| div().text_xs().text_color(rgb(MUTED)).child(t(text));
        let known = self.bots.sessions.iter().find(|row| row.id == change.chat);
        let current = known.map(|row| row.provider.as_str()).unwrap_or_default();
        let mut agents = div().flex().flex_wrap().gap_1();
        for id in change.agents.iter().flatten() {
            let (chat, provider) = (change.chat.clone(), id.clone());
            agents = agents.child(
                bot_button(
                    format!("bots-change-agent-{id}"),
                    provider_label(id).to_owned(),
                    locked || id == current,
                )
                .selected(id == current)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.change_bot_agent(chat.clone(), provider.clone(), cx)
                })),
            );
        }
        let hint = match &change.agents {
            None => Some("Checking available Agents…"),
            Some(agents) if agents.is_empty() => {
                Some("No Agent is ready to use. Install and sign in to one first.")
            }
            Some(_) => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(t("Change Agent")),
            )
            .when_some(self.bot_chat_title(&change.chat), |card, title| {
                card.child(div().child(title))
            })
            .child(caption(
                "The new Agent reads the earlier conversation and continues in this chat.",
            ))
            .child(agents)
            .children(change.agents.as_ref().and_then(|_| self.missing_agents(cx)))
            .when_some(hint, |card, hint| card.child(caption(hint)))
            .child(div().flex().child(
                bot_button("bots-cancel-agent", t("Cancel"), self.bots.busy).on_click(cx.listener(
                    |view, _, _, cx| {
                        view.bots.agent_change = None;
                        cx.notify();
                    },
                )),
            ))
    }
}
