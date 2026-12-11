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

## Staged read-only catalog and executor

The next backport adds a deliberately small runtime-wide read catalog:
`list_projects`, `list_workspaces`, `list_tabs`, `list_agent_profiles`,
`list_terminals`, `show_terminal` and `read_terminal`.
Run `alera mcp remote-tools` to inspect its generated schema. This command
does not start the Host, open a listener or enable Remote MCP.

Instead of spawning the upstream CLI for every tool call, the portable
implementation uses the existing authenticated loopback Host RPC client
with fixed methods and validated payloads. The executor checks a signed
call grant and local policy, limits concurrency to four calls, times out at
15 seconds and cancels outstanding reads when local policy changes. It
never starts an unavailable Host or retries a consumed grant. List pages
are capped at 100 items, sorted by identity, and projected to scalar
allowlists; outgoing results are capped at 256 KiB. Terminal reads are
capped at 8192 input bytes with cursor pagination, without a duplicate
base64 field. Host errors are replaced with fixed public messages.

The catalog omits paths, commands, tab payloads and profile configuration;
terminal text and user-chosen display names can still contain sensitive
information. Explicit consent to runtime-wide read access is required.
This executor is internal only, runs outside the Host actor, and does not
change the existing PTY-scoped local MCP server. Write tools, consent
management and live cloud revocation are not wired yet.

## Staged runtime relay multiplexing

The runtime relay now reserves the upstream `~mcp` frame ID for
`mcp.call`, `mcp.cancel`, and `mcp.result`. It never creates a mobile peer
for that ID. The connection owns at most four in-flight futures; no
detached call task can survive the socket. Duplicate in-flight IDs do not
replace the original, cancellation closes the outstanding Host RPC, and
the process-wide replay guard prevents reusing a consumed grant after a
reconnect. Policy changes (even off then on again) invalidate queued
calls, and deadlines begin at frame admission, capped at 15 seconds.
Input frames are capped at 32 KiB; encoded result frames at 1 MiB.
Saturated outgoing control queues fail the connection rather than grow
without bound.

The production relay still supplies no MCP configuration, so requests
are denied. Only an explicitly configured, trusted local relay owner may
provide the runtime directory and live access receiver. Gateway-side
consent and production transport integration are still missing. The
new cancellation behavior applies to reads: closing an RPC connection
does not guarantee rollback of a future mutation already accepted by
the Host.

## Staged Rust gateway call router

The cloud crate now includes a database-independent in-memory call router
for the same `~mcp` frame format. It verifies runtime-role relay leases and
typed MCP grants with the existing Ed25519 signer keys, then derives the
account, runtime, call ID and tool from verified claims. Runtime identity
is keyed by both account and runtime ID. Renewal requires the same key
version and public key, a fresh credential and a later expiration.

Each runtime connection has its own generation, at most four pending
calls and an eight-frame bounded outgoing queue. The registry is capped
at 256 connections; separate bounded replay records hold up to 8192
unexpired connection credentials and call IDs each. A replacement or
expired connection settles its pending calls as offline. Only the matching
connection may return a result; late/duplicate results are ignored. Caller
timeout or cancellation enqueues `mcp.cancel`; if the queue is full the
connection is retired instead. Results and credentials are not persisted
or logged by this module. Replay records are in-process only.

This call router has no public dispatch endpoint. Its registration policy
and dispatch inputs must come from trusted gateway code after live account,
consent, revocation and audit checks.

## Staged Rust WebSocket transport

The cloud crate includes an opt-in Axum router for `/v1/relay/{runtime_id}`.
It authenticates signed runtime and mobile Bearer grants and binds the path to
the verified runtime ID. An injected trusted `RuntimeAuthorizer` must verify
live account, ownership, registered device and key, and relay/MCP consent. The adapter
rechecks authorization after upgrade, during renewal and periodically
(five-second interval, two-second policy timeout). Denial, policy change or
unavailability closes the connection. Registration occurs after upgrade;
replacement, expiry and cancellation settle calls through the same router.

