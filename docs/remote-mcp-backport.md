# Remote MCP backport: call authorization foundation

The portable branch currently keeps Internet relay and hosted cloud services
disabled. This first backport does not change that default or expose an MCP
endpoint. It introduces database-independent authorization primitives from
upstream #924.

## Implemented contracts

- Cloud signs a separate Ed25519 `mcp-call+jwt` token, audience
  `alera-runtime-mcp`, valid for 120 seconds. Claims bind the account,
  runtime, grant, client, tool, access classification and call ID.
- Runtime verifies type, algorithm, issuer, audience, signature, subject,
  lifetime and bounded claim fields using the existing relay JWKS cache.
- Runtime-local admission requires exact call/account/runtime/tool identity,
  the catalog's trusted tool access level and the runtime's own access level
  (off by default).
- The process-wide replay guard persists across relay reconnections, bounds
  unexpired IDs to 4096, and fails closed on capacity exhaustion. It does not
  persist across a runtime process restart.

## Required before enabling remote execution

- Live consent, revocation, OAuth resource/audience separation, PKCE and
  refresh-token rotation must be implemented at the authorization gateway.
- Persist audit admission and perform scope/runtime/account checks before
  calling the signing primitive. Do not expose a public grant-signing route.
- Build the authoritative, typed tool catalog and argument validation;
  do not dispatch arbitrary shell commands. Pass catalog access, never an
  untrusted client's requested access value, into local admission.
- Bind relay connection identity to the authenticated runtime and handle
  cancellation, bounded execution/output, disconnects and concurrency.
- Re-check expiry, current runtime policy and revocation immediately before
  dispatch. Add persistent replay protection if restart-safe replay rejection
  is required.
- The upstream claim shape does not sign tool arguments. The gateway/relay
  is inside the trust boundary. Do not accept untrusted relay arguments as
  end-to-end authenticated; consider a versioned argument digest extension
  before enabling an untrusted transport.
- Keep the existing PostgreSQL path; a private SQLite deployment can reuse
  these primitives with transactional grant and audit storage without
  Cloudflare-specific infrastructure.

No production configuration, remote listener, or existing user account data
is changed by this backport.
