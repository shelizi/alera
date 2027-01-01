# Remote Access Relay

Remote Access is an explicit per-runtime opt-in. It lets an authenticated Alera mobile installation discover and connect to an active runtime through a direct local path first and an opaque Cloudflare Durable Object relay only when the direct transport fails.

## Flow

1. A desktop user enables `Enable Remote Access` in Mobile Gateway settings. The setting is stored in the runtime database and defaults to off.
2. The runtime signs in through the existing account service, registers an X25519-compatible identity public key, and keeps its private key in the local credential store.
3. The mobile app signs in directly with Google or GitHub through an external browser, using PKCE and a loopback callback where the platform permits it. It keeps a separate installation identity key in secure storage and registers only the public key.
4. The mobile app discovers active runtimes belonging to the same account. It tries a paired LAN, Tailnet, or VPN endpoint first. Only a transport failure permits relay fallback; authentication, authorization, protocol, and cryptographic failures are surfaced.
5. The cloud checks account ownership, client registration, runtime activity, revocation, and role before issuing a 120-second grant. The edge verifies the signed grant and routes the WebSocket to the Durable Object named for that runtime. An endpoint cannot forward another frame after its grant expires. Compatible endpoints renew authorization on the same socket; older endpoints reconnect for a fresh authorization decision.
6. The runtime and mobile app complete the versioned E2E handshake, confirm the transcript, and exchange the existing mobile runtime protocol inside encrypted envelopes. Binary terminal frames and future additive capabilities remain opaque to the edge.

## Threat Model

The cloud account authority is trusted to authenticate accounts, authorize runtime ownership, register or revoke identity public keys, and sign short-lived grants. Account deletion, refresh-token revocation, runtime transfer, device revocation, and key rotation are authority operations.

The relay is treated as hostile transport infrastructure. It can observe connection metadata, timing, frame sizes, peer count, and whether forwarding succeeds. It cannot read terminal commands, terminal output, workspace content, protocol JSON, or binary frames because those are encrypted end to end. The relay has no application payload storage, background timer, alarm, or outbound WebSocket. Transport buffers remain owned by the WebSocket platform.

The handshake binds the account, runtime id, mobile id, both static identity keys, both ephemeral keys, and a fresh nonce. Its role-specific confirmations prevent either side's confirmation from being reflected back as proof of the other role. HKDF-SHA256 derives independent client-to-runtime and runtime-to-client keys. ChaCha20-Poly1305 uses a direction-specific nonce derived from a strictly monotonic counter; counter gaps, replay, altered ciphertext, wrong peers, and transcript mismatches are rejected.

Encrypted relay envelopes larger than 48 KiB are split into ordered application-layer fragments and reassembled by the receiving peer before authenticated decryption. A complete envelope remains capped at 1 MiB. The edge forwards those fragments without interpreting them, while interrupted, out-of-order, or oversized sequences fail the affected connection. Incomplete assemblies expire after ten seconds, including when no further fragments arrive. Recovery always uses a fresh grant and handshake.

The first release does not provide key transparency. The account authority can maliciously substitute a registered public key, and a compromised account can authorize its own devices. Users should revoke the account or installation after suspected credential compromise. This limitation is deliberate and must not be described as protection against a malicious identity authority.

## Hosts That Connect To Each Other

On a private server, an approved Host can ask for a grant to another approved Host of the same account with `role: "peer"` in `POST /v1/relay/grants`. Without that role a Host still gets a grant for itself only, and the hosted cloud refuses the role. `GET /v1/runtime/peers` lists the other approved Hosts, connected or not; a phone and a Host that waits for approval cannot read it. A grant lets the frames through and says nothing about what the other Host allows: that Host decides itself and trusts no claim of the server about consent.

Frames of such a connection carry `~host/<id>` in the outer header. A phone chooses its own id, so this prefix is refused in every grant of a phone, and a phone with the id of a Host can neither replace it nor receive its frames. Hosts have eight places of their own per Host and leave part of the queue free, so they cannot keep phones out. They never count as MCP clients, whatever the MCP policy of the connecting Host is. Close code `4005` means that the Host accepts no work from other computers. What the accepting Host checks is in `docs/peer-access.md`.