The adapter supports `alera-relay-control-v1` renewal acknowledgments and
isolates the reserved `~mcp` binary frame channel from mobile data. Frame and message size are
limited to 1 MiB, writes are time-bounded, and a 20-second heartbeat checks
for 40 seconds of inactivity. The socket is retired before a bounded close
handshake. Loopback integration tests exercise real HTTP upgrades, calls,
timeouts, renewal, replacement and policy revocation.

## Staged opaque mobile relay

Runtime and mobile sockets share the same listener, but mobile clients
cannot send MCP frames or control another mobile. The mobile registry is
keyed by account and runtime ID, requires a live runtime with the signed
runtime public key, and permits eight mobiles per runtime. The runtime may
use mobile relay while MCP access is Off. Mobile authorization defaults to
denied. The server forwards only the original opaque binary frames; it
does not hold E2E private keys, decrypt payloads, reassemble fragments or
persist message contents. Endpoint handshake and cryptography are unchanged.

The negotiated ready gate, original connection ID across renewals, and
ordered empty-payload disconnect notifications protect replacement mobile
connections. Replacing a runtime disconnects its mobiles. Queues hold at
most 16 packets per peer and share a 64 MiB charged forwarding budget;
overflow closes the affected connection rather than silently losing encrypted
fragments. The budget covers queued and actively written packets, not all
socket buffers or process memory. Signed credentials have in-memory replay
protection; persistent revocation and replay storage remain future work.

Loopback WebSocket tests verify byte-exact opaque forwarding, mobile/MCP
channel isolation, mobile renewal and replacement. The private cross-process
fixture described below now also exercises the real Dart E2E client and Rust
Host request dispatcher through this server.

The adapter is intentionally not mounted in the production cloud router.
TLS termination, production authorization storage, OAuth call admission and
explicit runtime consent wiring remain required before deployment.

## Private SQLite relay storage

`SqliteStore` uses a separate migration directory and a bundled SQLite engine.
The database runs in WAL mode with FULL synchronous durability, foreign keys,
a five-second busy timeout and at most four pooled connections. Keep it on
local storage; use SQLite-aware backups rather than copying a live DB alone.
The existing PostgreSQL migrations and application state remain unchanged.

The initial schema stores accounts, verified provider identity bindings,
explicitly enrolled runtime/mobile devices, public keys, monotonic key versions,
relay enablement, MCP access policy and revocation timestamps. New devices
start disabled; revoked records cannot silently re-enroll, and runtime IDs
cannot be transferred by enrollment. These are trusted administration methods,
not public enrollment or OAuth endpoints.

The SQLite implementation of `RuntimeAuthorizer` validates the live account,
device, target runtime and registered keys. Its durable admission hook consumes
the signed relay credential ID in the same immediate write transaction as the
policy check. Only unexpired credential IDs are retained (maximum 8192); no
raw tokens, E2E keys or message payloads are stored. A consumed credential
remains consumed if the subsequent socket registration fails; clients must
request a fresh grant. A revoked live socket is retired on the periodic
authorization check, not by an instantaneous database notification.

This storage layer is exercised with an actual on-disk SQLite database and
loopback WebSocket server, including competing independent pools, reopen,
key rotation and revocation. It does not yet implement login transactions,
refresh-token rotation, mobile enrollment codes, account HTTP APIs, MCP
OAuth consent/audit storage or persistent MCP call replay protection. The
production router is still unchanged; there is no deployed SQLite service.

## Private SQLite sign-in and refresh sessions

Migration 0002 separates pending sign-in devices from enrolled relay keys.
Existing account/device/key/policy and consumed relay credential records are
preserved. A signed-in device without a key cannot enable relay. Trusted
enrollment can fill the pending key once, without overwriting an enrolled key
or resurrecting a revoked device. Runtime IDs remain globally owned.

