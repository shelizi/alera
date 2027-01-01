//! State and requests of the External Agents settings page. Every change is
//! followed by a fresh read, so the page shows only what the Host stored.
use super::*;
use alera_gpui_desktop::external_agents_model::{
    audit_records, AuditRecord, ExternalAccess, SharedProject, SlackConnector, AUDIT_PAGE,
    MAX_NAME_CHARS,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "native_settings_external_agents_pending_ui.rs"]
mod pending_ui;
#[path = "native_settings_external_agents_projects_ui.rs"]
mod projects_ui;
#[path = "native_settings_external_agents_ui.rs"]
mod settings_ui;
#[path = "native_external_agents_slack_actions.rs"]
mod slack_actions;
#[path = "native_settings_external_agents_slack_ui.rs"]
mod slack_ui;

const POLL_SECONDS: u64 = 10;

/// A waiting connection the user is looking at, before confirming it.
#[derive(Clone)]
pub(super) struct GrantReview {
    pub(super) grant_id: String,
    /// Empty for a new external Agent.
    pub(super) agent_id: String,
    pub(super) can_write: bool,
}

struct ExternalRead {
    access: std::io::Result<Value>,
    connectors: std::io::Result<Value>,
    projects: std::io::Result<Value>,
}

impl ExternalRead {
    fn read(bridge: &RuntimeCliBridge) -> Self {
        Self {
            access: bridge.external_call("external.access", json!({})),
            connectors: bridge.external_call("connector.list", json!({})),
            projects: bridge.external_call("project.list", json!({})),
        }
    }
}

pub(super) struct ExternalAgentsUi {
    pub(super) access: Option<ExternalAccess>,
    pub(super) load_error: String,
    pub(super) error: String,
    pub(super) busy: bool,
    polling: bool,
    watch: u64,
    /// Raised by each change, so an older read is not put over it.
    change: u64,
    /// Why a project could not be shared, by its ID.
    pub(super) refused: BTreeMap<String, String>,
    pub(super) projects: Vec<(String, String)>,
    pub(super) slack: Option<SlackConnector>,
    pub(super) slack_error: String,
    shown_slack: SlackConnector,
    slack_troubled: bool,
    pub(super) turning_off: bool,
    /// Used while there is no connector to keep the choice in.
    use_subagents: bool,
    pub(super) review: Option<GrantReview>,
    pub(super) name_input: Entity<QuickOpenInput>,
    pub(super) slack_open: bool,
    pub(super) texts_open: bool,
    pub(super) advanced_open: bool,
    pub(super) channel_input: Entity<QuickOpenInput>,
    pub(super) label_input: Entity<QuickOpenInput>,
    pub(super) member_input: Entity<QuickOpenInput>,
    pub(super) notices_draft: Option<BTreeSet<String>>,
    pub(super) projects_draft: Option<BTreeSet<String>>,
    pub(super) slack_problem: String,
    /// Why a secret was not taken, by `userToken` or `webhook`.
    pub(super) secret_problems: BTreeMap<&'static str, String>,
    /// Empty when the last test message was sent.
    pub(super) test_result: Option<String>,
    pub(super) globs_input: Entity<QuickOpenInput>,
    saved_globs: Vec<String>,
    pub(super) audit: Vec<AuditRecord>,
    pub(super) audit_loaded: bool,
    pub(super) audit_has_more: bool,
    pub(super) audit_loading: bool,
    pub(super) audit_error: String,
    pub(super) copied: Option<String>,
}

