//! Other Computers settings page: peer access toggle, risk warning, allowed
//! projects and agent profiles, pairing requests, approved sources, and audit log.
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, field};
use crate::native_settings_row::{
    divided_rows, setting_button_row, setting_note, setting_row, setting_switch_row, setting_text,
    CONTROL_WIDTH,
};
use alera_gpui_desktop::peer_access_model::{missing_setup, profile_risks, risk_description_key};
use alera_gpui_desktop::settings_menu_catalog::{
    first_matching_group_index_localized, section as catalog_section,
};
use alera_gpui_desktop::visual_tokens::ACCENT;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::Disableable as _;
use std::collections::BTreeSet;

fn seconds_until(raw: &str) -> Option<i64> {
    let expiry = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
    Some((expiry.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds())
}

fn expiry_label(locale: UiLocale, seconds: i64) -> String {
    if seconds < 0 {
        return tr(locale, "Expired");
    }
    let time = if seconds >= 60 {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    };
    tr(locale, "Expires in {time}").replace("{time}", &time)
}

fn local_timestamp(raw: &str) -> Option<String> {
    let time = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
    Some(
        time.with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
    )
}

fn risk_label(locale: UiLocale, marker: &str) -> String {
    risk_description_key(marker)
        .map(|key| format!("{} ({marker})", tr(locale, key)))
        .unwrap_or_else(|| marker.to_owned())
}

/// An Agent and what it does without asking.
pub(super) fn risk_lines(locale: UiLocale, name: &str, risks: &[String]) -> String {
    let lines: Vec<String> = risks
        .iter()
        .map(|marker| format!("- {}", risk_label(locale, marker)))
        .collect();
    format!("{name}\n{}", lines.join("\n"))
}

fn selected_label(locale: UiLocale, selected: usize, total: usize) -> String {
    tr(locale, "Selected: {selected}/{total}")
        .replace("{selected}", &selected.to_string())
        .replace("{total}", &total.to_string())
}

fn fold_toggle(
    id: &'static str,
    locale: UiLocale,
    open: bool,
) -> gpui_kit::component::button::Button {
    native_components::action_button(
        id,
        tr(locale, if open { "Collapse" } else { "Expand" }),
        false,
        false,
    )
}

/// All of them, also those added later, or only the chosen ones.
fn scope_choice(
    locale: UiLocale,
    projects: bool,
    all: bool,
    ready: bool,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let (id, every, some) = if projects {
        ("peer-projects", "All Projects", "Selected Projects Only")
    } else {
        ("peer-agents", "All Agents", "Selected Agents Only")
    };
    div()
        .flex()
        .flex_wrap()
        .gap_2()
        .child(
            native_components::action_button(format!("{id}-all"), tr(locale, every), all, false)
                .disabled(!ready)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.choose_peer_all(projects, true, window, cx)
                })),
        )
        .child(
            native_components::action_button(format!("{id}-some"), tr(locale, some), !all, false)
                .disabled(!ready)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.choose_peer_all(projects, false, window, cx)
                })),
        )
        .into_any_element()
}

fn checkbox_row(
    id: impl Into<gpui::ElementId>,
    checked: bool,
    enabled: bool,
    label: impl Into<gpui::SharedString>,
    on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    let label = label.into();
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            Checkbox::new(id)
                .label(label)
                .checked(checked)
                .disabled(!enabled)
                .on_change(on_toggle),
        )
        .into_any_element()
}

impl Workbench {
    /// A search that newly points into a folded group opens it once, so the
    /// user can still fold it while the words stay.
    pub(crate) fn open_searched_folds(&mut self, previous: &str, query: &str) {
        let locale = self.settings_menu_locale;
        let newly = |section: &str, title: &str| {
            search_points_at(query, locale, section, title)
                && !search_points_at(previous, locale, section, title)
        };
        let group = |index: usize| {
            catalog_section("peerAccess")
                .and_then(|entry| entry.groups.get(index))
                .map(|group| group.title)
        };
        let projects = group(1).is_some_and(|title| newly("peerAccess", title));
        let agents = group(2).is_some_and(|title| newly("peerAccess", title));
        let link = newly("mobileDevices", "Link A Device");
        self.peer_access_ui.projects_open |= projects;
        self.peer_access_ui.agents_open |= agents;
        self.account_mobile_ui.link_open |= link;
    }