The private sign-in engine reuses the existing OAuth provider registry,
exact loopback callback validation, PKCE S256, Google nonce verification and
Ed25519 access-token envelope. It admits only pre-linked provider subjects
with a verified email, not arbitrary provider users or email-based account
linking. Pending login transactions expire after five minutes, with a global
cap of 1024 unexpired transactions. State is stored only as a SHA-256 hash.
Valid exchanges consume the transaction before calling the provider;
provider errors require a fresh sign-in transaction.

Refresh tokens contain 32 random bytes; only SHA-256 hashes are persisted.
Sessions have a 30-day inactivity timeout and a 365-day absolute lifetime,
with at most 32 active families per device. Access tokens retain the existing
15-minute lifetime and are checked against live account, device, family,
client kind, client ID, authentication time and scopes. An immediate SQLite
write transaction marks the old token used, inserts the successor and links
the replacement. A partial unique index permits one unused token per family.
Replay revokes the entire family. Signing is performed before taking the
writer lock, so a signing failure cannot consume a usable refresh token.

Tests use real SQLite files, independent pools, a local signing key and a
fixture OAuth provider; the external Google/GitHub login flow has not yet
been exercised against a deployed server. The private router below now
exposes the compatible sign-in and refresh endpoints.

## Private SQLite HTTP and WebSocket router

The separate private router implements health, JWKS, auth transactions,
exchange, refresh, revoke, account details, relay identity registration,
relay grants, mobile runtime discovery and the shared WebSocket transport.
It reuses the existing request and response models. HTTP bodies are capped
at 64 KiB and API responses use Cache-Control: no-store. The relay URL is
derived from trusted operator configuration, never forwarded Host headers;
it requires WSS except for loopback WS tests. Runtime IDs must be safe URL
segments. Discovery reports currently connected, approved runtimes in the
authenticated mobile's account, not stale last-seen records. Account detail
uses zero push quota because delivery is not implemented.

Key registration requires a live session and does not approve relay or MCP
access. Replacing an existing key or version clears relay approval and MCP
access until an administrator approves the device again. Key/version
conflicts fail closed. Protected writes recheck account, device and session
ownership inside their SQLite transaction.

Migration 0003 records the issued lease ID, session family, target runtime
and expiry, never the raw signed credential. Grant issuance rechecks the
live session and registered keys after signing. Only recorded leases can
connect to the private router; admission atomically rechecks the live family
and consumes the grant. At most 8192 unexpired issued leases are retained.
Sign-out and refresh replay invalidate existing leases on the next live
authorization check (five-second polling interval, subject to bounded I/O).
This preserves the existing wire token format without requiring the client
to understand a new session claim.

Loopback tests use real HTTP requests, SQLite files and WebSockets to verify
login, key approval and rotation, refresh replay, account isolation, online
discovery, opaque forwarding and session revocation. The hosted PostgreSQL
router is unchanged. The private cross-process fixture now verifies the
mobile E2E client over loopback. Physical phone, deployed HTTPS and external
OAuth login remain release acceptance requirements.

## Private mobile pairing and standalone server

Migration 0004 adds five-minute, 256-bit, one-use mobile enrollment codes.
Only an approved runtime with a live login and registered relay key may
issue a code for its own runtime and the exact mobile installation ID.
The originating session, runtime approval and key version are checked
again when redeeming. Code hashes, not raw codes, are stored. Redemption,
pending device registration and creation of the mobile session family
commit together in one immediate transaction. Signing errors leave the
code unconsumed. Revoked devices cannot be resurrected; existing device
keys and approval are never overwritten by pairing. Newly paired devices
remain disabled until they register a key and an administrator approves
relay access. Limits are 1024 recent codes globally, 64 per account and
32 non-revoked mobile installations per account for the enrollment path.

