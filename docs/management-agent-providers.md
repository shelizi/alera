# Global Management Agent: Providers And Agent Programs

## Providers

| Provider | Stored ID | ACP executable / arguments |
| --- | --- | --- |
| Claude Code | claude | claude-agent-acp |
| Codex | codex | codex-acp |
| Antigravity | agy | agy acp |
| Devin | devin | devin acp |
| Grok | grok | grok agent stdio |
| Mistral Vibe | vibe | vibe-acp |

### Messages for an ACP Agent that is working

`management_acp_transport/steering.rs` decides from the answer to `initialize` how an Agent takes a message during a turn. Nothing is guessed: an Agent that does not say so, or whose behavior is not documented, gets the message when the turn is done.

| Agent | How it says so | What is sent |
| --- | --- | --- |
| Codex adapter from 2.4.0, Claude adapter from 0.90.0, Pi adapter | `_meta.steering.supported` | `_session/steering` with `idleBehavior: promptRequired` |
| Devin | `agentCapabilities._meta["cognition.ai/midTurnPrompts"]` | another `session/prompt` |
| Antigravity from 1.5.31 | documented for `agy acp`, recognized by its name and version | another `session/prompt` |
| Grok, Mistral Vibe, older versions | not at all | nothing until the turn is done |

- Older Codex adapters start a turn of their own when they are idle, which Alera could not follow. Older Claude adapters cancel an open question. Antigravity steers since 1.5.0, but a steered turn could hang before 1.5.31.
- `injected` means that the message is part of the running turn. After `promptRequired`, or a refusal, the Agent does not have it, and it is sent once as the next turn. When the turn ended before that answer, the next message waits for it.
- With several prompts, only the last answer ends the turn. Antigravity answers the older ones early and Devin all of them at the end. A prompt that fails after it may have run is reported as rejected and never sent again.
- Antigravity refuses a prompt while it asks for permission, so with that way messages wait until the question is answered. Steering goes on, like in a native connection.
- `takesMore` tells the apps whether a message is delivered now.
- Grok has `_x.ai/interject`, but it does not announce it, never says that a message was read, and drops waiting ones silently when the turn is stopped. Mistral Vibe refuses a second prompt.
- For non-`meanwhile` `managementAgent.prompt` calls while a conversation is busy (`queued`, `running`, `cancelling`, changing configuration, or already holding queued prompts), the Host queues up to 32 prompts in order inside `State.held` instead of rejecting or dropping them. They are returned with `accepted: true` and `queued: true`, shown in `unread`, kept out of `Survivor::heard()` (since they have not been sent to the Agent wire yet), persisted in the Bot Worker snapshot without truncation by `open_prompts()`, block idle reclamation while non-empty, and dispatch one at a time in FIFO order once the session is completely idle with no wire-sent steering prompts ahead. Group chat messages to a busy Bot without `takesMore` stay in SQLite `roomMessages` (and explain why they wait even for turns not started from the group chat) instead of double-queueing into `State.held`. `meanwhile: true` keeps requiring `takesMore`.

### Claude Code and Codex without an adapter

A new conversation with Claude Code or Codex uses the program itself when it is on PATH and recent enough (Claude Code 2.1.120, Codex 0.145.0). Every copy on PATH counts, so an old one from another installer does not hide a newer one. Otherwise it uses the ACP adapter. Saving an adapter path in Settings keeps new conversations on that adapter.

