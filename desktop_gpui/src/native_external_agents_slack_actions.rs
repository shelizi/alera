//! The Slack requests of the External Agents settings page.
use super::*;
use alera_gpui_desktop::external_agents_model::{
    valid_channel_id, valid_member_id, SlackConnector,
};
use serde_json::json;

impl Workbench {
    fn store_slack(&mut self, connector: SlackConnector, cx: &mut Context<Self>) {
        self.external_change(
            "connector.set",
            connector.set_payload(),
            |view, result, _| {
                if result.is_ok() {
                    view.external_agents_ui.notices_draft = None;
                    view.external_agents_ui.projects_draft = None;
                }
            },
            cx,
        );
    }

    pub(super) fn set_external_subagents(&mut self, value: bool, cx: &mut Context<Self>) {
        match self.external_agents_ui.slack.clone() {
            None => {
                self.external_agents_ui.use_subagents = value;
                cx.notify();
            }
            Some(mut slack) => {
                slack.use_subagents = value;
                self.external_change("connector.set", slack.set_payload(), |_, _, _| {}, cx);
            }
        }
    }

    /// Not held back by another request, because it stops messages in the name
    /// of the user.
    pub(super) fn turn_off_slack(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.external_agents_ui;
        let Some(mut current) = state.slack.clone().filter(SlackConnector::saved) else {
            return;
        };
        if state.turning_off {
            return;
        }
        let Some(bridge) = self.external_bridge() else {
            return;
        };
        current.enabled = false;
        let state = &mut self.external_agents_ui;
        state.turning_off = true;
        state.error.clear();
        state.change = state.change.wrapping_add(1);
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let (result, read) = cx
                .background_spawn(async move {
                    let result = bridge.external_call("connector.set", current.set_payload());
                    (result, ExternalRead::read(&bridge))
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.external_agents_ui;
                state.turning_off = false;
                if let Err(error) = result {
                    state.error = error.to_string();
                }
                state.install(read, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// What is typed, as the connector to store. Says why it cannot be stored.
    pub(super) fn typed_slack(&mut self, cx: &mut Context<Self>) -> Option<SlackConnector> {
        let state = &mut self.external_agents_ui;
        let mut next = state.saved_slack();
        let typed =
            |input: &Entity<QuickOpenInput>, cx: &App| input.read(cx).query().trim().to_owned();
        let channel = typed(&state.channel_input, cx);
        let member = typed(&state.member_input, cx);
        if (!channel.is_empty() && !valid_channel_id(&channel))
            || (!member.is_empty() && !valid_member_id(&member))
            || (next.enabled && (channel.is_empty() || member.is_empty()))
        {
            state.slack_problem = "Enter a channel ID that starts with C or G, and the member ID of Dot, which starts with U.".into();
            cx.notify();
            return None;
        }
        state.slack_problem.clear();
        next.channel_id = channel;
        next.channel_label = typed(&state.label_input, cx);
        next.dot_member_id = member;
        if let Some(notices) = state.notices_draft.clone() {
            next.notices = notices;
        }
        if let Some(projects) = state.projects_draft.clone() {
            next.projects = projects;
        }
        Some(next)
    }

    pub(super) fn save_slack(&mut self, connector: SlackConnector, cx: &mut Context<Self>) {
        self.store_slack(connector, cx);
    }

    /// True when Slack wake may be turned on now. Says why not otherwise.
    pub(super) fn slack_may_turn_on(&mut self, cx: &mut Context<Self>) -> bool {
        let state = &mut self.external_agents_ui;
        let saved = state.saved_slack();
        state.slack_problem = if state.slack_dirty(cx) {
            "Save your changes before turning it on.".into()
        } else if saved.channel_id.is_empty()
            || saved.dot_member_id.is_empty()
            || !saved.has_user_token
        {
            "Save the channel ID and the member ID, and paste the user token, before turning it on."
                .into()
        } else {
            String::new()
        };
        cx.notify();
        state.slack_problem.is_empty()
    }

    /// The value goes to the Host and is kept nowhere here.
    pub(super) fn save_slack_secret(
        &mut self,
        secret: &'static str,
        prefix: &str,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.external_agents_ui;
        state.secret_problems.remove(secret);
        let value = value.trim().to_owned();
        let id = state.saved_slack().id;
        let problem = if !value.starts_with(prefix) {
            Some("This does not look like the right value.")
        } else if id.is_empty() {
            Some("Save the Slack settings first.")
        } else {
            None
        };
        if let Some(problem) = problem {
            state.secret_problems.insert(secret, problem.into());
            cx.notify();
            return;
        }
        let payload = json!({"connectorId": id, "secret": secret, "value": value.clone()});
        self.external_change(
            "connector.setSecret",
            payload,
            move |view, result, _| {
                if let Err(error) = result {
                    let error = error.replace(&value, "…");
                    let state = &mut view.external_agents_ui;
                    state.error.clear();
                    state.secret_problems.insert(secret, error);
                }
            },
            cx,
        );
    }

    pub(super) fn test_slack(&mut self, cx: &mut Context<Self>) {
        let id = self.external_agents_ui.saved_slack().id;
        if id.is_empty() {
            return;
        }
        self.external_agents_ui.test_result = None;
        self.external_change(
            "connector.test",
            json!({"connectorId": id}),
            |view, result, _| {
                if let Ok(reply) = result {
                    view.external_agents_ui.test_result = Some(if reply["ok"] == true {
                        String::new()
                    } else {
                        reply["problem"].as_str().unwrap_or("uncertain").to_owned()
                    });
                }
            },
            cx,
        );
    }
}
