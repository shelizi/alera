//! What the External Agents settings page reads from the Host and sends back.
//! Same fields and rules as the Classic page.
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

pub const AUDIT_PAGE: usize = 20;
pub const MAX_NAME_CHARS: usize = 40;
pub const SLACK_NOTICE_KINDS: [&str; 4] = ["claimed", "question", "reported", "accepted"];
pub const PASSWORD_WARNING: &str = "Passwords written in the code will be seen too.";
pub const COMMAND_WARNING: &str = "A command runs as you: it can read, change and delete anything you can, also outside the project, and use the network. Alera cannot confine it.";

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedProject {
    pub project_id: String,
    pub allow_write: bool,
    pub allow_commands: bool,
    pub blocked_reason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalAgent {
    pub agent_id: String,
    pub display_name: String,
    pub can_write: bool,
    pub allow_commands: bool,
    pub max_concurrent: u64,
    pub last_seen_at: Option<String>,
    pub revoked: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingGrant {
    pub grant_id: String,
    pub client_name: String,
    pub wants_write: bool,
    pub first_seen_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalAccess {
    pub enabled: bool,
    pub revision: u64,
    pub relay_state: String,
    pub projects: Vec<SharedProject>,
    pub deny_globs: Vec<String>,
    pub agents: Vec<ExternalAgent>,
    pub pending: Vec<PendingGrant>,
}

impl ExternalAccess {
    pub fn from_value(value: &Value) -> Self {
        let time = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        Self {
            enabled: value["enabled"] == true,
            revision: value["revision"].as_u64().unwrap_or(0),
            relay_state: text(&value["relayState"]),
            projects: items(&value["projects"])
                .iter()
                .filter(|item| !text(&item["projectId"]).is_empty())
                .map(|item| SharedProject {
                    project_id: text(&item["projectId"]),
                    allow_write: item["allowWrite"] == true,
                    allow_commands: item["allowCommands"] == true,
                    blocked_reason: item["blockedReason"].as_str().map(str::to_owned),
                })
                .collect(),
            deny_globs: items(&value["denyGlobs"])
                .iter()
                .filter_map(|glob| glob.as_str().map(str::to_owned))
                .collect(),
            agents: items(&value["agents"])
                .iter()
                .filter(|item| !text(&item["agentId"]).is_empty())
                .map(|item| ExternalAgent {
                    agent_id: text(&item["agentId"]),
                    display_name: text(&item["displayName"]),
                    can_write: item["access"] == "write",
                    allow_commands: item["allowCommands"] == true,
                    max_concurrent: item["maxConcurrent"].as_u64().unwrap_or(1).clamp(1, 4),
                    last_seen_at: time(&item["lastSeenAt"]),
                    revoked: item["revoked"] == true,
                    connected: item["grant"]["grantId"].is_string(),
                })
                .collect(),
            pending: items(&value["pendingGrants"])
                .iter()
                .filter(|item| !text(&item["grantId"]).is_empty())
                .map(|item| PendingGrant {
                    grant_id: text(&item["grantId"]),
                    client_name: text(&item["clientName"]),
                    wants_write: item["access"] == "write",
                    first_seen_at: time(&item["firstSeenAt"]),
                })
                .collect(),
        }
    }

    pub fn project(&self, id: &str) -> Option<&SharedProject> {
        self.projects
            .iter()
            .find(|project| project.project_id == id)
    }

    /// The whole access, with one change. The Host refuses an old revision.
    pub fn set_payload(
        &self,
        enabled: bool,
        projects: &[SharedProject],
        deny_globs: &[String],
    ) -> Value {
        json!({
            "expectedRevision": self.revision,
            "enabled": enabled,
            "projects": projects.iter().map(|project| json!({
                "projectId": project.project_id,
                "allowWrite": project.allow_write,
                "allowCommands": project.allow_write && project.allow_commands,
            })).collect::<Vec<_>>(),
            "denyGlobs": deny_globs,
        })
    }

    /// Shares a project read-only or with writing, or takes it back with None.
    pub fn with_project(
        &self,
        id: &str,
        allow_write: Option<bool>,
        allow_commands: bool,
    ) -> Vec<SharedProject> {
        let mut next: Vec<SharedProject> = self
            .projects
            .iter()
            .filter(|project| project.project_id != id)
            .cloned()
            .collect();
        if let Some(allow_write) = allow_write {
            next.push(SharedProject {
                project_id: id.to_owned(),
                allow_write,
                allow_commands: allow_write && allow_commands,
                blocked_reason: None,
            });
        }
        next
    }
}

/// One call of an external Agent. It never holds contents or arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRecord {
    pub id: u64,
    pub at: Option<String>,
    pub agent_id: String,
    pub tool: String,
    pub path: Option<String>,
    pub code: String,
}

pub fn audit_records(value: &Value) -> Vec<AuditRecord> {
    items(&value["items"])
        .iter()
        .filter_map(|item| {
            Some(AuditRecord {
                id: item["id"].as_u64()?,
                at: item["at"].as_str().map(str::to_owned),
                agent_id: text(&item["agentId"]),
                tool: text(&item["tool"]),
                path: item["path"].as_str().map(str::to_owned),
                code: text(&item["code"]),
            })
        })
        .collect()
}

/// The Slack connector. The token and the webhook are only ever written, so
/// there is nothing here that could hold them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlackConnector {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub projects: BTreeSet<String>,
    pub channel_id: String,
    pub channel_label: String,
    pub dot_member_id: String,
    pub use_subagents: bool,
    pub notices: BTreeSet<String>,
    pub has_user_token: bool,
    pub has_webhook: bool,
    /// The code for why Alera turned it off.
    pub problem: Option<String>,
    /// The code for why only the notices stopped.
    pub notify_problem: Option<String>,
}

impl Default for SlackConnector {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "Slack".into(),
            enabled: false,
            projects: BTreeSet::new(),
            channel_id: String::new(),
            channel_label: String::new(),
            dot_member_id: String::new(),
            use_subagents: true,
            notices: SLACK_NOTICE_KINDS.iter().map(|s| (*s).to_owned()).collect(),
            has_user_token: false,
            has_webhook: false,
            problem: None,
            notify_problem: None,
        }
    }
}