- `managementSessions.connection` is written with the launch fence when a conversation begins with its Agent. It never changes afterwards, so a native conversation whose program disappeared fails instead of continuing through an adapter. Older conversations are `acp`. Switching the Agent, or rewinding, begins a new native conversation and decides again.
- `rust/alera-cli/src/management_native` speaks `codex app-server` or `claude -p` with streamed JSON, and presents the ACP vocabulary to `AcpSession`. Chats, dispatching, schedules and approvals therefore have one path and do not know the connection. The translators are plain state machines without input or output; `bridge.rs` owns the process.
- The program does its own sign-in. Alera reads no credentials, calls no model by itself, does not modify the program, and names itself (`clientInfo.name` is `alera`, `CLAUDE_AGENT_SDK_CLIENT_APP` is `alera/<version>`).
- The token of the management MCP travels over stdin, never in the arguments or the environment of the program.
- Both start in the mode the adapters use: Codex in `workspace-write` with automatic review, Claude Code in `auto` unless the person chose a default mode of their own.
- Codex offers its skills and `/compact` as commands. The other commands of `codex-acp` (`/status`, `/review`, `/plan`, `/goal`, `/mcp`, `/rename`, `/logout`) are not offered. Questions that need a form are declined, and Claude Code asks in the chat, or with `alera.ask_user` in the group chat, instead of using `AskUserQuestion`.
- `nativeProblem` in `providers` says why the program cannot be used: `missing`, `outdated`, `broken` (it ends without a version) or `unanswered` (no version in time). It is also in the status of a conversation, and stays there when the conversation uses an adapter instead, so both desktop apps show the reason and what helps. They look again by themselves.
- `unanswered` passes, but the connection of a conversation does not. A new conversation therefore fails then, with that reason, instead of using the adapter from now on. Trying again helps.
- The minimum versions are in `native_program` (`management_acp.rs`). They are the lowest ones that passed `installed_agent_supports_a_whole_chat` (`bot_live_probe.rs`), which starts and resumes a chat, sends messages while it works and while it asks, changes model and effort, and stops a turn.
- `managementAgent.providers` and the status of a conversation report `connection` (`native` or `acp`). A connection test reports `signIn` (`subscription`, `usage` or `provider`) for native connections, which Settings shows. All are additive.
- The version check runs `<program> --version` once for each installed file. This is the only thing that discovery runs.

For live checks set `ALERA_BOT_PROBE` to `claude` or `codex` and run the ignored tests of `bot_live_probe.rs`; `ALERA_BOT_PROBE_ADAPTER=1` compares with the adapter. `tool/debug/test_bot_dispatch_live.py` covers the whole dispatch flow.

Select an installed adapter. The Host only resolves these fixed presets on
absolute PATH entries or an explicit absolute path with the matching preset
filename. No installer is executed automatically. An adapter's initialize
capabilities, not its name, determine support for session/load.

### Explicit ACP adapter diagnostics

Desktop settings can request probeProvider for an exact provider and saved
preferences revision; unsaved executable changes must be saved first.
The Host launches only the resolved preset, using a dedicated private
probe directory. It performs ACP initialize only, advertises the
negotiated protocol and resume/MCP transport capabilities, and requests
child cleanup. It does not create/load a conversation, authenticate,
install adapters, grant permissions, register MCP servers or send a
prompt. Raw errors, initialization payloads and stderr are not exposed.
Only one diagnostic process may run at once, sharing the existing
management process capacity. The Host actor remains responsive; provider
discovery returns checking or a sanitized result tied to the saved
revision, configured path and a resolved launch file stamp (canonical
path, size and modification time). The probe checks the stamp again
after initialization. This detects observed launch-file changes, not
changes to all binaries invoked by a shim. Logical probe completion
is published before notifying the Host, including interruption.
Results are in-memory, not a permanent executable attestation.
Initialization is not proof of
login, session creation, prompt execution or process-tree cleanup.

The current host PATH contains the agy, devin and grok presets. Claude
and Codex CLIs are present, but claude-agent-acp and codex-acp are not on
PATH. No adapter was installed or reconfigured by this change. Both
desktop panels expose explicit Test ACP connection and Refresh test
result controls; mobile cannot start a probe. Pending diagnostics refresh
automatically while Settings is open, approximately every two seconds
for at most 30 reads. These reads never launch an adapter or overwrite
unsaved input; a changed saved preference revision invalidates the
previous snapshot. The latest shared Flutter suite passed 10/10,
including explicit initiation, exact revision, automatic result refresh,
unsaved input retention and stale-revision invalidation.

The initial diagnostics passed 39 CLI/Host and 16 core regression tests.
The opt-in real-host initialize check completed on all five presets:
agy, Devin and Grok negotiated ACP v1 and advertised loadSession.
Devin and Grok advertised HTTP and SSE MCP transports; agy did not.
Claude and Codex ACP adapters remain unavailable on PATH. Direct child
cleanup reported success for the three initialized adapters. A separate
opt-in test creates an isolated native session and requests exact
session/load in a new process, without registering MCP or sending a
prompt. Latest Rust metadata/lifecycle regression, live session
roundtrip, and updated GPUI compile results are pending.

