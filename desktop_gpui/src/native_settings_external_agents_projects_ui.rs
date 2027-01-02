//! Shared projects, the text for Dot, and the advanced part of the External
//! Agents settings page.
use super::settings_ui::{choices, fill, line, local_time, note_line, reason, sized};
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, field};
use crate::native_settings_row::{setting_dropdown, setting_group, setting_switch_row};
use alera_gpui_desktop::external_agents_model::{
    tool_name, ExternalAccess, COMMAND_WARNING, PASSWORD_WARNING,
};
use alera_gpui_desktop::external_agents_texts::{
    CONSENT_WITHOUT_SUBAGENTS, CONSENT_WITH_SUBAGENTS, INSTRUCTIONS_WITHOUT_SUBAGENTS,
    INSTRUCTIONS_WITH_SUBAGENTS,
};
use alera_gpui_desktop::visual_tokens::{AGENT_BLOCKED, AGENT_WAITING};
use gpui_kit::component::Disableable as _;

fn fold_button(
    id: &'static str,
    locale: UiLocale,
    open: bool,
    toggle: fn(&mut Workbench, &mut Context<Workbench>),
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    native_components::action_button(
        id,
        tr(locale, if open { "Collapse" } else { "Expand" }),
        false,
        false,
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        toggle(view, cx);
        cx.notify();
    }))
    .into_any_element()
}