impl ExternalAgentsUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let input = |hint: &'static str, lines: bool, cx: &mut Context<Workbench>| {
            let field = cx.new(|cx| QuickOpenInput::automation_input(hint, lines, cx));
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        Self {
            access: None,
            load_error: String::new(),
            error: String::new(),
            busy: false,
            polling: false,
            watch: 0,
            change: 0,
            refused: BTreeMap::new(),
            projects: Vec::new(),
            slack: None,
            slack_error: String::new(),
            shown_slack: SlackConnector::default(),
            slack_troubled: false,
            turning_off: false,
            use_subagents: true,
            review: None,
            name_input: input("Name", false, cx),
            slack_open: false,
            texts_open: false,
            advanced_open: false,
            channel_input: input("Channel ID", false, cx),
            label_input: input("Channel Name", false, cx),
            member_input: input("Member ID Of Dot", false, cx),
            notices_draft: None,
            projects_draft: None,
            slack_problem: String::new(),
            secret_problems: BTreeMap::new(),
            test_result: None,
            globs_input: input("*.local", true, cx),
            saved_globs: Vec::new(),
            audit: Vec::new(),
            audit_loaded: false,
            audit_has_more: false,
            audit_loading: false,
            audit_error: String::new(),
            copied: None,
        }
    }

    pub(super) fn use_subagents(&self) -> bool {
        self.slack
            .as_ref()
            .map_or(self.use_subagents, |slack| slack.use_subagents)
    }

    pub(super) fn saved_slack(&self) -> SlackConnector {
        self.slack.clone().unwrap_or_default()
    }

    /// Whether a Slack field differs from what is stored.
    fn slack_dirty(&self, cx: &App) -> bool {
        let saved = self.saved_slack();
        let typed = |input: &Entity<QuickOpenInput>| input.read(cx).query().trim().to_owned();
        typed(&self.channel_input) != saved.channel_id
            || typed(&self.label_input) != saved.channel_label
            || typed(&self.member_input) != saved.dot_member_id
            || self
                .notices_draft
                .as_ref()
                .is_some_and(|n| *n != saved.notices)
            || self
                .projects_draft
                .as_ref()
                .is_some_and(|p| *p != saved.projects)
    }

    fn install(&mut self, read: ExternalRead, cx: &mut Context<Workbench>) {
        match read.access {
            Ok(value) => {
                let access = ExternalAccess::from_value(&value);
                // Keeps what the user is typing unless the stored list changed.
                if access.deny_globs != self.saved_globs {
                    self.saved_globs = access.deny_globs.clone();
                    let text = self.saved_globs.join("\n");
                    self.globs_input.update(cx, |input, cx| {
                        input.set_query(&text, cx);
                    });
                }
                self.access = Some(access);
                self.load_error.clear();
            }
            Err(error) => self.load_error = error.to_string(),
        }
        match read.connectors {
            Ok(value) => {
                self.install_slack(SlackConnector::from_list(&value), cx);
                self.slack_error.clear();
            }
            Err(error) => {
                // A Host without these requests shows no such section.
                let error = error.to_string();
                if error.contains("Unknown terminal host request") {
                    self.slack = None;
                    self.slack_error.clear();
                } else {
                    self.slack_error = error;
                }
            }
        }
        if let Ok(value) = read.projects {
            let list = value.as_array().or_else(|| value["projects"].as_array());
            self.projects = list
                .into_iter()
                .flatten()
                .filter_map(|project| {
                    let id = project["id"].as_str()?.to_owned();
                    let name = project["name"].as_str().unwrap_or(&id).to_owned();
                    Some((id, name))
                })
                .collect();
        }
        let troubled = !self.slack_error.is_empty()
            || self
                .slack
                .as_ref()
                .is_some_and(|s| s.problem.is_some() || s.notify_problem.is_some());
        if troubled && !self.slack_troubled {
            self.slack_open = true;
        }
        self.slack_troubled = troubled;
    }

    /// A field the user has not changed follows what is stored.
    fn install_slack(&mut self, slack: SlackConnector, cx: &mut Context<Workbench>) {
        let before = std::mem::replace(&mut self.shown_slack, slack.clone());
        for (input, before, now) in [
            (&self.channel_input, before.channel_id, &slack.channel_id),
            (
                &self.label_input,
                before.channel_label,
                &slack.channel_label,
            ),
            (
                &self.member_input,
                before.dot_member_id,
                &slack.dot_member_id,
            ),
        ] {
            if before != *now && input.read(cx).query().trim() == before {
                input.update(cx, |input, cx| {
                    input.set_query(now, cx);
                });
            }
        }
        self.slack = Some(slack);
    }
}

impl Workbench {
    fn external_bridge(&self) -> Option<RuntimeCliBridge> {
        self.runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
    }

