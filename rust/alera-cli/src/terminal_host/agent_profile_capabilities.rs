/// Advertised once profile removal is impact-gated and requires explicit
/// confirmation. Older hosts delete directly, so callers must never fall back.
pub(crate) const RUNTIME_HOST_AGENT_PROFILE_REMOVAL_CAPABILITY: &str =
    "orchestrationAgentProfileRemovalV1";

/// Advertised once updates and removals use optimistic concurrency tokens.
pub(crate) const RUNTIME_HOST_AGENT_PROFILE_REVISIONS_CAPABILITY: &str =
    "orchestrationAgentProfileRevisionsV1";

/// Advertised once agent-profile launch receipts are durable and scoped to the
/// authenticated caller and workspace.
pub(crate) const RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY: &str =
    "agentProfileLaunchIdempotencyV1";

/// Lists Host-installed Agent CLIs and opens interactive Agents or Profiles.
pub(crate) const RUNTIME_HOST_MOBILE_AGENT_TERMINAL_CAPABILITY: &str =
    "mobileAgentTerminalV1";

/// Local desktop executable overrides consumed by the Host's Agent catalog.
pub(crate) const RUNTIME_HOST_DESKTOP_AGENT_EXECUTABLES_CAPABILITY: &str =
    "desktopAgentExecutablesV1";

/// Read-only recovery of an exact interactive Agent launch receipt.
pub(crate) const RUNTIME_HOST_MOBILE_AGENT_TERMINAL_RECEIPT_CAPABILITY: &str =
    "mobileAgentTerminalReceiptV1";