Turning a Host off or removing it closes its connections to other Hosts with the next check, and at the latest when the grant of 120 seconds ends.

## Browser Clients

A browser cannot set `Authorization` on a WebSocket. The private server also accepts a mobile grant as one extra subprotocol, `alera-relay-grant.<grant>`. It is never echoed, an upgrade carrying two credentials is refused, and runtime grants must still use the header. Reverse proxies must not log `Sec-WebSocket-Protocol`. The hosted `edge/` Worker does not accept this form.

A Host replays at most 448 KiB of raw terminal history to a Relay client. That is 13 frames, and the Relay keeps 16 for each client.

On a private server, an approved phone or browser may manage the devices of its own account through `/v1/devices`. Signing in with a password still creates only a pending device. It sees no other device under `/v1/account` and cannot read or publish synchronized configuration. A session under an approved id is not proof enough either, in case that id became known. Each change therefore needs a one-use challenge answered with the approved device's X25519 relay key. The first device of an account is still approved by an operator.

Both desktop apps look for a new device every 15 seconds while their window shows, ask about it once, and list all devices in the account settings. The GPUI desktop reads them through `account.status` and `account.devices.*` of `alera native-rpc-bridge`, which hands on only what the list shows and accepts only a reviewed approval, a switch-off or a removal. Its question ignores Enter, because it can appear while the user types into a terminal.

## Authorization Renewal

New peers negotiate the WebSocket subprotocol `alera-relay-control-v1`. Reserved outer frames with a zero client-id length carry control JSON, never encrypted application traffic. `auth.renew` contains a request id and a fresh Cloud grant; `auth.renewed` acknowledges that id and the authorized expiry. Grants retain their 120-second lifetime and renewal starts 30 seconds early, with one renewal in flight per connection. The edge validates identity and expiry again after asynchronous JWKS verification, so a replacement or expiry always wins.

A mobile first sends encrypted `mobile.relayAuthorization.renew` to a runtime advertising `relayAuthorizationRenewalV1`, then renews the edge with the same grant. The runtime independently verifies the Cloud signature and unchanged account, runtime, client, role and public keys. It enforces the mobile expiry on both reads and writes. Successful renewal preserves keys, counters, terminal state and drafts. An expired connection needs a new handshake and never replays commands. Cloud revocation takes effect when renewal is refused, no later than the existing grant's expiry; this is not an instantaneous revocation push channel.

Runtime-only `peer.ready` and `peer.close` control messages bind to the initial handshake grant id. A new mobile cannot receive leftover ciphertext until the runtime has acknowledged its current handshake, and late cleanup cannot close a replacement connection. Attachments retain that connection identity across renewal and Durable Object reconstruction. Compatibility uses the previous reconnect behavior when the subprotocol or runtime capability is absent. Neither strict protocol version changes.