impl SlackConnector {
    pub fn from_value(item: &Value) -> Self {
        let config = &item["config"];
        let id = text(&item["id"]);
        Self {
            id: if id.is_empty() {
                text(&item["connectorId"])
            } else {
                id
            },
            name: text(&item["name"]),
            enabled: item["enabled"] == true,
            projects: items(&item["projects"])
                .iter()
                .filter_map(|project| project.as_str().map(str::to_owned))
                .collect(),
            channel_id: text(&config["channelId"]),
            channel_label: text(&config["channelLabel"]),
            dot_member_id: text(&config["dotMemberId"]),
            use_subagents: config["useSubagents"] != false,
            notices: SLACK_NOTICE_KINDS
                .iter()
                .filter(|kind| config["notify"][**kind] == true)
                .map(|kind| (*kind).to_owned())
                .collect(),
            has_user_token: item["hasUserToken"] == true,
            has_webhook: item["hasWebhook"] == true,
            problem: item["problem"].as_str().map(str::to_owned),
            notify_problem: item["notifyProblem"].as_str().map(str::to_owned),
        }
    }

    /// The first Slack connector of a list, or one that is not saved yet.
    pub fn from_list(value: &Value) -> Self {
        let list = [value, &value["connectors"], &value["items"]]
            .into_iter()
            .find_map(Value::as_array);
        list.and_then(|list| list.iter().find(|item| item["kind"] == "slack"))
            .map_or_else(Self::default, Self::from_value)
    }

    pub fn saved(&self) -> bool {
        !self.id.is_empty()
    }

    pub fn set_payload(&self) -> Value {
        let notify: Map<String, Value> = SLACK_NOTICE_KINDS
            .iter()
            .map(|kind| {
                (
                    (*kind).to_owned(),
                    Value::Bool(self.notices.contains(*kind)),
                )
            })
            .collect();
        let mut payload = json!({
            "kind": "slack",
            "name": if self.name.is_empty() { "Slack" } else { &self.name },
            "enabled": self.enabled,
            "projects": self.projects,
            "config": {
                "channelId": self.channel_id,
                "channelLabel": self.channel_label,
                "dotMemberId": self.dot_member_id,
                "useSubagents": self.use_subagents,
                "notify": notify,
            },
        });
        if self.saved() {
            payload["connectorId"] = json!(self.id);
        }
        payload
    }
}