### Opt-in live prompt and MCP acceptance

Checkpoint 40f3a316c records the attention and diagnostic implementation.
Its latest native compile/session roundtrip checks are still required
before release. The next acceptance layer is deliberately a test-only
module, acp_live_acceptance, with an isolated stdio MCP fixture and an
explicitly ignored acp_live_prompt_mcp_acceptance test. It requires an
installed Node executable and provider adapter, and may consume provider
model quota and create diagnostic conversations. The fixture exposes only
diagnostic_ping, accepts empty arguments, and returns a random test token.
No real Alera runtime, inventory, settings, mutation capability or proof
token is connected. ACP permission requests are cancelled rather than
approved. An exact text reply on end_turn, ordered local initialize,
initialized, tools/list and tools/call evidence, and direct-child cleanup
are all required for acceptancePassed. The fixture negotiates a supported
MCP version, rejects tool requests before initialized, validates empty
tool arguments and counts actual UTF-8 bytes against a 64 KiB frame limit.
The marker is integration evidence, not an attestation against a
malicious local adapter. Raw replies, native session IDs and the nonce
are not printed. The prompt deadline is 90 seconds; reply collection is
bounded to 16 KiB. This test is intentionally outside the existing
management_ include-ignored filter: run acp_live_prompt_mcp_acceptance
explicitly with --ignored when the prior session acceptance is resolved.

The standalone Node fixture now passes 11/11 subprocess regression
tests covering negotiation, initialization order, malformed requests,
wrong tool/arguments, exact token, deduplication, invalid UTF-8, oversized
or incomplete frames and out-of-order evidence. The Rust consumer
requires exact ordered markers and rejects foreign or restarted evidence.

Independent temporary Node ACP diagnostics in the ignored build directory
verified all three installed adapters (agy, Devin, Grok): each initialized
ACP, created a session, completed a prompt with end_turn, discovered the
fixture MCP tool, and confirmed direct-child cleanup. Antigravity also
called the tool and returned its exact random token. Grok called the tool
but its final reply did not match the exact token contract. Devin asked
for permission once; the diagnostic refused it, and the provider reported
TOOL_UNAVAILABLE without calling the tool. No permission was granted.
These are independent provider-side observations, not acceptance of the
current Alera Host, full process-tree cleanup, session restoration, or
real management MCP authorization. The Rust acceptance runner now
distinguishes tool execution evidence and exact final-response shape
without logging raw replies.

The previous focused Rust compilation/session roundtrip reached its
30-minute deadline without running the tests. The host had severe
E-drive I/O contention. The queued GPUI cargo check later completed
successfully; it predates the following permission-review changes.

Independent ACP cross-process restoration diagnostics created a fresh
session, asked it to remember a synthetic token, closed the first
adapter process, loaded the original native ID in another process, and
asked for the token without supplying it again. Antigravity and Grok
both replayed the original prompt and reply, then recalled the exact
token. Devin accepted the first prompt and advertised loadSession, but
session/load returned error -32015 after the diagnostic forcibly closed
the first adapter. A subsequent independent Devin diagnostic closed
stdin normally and let the process exit before opening a fresh process.
It then successfully loaded the exact original ID, replayed 11 updates
including the synthetic prompt and answer, and returned the exact
remembered token without receiving it again. Both processes exited
normally and the first load succeeded without retry. This establishes
that graceful exit can avoid the observed failure, not that all -32015
responses have the same cause. No replacement conversation was created.

### Graceful ACP shutdown and exact resume

Established runs now revoke MCP admission, pending permission review
and the current turn immediately on Stop, but queue one Stop command
instead of aborting a running adapter. The driver cancels an active
prompt, closes the ACP stdin pipe, drains stdout without retaining
additional output, and permits up to ten seconds for normal child exit.
Timeout falls back to bounded direct-child termination. The Host
exposes graceful, exitedWithError, forced, or unconfirmed shutdown
outcomes and keeps explicit Stop in the stopping phase until cleanup.
An interrupted turn is still recorded with unknown outcome; no new
prompt or permission is admitted while closing. Uncertain setup and
unavailable control queues retain forced-stop behavior and the existing
durable creation fence. Host shutdown signals all runs before waiting,
with a shared 15-second grace deadline, then bounded history flushes.
This is direct-child handling, not a verified Windows process-tree
shutdown or a guarantee of provider-side persistence.