impl Workbench {
    pub(super) fn render_external_projects(
        &self,
        access: &ExternalAccess,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        // A project that is gone is still listed, so it can be removed.
        let mut all = state.projects.clone();
        for shared in &access.projects {
            if !all.iter().any(|(id, _)| *id == shared.project_id) {
                all.push((shared.project_id.clone(), shared.project_id.clone()));
            }
        }
        // Only what is shared or was refused. The others are added from the menu.
        let (shown, others): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|(id, _)| access.project(id).is_some() || state.refused.contains_key(id));
        let count = access.projects.len().to_string();
        let mut add = Vec::new();
        let none_offered = others.is_empty();
        if !none_offered {
            let mut offered = choices(locale, &[("", "Share A Project")]);
            offered.extend(
                others
                    .iter()
                    .map(|(id, name)| (id.clone(), name.clone().into())),
            );
            add.push(sized(
                220.,
                setting_dropdown(
                    "external-project-add",
                    "",
                    offered,
                    !state.busy,
                    cx.listener(move |view, value: &str, window, cx| {
                        let Some((id, name)) = others.iter().find(|(id, _)| id == value) else {
                            return;
                        };
                        let locale = view.settings_menu_locale;
                        let id = id.clone();
                        // It starts read only. Writing is asked for on its row.
                        confirm_settings_action(
                            tr(locale, "Share This Project?"),
                            fill(locale, "External Agents will be able to read the code of \"{name}\", and it is sent to their service.", &[("name", name)]),
                            tr(locale, "Share"),
                            tr(locale, "Cancel"),
                            true,
                            move |view, _, cx| {
                                view.set_external_project(&id, Some(false), false, cx)
                            },
                            window,
                            cx,
                        );
                    }),
                ),
            ));
        }
        let none = (shown.is_empty() && none_offered)
            .then(|| (tr(locale, "No projects found."), MUTED));
        let header = line(
            fill(locale, "Shared: {count}", &[("count", &count)]),
            none.into_iter().collect(),
            add,
        );
        let mut rows = vec![header];
        rows.extend(
            shown
                .into_iter()
                .map(|(id, name)| self.render_external_project(access, id, name, cx)),
        );
        setting_group(
            tr(locale, "Shared Projects"),
            tr(locale, "No project is shared until you choose it here."),
            rows,
        )
    }

    fn render_external_project(
        &self,
        access: &ExternalAccess,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let ready = !state.busy;
        let shared = access.project(&id);
        let sharing = match shared {
            None => "none",
            Some(shared) if shared.allow_write => "write",
            Some(_) => "read",
        };
        let commands = shared.is_some_and(|shared| shared.allow_commands);
        let mut notes = Vec::new();
        if let Some(blocked) = shared
            .and_then(|shared| shared.blocked_reason.clone())
            .or_else(|| state.refused.get(&id).cloned())
        {
            let blocked = reason(locale, &blocked);
            notes.push((
                fill(locale, "Blocked: {reason}", &[("reason", &blocked)]),
                AGENT_BLOCKED,
            ));
        }
        let mut controls = Vec::new();
        if sharing == "write" {
            let (id, name) = (id.clone(), name.clone());
            controls.push(sized(
                170.,
                setting_dropdown(
                    format!("external-project-commands-{id}"),
                    if commands { "run" } else { "none" },
                    choices(locale, &[("none", "No Commands"), ("run", "Run Commands")]),
                    ready,
                    cx.listener(move |view, value: &str, window, cx| {
                        let locale = view.settings_menu_locale;
                        if value != "run" {
                            view.set_external_project(&id, Some(true), false, cx);
                            return;
                        }
                        let message = format!(
                            "{} {}",
                            fill(locale, "External Agents that may run commands will be able to run them for work in \"{name}\".", &[("name", &name)]),
                            tr(locale, COMMAND_WARNING)
                        );
                        let id = id.clone();
                        confirm_settings_action(
                            tr(locale, "Allow Commands In This Project?"),
                            message,
                            tr(locale, "Allow Commands"),
                            tr(locale, "Cancel"),
                            true,
                            move |view, _, cx| {
                                view.set_external_project(&id, Some(true), true, cx)
                            },
                            window,
                            cx,
                        );
                    }),
                ),
            ));
        }
        let title = name.clone();
        controls.push(sized(
            170.,
            setting_dropdown(
                format!("external-project-{id}"),
                sharing,
                choices(
                    locale,
                    &[("none", "Not Shared"), ("read", "Read Only"), ("write", "Read And Write")],
                ),
                ready,
                cx.listener(move |view, value: &str, window, cx| {
                    let locale = view.settings_menu_locale;
                    let id = id.clone();
                    if value == "none" {
                        confirm_settings_action(
                            tr(locale, "Stop Sharing This Project?"),
                            fill(locale, "External Agents can no longer reach \"{name}\", including work they are doing in it.", &[("name", &name)]),
                            tr(locale, "Stop Sharing"),
                            tr(locale, "Cancel"),
                            true,
                            move |view, _, cx| view.set_external_project(&id, None, false, cx),
                            window,
                            cx,
                        );
                        return;
                    }
                    let write = value == "write";
                    // Narrowing writing to reading needs no question.
                    if !write && sharing == "write" {
                        view.set_external_project(&id, Some(false), false, cx);
                        return;
                    }
                    let what = fill(
                        locale,
                        if write {
                            "External Agents will be able to read, change and commit files of \"{name}\"."
                        } else {
                            "External Agents will be able to read the code of \"{name}\", and it is sent to their service."
                        },
                        &[("name", &name)],
                    );
                    let message = if write {
                        format!("{what} {}", tr(locale, PASSWORD_WARNING))
                    } else {
                        what
                    };
                    confirm_settings_action(
                        tr(locale, if write { "Let Them Change This Project?" } else { "Share This Project?" }),
                        message,
                        tr(locale, if write { "Allow Changes" } else { "Share" }),
                        tr(locale, "Cancel"),
                        true,
                        // Commands are kept while writing stays, and never given
                        // by changing the sharing.
                        move |view, _, cx| {
                            view.set_external_project(&id, Some(write), commands, cx)
                        },
                        window,
                        cx,
                    );
                }),
            ),
        ));
        line(title, notes, controls)
    }

    pub(super) fn render_external_texts(&self, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let open = state.texts_open;
        let toggle = fold_button(
            "external-texts-toggle",
            locale,
            open,
            |view, _| view.external_agents_ui.texts_open ^= true,
            cx,
        );
        let mut rows = vec![line(tr(locale, "Text For Dot"), Vec::new(), vec![toggle])];
        if open {
            let subagents = state.use_subagents();
            let settable = !state.busy
                && !state.turning_off
                && (state.slack.is_some() || state.slack_error.is_empty());
            rows.push(
                setting_switch_row(
                    "external-use-subagents",
                    tr(locale, "Let Dot Start Subagents"),
                    tr(locale, "Copy the text again after you change this."),
                    subagents,
                    settable,
                    cx.listener(|view, on: &bool, _, cx| view.set_external_subagents(*on, cx)),
                )
                .into_any_element(),
            );
            let label = state.saved_slack().channel_label;
            let label = label.trim().replacen('#', "", 1);
            let channel = if label.is_empty() {
                tr(locale, "channel-name")
            } else {
                label
            };
            let instructions = fill(
                locale,
                if subagents {
                    INSTRUCTIONS_WITH_SUBAGENTS
                } else {
                    INSTRUCTIONS_WITHOUT_SUBAGENTS
                },
                &[("channel", &channel)],
            );
            let consent = tr(
                locale,
                if subagents {
                    CONSENT_WITH_SUBAGENTS
                } else {
                    CONSENT_WITHOUT_SUBAGENTS
                },
            );
            rows.push(self.render_copy_block(
                "external-copy-instructions",
                "Watching Instructions",
                "Paste all of it to Dot.",
                instructions,
                cx,
            ));
            rows.push(self.render_copy_block(
                "external-copy-consent",
                "Permission Text",
                "Say this in your own chat with Dot, so it can work without asking each time. Do not allow more than this.",
                consent,
                cx,
            ));
        }
        setting_group("", "", rows)
    }

    fn render_copy_block(
        &self,
        id: &'static str,
        title: &str,
        note: &str,
        text: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let copied = self.external_agents_ui.copied.as_deref() == Some(text.as_str());
        let value = text.clone();
        let button = native_components::action_button(
            id,
            tr(locale, if copied { "Copied" } else { "Copy" }),
            false,
            false,
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
            view.external_agents_ui.copied = Some(value.clone());
            cx.notify();
        }))
        .into_any_element();
        div()
            .flex()
            .flex_col()
            .child(line(
                tr(locale, title),
                vec![(tr(locale, note), MUTED)],
                vec![button],
            ))
            .child(
                div()
                    .id(gpui::SharedString::from(format!("{id}-text")))
                    .mx_4()
                    .mb_4()
                    .p_3()
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(TOOLBAR))
                    .text_xs()
                    .text_color(rgb(TEXT))
                    .child(text),
            )
            .into_any_element()
    }

    pub(super) fn render_external_advanced(
        &self,
        access: &ExternalAccess,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let open = state.advanced_open;
        let toggle = fold_button(
            "external-advanced-toggle",
            locale,
            open,
            |view, cx| {
                view.external_agents_ui.advanced_open ^= true;
                if view.external_agents_ui.advanced_open {
                    view.load_external_audit(false, cx);
                }
            },
            cx,
        );
        let mut rows = vec![line(
            tr(locale, "Advanced"),
            vec![(tr(locale, "Hidden Files And Recent Calls"), MUTED)],
            vec![toggle],
        )];
        if open {
            let save = native_components::action_button(
                "external-save-globs",
                tr(locale, "Save File Names"),
                false,
                false,
            )
            .disabled(state.busy)
            .on_click(cx.listener(|view, _, window, cx| view.save_external_globs(window, cx)));
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child(tr(locale, "More Hidden File Names")),
                    )
                    .child(note_line(
                        tr(locale, "One pattern per line, such as *.local. Keys, credentials and ignored files are always hidden."),
                        MUTED,
                    ))
                    .child(field(&state.globs_input))
                    .child(div().flex().child(save))
                    .into_any_element(),
            );
            let mut notes = Vec::new();
            if !state.audit_error.is_empty() {
                notes.push((reason(locale, &state.audit_error), AGENT_BLOCKED));
            } else if state.audit_loaded && state.audit.is_empty() {
                notes.push((tr(locale, "No calls yet."), MUTED));
            }
            for record in &state.audit {
                let agent = access
                    .agents
                    .iter()
                    .find(|agent| agent.agent_id == record.agent_id)
                    .map_or_else(
                        || tr(locale, "Unknown Agent"),
                        |agent| agent.display_name.clone(),
                    );
                let mut parts = vec![
                    local_time(locale, record.at.as_deref()),
                    agent,
                    tr(locale, tool_name(&record.tool)),
                ];
                parts.extend(record.path.clone());
                let ok = record.code.is_empty() || record.code == "ok";
                if !ok {
                    parts.push(fill(locale, "Refused ({code})", &[("code", &record.code)]));
                }
                notes.push((parts.join(" · "), if ok { MUTED } else { AGENT_WAITING }));
            }
            let mut controls = vec![native_components::action_button(
                "external-audit-refresh",
                tr(locale, "Refresh"),
                false,
                false,
            )
            .disabled(state.audit_loading)
            .on_click(cx.listener(|view, _, _, cx| view.load_external_audit(false, cx)))
            .into_any_element()];
            if state.audit_has_more {
                controls.push(
                    native_components::action_button(
                        "external-audit-more",
                        tr(locale, "Load More"),
                        false,
                        false,
                    )
                    .disabled(state.audit_loading)
                    .on_click(cx.listener(|view, _, _, cx| view.load_external_audit(true, cx)))
                    .into_any_element(),
                );
            }
            rows.push(line(tr(locale, "Recent Calls"), notes, controls));
        }
        setting_group("", "", rows)
    }

    fn save_external_globs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let next: Vec<String> = state
            .globs_input
            .read(cx)
            .query()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        let shows_again = state
            .access
            .as_ref()
            .is_some_and(|access| access.deny_globs.iter().any(|glob| !next.contains(glob)));
        if !shows_again {
            self.set_external_globs(next, cx);
            return;
        }
        confirm_settings_action(
            tr(locale, "Show These Files Again?"),
            tr(locale, "Some names are no longer hidden, so external Agents will be able to read matching files in shared projects."),
            tr(locale, "Save"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| view.set_external_globs(next.clone(), cx),
            window,
            cx,
        );
    }
}
