//! The requests of the External Agents settings page. The Host keeps them for
//! local clients and checks every value again; the shapes here only keep the
//! relay from passing anything else.
use super::{valid_display_name, valid_id};
use crate::runtime_host_client::MultiplexError;
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::time::Duration;

const MAX_LIST: usize = 1024;
const MAX_ERROR_CHARS: usize = 600;

pub(super) fn method_name(method: &str) -> Option<&'static str> {
    const METHODS: [&str; 11] = [
        "external.access",
        "external.audit",
        "external.setAccess",
        "external.confirmGrant",
        "external.revokeGrant",
        "external.revokeAgent",
        "external.updateAgent",
        "connector.list",
        "connector.set",
        "connector.setSecret",
        "connector.test",
    ];
    METHODS.into_iter().find(|name| *name == method)
}

pub(super) fn allowed_fields(method: &str) -> Option<&'static [&'static str]> {
    Some(match method_name(method)? {
        "external.audit" => &["before", "limit"],
        "external.setAccess" => &["expectedRevision", "enabled", "projects", "denyGlobs"],
        "external.confirmGrant" => &["grantId", "access", "agentId", "displayName"],
        "external.revokeGrant" => &["grantId"],
        "external.revokeAgent" => &["agentId"],
        "external.updateAgent" => &["agentId", "access", "maxConcurrent", "allowCommands"],
        "connector.set" => &[
            "connectorId",
            "kind",
            "name",
            "enabled",
            "projects",
            "config",
        ],
        "connector.setSecret" => &["connectorId", "secret", "value"],
        "connector.test" => &["connectorId"],
        _ => &[],
    })
}

fn optional(value: &Value, check: impl Fn(&Value) -> bool) -> bool {
    value.is_null() || check(value)
}

fn access(value: &Value) -> bool {
    matches!(value.as_str(), Some("read" | "write"))
}

fn shared_project(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| fields.len() <= 3)
        && valid_id(&value["projectId"], 128)
        && value["allowWrite"].is_boolean()
        && optional(&value["allowCommands"], Value::is_boolean)
}

fn list(value: &Value, item: impl Fn(&Value) -> bool) -> bool {
    value
        .as_array()
        .is_some_and(|items| items.len() <= MAX_LIST && items.iter().all(item))
}

pub(super) fn validate(method: &str, payload: &Value) -> Result<()> {
    let ok = match method {
        "external.audit" => {
            optional(&payload["before"], Value::is_u64)
                && optional(&payload["limit"], |v| {
                    v.as_u64().is_some_and(|n| (1..=100).contains(&n))
                })
        }
        "external.setAccess" => {
            payload["expectedRevision"].is_u64()
                && payload["enabled"].is_boolean()
                && list(&payload["projects"], shared_project)
                && list(&payload["denyGlobs"], Value::is_string)
        }
        "external.confirmGrant" => {
            valid_display_name(&payload["grantId"], 256)
                && access(&payload["access"])
                && optional(&payload["agentId"], |v| valid_display_name(v, 256))
                && optional(&payload["displayName"], |v| valid_display_name(v, 160))
        }
        "external.revokeGrant" => valid_display_name(&payload["grantId"], 256),
        "external.revokeAgent" => valid_display_name(&payload["agentId"], 256),
        "external.updateAgent" => {
            valid_display_name(&payload["agentId"], 256)
                && optional(&payload["access"], access)
                && optional(&payload["maxConcurrent"], |v| {
                    v.as_u64().is_some_and(|n| (1..=4).contains(&n))
                })
                && optional(&payload["allowCommands"], Value::is_boolean)
        }
        "connector.set" => {
            optional(&payload["connectorId"], |v| valid_display_name(v, 256))
                && payload["kind"] == "slack"
                && payload["name"].is_string()
                && payload["enabled"].is_boolean()
                && list(&payload["projects"], |v| valid_id(v, 128))
                && payload["config"].is_object()
        }
        "connector.setSecret" => {
            valid_display_name(&payload["connectorId"], 256)
                && matches!(payload["secret"].as_str(), Some("userToken" | "webhook"))
                && payload["value"]
                    .as_str()
                    .is_some_and(|v| v.len() <= 4096 && !v.chars().any(char::is_control))
        }
        "connector.test" => valid_display_name(&payload["connectorId"], 256),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        // Never quotes the payload, which may hold a secret.
        Err(anyhow!("Invalid external access payload"))
    }
}

/// Checking the shared repositories and reaching Slack take a while.
pub(super) fn request_timeout(method: &str) -> Option<Duration> {
    method_name(method).map(|_| Duration::from_secs(60))
}

/// The page shows why the Host refused. A secret is taken out of the words, in
/// case the Host ever quotes what it was given.
pub(super) fn refusal(
    method: &str,
    secret: Option<&str>,
    error: &MultiplexError,
) -> Option<String> {
    method_name(method)?;
    let MultiplexError::HostRejected { message, .. } = error else {
        return None;
    };
    let message = match secret {
        Some(secret) if !secret.is_empty() => message.replace(secret, "…"),
        _ => message.clone(),
    };
    Some(message.chars().take(MAX_ERROR_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_settings_requests_are_relayed() {
        assert_eq!(method_name("external.access"), Some("external.access"));
        assert_eq!(method_name("external.stopCommand"), None);
        assert_eq!(method_name(""), None);
        assert_eq!(allowed_fields("connector.list"), Some(&[][..]));
        assert!(allowed_fields("account.signOut").is_none());
    }

    #[test]
    fn shapes_are_checked() {
        assert!(validate(
            "external.setAccess",
            &json!({"expectedRevision": 1, "enabled": true, "denyGlobs": [],
                "projects": [{"projectId": "p1", "allowWrite": true, "allowCommands": false}]}),
        )
        .is_ok());
        assert!(validate(
            "external.updateAgent",
            &json!({"agentId": "a1", "maxConcurrent": 5}),
        )
        .is_err());
        assert!(validate(
            "connector.setSecret",
            &json!({"connectorId": "c1", "secret": "other", "value": "x"}),
        )
        .is_err());
    }

    #[test]
    fn a_refusal_never_repeats_a_secret() {
        let error = MultiplexError::HostRejected {
            message: "bad value fake-secret".into(),
            code: None,
            elapsed_ms: 0,
        };
        assert_eq!(
            refusal("connector.setSecret", Some("fake-secret"), &error).as_deref(),
            Some("bad value …")
        );
        assert_eq!(refusal("peerAccess.status", None, &error), None);
    }
}
