//! External Agents settings page: the main switch, connections that wait for
//! the user, and the Agents that were added.
use super::*;
use crate::native_settings_resource_layout::confirm_settings_action;
use crate::native_settings_row::{setting_dropdown, setting_group, setting_switch_row};
use alera_gpui_desktop::external_agents_model::{
    reason_parts, ExternalAccess, ExternalAgent, COMMAND_WARNING, PASSWORD_WARNING,
};
use alera_gpui_desktop::visual_tokens::{AGENT_BLOCKED, AGENT_WAITING};
use gpui_kit::component::Disableable as _;
use serde_json::json;

pub(super) fn fill(locale: UiLocale, source: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(tr(locale, source), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
}

/// A refusal of the Host, translated where the reason is a known one.
pub(super) fn reason(locale: UiLocale, failure: &str) -> String {
    match reason_parts(failure) {
        (source, Some((name, value))) => tr(locale, &source).replace(name, &value),
        (source, None) => tr(locale, &source),
    }
}

pub(super) fn local_time(locale: UiLocale, time: Option<&str>) -> String {
    match time.and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) {
        Some(time) => time
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => tr(locale, "Never"),
    }
}

/// A title with its notes and controls, which wrap below it when narrow.
pub(super) fn line(
    title: String,
    notes: Vec<(String, u32)>,
    controls: Vec<gpui::AnyElement>,
) -> gpui::AnyElement {
    let text = div()
        .flex_1()
        .min_w(px(240.))
        .flex()
        .flex_col()
        .gap_1()
        .when(!title.is_empty(), |text| {
            text.child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(TEXT))
                    .child(title),
            )
        })
        .children(
            notes
                .into_iter()
                .map(|(note, color)| note_line(note, color)),
        );
    div()
        .p_4()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_4()
        .child(text)
        .when(!controls.is_empty(), |row| {
            row.child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .children(controls),
            )
        })
        .into_any_element()
}

pub(super) fn note_line(text: impl Into<gpui::SharedString>, color: u32) -> gpui::Div {
    div().text_xs().text_color(rgb(color)).child(text.into())
}

pub(super) fn choices(
    locale: UiLocale,
    values: &[(&str, &str)],
) -> Vec<(String, gpui::SharedString)> {
    values
        .iter()
        .map(|(value, label)| ((*value).to_owned(), tr(locale, label).into()))
        .collect()
}

pub(super) fn sized(width: f32, control: gpui::AnyElement) -> gpui::AnyElement {
    div().w(px(width)).child(control).into_any_element()
}