The edge retains the [WebSocket Hibernation API](https://developers.cloudflare.com/durable-objects/best-practices/websockets/), including platform-native ping/pong. A native pong checks transport to the edge; the encrypted `mobile.status.get` probe checks the complete path to the runtime.

## Privacy Boundary

The cloud stores account and runtime metadata plus public identity keys. It stores no private identity keys, relay grants, relay frames, commands, output, or workspace content. The edge and Durable Object may retain provider request logs and platform connection metadata according to the provider's operational retention, so logs must never include bearer grants, identity private material, frame payloads, or decrypted content.

Remote access is live-only. Disconnecting either endpoint loses in-flight data; no command or output is queued for later delivery. Reconnect obtains a fresh grant and performs a fresh handshake. Removing an account from the phone revokes its cloud refresh-token family before deleting the local session.

## Operations

- Keep `ALERA_RELAY_BASE_URL` aligned with the public Worker route. Production uses `wss://api.alera.build/v1/relay`.
- Keep `RELAY_ISSUER` and `RELAY_JWKS_URL` in the Worker configuration aligned with the cloud issuer and public JWKS endpoint.
- Deploy the additive SQL migration before relying on relay identity registration. Existing runtimes remain compatible because the setting and identity rows default to disabled or absent.
- Treat the relay mobile connection limit, frame size limit, and 120-second grant lifetime as security and cost controls. Change them only with matching cloud, edge, Rust, mobile, and test updates.
- On suspected account or key compromise, revoke the account or mobile installation, rotate the affected identity key with a higher key version, and verify that discovery and grant issuance stop for revoked records.

## Connection Recovery And Presence

The mobile home screen waits for stored hosts and account initialization before publishing its initial list. Account token rotation does not invalidate that list. Discovery runs across accounts concurrently, renews expiring account sessions first, and retains the last successful remote list during temporary discovery failures. Account removal removes its cached hosts. Subsequent refreshes keep the host cards mounted, preserving their connection providers; a foreground transition after a full background state refreshes discovery, while a focus-only transition does not.

Foreground consumers share one `mobile.status.get` probe per connection. The additive `includeNetworkStatus: false` field avoids spawning Tailscale and NetBird detection commands for connection checks; an older runtime can ignore it without a protocol change. The request deadline is four seconds and removes timed-out requests from the pending map. A paired host's direct socket attempt has a three-second connection deadline before transport-only relay fallback. Optional crash-report metadata no longer delays authentication. Probe results from an earlier lifecycle transition cannot reattach a terminal after it has gone into the background.

Local connection diagnostics distinguish recovery after an observed loss from
initial setup and deliberate healthy-client replacement. The mobile Host
controller counts recovery attempts, completed unsuccessful attempts and
successful authenticated reconnections; elapsed recovery time includes retry
waits and any time spent paused. Its Host card displays the last recovery
duration and the RTT of the existing encrypted status RPC. Failed/stale
probes and background transitions clear the latency sample. A failed or
cancelled setup after loss is an unsuccessful attempt, not necessarily a
network failure. These counters live only as long as the Host controller.

Runtime Relay status includes local generation-scoped recovery diagnostics.
Runtime success refers to WebSocket setup, not the mobile's end-to-end
authentication or confirmation of application delivery. Its RTT measures
matched native Ping/Pong round trips to the Relay, including local queueing;
no extra heartbeat is sent. First or stale RTT samples remain unknown.
Both clients use monotonic elapsed times and count only completed recovery
attempts in the success-rate denominator. Neither sends these diagnostics
to an external telemetry provider.

The Runtime's renewal and reconnect lanes honor retryable HTTP Retry-After
responses, including WebSocket upgrade failures. Renewal retries use the
existing bounded jittered exponential backoff; the pending monotonic grant
cooldown survives socket failure and expiry within the same generation.
Unrepresentable or longer-than-one-year retry deadlines block automatic
retry instead of overflowing timers or shortening the requested wait.
When the Relay closes the Runtime's socket with 1007 or 1008, the Runtime asks
for a new grant after a long jittered backoff, from one minute up to ten. A
close with 1009, a refused grant and a grant that does not match still stop it.

The desktop exposes authenticated live relay peers in `connectedRelayDevices`, separate from locally paired devices. Their access comes from Cloud authorization, so the desktop does not offer the local pairing rename/revoke/delete actions for them. Disconnects emit `mobileDevicesChanged`, and disabling Remote Access disconnects all relay clients. Presence is live-only, not a durable inventory of every mobile installation on the account.

Desktop status requests that need overlay diagnostics run those commands concurrently outside the server actor, so opening Mobile Devices settings cannot delay terminal traffic or a phone's foreground probe. The actor rechecks live relay presence when the diagnostics complete rather than returning a device that disconnected while they were running.

The runtime releases peer writers and actor clients on socket exit, authorization expiry and cancellation. Handshake validation, socket reading and socket writing run independently. Each handshake has a ten-second deadline. JWKS uses one shared HTTP client and a 60-second cache, coalesces lookups, and permits a controlled refresh for an unknown signing key. Failed lookups are briefly coalesced too. The native WebSocket heartbeat runs every 20 seconds and detects missing responses after 40 seconds; writes have a five-second deadline. Cloud presence refreshes do not block forwarding.

Queues reserve bytes before encryption: 4 MiB per peer for output and incoming packets, another 2 MiB per peer for fragmented requests being assembled or waiting for the Host, and 32 MiB per runtime for all of it together. A reservation never waits: a peer that finds no room is disconnected and takes nothing from the others. These are application queue budgets, not total process RSS or bounds on operating-system/Cloudflare buffers. Terminal pressure uses the existing pause/resynchronization path; failure to queue essential control disconnects only that peer. The shared socket writer alternates fragments while preserving per-peer order and never skips a ciphertext counter. Restart and shutdown execute only after the preceding response has been written to the local socket, which does not prove remote receipt.

The Relay closes a client that has 16 frames waiting with code 1013, and a write of the Host proves only that the Relay has the frame. The Host therefore counts what the client has not received yet (`relay_send_window.rs`). After a few frames it sends `outputResyncRequired` for the session `~relay-receipt/<position>`, which no terminal has. Every client that can use the Relay answers it with `setOutputPaused` for the same session, and that answer proves that everything before it arrived. The answer ends in `relay_runtime_peer.rs` and never reaches the server. Terminal output may use 3 to 10 of the 16 places, fewer when answers take long, so that replies do not wait behind much output. Beyond that the client falls behind as with a full queue, and the Host sends what it missed in pieces of 32 KiB, or asks it to take a snapshot when more than 448 KiB are missing. The event `outputCatchUp` surrounds the part that is older than two seconds, so that a client does not answer terminal queries nobody waits for any more; clients that do not know it ignore it. Replies and events are held only when the Relay has no place left for them. A single reply of more than 15 frames, about 720 KiB, goes out at once and can still close a slow connection. A client that does not answer the first question for 30 seconds is served without these limits.

Opening a mobile connection has one 30-second cancellation scope covering discovery, Cloud HTTP bodies, the WebSocket upgrade and authentication. A paired direct attempt retains its three-second limit. Network failures, timeouts, HTTP 408/429 and 5xx recover with exponential jitter and HTTP Retry-After where available; permanent authorization, protocol and cryptographic failures stop automatic recovery. A Cloud 401 permits one session refresh. Retry counters reset after 30 seconds of connection health, not immediately after a successful handshake. Identity registration is shared by account and key, and mobile secure storage persists the private key and its version together. Conflict rotation is bounded.

Desktop status exposes relay phase, transport, classified last error, next retry, connection time and observed activity. Connected mobile timestamps reflect the actual connection and received requests instead of query time. Known remote hosts stay visible during discovery failures, with a stale-discovery indication. The phone exposes its selected transport and recovery state.

The edge rejects a mobile upgrade immediately with `relay_runtime_unavailable` when no matching, unexpired runtime is connected. A disconnect is delivered once even if both error and close callbacks occur. Replaced sockets cannot forward or receive subsequent frames.

## Reliability Validation

Regression coverage includes delayed account startup, credential rotation, expired credentials, temporary discovery outages, background/resume transitions, retained host widgets, shared probes, late probe failures, local-only pairing permissions, relay peer cleanup, and edge disconnect ordering. The mobile loopback relay test performs the encrypted handshake, exchanges concurrent fragmented payloads, and reconnects using fresh ephemeral keys. Rust and Dart also share fixed cryptographic interoperability vectors.

The local cross-language fixture runs the production Dart relay client, Rust relay transport and bundled Worker/Durable Object under workerd. Its fake Cloud authority only supplies fixture identities, JWKS and grants; its Rust actor returns protocol hello and echo responses. It does not replace a full desktop/mobile product acceptance test. Use `bun run test:integration`, `bun run test:adversarial` or `bun run test:soak` from `edge/`; set `FLUTTER_BIN` if Flutter is not on PATH. The eight-peer traffic test records connection and response p50/p95 and mobile peak RSS. The adversarial test includes an unfinished handshake, a peer that stops consuming output and six responsive peers, one sending fragmented traffic. Rust tests cover byte budgets, interleaving and restart write receipts.

Local automated tests do not measure production latency or prove Android/iOS suspension behavior. Release verification must still exercise a real phone against the updated desktop and edge: cold start, rapid app switching, a file picker round trip, Wi-Fi/cellular changes, a background interval longer than grant expiry, and a runtime restart. Confirm that terminal drafts survive, remote device presence follows the live connection, and no stale commands are replayed. Publishing or replacing the installed apps and edge is a separate operation.

## Deferred Work

The initial implementation intentionally defers key transparency, offline relay delivery, payload-aware support tooling, multi-runtime relay multiplexing, and durable connection history. Any future observability must remain metadata-only and must preserve the ciphertext-only boundary.