    /// Where a group of a page is shown. A pairing request expires, so its
    /// group comes first while one waits.
    pub(crate) fn catalog_group_position(&self, section: &str, index: usize) -> usize {
        const PAIRING: usize = 3;
        let waiting = section == "peerAccess"
            && self
                .peer_access_ui
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot["question"].is_object());
        match index {
            PAIRING if waiting => 0,
            _ if waiting && index < PAIRING => index + 1,
            _ => index,
        }
    }

    pub(crate) fn render_peer_access_row(
        &self,
        title: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui;
        let Some(snapshot) = state.snapshot.as_ref() else {
            let detail = if state.status_message.is_empty() {
                String::new()
            } else {
                state.format_error(locale, &state.status_message)
            };
            return setting_button_row(
                format!("peer-refresh-{title}"),
                tr(locale, "Other computer access unavailable"),
                detail,
                tr(locale, "Refresh"),
                !state.busy,
                cx.listener(|view, _, _, cx| view.refresh_peer_access(cx)),
            )
            .into_any_element();
        };
        match title {
            "Computers You Can Give Work To" => self.render_peer_hosts_group(snapshot, cx),
            "Access From Other Computers" => self.render_peer_access_group(snapshot, cx),
            "Allowed Agents" => self.render_peer_agents_group(snapshot, cx),
            "Pairing Requests" => self.render_peer_pairing_group(snapshot, cx),
            "Approved Computers" => self.render_peer_sources_group(snapshot, cx),
            _ => self.render_peer_audit_group(cx),
        }
    }

    pub(super) fn render_peer_active_work_prompt(
        &self,
        pending: &PendingActiveWork,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let (title, message) = match pending {
            PendingActiveWork::Disable | PendingActiveWork::SaveDraft => (
                tr(locale, "Active Work Handling"),
                tr(
                    locale,
                    "Access is being closed while remote tasks may still be running. Choose what to do with active tasks.",
                ),
            ),
            PendingActiveWork::Revoke { name, .. } => (
                tr(locale, "Revoke {name}?").replace("{name}", name),
                tr(
                    locale,
                    "This computer loses access immediately. Choose what to do with any active work it dispatched.",
                ),
            ),
            PendingActiveWork::Forget { name, .. } => (
                tr(locale, "Forget {name}?").replace("{name}", name),
                tr(
                    locale,
                    "This computer is removed from the list and loses access immediately. Choose what to do with any active work it dispatched.",
                ),
            ),
        };
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .bg(rgb(TOOLBAR))
            .child(setting_text(title, message))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "peer-active-work-stop",
                            tr(locale, "Stop Active Work"),
                            true,
                            true,
                        )
                        .disabled(self.peer_access_ui.busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.resolve_peer_active_work(Some("stop"), cx)
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "peer-active-work-keep",
                            tr(locale, "Keep Active Work"),
                            false,
                            false,
                        )
                        .disabled(self.peer_access_ui.busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.resolve_peer_active_work(Some("keep"), cx)
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "peer-active-work-ask",
                            tr(locale, "Ask In Group Chat"),
                            false,
                            false,
                        )
                        .disabled(self.peer_access_ui.busy)
                        .on_click(
                            cx.listener(|view, _, _, cx| view.resolve_peer_active_work(None, cx)),
                        ),
                    )
                    .child(
                        native_components::action_button(
                            "peer-active-work-cancel",
                            tr(locale, "Cancel"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.peer_access_ui.pending_active_work = None;
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_peer_access_group(
        &self,
        snapshot: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui;
        let Some(draft) = state.draft.as_ref() else {
            return div().into_any_element();
        };
        let ready = !state.busy;
        let cloud_enabled = snapshot["cloudEnabled"] == true;
        let signed_in = snapshot["signedIn"] == true;
        let can_enable = cloud_enabled && signed_in;
        let is_open = snapshot["open"] == true;
        let server_enabled = snapshot["settings"]["enabled"] == true;
        let relay_state = snapshot["relay"]["state"].as_str().unwrap_or("disabled");
        let nothing = missing_setup(snapshot).contains(&"No project is open to other computers.");
        let relay_detail = if server_enabled && nothing {
            "Enabled, but no project is selected so nothing is offered."
        } else {
            match relay_state {
                "connected" => "Connected to the encrypted relay.",
                "connecting" => "Connecting to the relay.",
                "retrying" => "The relay is unavailable. Reconnecting automatically.",
                "blocked" => "Authorization failed. Review your Alera account sign-in.",
                "disabled" => "The relay is not connected.",
                _ => "This runtime does not report relay connection health.",
            }
        };
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        if !state.notice_message.is_empty() {
            rows.push(
                div()
                    .p_4()
                    .child(setting_note(state.notice_message.clone()))
                    .into_any_element(),
            );
        }
        if !state.error_message.is_empty() && !self.peer_unsaved(cx) {
            rows.push(
                div()
                    .p_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(AGENT_WAITING))
                            .child(state.error_message.clone()),
                    )
                    .into_any_element(),
            );
        }
        // A paired computer can be given nothing until these are done.
        if snapshot["sources"]
            .as_array()
            .is_some_and(|sources| !sources.is_empty())
        {
            for line in missing_setup(snapshot) {
                rows.push(
                    div()
                        .p_4()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(AGENT_WAITING))
                                .child(tr(locale, line)),
                        )
                        .into_any_element(),
                );
            }
        }
        // A Host that cannot rename this computer says no name.
        if let Some(system) = snapshot["systemName"].as_str() {
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(setting_text(
                        format!(
                            "{}: {}",
                            tr(locale, "Computer Name"),
                            snapshot["computerName"].as_str().unwrap_or(system)
                        ),
                        tr(locale, "Leave it empty to use the name of the system."),
                    ))
                    .child(field(&state.name_input))
                    .child(
                        div().flex().child(
                            native_components::action_button(
                                "peer-computer-name-save",
                                tr(locale, "Save Name"),
                                false,
                                false,
                            )
                            .disabled(!ready)
                            .on_click(cx.listener(|view, _, _, cx| view.save_computer_name(cx))),
                        ),
                    )
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .p_4()
                .flex()
                .flex_col()
                .gap_1()
                .child(setting_text(
                    tr(locale, "Security Notice"),
                    tr(
                        locale,
                        "Agents dispatched by another computer run as the current user on this computer. Project limits are not a sandbox.",
                    ),
                ))
                .into_any_element(),
        );
        if !cloud_enabled {
            rows.push(
                div()
                    .p_4()
                    .child(setting_text(
                        tr(locale, "Private Cloud Disabled"),
                        tr(
                            locale,
                            "Enable your own private cloud server before accepting work from other computers.",
                        ),
                    ))
                    .into_any_element(),
            );
        } else if !signed_in {
            rows.push(
                div()
                    .p_4()
                    .child(setting_text(
                        tr(locale, "Sign In Required"),
                        tr(
                            locale,
                            "Sign in to your Alera account before accepting work from other computers.",
                        ),
                    ))
                    .into_any_element(),
            );
        }
        rows.push(
            setting_switch_row(
                "peer-access-enabled",
                tr(locale, "Accept Work From Other Computers"),
                tr(
                    locale,
                    "Allow approved computers on your Alera account to dispatch work to this computer.",
                ),
                draft.enabled,
                ready && (draft.enabled || can_enable),
                cx.listener(|view, on: &bool, window, cx| {
                    let locale = view.settings_menu_locale;
                    if *on {
                        let (message, risky) = view.peer_enable_words(locale);
                        confirm_settings_action(
                            tr(locale, "Enable Access From Other Computers?"),
                            message,
                            tr(locale, "Enable Access"),
                            tr(locale, "Cancel"),
                            true,
                            move |view, _, cx| {
                                if let Some(draft) = view.peer_access_ui.draft.as_mut() {
                                    draft.enabled = true;
                                    draft.profiles.extend(risky.clone());
                                    view.peer_access_ui.error_message.clear();
                                    cx.notify();
                                }
                            },
                            window,
                            cx,
                        );
                    } else if view
                        .peer_access_ui
                        .baseline
                        .as_ref()
                        .is_some_and(|base| base["enabled"] == true)
                    {
                        view.peer_access_ui.pending_active_work = Some(PendingActiveWork::Disable);
                        cx.notify();
                    } else if let Some(draft) = view.peer_access_ui.draft.as_mut() {
                        draft.enabled = false;
                        cx.notify();
                    }
                }),
            )
            .into_any_element(),
        );
        // Saving asks below the page, beside the button that asked.
        if matches!(state.pending_active_work, Some(PendingActiveWork::Disable)) {
            if let Some(pending) = state.pending_active_work.as_ref() {
                rows.push(self.render_peer_active_work_prompt(pending, cx));
            }
        }
        rows.push(
            setting_row(
                tr(locale, "Relay Status"),
                tr(locale, relay_detail),
                CONTROL_WIDTH,
                native_components::status_tag(
                    tr(
                        locale,
                        if is_open {
                            "Accepting Work"
                        } else {
                            "Not Accepting"
                        },
                    ),
                    if is_open { ACCENT } else { TOOLBAR },
                    if is_open { PANEL } else { TEXT },
                ),
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                tr(locale, "Max Concurrent Tasks"),
                tr(
                    locale,
                    "Maximum remote tasks running at the same time (1 to 8).",
                ),
                CONTROL_WIDTH,
                field(&state.max_concurrent_input),
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                tr(locale, "Daily Task Limit"),
                tr(locale, "Maximum remote tasks accepted per day (1 to 1000)."),
                CONTROL_WIDTH,
                field(&state.daily_limit_input),
            )
            .into_any_element(),
        );
        let projects = snapshot["projects"].as_array().cloned().unwrap_or_default();
        let project_count = projects.len();
        let project_children: Vec<gpui::AnyElement> = if projects.is_empty() {
            vec![setting_note(tr(locale, "No projects found.")).into_any_element()]
        } else {
            projects
                .into_iter()
                .filter_map(|project| {
                    let id = project["id"].as_str()?.to_owned();
                    let name = project["name"].as_str().unwrap_or(&id).to_owned();
                    let checked = draft.all_projects || draft.project_ids.contains(&id);
                    Some(checkbox_row(
                        format!("peer-project-{id}"),
                        checked,
                        ready && !draft.all_projects,
                        name,
                        cx.listener(move |view, next: &bool, _, cx| {
                            if let Some(draft) = view.peer_access_ui.draft.as_mut() {
                                if *next {
                                    draft.project_ids.insert(id.clone());
                                } else {
                                    draft.project_ids.remove(&id);
                                }
                                view.peer_access_ui.error_message.clear();
                                cx.notify();
                            }
                        }),
                    ))
                })
                .collect()
        };
        let projects_open = state.projects_open;
        let chosen = snapshot["projects"].as_array().map(|all| {
            let chosen = all
                .iter()
                .filter_map(|project| project["id"].as_str())
                .filter(|id| draft.all_projects || draft.project_ids.contains(*id));
            chosen.count()
        });
        let toggle = (!project_children.is_empty() && project_count > 0).then(|| {
            fold_toggle("peer-projects-toggle", locale, projects_open).on_click(cx.listener(
                move |view, _, _, cx| {
                    view.peer_access_ui.projects_open = !projects_open;
                    cx.notify();
                },
            ))
        });
        let count = selected_label(locale, chosen.unwrap_or_default(), project_count);
        rows.push(
            div()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(setting_text(
                    tr(locale, "Allowed Projects"),
                    tr(
                        locale,
                        "Choose which projects other computers can dispatch work into. Project limits are not a sandbox.",
                    ),
                ))
                .child(scope_choice(locale, true, draft.all_projects, ready, cx))
                .when(draft.all_projects, |rows| {
                    rows.child(setting_note(tr(
                        locale,
                        "All projects are currently open, including those you add later.",
                    )))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().text_sm().text_color(rgb(TEXT)).child(count))
                        .children(toggle),
                )
                .when((projects_open && !draft.all_projects) || project_count == 0, |rows| {
                    rows.children(project_children)
                })
                .into_any_element(),
        );
        rows.push(
            div()
                .p_4()
                .flex()
                .justify_end()
                .child(
                    native_components::action_button(
                        "peer-refresh",
                        tr(locale, "Refresh"),
                        false,
                        false,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, _, cx| view.refresh_peer_access(cx))),
                )
                .into_any_element(),
        );
        divided_rows(rows).into_any_element()
    }

    /// What turning access on agrees to, and the consents it stands for.
    fn peer_enable_words(
        &self,
        locale: UiLocale,
    ) -> (String, std::collections::BTreeMap<String, BTreeSet<String>>) {
        let mut words = vec![tr(
            locale,
            "Allowing other computers to dispatch work carries real risk. Agents run as the current user on this computer, and project limits are not a sandbox.",
        )];
        let mut risky = std::collections::BTreeMap::new();
        let state = &self.peer_access_ui;
        let (Some(snapshot), Some(draft)) = (state.snapshot.as_ref(), state.draft.as_ref()) else {
            return (words.remove(0), risky);
        };
        if draft.all_projects {
            words.push(tr(
                locale,
                "All projects are currently open. You can limit them on this page.",
            ));
        }
        if draft.all_agents {
            words.push(tr(
                locale,
                "All Agents are currently allowed. You can limit them on this page.",
            ));
        }
        let mut listed = Vec::new();
        for profile in snapshot["profiles"].as_array().into_iter().flatten() {
            let Some(id) = profile["id"].as_str() else {
                continue;
            };
            let risks = profile_risks(profile);
            let chosen = draft.all_agents || draft.profiles.contains_key(id);
            if risks.is_empty() || !chosen {
                continue;
            }
            let name = profile["name"].as_str().unwrap_or(id);
            listed.push(risk_lines(locale, name, &risks));
            risky.insert(id.to_owned(), risks.into_iter().collect());
        }
        if !listed.is_empty() {
            words.push(tr(
                locale,
                "These Agents act without asking for permission. Approved computers can run them on this computer without these safeguards:",
            ));
            words.extend(listed);
        }
        (words.join("\n\n"), risky)
    }

    fn render_peer_agents_group(
        &self,
        snapshot: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui;
        let ready = !state.busy;
        let profiles = snapshot["profiles"].as_array().cloned().unwrap_or_default();
        if profiles.is_empty() {
            return div()
                .p_4()
                .child(setting_note(tr(locale, "No agent profiles found.")))
                .into_any_element();
        }
        let count = profiles.len();
        let mut chosen = 0;
        let mut unconfirmed: Vec<String> = Vec::new();
        let rows: Vec<gpui::AnyElement> = profiles
            .into_iter()
            .filter_map(|profile| {
                let id = profile["id"].as_str()?.to_owned();
                let name = profile["name"].as_str().unwrap_or(&id).to_owned();
                let agent_type = profile["agentType"].as_str().unwrap_or_default().to_owned();
                let risks: Vec<String> = profile["risks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                let every = state.draft.as_ref().is_some_and(|draft| draft.all_agents);
                let selected = every
                    || state
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.profiles.contains_key(&id));
                let consent_complete = selected && self.peer_profile_is_consented(&id, &risks);
                if selected {
                    chosen += 1;
                    if !risks.is_empty() && !consent_complete {
                        unconfirmed.push(name.clone());
                    }
                }
                let toggle_id = id.clone();
                let toggle_name = name.clone();
                let toggle_risks = risks.clone();
                let review_id = id.clone();
                let review_name = name.clone();
                let review_risks = risks.clone();
                let badge = if risks.is_empty() {
                    Some(native_components::status_tag(
                        tr(locale, "No Risks Reported"),
                        TOOLBAR,
                        TEXT,
                    ))
                } else if consent_complete {
                    Some(native_components::status_tag(
                        tr(locale, "Confirmed"),
                        TOOLBAR,
                        TEXT,
                    ))
                } else if selected {
                    Some(native_components::status_tag(
                        tr(locale, "Needs Reconfirmation"),
                        AGENT_WAITING,
                        PANEL,
                    ))
                } else {
                    None
                };
                Some(
                    div()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w_0().child(checkbox_row(
                                    format!("peer-profile-{id}"),
                                    selected,
                                    ready && !every,
                                    format!("{name} ({agent_type})"),
                                    cx.listener(move |view, _, window, cx| {
                                        view.toggle_peer_profile_consent(
                                            toggle_id.clone(),
                                            toggle_name.clone(),
                                            toggle_risks.clone(),
                                            false,
                                            window,
                                            cx,
                                        );
                                    }),
                                )))
                                .children(badge)
                                .when(selected && !risks.is_empty() && !consent_complete, |row| {
                                    row.child(
                                        native_components::action_button(
                                            format!("peer-review-{id}"),
                                            tr(locale, "Review Risks"),
                                            false,
                                            false,
                                        )
                                        .disabled(!ready)
                                        .on_click(
                                            cx.listener(move |view, _, window, cx| {
                                                view.toggle_peer_profile_consent(
                                                    review_id.clone(),
                                                    review_name.clone(),
                                                    review_risks.clone(),
                                                    true,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                }),
                        )
                        .children(risks.iter().map(|marker| {
                            div()
                                .pl_6()
                                .text_xs()
                                .text_color(rgb(AGENT_WAITING))
                                .child(format!("- {}", risk_label(locale, marker)))
                        }))
                        .into_any_element(),
                )
            })
            .collect();
        let open = state.agents_open;
        let mut all =
            vec![div()
                .p_4()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT))
                                .child(selected_label(locale, chosen, count)),
                        )
                        .when(!unconfirmed.is_empty(), |line| {
                            line.child(div().text_xs().text_color(rgb(AGENT_WAITING)).child(
                                format!(
                                    "{}: {}",
                                    tr(locale, "Needs Reconfirmation"),
                                    unconfirmed.join(", ")
                                ),
                            ))
                        }),
                )
                .child(
                    fold_toggle("peer-agents-toggle", locale, open).on_click(cx.listener(
                        move |view, _, _, cx| {
                            view.peer_access_ui.agents_open = !open;
                            cx.notify();
                        },
                    )),
                )
                .into_any_element()];
        let every = state.draft.as_ref().is_some_and(|draft| draft.all_agents);
        all.insert(
            0,
            div()
                .p_4()
                .child(scope_choice(locale, false, every, ready, cx))
                .into_any_element(),
        );
        if open {
            all.extend(rows);
        }
        divided_rows(all).into_any_element()
    }

    fn render_peer_pairing_group(
        &self,
        snapshot: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ready = !self.peer_access_ui.busy;
        let Some(question) = snapshot["question"].as_object() else {
            return div()
                .p_4()
                .child(setting_note(tr(locale, "No pending pairing requests.")))
                .into_any_element();
        };
        let name = question
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let request_id = question
            .get("requestId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let code = question
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let expiry = question
            .get("expiresAt")
            .and_then(Value::as_str)
            .and_then(seconds_until)
            .map(|secs| expiry_label(locale, secs))
            .unwrap_or_else(|| tr(locale, "Unknown"));
        let approve_id = request_id.clone();
        let approve_code = code.clone();
        let refuse_id = request_id;
        let refuse_code = code.clone();
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(setting_text(name, expiry))
            .child(setting_note(tr(locale, "Verification Code")))
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(code),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "peer-pair-approve",
                            tr(locale, "Approve"),
                            true,
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.answer_peer_question(
                                approve_id.clone(),
                                approve_code.clone(),
                                true,
                                cx,
                            );
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "peer-pair-refuse",
                            tr(locale, "Refuse"),
                            false,
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.answer_peer_question(
                                refuse_id.clone(),
                                refuse_code.clone(),
                                false,
                                cx,
                            );
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_peer_sources_group(
        &self,
        snapshot: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui;
        let ready = !state.busy;
        let sources = snapshot["sources"].as_array().cloned().unwrap_or_default();
        if sources.is_empty() {
            return div()
                .p_4()
                .child(setting_note(tr(locale, "No approved computers yet.")))
                .into_any_element();
        }
        let rows: Vec<gpui::AnyElement> = sources
            .into_iter()
            .filter_map(|source| {
                let runtime_id = source["runtimeId"].as_str()?.to_owned();
                let name = source["name"].as_str().unwrap_or(&runtime_id).to_owned();
                let state_kind = source["state"].as_str().unwrap_or("revoked");
                let state_label = match state_kind {
                    "allowed" => "Allowed",
                    "keyChanged" => "Key Changed",
                    _ => "Revoked",
                };
                let project_summary = match source["projectIds"].as_array() {
                    None => tr(locale, "All allowed projects"),
                    Some(items) => tr(locale, "{count} project(s)")
                        .replace("{count}", &items.len().to_string()),
                };
                let agent_summary = match source["profileIds"].as_array() {
                    None => tr(locale, "All allowed agents"),
                    Some(items) => {
                        tr(locale, "{count} agent(s)").replace("{count}", &items.len().to_string())
                    }
                };
                let approved = source["approvedAt"]
                    .as_str()
                    .and_then(local_timestamp)
                    .unwrap_or_else(|| tr(locale, "Never"));
                let seen = source["lastSeenAt"]
                    .as_str()
                    .and_then(local_timestamp)
                    .unwrap_or_else(|| tr(locale, "Never"));
                let detail = format!(
                    "{project_summary} · {agent_summary} · {} · {}",
                    tr(locale, "Approved: {time}").replace("{time}", &approved),
                    tr(locale, "Last seen: {time}").replace("{time}", &seen),
                );
                let pending_here = state.pending_active_work.as_ref().filter(|pending| {
                    matches!(
                        pending,
                        PendingActiveWork::Revoke { runtime_id: id, .. }
                        | PendingActiveWork::Forget { runtime_id: id, .. }
                        if id == &runtime_id
                    )
                });
                let editing_here = state
                    .source_limit_draft
                    .as_ref()
                    .filter(|draft| draft.runtime_id == runtime_id);
                let limit_source = source.clone();
                let limit_id = runtime_id.clone();
                let revoke_id = runtime_id.clone();
                let revoke_name = name.clone();
                let forget_id = runtime_id.clone();
                let forget_name = name.clone();
                let mut container = div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(setting_text(name, detail))
                            .child(native_components::status_tag(
                                tr(locale, state_label),
                                if state_kind == "allowed" {
                                    TOOLBAR
                                } else {
                                    AGENT_WAITING
                                },
                                if state_kind == "allowed" { TEXT } else { PANEL },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                native_components::action_button(
                                    format!("peer-limit-{runtime_id}"),
                                    tr(locale, "Limit Access"),
                                    false,
                                    false,
                                )
                                .disabled(!ready)
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        let all_projects = limit_source["projectIds"].is_null();
                                        let all_profiles = limit_source["profileIds"].is_null();
                                        let project_ids: BTreeSet<String> = limit_source
                                            ["projectIds"]
                                            .as_array()
                                            .into_iter()
                                            .flatten()
                                            .filter_map(Value::as_str)
                                            .map(str::to_owned)
                                            .collect();
                                        let profile_ids: BTreeSet<String> = limit_source
                                            ["profileIds"]
                                            .as_array()
                                            .into_iter()
                                            .flatten()
                                            .filter_map(Value::as_str)
                                            .map(str::to_owned)
                                            .collect();
                                        view.peer_access_ui.source_limit_draft =
                                            Some(SourceLimitDraft {
                                                runtime_id: limit_id.clone(),
                                                all_projects,
                                                project_ids,
                                                all_profiles,
                                                profile_ids,
                                            });
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(state_kind != "revoked", |row| {
                                row.child(
                                    native_components::action_button(
                                        format!("peer-revoke-{runtime_id}"),
                                        tr(locale, "Revoke"),
                                        false,
                                        true,
                                    )
                                    .disabled(!ready)
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.peer_access_ui.pending_active_work =
                                                Some(PendingActiveWork::Revoke {
                                                    runtime_id: revoke_id.clone(),
                                                    name: revoke_name.clone(),
                                                });
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .child(
                                native_components::action_button(
                                    format!("peer-forget-{runtime_id}"),
                                    tr(locale, "Forget"),
                                    false,
                                    true,
                                )
                                .disabled(!ready)
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.peer_access_ui.pending_active_work =
                                            Some(PendingActiveWork::Forget {
                                                runtime_id: forget_id.clone(),
                                                name: forget_name.clone(),
                                            });
                                        cx.notify();
                                    },
                                )),
                            ),
                    );
                if let Some(limit_draft) = editing_here {
                    container = container.child(self.render_peer_source_limit_editor(
                        snapshot,
                        limit_draft,
                        cx,
                    ));
                }
                if let Some(pending) = pending_here {
                    container = container.child(self.render_peer_active_work_prompt(pending, cx));
                }
                Some(container.into_any_element())
            })
            .collect();
        divided_rows(rows).into_any_element()
    }

    fn render_peer_source_limit_editor(
        &self,
        snapshot: &Value,
        draft: &SourceLimitDraft,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ready = !self.peer_access_ui.busy;
        let saved = PeerAccessDraft::from_value(&snapshot["settings"]);
        let listed = |key: &str| snapshot[key].as_array().into_iter().flatten();
        let global_projects: BTreeSet<String> = listed("projects")
            .filter_map(|project| project["id"].as_str())
            .filter(|id| saved.all_projects || saved.project_ids.contains(*id))
            .map(str::to_owned)
            .collect();
        let global_profiles: BTreeSet<String> = listed("profiles")
            .filter_map(|profile| Some((profile["id"].as_str()?, profile_risks(profile))))
            .filter(|(id, risks)| {
                alera_gpui_desktop::peer_access_model::allows_profile(
                    saved.all_agents,
                    risks,
                    saved.profiles.get(*id),
                )
            })
            .map(|(id, _)| id.to_owned())
            .collect();
        let mut children: Vec<gpui::AnyElement> = vec![
            setting_note(tr(
                locale,
                "Restrict this computer to a subset of the projects and agent profiles allowed above. It can never exceed global limits.",
            ))
            .into_any_element(),
            checkbox_row(
                "peer-limit-all-projects",
                draft.all_projects,
                ready,
                tr(locale, "All Allowed Projects"),
                cx.listener(|view, next: &bool, _, cx| {
                    if let Some(limit) = view.peer_access_ui.source_limit_draft.as_mut() {
                        limit.all_projects = *next;
                        cx.notify();
                    }
                }),
            ),
        ];
        if !draft.all_projects {
            for project in snapshot["projects"].as_array().into_iter().flatten() {
                let Some(id) = project["id"].as_str() else {
                    continue;
                };
                if !global_projects.contains(id) {
                    continue;
                }
                let id_owned = id.to_owned();
                let name = project["name"].as_str().unwrap_or(id).to_owned();
                children.push(checkbox_row(
                    format!("peer-limit-proj-{id}"),
                    draft.project_ids.contains(id),
                    ready,
                    name,
                    cx.listener(move |view, next: &bool, _, cx| {
                        if let Some(limit) = view.peer_access_ui.source_limit_draft.as_mut() {
                            if *next {
                                limit.project_ids.insert(id_owned.clone());
                            } else {
                                limit.project_ids.remove(&id_owned);
                            }
                            cx.notify();
                        }
                    }),
                ));
            }
        }
        children.push(checkbox_row(
            "peer-limit-all-profiles",
            draft.all_profiles,
            ready,
            tr(locale, "All Allowed Agents"),
            cx.listener(|view, next: &bool, _, cx| {
                if let Some(limit) = view.peer_access_ui.source_limit_draft.as_mut() {
                    limit.all_profiles = *next;
                    cx.notify();
                }
            }),
        ));
        if !draft.all_profiles {
            for profile in snapshot["profiles"].as_array().into_iter().flatten() {
                let Some(id) = profile["id"].as_str() else {
                    continue;
                };
                if !global_profiles.contains(id) {
                    continue;
                }
                let id_owned = id.to_owned();
                let name = profile["name"].as_str().unwrap_or(id).to_owned();
                children.push(checkbox_row(
                    format!("peer-limit-prof-{id}"),
                    draft.profile_ids.contains(id),
                    ready,
                    name,
                    cx.listener(move |view, next: &bool, _, cx| {
                        if let Some(limit) = view.peer_access_ui.source_limit_draft.as_mut() {
                            if *next {
                                limit.profile_ids.insert(id_owned.clone());
                            } else {
                                limit.profile_ids.remove(&id_owned);
                            }
                            cx.notify();
                        }
                    }),
                ));
            }
        }
        children.push(
            div()
                .flex()
                .gap_2()
                .child(
                    native_components::action_button(
                        "peer-limit-save",
                        tr(locale, "Save"),
                        true,
                        false,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, _, cx| view.save_peer_source_limits(cx))),
                )
                .child(
                    native_components::action_button(
                        "peer-limit-cancel",
                        tr(locale, "Cancel"),
                        false,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.peer_access_ui.source_limit_draft = None;
                        cx.notify();
                    })),
                )
                .into_any_element(),
        );
        div()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(TOOLBAR))
            .flex()
            .flex_col()
            .gap_2()
            .children(children)
            .into_any_element()
    }

    fn render_peer_audit_group(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui;
        let mut rows: Vec<gpui::AnyElement> = vec![div()
            .p_4()
            .flex()
            .justify_end()
            .gap_2()
            .when(state.audit_expanded, |row| {
                row.child(
                    native_components::action_button(
                        "peer-audit-refresh",
                        tr(locale, "Refresh"),
                        false,
                        false,
                    )
                    .disabled(state.audit_loading)
                    .on_click(cx.listener(|view, _, _, cx| view.refresh_peer_audit(cx))),
                )
            })
            .child(
                native_components::action_button(
                    "peer-audit-toggle",
                    tr(
                        locale,
                        if state.audit_expanded {
                            "Hide Activity Log"
                        } else {
                            "Show Activity Log"
                        },
                    ),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let expand = !view.peer_access_ui.audit_expanded;
                    view.peer_access_ui.audit_expanded = expand;
                    view.peer_access_ui.audit_all = false;
                    if expand {
                        view.refresh_peer_audit(cx);
                    }
                    cx.notify();
                })),
            )
            .into_any_element()];
        if state.audit_expanded {
            if state.audit_loading {
                rows.push(
                    div()
                        .p_4()
                        .child(setting_note(tr(locale, "Loading…")))
                        .into_any_element(),
                );
            } else if !state.audit_error.is_empty() {
                rows.push(
                    div()
                        .p_4()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(AGENT_WAITING))
                                .child(state.format_error(locale, &state.audit_error)),
                        )
                        .into_any_element(),
                );
            } else if state.audit_items.is_empty() {
                rows.push(
                    div()
                        .p_4()
                        .child(setting_note(tr(locale, "No activity recorded yet.")))
                        .into_any_element(),
                );
            } else {
                // A long log starts with the newest ones only.
                const FIRST_SHOWN: usize = 10;
                let total = state.audit_items.len();
                let shown = if state.audit_all {
                    total
                } else {
                    total.min(FIRST_SHOWN)
                };
                for item in state.audit_items.iter().take(shown) {
                    let action = item["action"].as_str().unwrap_or_default().to_owned();
                    let at = item["at"]
                        .as_str()
                        .and_then(local_timestamp)
                        .unwrap_or_else(|| tr(locale, "Unknown"));
                    let actor = item["name"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .or_else(|| item["runtimeId"].as_str().filter(|s| !s.is_empty()))
                        .map(str::to_owned)
                        .unwrap_or_else(|| tr(locale, "Unknown"));
                    let mut parts = vec![at, actor];
                    if let Some(work_id) = item["workId"].as_str().filter(|s| !s.is_empty()) {
                        parts.push(tr(locale, "Work ID: {id}").replace("{id}", work_id));
                    }
                    if let Some(reason) = item["reason"].as_str().filter(|s| !s.is_empty()) {
                        parts.push(tr(locale, "Reason: {reason}").replace("{reason}", reason));
                    }
                    let outcome = item["outcome"].as_str().unwrap_or_default();
                    let outcome_label = match outcome {
                        "ok" => tr(locale, "OK"),
                        "refused" => tr(locale, "Refused"),
                        "failed" => tr(locale, "Failed"),
                        other => other.to_owned(),
                    };
                    rows.push(
                        div()
                            .p_4()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(setting_text(action, parts.join(" · ")))
                            .child(native_components::status_tag(
                                outcome_label,
                                if outcome == "ok" {
                                    TOOLBAR
                                } else {
                                    AGENT_WAITING
                                },
                                if outcome == "ok" { TEXT } else { PANEL },
                            ))
                            .into_any_element(),
                    );
                }
                if shown < total {
                    let label = tr(locale, "Show All ({count})");
                    let label = label.replace("{count}", &total.to_string());
                    rows.push(
                        div()
                            .p_4()
                            .flex()
                            .child(
                                native_components::action_button(
                                    "peer-audit-all",
                                    label,
                                    false,
                                    false,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.peer_access_ui.audit_all = true;
                                        cx.notify();
                                    },
                                )),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        divided_rows(rows).into_any_element()
    }
}

/// Whether the first group that the words of a search match is this one.
fn search_points_at(query: &str, locale: UiLocale, section: &str, title: &str) -> bool {
    catalog_section(section).is_some_and(|entry| {
        first_matching_group_index_localized(entry, query, locale)
            .is_some_and(|index| entry.groups[index].title == title)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_search_for_the_group_points_into_it() {
        let points =
            |query| search_points_at(query, UiLocale::English, "mobileDevices", "Link A Device");
        assert!(points("Link A Device"));
        assert!(!points(""));
        assert!(!points("no such setting"));
    }
}
