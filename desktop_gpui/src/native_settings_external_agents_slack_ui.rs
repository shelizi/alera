//! Slack wake and notices on the External Agents settings page. A secret can
//! only be pasted or replaced, and is never shown again.
use super::settings_ui::{fill, line, note_line, reason};
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, field};
use crate::native_settings_row::{setting_group, setting_switch_row};
use alera_gpui_desktop::external_agents_model::{
    slack_problem_source, ExternalAccess, SlackConnector, SLACK_NOTICE_KINDS,
};
use alera_gpui_desktop::visual_tokens::{AGENT_BLOCKED, AGENT_WAITING};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::Disableable as _;
use std::rc::Rc;

type SaveSecret = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// A masked field of its own: it is emptied as soon as its value is sent.
#[derive(IntoElement)]
struct SecretField {
    id: &'static str,
    button: String,
    enabled: bool,
    on_save: SaveSecret,
}

impl gpui::RenderOnce for SecretField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let input = window.use_keyed_state(self.id, cx, |window, cx| {
            InputState::new(window, cx).masked(true)
        });
        let (value, on_save) = (input.clone(), self.on_save);
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(220.))
                    .child(Input::new(&input).w_full().disabled(!self.enabled)),
            )
            .child(
                native_components::action_button(
                    gpui::SharedString::from(format!("{}-save", self.id)),
                    self.button,
                    false,
                    false,
                )
                .disabled(!self.enabled)
                .on_click(move |_, window, cx| {
                    let secret = value.read(cx).value().to_string();
                    value.update(cx, |input, cx| input.set_value("", window, cx));
                    on_save(secret, window, cx);
                }),
            )
    }
}

fn notice_label(kind: &str) -> &'static str {
    match kind {
        "claimed" => "Work Claimed",
        "question" => "Answer Needed",
        "reported" => "Result Reported",
        _ => "Work Accepted",
    }
}