The shared Classic/mobile and native GPUI panels show the closing
state, disable repeated Stop, and warn when a graceful exit was not
confirmed. Resume always addresses the exact original saved session.
An independent Rust test harness compiled the actual ACP protocol and
transport source against cached dependencies; all 12 tests passed,
including a real local Node subprocess which writes 1 MiB on EOF,
nonzero exit, a bounded forced-stop case, and cancellation of pending
permissions. The shared Flutter suite passed 12/12 including the exact
Stop/Resume identity and forced-exit warning. Earlier Host cargo check
including test sources passed before the graceful-stop changes; current
integrated Host and GPUI verification is still required.

### Native model selection and session controls

For a new session the Host requests Devin Smart (`smart`), Antigravity
Auto (`auto`) or Mistral Vibe Ask (`ask`) only if the adapter advertises the corresponding mode.
It leaves resumed sessions untouched and reports an unconfirmed mode
in the panel. A missing mode never triggers a fallback to bypass.

The model selector uses the adapter's advertised `configOptions`.
Older adapters can supply `models` and accept `session/set_model`.
A native model configuration takes precedence when both are present.
Switching models keeps the same session and draft.

The button below the composer names the model and opens one panel for Agent, model, effort and other options. Choosing another Agent there creates a new session. Right-click a stopped or failed session in
the sidebar to archive it, or long-press on mobile. Show archived sessions
to restore one through the same menu.

### Turn-local native permission review

Actual Devin permission diagnostics showed a request with toolCallId
but without title or rawInput, and five allow_always options. An earlier
tool_call notification for that exact live call supplied both the title
and rawInput. All diagnostic permission requests were cancelled.

The Host now retains a bounded per-turn tool-call review cache (64
identities, 64 KiB per call, 256 KiB total). It uses only the current
native prompt's tool_call / tool_call_update events. Missing permission
details may be filled from the observed matching call; explicit
conflicts, orphan updates, duplicate creation, oversized data and cache
overflow fail closed. The original request options remain authoritative
for the ACP response. The review snapshot exposes all valid native
options, including persistent approval and rejection when explicitly
selected by the operator. Automatic management approval remains limited
to one-time approval for verified Alera MCP calls. Rejecting and
cancelling are always possible. With incomplete details that can still be
read, allowing once is possible after reading them, and allowing for good
is not. Updates that arrive before their call is announced are kept and do
not spoil it. Only details that were missing are added to a pending review;
any other change turns allowing off. A changed
snapshot invalidates the presented choice rather than silently replacing
the details, and the Host rechecks the review and turn before sending a
queued selection. Cancel remains available even if review is incomplete.
Classic, GPUI and mobile display the correlated details and say why an answer
is off. Missing review metadata never authorizes allowing for good.

Each option is addressed by its native option ID. For example, if Devin
offers five different scopes with the same `allow_always` kind, all five
remain distinct. An operator can select exactly one. Changing the evidence
or submitting the choice invalidates further selections for that request.

Live empty-session loading passed for Antigravity and Grok. Devin
returned -32016 after graceful shutdown; Claude and Codex adapters were
unavailable. This is not evidence that nonempty sessions fail to load.
Never replace the original session silently. The new opt-in
acp_live_devin_persisted_owner_restart covers a synthetic prompt,
graceful shutdown, SQLite reopen, new management owner and generation,
exact session identity, replay, recall, and replay deduplication. MCP
is disabled; this is not a full separate Host executable restart.
The actual Devin persisted-owner test passed in 22.38 seconds:
the first prompt completed with an exact synthetic token, shutdown
was graceful, history survived reopening SQLite, a new generation
loaded the same native session, both original messages replayed,
the second prompt recalled the exact token without resupplying it,
and the second graceful shutdown retained exactly two user prompts
without duplicating replay.