fn slack_id(value: &str, first: &[char]) -> bool {
    (3..=32).contains(&value.len())
        && value.starts_with(first)
        && value
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub fn valid_channel_id(value: &str) -> bool {
    slack_id(value, &['C', 'G'])
}

pub fn valid_member_id(value: &str) -> bool {
    slack_id(value, &['U', 'W'])
}

/// The sentence for a code of Slack, with `{code}` still in it.
pub fn slack_problem_source(code: &str) -> &'static str {
    match code {
        "invalid_auth" | "not_authed" | "token_revoked" | "token_expired" | "account_inactive"
        | "missing_scope" | "not_allowed_token_type" | "no_permission" | "access_denied"
        | "org_login_required" | "two_factor_setup_required" | "team_access_not_granted"
        | "ekm_access_denied" => "Slack refused the token. Install the app again and paste the new token, or ask the workspace admin. ({code})",
        "channel_not_found"
        | "not_in_channel"
        | "is_archived"
        | "posting_to_channel_denied"
        | "restricted_action"
        | "restricted_action_read_only_channel"
        | "restricted_action_thread_only_channel" => {
            "Slack cannot post to this channel. Check the channel. ({code})"
        }
        "message_limit_exceeded" => "The message limit of the workspace is used up. ({code})",
        "invalid_token" | "no_service" | "no_active_hooks" | "channel_is_archived"
        | "action_prohibited" | "no_team" | "team_disabled" => {
            "Slack refused the webhook address. Check it or make a new one. ({code})"
        }
        "unreachable" => "Slack could not be reached. ({code})",
        "uncertain" => "It is not known whether the message arrived. ({code})",
        _ => "Slack refused the message. ({code})",
    }
}

/// A tool of an external Agent, as the audit names it.
pub fn tool_name(tool: &str) -> &str {
    match tool {
        "work_list" => "List Work",
        "work_claim" => "Claim Work",
        "work_progress" => "Report Progress",
        "work_ask" => "Ask A Question",
        "work_report" => "Report Result",
        "list_files" => "List Files",
        "read_file" => "Read File",
        "search_text" => "Search Text",
        "apply_patch" => "Change Files",
        "diff" => "View Changes",
        "commit" => "Commit",
        other => other,
    }
}

/// The Host says why in English. The known reasons are given as a sentence to
/// translate and the values to put into it.
pub fn reason_parts(failure: &str) -> (String, Option<(&'static str, String)>) {
    let reason = ["Bad state: ", "FormatException: "]
        .iter()
        .find_map(|prefix| failure.strip_prefix(prefix))
        .unwrap_or(failure);
    const SECRETS: &str = ": version control holds keys or credentials: ";
    if let Some((_, files)) = reason.split_once(SECRETS) {
        return (
            "Version control holds keys or credentials: {files}".into(),
            Some(("{files}", files.to_owned())),
        );
    }
    if reason.ends_with(": not a readable git repository.") {
        return ("This folder is not a readable git repository.".into(), None);
    }
    (reason.to_owned(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_need_writing() {
        let access = ExternalAccess {
            revision: 3,
            ..Default::default()
        };
        let next = access.with_project("p1", Some(false), true);
        assert!(!next[0].allow_commands);
        let payload = access.set_payload(true, &access.with_project("p1", Some(true), true), &[]);
        assert_eq!(payload["expectedRevision"], 3);
        assert_eq!(payload["projects"][0]["allowCommands"], true);
        assert!(access.with_project("p1", None, true).is_empty());
    }

    #[test]
    fn the_slack_connector_keeps_no_secret() {
        let connector = SlackConnector::from_list(&json!({"connectors": [{
            "id": "c1", "kind": "slack", "hasUserToken": true, "userToken": "fake",
            "config": {"notify": {"claimed": true}},
        }]}));
        assert!(connector.has_user_token);
        let payload = connector.set_payload();
        assert_eq!(payload["connectorId"], "c1");
        assert_eq!(payload["config"]["notify"]["question"], false);
        assert!(!payload.to_string().contains("fake"));
    }

    #[test]
    fn ids_and_reasons() {
        assert!(valid_channel_id("C0AB12"));
        assert!(!valid_channel_id("general"));
        assert!(valid_member_id("U0AB12"));
        let (source, value) =
            reason_parts("Bad state: x: version control holds keys or credentials: a.pem");
        assert_eq!(source, "Version control holds keys or credentials: {files}");
        assert_eq!(value.unwrap().1, "a.pem");
    }
}