    /// Reads the page and keeps reading while it is shown, so a connection that
    /// waits for the user appears.
    pub(super) fn open_external_agents(&mut self, cx: &mut Context<Self>) {
        self.external_agents_ui.watch = self.external_agents_ui.watch.wrapping_add(1);
        let watch = self.external_agents_ui.watch;
        self.refresh_external_agents(cx);
        cx.spawn(async move |owner, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(POLL_SECONDS))
                .await;
            let active = owner.update(cx, |view, cx| {
                let active = view.settings_section.as_deref() == Some("externalAgents")
                    && view.external_agents_ui.watch == watch;
                if active && !view.external_agents_ui.busy {
                    view.refresh_external_agents(cx);
                }
                active
            });
            if !active.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    pub(super) fn refresh_external_agents(&mut self, cx: &mut Context<Self>) {
        if self.external_agents_ui.polling {
            return;
        }
        let Some(bridge) = self.external_bridge() else {
            self.external_agents_ui.load_error = "Local Runtime Host unavailable.".into();
            cx.notify();
            return;
        };
        self.external_agents_ui.polling = true;
        let change = self.external_agents_ui.change;
        cx.spawn(async move |owner, cx| {
            let read = cx
                .background_spawn(async move { ExternalRead::read(&bridge) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.external_agents_ui;
                state.polling = false;
                if state.change == change {
                    state.install(read, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Sends one change, then reads again. `done` sees the answer.
    fn external_change(
        &mut self,
        method: &'static str,
        payload: Value,
        done: impl FnOnce(&mut Self, Result<Value, String>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.external_agents_ui.busy {
            return;
        }
        let Some(bridge) = self.external_bridge() else {
            return;
        };
        let state = &mut self.external_agents_ui;
        state.busy = true;
        state.error.clear();
        state.change = state.change.wrapping_add(1);
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let (result, read) = cx
                .background_spawn(async move {
                    let result = bridge.external_call(method, payload);
                    (result, ExternalRead::read(&bridge))
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let result = result.map_err(|error| error.to_string());
                view.external_agents_ui.busy = false;
                if let Err(error) = &result {
                    view.external_agents_ui.error = error.clone();
                }
                view.external_agents_ui.install(read, cx);
                done(view, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn external_send(&mut self, method: &'static str, payload: Value, cx: &mut Context<Self>) {
        self.external_change(method, payload, |_, _, _| {}, cx);
    }

    pub(super) fn set_external_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let Some(access) = self.external_agents_ui.access.as_ref() else {
            return;
        };
        let payload = access.set_payload(enabled, &access.projects, &access.deny_globs);
        self.external_send("external.setAccess", payload, cx);
    }

    pub(super) fn set_external_project(
        &mut self,
        id: &str,
        allow_write: Option<bool>,
        allow_commands: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(access) = self.external_agents_ui.access.as_ref() else {
            return;
        };
        let projects: Vec<SharedProject> = access.with_project(id, allow_write, allow_commands);
        let payload = access.set_payload(access.enabled, &projects, &access.deny_globs);
        self.external_agents_ui.refused.remove(id);
        let id = id.to_owned();
        self.external_change(
            "external.setAccess",
            payload,
            move |view, result, _| {
                if let (Err(error), Some(_)) = (result, allow_write) {
                    view.external_agents_ui.refused.insert(id, error);
                }
            },
            cx,
        );
    }

    pub(super) fn set_external_globs(&mut self, globs: Vec<String>, cx: &mut Context<Self>) {
        let Some(access) = self.external_agents_ui.access.as_ref() else {
            return;
        };
        let payload = access.set_payload(access.enabled, &access.projects, &globs);
        self.external_send("external.setAccess", payload, cx);
    }

    pub(super) fn start_external_review(&mut self, grant_id: &str, cx: &mut Context<Self>) {
        let state = &mut self.external_agents_ui;
        let Some(grant) = state
            .access
            .as_ref()
            .and_then(|a| a.pending.iter().find(|g| g.grant_id == grant_id))
        else {
            return;
        };
        let name: String = grant
            .client_name
            .trim()
            .chars()
            .take(MAX_NAME_CHARS)
            .collect();
        state.review = Some(GrantReview {
            grant_id: grant_id.to_owned(),
            agent_id: String::new(),
            can_write: false,
        });
        state.name_input.update(cx, |input, cx| {
            input.set_query(&name, cx);
        });
        cx.notify();
    }

    pub(super) fn confirm_external_review(&mut self, cx: &mut Context<Self>) {
        let state = &self.external_agents_ui;
        let Some(review) = state.review.clone() else {
            return;
        };
        let mut payload = json!({
            "grantId": review.grant_id,
            "access": if review.can_write { "write" } else { "read" },
        });
        if review.agent_id.is_empty() {
            let name: String = state
                .name_input
                .read(cx)
                .query()
                .trim()
                .chars()
                .take(MAX_NAME_CHARS)
                .collect();
            if name.is_empty() {
                return;
            }
            payload["displayName"] = json!(name.trim());
        } else {
            payload["agentId"] = json!(review.agent_id);
        }
        self.external_agents_ui.review = None;
        self.external_send("external.confirmGrant", payload, cx);
    }

    pub(super) fn revoke_external_grant(&mut self, grant_id: &str, cx: &mut Context<Self>) {
        self.external_send("external.revokeGrant", json!({"grantId": grant_id}), cx);
    }

    pub(super) fn revoke_external_agent(&mut self, agent_id: &str, cx: &mut Context<Self>) {
        self.external_send("external.revokeAgent", json!({"agentId": agent_id}), cx);
    }

    pub(super) fn update_external_agent(
        &mut self,
        agent_id: &str,
        change: Value,
        cx: &mut Context<Self>,
    ) {
        let mut payload = change;
        payload["agentId"] = json!(agent_id);
        self.external_send("external.updateAgent", payload, cx);
    }

    pub(super) fn load_external_audit(&mut self, more: bool, cx: &mut Context<Self>) {
        if self.external_agents_ui.audit_loading {
            return;
        }
        let Some(bridge) = self.external_bridge() else {
            return;
        };
        let mut payload = json!({"limit": AUDIT_PAGE});
        if let Some(last) = self.external_agents_ui.audit.last().filter(|_| more) {
            payload["before"] = json!(last.id);
        }
        self.external_agents_ui.audit_loading = true;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.external_call("external.audit", payload) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.external_agents_ui;
                state.audit_loading = false;
                match result {
                    Ok(value) => {
                        let records = audit_records(&value);
                        state.audit_has_more = records.len() == AUDIT_PAGE;
                        if more {
                            state.audit.extend(records);
                        } else {
                            state.audit = records;
                        }
                        state.audit_loaded = true;
                        state.audit_error.clear();
                    }
                    Err(error) => state.audit_error = error.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
