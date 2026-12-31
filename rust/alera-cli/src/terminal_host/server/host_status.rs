use serde_json::{json, Value};

use crate::terminal_host::host_capabilities::status_capabilities;
use crate::terminal_host::protocol::PROTOCOL_VERSION;
use crate::terminal_host::runtime_build_info;

use super::ServerActor;

/// Asked once when the Host starts, which fixes the time.
pub(super) fn host_started_at() -> chrono::DateTime<chrono::Utc> {
    static STARTED: std::sync::OnceLock<chrono::DateTime<chrono::Utc>> = std::sync::OnceLock::new();
    *STARTED.get_or_init(chrono::Utc::now)
}

/// Identity of the exact Host process, invalidated on replacement.
pub(super) fn app_quit_instance() -> &'static str {
    static INSTANCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    INSTANCE.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

impl ServerActor {
    /// Payload of `status.get`: versions, advertised capabilities and live
    /// counts.
    pub(super) fn host_status_payload(&self) -> Value {
        json!({
            "runtimeHostVersion": runtime_build_info::version(),
            "runtimeHostCommit": runtime_build_info::build().unwrap_or("unknown"),
            "protocolVersion": PROTOCOL_VERSION,
            "orchestrationProtocolVersion": crate::terminal_host::protocol::ORCHESTRATION_PROTOCOL_VERSION,
            "dispatchPreambleVersion": crate::terminal_host::protocol::DISPATCH_PREAMBLE_VERSION,
            "skillVersion": crate::terminal_host::protocol::ORCHESTRATION_SKILL_VERSION,
            "runtime": "alera",
            "runtimeCapabilities": status_capabilities(),
            // Absent when the host has not initialized file logging, so
            // a client must treat it as optional rather than required.
            "logDirectory": crate::terminal_host::diagnostics::log_directory()
                .map(|path| path.to_string_lossy().to_string()),
            "crashReportingEnabled": false,
            "configurationCloudSyncEnabled": self.account_push.private_cloud_enabled
                && crate::terminal_host::alera_account::cloud_base_url::is_private_cloud_origin(
                    self.account_push.service.base_url(),
                ),
            "selfHostedCloudConfigured": crate::terminal_host::alera_account::cloud_base_url::is_private_cloud_origin(
                self.account_push.service.base_url(),
            ),
            "authenticated": true,
            "persistent": self.config.persistent,
            "appQuitInstance": app_quit_instance(),
            "activeSessions": self.sessions.values().filter(|session| session.running()).count(),
            "activeAgents": self.active_agent_count(),
            "activePushSubscriptions": self.account_push.active_subscriptions,
            "mobileGatewayEnabled": self.mobile_gateway.is_some(),
            "deferredAdmission": self.deferred_admission.snapshot(),
        })
    }
}

#[cfg(test)]
#[path = "host_status_tests.rs"]
mod host_status_tests;
