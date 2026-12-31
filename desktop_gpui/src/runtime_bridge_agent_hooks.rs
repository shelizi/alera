//! The Agent hook switches of the Host.
use super::*;

impl RuntimeCliBridge {
    /// Read-only Host Hook flags, through a secret-free CLI projection.
    /// An older CLI/Host or malformed reply fails closed; no inference from
    /// a running Agent process may silently enable native notifications.
    pub fn agent_hook_settings_versioned_snapshot(&self) -> io::Result<AgentHookSettingsSnapshot> {
        let response = self.rpc_json_with_fallback(
            "runtimeSettings.agentHooksGet",
            serde_json::json!({}),
            || self.desktop_settings_command(&[OsString::from("agent-hooks-get")]),
        )?;
        validate_desktop_settings_response(Some("agent-hooks-get"), &response)?;
        parse_versioned_agent_hook_settings(&response)
    }

    /// Writes exactly one Agent Hook via Host's atomic expectedRevision CAS.
    /// Caller must supply an observed, unmodified Host snapshot. CLI also
    /// compares the old Provider value before sending its two-field update.
    pub fn agent_hook_settings_compare_and_set(
        &self,
        observed: &AgentHookSettingsSnapshot,
        agent: &str,
        enabled: bool,
    ) -> io::Result<AgentHookSettingsSnapshot> {
        if agent.is_empty()
            || agent.len() > 64
            || !agent.bytes().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
            })
            || observed.revision < 0
            || observed.revision == i64::MAX
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid Agent Hook CAS target",
            ));
        }
        let response = self.desktop_settings_command(&[
            OsString::from("agent-hooks-cas"),
            OsString::from("--agent-id"),
            OsString::from(agent),
            OsString::from("--expected-revision"),
            OsString::from(observed.revision.to_string()),
            OsString::from("--expected-enabled"),
            OsString::from(
                observed
                    .switches
                    .get(agent)
                    .copied()
                    .unwrap_or(false)
                    .to_string(),
            ),
            OsString::from("--enabled"),
            OsString::from(enabled.to_string()),
        ])?;
        validate_agent_hook_cas_readback(observed, agent, enabled, &response)
    }
}

/// Settings CLI shares a transport but different verbs have intentionally
/// different secret-free result contracts. Never interpret a pin-list array
/// or pin-set projection as a full DesktopSettings snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentHookSettingsSnapshot {
    pub revision: i64,
    pub switches: HashMap<String, bool>,
}

pub(super) fn parse_versioned_agent_hook_settings(
    response: &Value,
) -> io::Result<AgentHookSettingsSnapshot> {
    let fields = response.as_object().ok_or_else(|| {
        io::Error::new(
            ErrorKind::InvalidData,
            "Host Agent Hooks reply is not an object",
        )
    })?;
    if fields.len() != 3
        || response.get("kind").and_then(Value::as_str) != Some("agentHookSettings")
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Unexpected Host Hook response",
        ));
    }
    let revision = response
        .get("revision")
        .and_then(Value::as_i64)
        .filter(|revision| *revision >= 0 && *revision < i64::MAX)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Host Hook revision missing"))?;
    let hooks = response
        .get("agentStatusHooks")
        .and_then(Value::as_object)
        .filter(|map| map.len() <= 64)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid Host Hook switches"))?;
    let mut parsed = HashMap::with_capacity(hooks.len());
    for (agent, enabled) in hooks {
        if agent.is_empty()
            || agent.len() > 64
            || !agent.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'-' | b'_')
            })
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Invalid Host Agent identity",
            ));
        }
        let enabled = enabled
            .as_bool()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid Host Hook boolean"))?;
        parsed.insert(agent.clone(), enabled);
    }
    Ok(AgentHookSettingsSnapshot {
        revision,
        switches: parsed,
    })
}

pub(super) fn parse_agent_hook_settings_snapshot(
    response: &Value,
) -> io::Result<HashMap<String, bool>> {
    Ok(parse_versioned_agent_hook_settings(response)?.switches)
}