The default `alera-cloud` command still runs the hosted PostgreSQL server.
The explicit `alera-cloud private` commands use only SQLite. Set
`ALERA_SQLITE_PATH` to a dedicated local file in a protected directory.
Initialize once with `alera-cloud private init`; initialization refuses an
existing file, and subsequent commands check the private migration marker
before opening or migrating the database. Protect the DB and WAL using
filesystem permissions (Unix initialization creates a mode-0600 file;
Windows directory permissions are the operator's responsibility).

Local administration (no network admin endpoint):

```text
alera-cloud private account-add <email> <google|github> <provider-subject>
alera-cloud private account-link <account-uuid> <google|github> <provider-subject>
alera-cloud private accounts
alera-cloud private devices <account-uuid>
alera-cloud private device-policy <account-uuid> runtime <device-id> relay
alera-cloud private device-policy <account-uuid> mobile <device-id> relay
alera-cloud private device-revoke <account-uuid> <runtime|mobile> <device-id>
alera-cloud private account-revoke <account-uuid>
```

Account creation and initial identity binding are atomic. The operator must
know and verify the provider's immutable subject; an email address is not
an identity binding. Device listing includes a SHA-256 public-key fingerprint
for approval checks. The policy choices are `off`, `relay`, `read` and `full`;
the latter two are runtime-only staged MCP modes, not public MCP endpoints.
Revocation is permanent for the existing device ID.

For `alera-cloud private serve`, set `ALERA_PUBLIC_BASE_URL` to the public
HTTPS origin (HTTP only for loopback testing), `ALERA_SIGNING_KEY_ID`,
`ALERA_SIGNING_SEED_B64URL` to a stable, securely generated 32-byte local
signing seed, and either the Google or GitHub client ID and secret. The
issuer and WS/WSS relay URL are derived from the configured origin. The
listener defaults to `127.0.0.1:6769`; `ALERA_BIND` may select another
loopback address and port. Non-loopback binds are rejected. TLS termination
belongs to a trusted reverse proxy. No `DATABASE_URL`, Cloudflare origin
secret, KMS or FCM configuration is required. The service does not generate
credentials, expose an external listener, or change the hosted config.

Client-side origin selection is described below. External OAuth and physical
mobile acceptance still require validation. Push delivery, config sync, public
MCP OAuth/dispatch, production rate limiting, maintenance/retention and
Docker deployment remain future work. Do not expose the staged listener
to untrusted public traffic before hardening and real client validation.

## Client cloud origin selection

Mobile Accounts has a Cloud Server dialog. Save an HTTPS origin without
credentials, paths, query or fragment, then fully restart the app. HTTP is
accepted only on literal loopback for development. The app freezes its
selected configuration at bootstrap, rather than switching providers in
the middle of an authenticated operation. Sessions and E2E identities use
separate secure-storage namespaces per canonical origin. The installation
ID stays global so existing direct host pairings continue to work.

The desktop profile supports the local commands:

```text
alera runtime cloud-server show
alera runtime cloud-server set https://alera.example.com
alera runtime cloud-server reset
```

Use `--runtime-dir` on the runtime command to select an explicit profile.
The selected origin is stored in the existing Runtime SQLite metadata;
`ALERA_CLOUD_URL`, when set, takes precedence. Restart the Runtime Host to
apply it. HTTP, JWKS and relay verification use the same active origin.
The desktop credentials are namespaced by SHA-256 of the origin, with
account ID checks before refresh or reuse of the relay private key.
The single local account metadata record still requires re-sign-in after
switching to a different account/server. Private cloud access defaults to
off. Classic and GPUI expose the same local Host-owned settings under
Settings / Account / Private Cloud. Saving an origin revokes prior consent;
restart the Runtime Host to apply the new origin. Enable only the exact active
private origin. The official alera.build domain and its subdomains cannot be
enabled in this portable build. The legacy remote-access flag cannot grant
consent. Disabling stops the relay and disposes relay clients without changing
direct LAN pairing. Stale relay-generation messages are rejected.

For a running Host, the CLI provides `alera runtime cloud-server show`,
`set <origin>`, `reset`, `enable --expected-origin <origin>` and
`disable --expected-origin <origin>`. The origin is not a credential. Sign in
through the desktop Account UI, approve the runtime key using the private
server administrator CLI, and reconnect. The mobile app must use that same
server origin, pair locally or sign in, register its key and obtain administrator
approval. GPUI can refresh its displayed state after browser sign-in.

Unbound legacy credentials are deliberately not imported or deleted because
their original server cannot be proven. Existing cloud users must sign in
again once. Requests reject mismatched session origins before sending
credentials; HTTP redirects are disabled. Private relay URLs must target
the configured server. Paired-host enrollment responses also identify the
issuing origin; legacy hosts without this field must be upgraded before
using cloud enrollment. Private mobile origins skip unsupported hosted push
operations. Private enrollment registers the mobile relay key before discovery.
Hosted push, public MCP execution, account transfer/deletion and cloud config
sync remain disabled or unsupported. Real OAuth, deployed HTTPS and physical
mobile end-to-end acceptance still require verification before public exposure.

## Private Docker deployment

The shared Dockerfile includes the SQLite migrations and provides an explicit
`private` target; the default remains the hosted target. The independent
`cloud/docker-compose.private.yml` project uses a protected SQLite volume
and a nonroot Caddy sidecar in the same network namespace. Rust keeps its
loopback-only listener. Default publication is host loopback only; use an
existing HTTPS proxy or the optional allowlisted HTTPS override. The
signing seed and OAuth client secrets support bounded read-only file sources
without passing secret contents to the proxy or Compose environment.
See `cloud/deploy/private/README.md` for setup, explicit initialization,
approval, backups, and the isolated Docker smoke script. Container image
builds, actual proxy/TLS acceptance, physical phone and public-service
rate limiting remain release requirements.

## Private cloud cross-process acceptance

The repeatable integration runner is independent of workerd, PostgreSQL and
the production account service. It uses a temporary SQLite DB, a loopback
HTTP/WS listener, the real private API, a fixture OAuth provider, the production
Runtime Host account/relay/dispatcher modules, and the production Dart
HTTP and encrypted relay clients. The Host fixture has an already authenticated
local pairing client; it does not exercise the QR pairing UI, OS keyring, PTY,
or production background/mobile lifecycle. All fixture credentials and marker
files are isolated; no test-only HTTP routes are mounted.

From the repository root, compile the test executables (use their paths
reported by Cargo), resolve the mobile Flutter dependencies, then run:

```text
cd cloud
cargo test --locked --lib --no-run
cd ../rust
cargo test --locked -p alera-cli --bin alera --no-run
cd ../mobile
flutter pub get
cd ..
node tool/testing/private_relay_integration.mjs <cloud-test-exe> <host-test-exe> <flutter-bin> 0
node tool/testing/private_relay_integration.mjs <cloud-test-exe> <host-test-exe> <flutter-bin> 125
```

The quick case checks real desktop PKCE callback/exchange, pending runtime
approval, explicit reconnect, one-use mobile enrollment, pending mobile
approval, refresh rotation, E2E hello, live Host status, forbidden local
administrative RPCs, replacement socket, session revocation, relay disable
and sign-out. The 125-second case probes beyond the original 120-second
lease and requires a real renewal on the same encrypted connection. It
records only aggregate probe counts, renewal requests and revocation latency.
The runner cleans up fixture-owned children and temporary rendezvous files.
Neither mode measures public network latency or certifies real Google/GitHub,
reverse-proxy TLS, device sleep/resume or live terminal I/O.

## Required before enabling remote execution

- Live consent, revocation, OAuth resource/audience separation, PKCE and
  refresh-token rotation must be implemented at the authorization gateway.
- Persist audit admission and perform scope/runtime/account checks before
  calling the signing primitive. Do not expose a public grant-signing route.
- Extend the staged authoritative, typed read catalog only after reviewing
  mutation semantics and authorization; do not dispatch arbitrary shell
  commands. Pass catalog access, never an
  untrusted client's requested access value, into local admission.
- Connect the staged WebSocket router to a production live authorizer,
  TLS listener and explicit local consent in the runtime relay.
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