impl Workbench {
    pub(crate) fn render_external_agents_page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let Some(access) = state.access.as_ref() else {
            let (title, controls) = if state.load_error.is_empty() {
                (tr(locale, "Loading…"), Vec::new())
            } else {
                let retry = native_components::action_button(
                    "external-retry",
                    tr(locale, "Try Again"),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.refresh_external_agents(cx)))
                .into_any_element();
                (reason(locale, &state.load_error), vec![retry])
            };
            return setting_group("", "", vec![line(title, Vec::new(), controls)])
                .into_any_element();
        };
        let mut page = div().flex().flex_col().gap_4();
        if !state.error.is_empty() {
            page = page.child(note_line(reason(locale, &state.error), AGENT_BLOCKED));
        }
        page = page.child(self.render_external_master(access, cx));
        if access.enabled {
            page = page
                .child(self.render_external_pending(access, cx))
                .child(self.render_external_agents(access, cx))
                .child(self.render_external_projects(access, cx))
                .child(self.render_external_texts(cx))
                .children(self.render_external_slack(access, cx))
                .child(self.render_external_advanced(access, cx));
        }
        page.into_any_element()
    }

    fn render_external_master(&self, access: &ExternalAccess, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let detail = if access.enabled {
            "Only the projects you share below can be reached."
        } else {
            "Off. Nothing on this computer can be reached from outside."
        };
        let mut row = setting_switch_row(
            "external-agents-enabled",
            tr(locale, "Allow External Agents"),
            tr(locale, detail),
            access.enabled,
            !self.external_agents_ui.busy,
            cx.listener(|view, on: &bool, window, cx| {
                let locale = view.settings_menu_locale;
                if !*on {
                    view.set_external_enabled(false, cx);
                    return;
                }
                confirm_settings_action(
                    tr(locale, "Let External Agents Connect?"),
                    tr(locale, "Agents outside this computer, such as Dot, will be able to read the code of the projects you share, and it is sent to their service. You still confirm each connection."),
                    tr(locale, "Turn On"),
                    tr(locale, "Cancel"),
                    false,
                    |view, _, cx| view.set_external_enabled(true, cx),
                    window,
                    cx,
                );
            }),
        );
        if access.enabled && access.relay_state != "connected" {
            row = row.child(note_line(
                tr(
                    locale,
                    "The cloud connection is not ready, so they cannot connect for now.",
                ),
                AGENT_WAITING,
            ));
        }
        setting_group(
            tr(locale, "External Agents"),
            tr(locale, "Let an Agent outside this computer, such as Dot, read and change the projects you share."),
            vec![row.into_any_element()],
        )
    }

    fn render_external_agents(&self, access: &ExternalAccess, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let mut rows: Vec<gpui::AnyElement> = access
            .agents
            .iter()
            .map(|agent| self.render_external_agent(agent, cx))
            .collect();
        if rows.is_empty() {
            rows.push(line(
                tr(locale, "No external Agent is connected."),
                Vec::new(),
                Vec::new(),
            ));
        }
        setting_group(tr(locale, "Added Agents"), "", rows)
    }

    fn render_external_agent(
        &self,
        agent: &ExternalAgent,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let (ready, subagents) = (!state.busy, state.use_subagents());
        let mut notes = Vec::new();
        // The Host keeps no time once a grant ended.
        if agent.connected || agent.last_seen_at.is_some() {
            let time = local_time(locale, agent.last_seen_at.as_deref());
            notes.push((
                fill(locale, "Last connected: {time}", &[("time", &time)]),
                MUTED,
            ));
        }
        if !agent.revoked && !agent.connected {
            notes.push((
                tr(
                    locale,
                    "Not connected. Connect it again from the other service.",
                ),
                AGENT_WAITING,
            ));
        }
        if !agent.revoked && !subagents {
            notes.push((
                tr(
                    locale,
                    "One item at once, because Dot may not start subagents.",
                ),
                MUTED,
            ));
        }
        if agent.revoked {
            let badge = native_components::status_tag(tr(locale, "Revoked"), TOOLBAR, TEXT)
                .into_any_element();
            return line(agent.display_name.clone(), notes, vec![badge]);
        }
        let mut controls = Vec::new();
        let (id, name, writes) = (
            agent.agent_id.clone(),
            agent.display_name.clone(),
            agent.can_write,
        );
        controls.push(sized(
            170.,
            setting_dropdown(
                format!("external-access-{id}"),
                if writes { "write" } else { "read" },
                choices(locale, &[("read", "Read Only"), ("write", "Read And Write")]),
                ready,
                cx.listener(move |view, value: &str, window, cx| {
                    let locale = view.settings_menu_locale;
                    if value != "write" {
                        view.update_external_agent(&id, json!({"access": "read"}), cx);
                        return;
                    }
                    let message = format!(
                        "{} {}",
                        fill(locale, "\"{name}\" will be able to change and commit files in the projects shared for writing.", &[("name", &name)]),
                        tr(locale, PASSWORD_WARNING)
                    );
                    let id = id.clone();
                    confirm_settings_action(
                        tr(locale, "Let It Change Files?"),
                        message,
                        tr(locale, "Allow Changes"),
                        tr(locale, "Cancel"),
                        true,
                        move |view, _, cx| {
                            view.update_external_agent(&id, json!({"access": "write"}), cx)
                        },
                        window,
                        cx,
                    );
                }),
            ),
        ));
        if agent.can_write {
            let (id, name) = (agent.agent_id.clone(), agent.display_name.clone());
            controls.push(sized(
                170.,
                setting_dropdown(
                    format!("external-commands-{id}"),
                    if agent.allow_commands { "run" } else { "none" },
                    choices(locale, &[("none", "No Commands"), ("run", "Run Commands")]),
                    ready,
                    cx.listener(move |view, value: &str, window, cx| {
                        let locale = view.settings_menu_locale;
                        if value != "run" {
                            view.update_external_agent(&id, json!({"allowCommands": false}), cx);
                            return;
                        }
                        let message = format!(
                            "{} {}",
                            fill(locale, "\"{name}\" will be able to run any program on this computer, in the projects that allow commands.", &[("name", &name)]),
                            tr(locale, COMMAND_WARNING)
                        );
                        let id = id.clone();
                        confirm_settings_action(
                            tr(locale, "Let It Run Commands?"),
                            message,
                            tr(locale, "Allow Commands"),
                            tr(locale, "Cancel"),
                            true,
                            move |view, _, cx| {
                                view.update_external_agent(&id, json!({"allowCommands": true}), cx)
                            },
                            window,
                            cx,
                        );
                    }),
                ),
            ));
        }
        let (id, current) = (agent.agent_id.clone(), agent.max_concurrent);
        let counts = (1..=4u64)
            .map(|most| {
                let label = fill(locale, "{count} At Once", &[("count", &most.to_string())]);
                (most.to_string(), label.into())
            })
            .collect::<Vec<_>>();
        controls.push(sized(
            150.,
            setting_dropdown(
                format!("external-concurrent-{id}"),
                &(if subagents { current } else { 1 }).to_string(),
                counts,
                ready && subagents,
                cx.listener(move |view, value: &str, window, cx| {
                    let locale = view.settings_menu_locale;
                    let Ok(most) = value.parse::<u64>() else {
                        return;
                    };
                    if most <= current {
                        view.update_external_agent(&id, json!({"maxConcurrent": most}), cx);
                        return;
                    }
                    let id = id.clone();
                    confirm_settings_action(
                        tr(locale, "Allow More Work At Once?"),
                        tr(locale, "It can work on more items at the same time, which uses more of your quota with that service and gives you more to check."),
                        tr(locale, "Allow"),
                        tr(locale, "Cancel"),
                        false,
                        move |view, _, cx| {
                            view.update_external_agent(&id, json!({"maxConcurrent": most}), cx)
                        },
                        window,
                        cx,
                    );
                }),
            ),
        ));
        let (id, name) = (agent.agent_id.clone(), agent.display_name.clone());
        controls.push(
            native_components::action_button(
                format!("external-revoke-{id}"),
                tr(locale, "Revoke"),
                false,
                true,
            )
            .disabled(!ready)
            .on_click(cx.listener(move |view, _, window, cx| {
                let locale = view.settings_menu_locale;
                let id = id.clone();
                confirm_settings_action(
                    tr(locale, "Revoke This Agent?"),
                    fill(locale, "\"{name}\" loses access right away, including the work it is doing. Files already changed stay in their worktrees.", &[("name", &name)]),
                    tr(locale, "Revoke"),
                    tr(locale, "Cancel"),
                    true,
                    move |view, _, cx| view.revoke_external_agent(&id, cx),
                    window,
                    cx,
                );
            }))
            .into_any_element(),
        );
        line(agent.display_name.clone(), notes, controls)
    }
}