impl Workbench {
    pub(super) fn render_external_slack(
        &self,
        access: &ExternalAccess,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        if state.slack.is_none() && state.slack_error.is_empty() {
            return None;
        }
        let saved = state.saved_slack();
        let open = state.slack_open;
        let configured = saved.saved() && saved.has_user_token && !saved.channel_id.is_empty();
        let mut controls = Vec::new();
        if state.slack.is_some() {
            let badge = if saved.enabled {
                "Turned On"
            } else if saved.problem.is_some() || configured {
                "Turned Off"
            } else {
                "Not Set Up"
            };
            controls.push(
                native_components::status_tag(tr(locale, badge), TOOLBAR, TEXT).into_any_element(),
            );
        }
        controls.push(
            native_components::action_button(
                "external-slack-toggle",
                tr(locale, if open { "Collapse" } else { "Expand" }),
                false,
                false,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.external_agents_ui.slack_open ^= true;
                cx.notify();
            }))
            .into_any_element(),
        );
        let mut notes = vec![(
            tr(locale, "This token can post messages as you. Alera only posts fixed messages to the channel below. To revoke it, remove the app in Slack."),
            MUTED,
        )];
        if !state.slack_error.is_empty() {
            notes.push((
                format!(
                    "{} {}",
                    tr(locale, "The Slack settings could not be read."),
                    reason(locale, &state.slack_error)
                ),
                AGENT_BLOCKED,
            ));
            controls.push(
                native_components::action_button(
                    "external-slack-retry",
                    tr(locale, "Try Again"),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.refresh_external_agents(cx)))
                .into_any_element(),
            );
        }
        let mut rows = vec![line(tr(locale, "Slack Wake And Notices"), notes, controls)];
        if open && state.slack.is_some() {
            rows.push(self.render_slack_switch(&saved, cx));
            rows.push(self.render_slack_form(access, &saved, cx));
            rows.push(self.render_slack_secret(
                &saved,
                "userToken",
                "User Token",
                "xoxp-",
                saved.has_user_token,
                cx,
            ));
            rows.push(self.render_slack_secret(
                &saved,
                "webhook",
                "Webhook Address",
                "https://hooks.slack.com/services/",
                saved.has_webhook,
                cx,
            ));
        }
        Some(setting_group("", "", rows))
    }

    fn render_slack_switch(
        &self,
        saved: &SlackConnector,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let enabled = saved.enabled;
        let mut row = setting_switch_row(
            "external-slack-enabled",
            tr(locale, "Wake Dot Through Slack"),
            tr(locale, "Work that already waited before you turn this on is not woken. Use Dispatch Now on its card."),
            enabled,
            // Turning it off does not wait for another request.
            !state.turning_off && (enabled || !state.busy),
            cx.listener(|view, on: &bool, window, cx| {
                let locale = view.settings_menu_locale;
                if !*on {
                    view.turn_off_slack(cx);
                    return;
                }
                if !view.slack_may_turn_on(cx) {
                    return;
                }
                confirm_settings_action(
                    tr(locale, "Turn On Slack Wake?"),
                    tr(locale, "Alera will post fixed messages to this channel in your name when work waits for Dot."),
                    tr(locale, "Turn On"),
                    tr(locale, "Cancel"),
                    false,
                    |view, _, cx| {
                        let mut next = view.external_agents_ui.saved_slack();
                        next.enabled = true;
                        view.save_slack(next, cx);
                    },
                    window,
                    cx,
                );
            }),
        );
        for (problem, color) in [
            (saved.problem.as_deref(), AGENT_BLOCKED),
            (saved.notify_problem.as_deref(), AGENT_WAITING),
        ] {
            if let Some(code) = problem {
                let text = fill(locale, slack_problem_source(code), &[("code", code)]);
                row = row.child(note_line(text, color));
            }
        }
        row.into_any_element()
    }

    fn render_slack_form(
        &self,
        access: &ExternalAccess,
        saved: &SlackConnector,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let notices = state
            .notices_draft
            .clone()
            .unwrap_or_else(|| saved.notices.clone());
        let chosen = state
            .projects_draft
            .clone()
            .unwrap_or_else(|| saved.projects.clone());
        let shared: Vec<(String, String)> = state
            .projects
            .iter()
            .filter(|(id, _)| access.project(id).is_some())
            .cloned()
            .collect();
        let served = shared.iter().any(|(id, _)| chosen.contains(id));
        let mut form = div().p_4().flex().flex_col().gap_2();
        for (label, input) in [
            ("Channel ID", &state.channel_input),
            ("Channel Name", &state.label_input),
            ("Member ID Of Dot", &state.member_input),
        ] {
            form = form
                .child(note_line(tr(locale, label), MUTED))
                .child(field(input));
        }
        let (served_note, served_color) = if served {
            (
                "Only work in these projects wakes Dot and sends notices.",
                MUTED,
            )
        } else {
            (
                "No project is chosen, so Slack serves no work at all.",
                AGENT_WAITING,
            )
        };
        form = form
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .child(tr(locale, "Projects To Wake For")),
            )
            .child(note_line(tr(locale, served_note), served_color));
        for (id, name) in shared {
            let checked = chosen.contains(&id);
            form = form.child(
                Checkbox::new(gpui::SharedString::from(format!(
                    "external-slack-project-{id}"
                )))
                .label(name)
                .checked(checked)
                .on_change(cx.listener(move |view, next: &bool, _, cx| {
                    let state = &mut view.external_agents_ui;
                    let mut projects = state
                        .projects_draft
                        .clone()
                        .unwrap_or_else(|| state.saved_slack().projects);
                    if *next {
                        projects.insert(id.clone());
                    } else {
                        projects.remove(&id);
                    }
                    state.projects_draft = Some(projects);
                    cx.notify();
                })),
            );
        }
        form = form
            .child(div().text_sm().text_color(rgb(TEXT)).child(tr(locale, "Notices")))
            .child(note_line(
                tr(locale, "Notices need a webhook address. They carry only the work number and a fixed sentence."),
                MUTED,
            ));
        for kind in SLACK_NOTICE_KINDS {
            form = form.child(
                Checkbox::new(gpui::SharedString::from(format!(
                    "external-slack-notice-{kind}"
                )))
                .label(tr(locale, notice_label(kind)))
                .checked(notices.contains(kind))
                .on_change(cx.listener(move |view, next: &bool, _, cx| {
                    let state = &mut view.external_agents_ui;
                    let mut notices = state
                        .notices_draft
                        .clone()
                        .unwrap_or_else(|| state.saved_slack().notices);
                    if *next {
                        notices.insert(kind.to_owned());
                    } else {
                        notices.remove(kind);
                    }
                    state.notices_draft = Some(notices);
                    cx.notify();
                })),
            );
        }
        if !state.slack_problem.is_empty() {
            form = form.child(note_line(tr(locale, &state.slack_problem), AGENT_BLOCKED));
        }
        if let Some(result) = state.test_result.as_deref() {
            form = form.child(if result.is_empty() {
                note_line(tr(locale, "The test message was sent."), MUTED)
            } else {
                note_line(
                    fill(locale, slack_problem_source(result), &[("code", result)]),
                    AGENT_BLOCKED,
                )
            });
        }
        let save = native_components::action_button(
            "external-slack-save",
            tr(locale, "Save Slack Settings"),
            true,
            false,
        )
        .disabled(state.busy)
        .on_click(cx.listener(|view, _, window, cx| view.save_slack_form(window, cx)));
        let test = native_components::action_button(
            "external-slack-test",
            tr(locale, "Send Test Message"),
            false,
            false,
        )
        .disabled(state.busy || !saved.saved() || !saved.has_user_token)
        .on_click(cx.listener(|view, _, _, cx| view.test_slack(cx)));
        form.child(div().flex().flex_wrap().gap_2().child(save).child(test))
            .into_any_element()
    }

    fn save_slack_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let saved = self.external_agents_ui.saved_slack();
        let Some(next) = self.typed_slack(cx) else {
            return;
        };
        let moves = saved.enabled
            && (next.channel_id != saved.channel_id
                || next.dot_member_id != saved.dot_member_id
                || !next.projects.is_subset(&saved.projects));
        if !moves {
            self.save_slack(next, cx);
            return;
        }
        confirm_settings_action(
            tr(locale, "Change Where Alera Posts?"),
            tr(
                locale,
                "Slack wake is on. From now on Alera posts in your name with these settings.",
            ),
            tr(locale, "Save"),
            tr(locale, "Cancel"),
            false,
            move |view, _, cx| view.save_slack(next.clone(), cx),
            window,
            cx,
        );
    }

    fn render_slack_secret(
        &self,
        saved: &SlackConnector,
        secret: &'static str,
        title: &str,
        prefix: &'static str,
        is_set: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let enabled = saved.saved() && !state.busy;
        let note = if !saved.saved() {
            "Save the Slack settings first."
        } else if is_set {
            "Saved. It is not shown again."
        } else {
            "Not set."
        };
        let mut notes = vec![(tr(locale, note), MUTED)];
        if let Some(problem) = state.secret_problems.get(secret) {
            notes.push((reason(locale, problem), AGENT_BLOCKED));
        }
        let owner = cx.entity().downgrade();
        let field = SecretField {
            id: if secret == "webhook" {
                "external-slack-webhook"
            } else {
                "external-slack-token"
            },
            button: tr(locale, if is_set { "Replace" } else { "Save" }),
            enabled,
            on_save: Rc::new(move |value: String, _: &mut Window, cx: &mut App| {
                let _ = owner.update(cx, |view, cx| {
                    view.save_slack_secret(secret, prefix, value, cx)
                });
            }),
        };
        line(tr(locale, title), notes, vec![field.into_any_element()])
    }
}