The full CLI test relink exceeded its 15-minute job deadline.
A focused rustc harness compiled the same management modules against
the existing real alera_core runtime library, with Windows import
library paths taken from the Cargo build outputs. That harness passed
25 ordinary tests and the explicit Node EOF fixture, plus the live
Devin persisted-owner test. This verifies the management modules and
real SQLite integration; it does not replace a fresh full CLI build.

The focused harness also ran the opt-in real-provider MCP diagnostic.
Antigravity passed initialization, discovery, exactly one fixture call
and exact reply. Grok called the fixture and returned its token with
additional text, so the strict reply contract remains unverified.
Devin initialized and listed the fixture but requested permission;
the diagnostic cancelled it and no fixture call occurred. Claude and
Codex CLI executables exist on the test host, but their ACP adapter
executables were not found on PATH. The successful diagnostic test
harness exit does not mean every provider passed. No live permission
was granted.

Adapter probes now distinguish a verified initialize handshake from
graceful, nonzero, forced and unconfirmed shutdown outcomes. Successful
handshake with abnormal exit is an explicit warning, not a normal
initialize result. The strict live MCP acceptance also requires a
graceful exit. Generation-scoped failureStage and remoteErrorCode
identify failed native loads without guessing the meaning of provider
codes or manufacturing replacement sessions. Classic, GPUI and mobile
show the actual exit reason and retained-history/identical-session retry
guidance. The focused native suite passed 27 ordinary tests and the
Node EOF fixture; Flutter passed 13/13 and analysis reported no issues.
Host and GPUI integrated cargo checks passed before the final probe
grace-period adjustment. A live initialize-only diagnostic first
observed Devin's forced exit with a one-second grace period; increasing
the bounded grace period to ten seconds (matching session shutdown)
and recompiling the focused harness yielded graceful exit for all
three installed ACP adapters: Antigravity, Devin and Grok. No prompt
or session creation was performed by that probe.

Desktop provider discovery distinguishes an unavailable configured path,
an installed CLI without its separate ACP adapter, and a missing adapter.
Settings identify the upstream Claude and Codex ACP packages and retain
explicit saved-path, refresh and probe controls. Alera does not install
or authenticate adapters automatically.
Pinned @agentclientprotocol/claude-agent-acp 0.116.0 and
@agentclientprotocol/codex-acp 2.13.0 were installed only in the ignored
branch test directory with npm --ignore-scripts. Codex reported its
version; Claude's --version timed out. With the existing focused
transport binary and process-local npm PATH, both new adapters reached
the initialize timeout. Antigravity, Devin and Grok initialized and
exited gracefully. Do not equate installed packages with working ACP.
Flutter 13/13 and analysis passed; GPUI cargo check passed. The latest
focused native rebuild and full Host cargo check reached their
deadlines; the new discovery Rust tests need verification.
No new production build or publication is claimed.

### Native turn observations (Codex first)

Delivery and task observations are independent. For a reviewed Codex
message, the Host requires an actual writer submit marker, an exact
matching UserPromptSubmit within 45 seconds, the same live PTY, workspace,
tab and conversation activation, verified native session and turn UUIDs,
and the same physical rollout source. A successful writer acknowledgment
must also be recorded; hooks received before acknowledgment are buffered.
A matching Stop must identify that exact turn and source. Competing input,
ownership changes or unrelated prompts invalidate correlation. The observer
remembers 32 recent native turns per terminal and bounds the observation
window to 24 hours. It is not reconstructed or replayed after restart.
A Stop indicates that a turn ended, not that the requested work succeeded.
Providers or hooks lacking the required identity remain delivery-only;
unreported external input can still prevent causal verification.

Native evidence is appended to the exact delivered SQLite receipt without
changing its delivery status. A final observation cannot be replaced by
a different turn or report. Only the matched Stop's own last_agent_message
can supply a bounded 4 KiB untrusted report excerpt. The current management
generation may read that exact observation using alera.get_action_status.
Historical summaries contain observation status, times and report
availability, not the report text or native paths. Classic, GPUI and
mobile distinguish start observed, turn ended, interrupted and not
observed. Commit b7359da96 passed 38 focused CLI/Host tests and 15 core
tests (including native Hook fixture and SQLite evidence), plus six shared
Flutter Widget tests and static analysis.
