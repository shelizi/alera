//! Local Remote MCP admission independent of the relay and cloud database.
//! A caller must use the catalog's trusted access classification, never a
//! client-provided access value. No call dispatch is enabled by this module.

use std::{collections::HashMap, sync::Mutex};

use super::relay_runtime_auth::CallGrantClaims;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum McpAccess {
    #[default]
    Off,
    Read,
    Full,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ToolAccess {
    Read,
    Execute,
}

impl McpAccess {
    fn allows(self, tool: ToolAccess) -> bool {
        matches!(
            (self, tool),
            (Self::Read, ToolAccess::Read) | (Self::Full, _)
        )
    }
}

pub(super) struct CallIdentity<'a> {
    pub(super) call_id: &'a str,
    pub(super) account_id: &'a str,
    pub(super) runtime_id: &'a str,
    pub(super) tool: &'a str,
    pub(super) catalog_access: ToolAccess,
    pub(super) runtime_access: McpAccess,
}

const MAX_CONSUMED_CALLS: usize = 4096;

// The guard lives for the runtime process, not for a particular relay socket.
// It is intentionally bounded. If full, refuse admission rather than evicting
// an unexpired call ID that could then be replayed.
static CONSUMED_CALLS: std::sync::LazyLock<ReplayGuard> =
    std::sync::LazyLock::new(|| ReplayGuard::new(MAX_CONSUMED_CALLS));

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(super) enum AdmissionError {
    #[error("The MCP call grant does not match this call.")]
    IdentityMismatch,
    #[error("The MCP call grant is expired.")]
    Expired,
    #[error("MCP Control is disabled or the tool needs execute access.")]
    AccessDenied,
    #[error("The MCP call grant was already used.")]
    Replayed,
    #[error("The MCP replay guard is unavailable or full.")]
    Capacity,
}

struct ReplayGuard {
    max_entries: usize,
    seen: Mutex<HashMap<String, i64>>,
}

impl ReplayGuard {
    fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            seen: Mutex::new(HashMap::new()),
        }
    }

    fn admit(
        &self,
        claims: &CallGrantClaims,
        call: &CallIdentity<'_>,
        now: i64,
    ) -> Result<(), AdmissionError> {
        if claims.jti != call.call_id
            || claims.account_id != call.account_id
            || claims.runtime_id != call.runtime_id
            || claims.tool != call.tool
        {
            return Err(AdmissionError::IdentityMismatch);
        }
        if claims.exp <= now {
            return Err(AdmissionError::Expired);
        }
        if claims.access != call.catalog_access || !call.runtime_access.allows(call.catalog_access)
        {
            return Err(AdmissionError::AccessDenied);
        }
        let mut seen = self.seen.lock().map_err(|_| AdmissionError::Capacity)?;
        seen.retain(|_, expiry| *expiry > now);
        if seen.contains_key(&claims.jti) {
            return Err(AdmissionError::Replayed);
        }
        if seen.len() >= self.max_entries {
            return Err(AdmissionError::Capacity);
        }
        seen.insert(claims.jti.clone(), claims.exp);
        Ok(())
    }
}

/// Invoke only after signature verification, immediately before dispatch.
/// Re-check local settings when an actual call executor is connected.
pub(super) fn admit_verified_call(
    claims: &CallGrantClaims,
    call: &CallIdentity<'_>,
) -> Result<(), AdmissionError> {
    CONSUMED_CALLS.admit(claims, call, chrono::Utc::now().timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claims(id: &str, access: ToolAccess, exp: i64) -> CallGrantClaims {
        serde_json::from_value(json!({
            "iss": "https://cloud.example", "sub": "account", "aud": "alera-runtime-mcp",
            "iat": 100, "nbf": 95, "exp": exp, "jti": id, "accountId": "account",
            "runtimeId": "runtime", "grantId": "grant", "clientId": "client",
            "clientName": "Example", "tool": "workspace_list", "access": access, "canWrite": false
        }))
        .unwrap()
    }

    fn identity(
        id: &str,
        catalog_access: ToolAccess,
        runtime_access: McpAccess,
    ) -> CallIdentity<'_> {
        CallIdentity {
            call_id: id,
            account_id: "account",
            runtime_id: "runtime",
            tool: "workspace_list",
            catalog_access,
            runtime_access,
        }
    }

    #[test]
    fn local_access_matrix_and_signed_catalog_level_must_match() {
        assert_eq!(McpAccess::default(), McpAccess::Off);
        for runtime in [McpAccess::Off, McpAccess::Read, McpAccess::Full] {
            for signed in [ToolAccess::Read, ToolAccess::Execute] {
                for catalog in [ToolAccess::Read, ToolAccess::Execute] {
                    let guard = ReplayGuard::new(8);
                    let result = guard.admit(
                        &claims("call", signed, 220),
                        &identity("call", catalog, runtime),
                        101,
                    );
                    assert_eq!(
                        result.is_ok(),
                        signed == catalog
                            && (runtime == McpAccess::Full
                                || runtime == McpAccess::Read && catalog == ToolAccess::Read)
                    );
                }
            }
        }
    }

    #[test]
    fn identity_is_exact_and_denials_do_not_consume_a_valid_call() {
        let guard = ReplayGuard::new(4);
        let grant = claims("call", ToolAccess::Read, 220);
        for bad in [
            CallIdentity {
                call_id: "different",
                ..identity("call", ToolAccess::Read, McpAccess::Read)
            },
            CallIdentity {
                account_id: "other",
                ..identity("call", ToolAccess::Read, McpAccess::Read)
            },
            CallIdentity {
                runtime_id: "other",
                ..identity("call", ToolAccess::Read, McpAccess::Read)
            },
            CallIdentity {
                tool: "terminal_write",
                ..identity("call", ToolAccess::Read, McpAccess::Read)
            },
        ] {
            assert_eq!(
                guard.admit(&grant, &bad, 101),
                Err(AdmissionError::IdentityMismatch)
            );
        }
        let valid = identity("call", ToolAccess::Read, McpAccess::Read);
        assert_eq!(
            guard.admit(&grant, &valid, 220),
            Err(AdmissionError::Expired)
        );
        assert!(guard.admit(&grant, &valid, 101).is_ok());
        assert_eq!(
            guard.admit(&grant, &valid, 102),
            Err(AdmissionError::Replayed)
        );
    }

    #[test]
    fn bounded_replay_guard_never_evicts_unexpired_grants() {
        let guard = ReplayGuard::new(2);
        let admit = |id, exp, now| {
            guard.admit(
                &claims(id, ToolAccess::Read, exp),
                &identity(id, ToolAccess::Read, McpAccess::Full),
                now,
            )
        };
        assert!(admit("one", 200, 101).is_ok());
        assert!(admit("two", 220, 101).is_ok());
        assert_eq!(admit("three", 230, 101), Err(AdmissionError::Capacity));
        assert_eq!(admit("one", 200, 101), Err(AdmissionError::Replayed));
        assert!(admit("three", 230, 200).is_ok());
        assert_eq!(admit("two", 220, 200), Err(AdmissionError::Replayed));
    }

    #[test]
    fn concurrent_replay_admits_exactly_one_caller() {
        let guard = ReplayGuard::new(8);
        let winners = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..16)
                .map(|_| {
                    scope.spawn(|| {
                        guard
                            .admit(
                                &claims("same", ToolAccess::Read, 220),
                                &identity("same", ToolAccess::Read, McpAccess::Full),
                                101,
                            )
                            .is_ok()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|won| *won)
                .count()
        });
        assert_eq!(winners, 1);
    }
}