fn validate_agent_hook_cas_readback(
    before: &AgentHookSettingsSnapshot,
    agent: &str,
    enabled: bool,
    response: &Value,
) -> io::Result<AgentHookSettingsSnapshot> {
    let after = parse_versioned_agent_hook_settings(response)?;
    let mut expected = before.switches.clone();
    if !expected.contains_key(agent) && expected.len() >= 64 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Too many Agent Hooks",
        ));
    }
    let is_noop = before.switches.get(agent).copied().unwrap_or(false) == enabled;
    if !is_noop {
        expected.insert(agent.to_owned(), enabled);
    }
    let next_revision = if is_noop {
        before.revision
    } else {
        before
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "Host Hook revision overflow"))?
    };
    if after.revision != next_revision || after.switches != expected {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host Agent Hook CAS readback mismatch",
        ));
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_hook_settings_snapshot_is_strict_boolean_read_only_and_fail_closed() {
        let safe = serde_json::json!({
            "kind":"agentHookSettings",
            "revision": 7,
            "agentStatusHooks":{"codex":true,"claude":false,"grok":true}
        });
        let parsed = parse_agent_hook_settings_snapshot(&safe).unwrap();
        assert_eq!(parsed.get("codex"), Some(&true));
        assert_eq!(parsed.get("claude"), Some(&false));
        let versioned = parse_versioned_agent_hook_settings(&safe).unwrap();
        assert_eq!(versioned.revision, 7);
        assert_eq!(versioned.switches.get("codex"), Some(&true));
        assert!(!parsed.contains_key("unknown"));
        assert!(
            parse_agent_hook_settings_snapshot(&serde_json::json!({
                "kind":"agentHookSettings","revision":0,"agentStatusHooks":{}
            }))
            .unwrap()
            .is_empty(),
            "default Host Hook settings are all disabled"
        );
        assert!(validate_desktop_settings_response(Some("agent-hooks-get"), &safe).is_ok());
        for unsafe_reply in [
            serde_json::json!({"kind":"agentHookSettings","agentStatusHooks":{"codex":"true"}}),
            serde_json::json!({"kind":"agentHookSettings","agentStatusHooks":{"codex":true},"apiKey":"SECRET"}),
            serde_json::json!({"kind":"desktopSettings","agentStatusHooks":{"codex":true}}),
            serde_json::json!({"kind":"agentHookSettings","agentStatusHooks":{"BAD\nKEY":true}}),
        ] {
            assert!(
                parse_agent_hook_settings_snapshot(&unsafe_reply).is_err(),
                "unexpected Host response must not turn on Native Hook notifications"
            );
        }
    }

    #[test]
    fn agent_hook_cas_readback_cannot_confirm_stale_or_other_provider_changes() {
        let before = AgentHookSettingsSnapshot {
            revision: 17,
            switches: HashMap::from([("codex".into(), false), ("claude".into(), true)]),
        };
        let confirmed = serde_json::json!({
            "kind":"agentHookSettings","revision":18,
            "agentStatusHooks":{"codex":true,"claude":true}
        });
        assert!(validate_agent_hook_cas_readback(&before, "codex", true, &confirmed).is_ok());
        for bad in [
            serde_json::json!({"kind":"agentHookSettings","revision":17,"agentStatusHooks":{"codex":true,"claude":true}}),
            serde_json::json!({"kind":"agentHookSettings","revision":19,"agentStatusHooks":{"codex":true,"claude":true}}),
            serde_json::json!({"kind":"agentHookSettings","revision":18,"agentStatusHooks":{"codex":false,"claude":true}}),
            serde_json::json!({"kind":"agentHookSettings","revision":18,"agentStatusHooks":{"codex":true,"claude":false}}),
            serde_json::json!({"kind":"agentHookSettings","revision":18,"agentStatusHooks":{"codex":true,"claude":true},"secret":"NOPE"}),
        ] {
            assert!(validate_agent_hook_cas_readback(&before, "codex", true, &bad).is_err());
        }
    }
}
