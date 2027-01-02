# Global Management Agent: Requests And Management MCP

## Desktop request contract

The following RPCs require an authenticated local app-role Host connection.
The local OS user remains the trust boundary; app-role selection is not an
OS-level sandbox. Mobile/relay/CLI management conversation control is not yet
enabled. The following payloads are JSON objects.

- `managementAgent.status`: empty payload. Returns phase, generation,
  provider, native sessionId, loadSession, turnId, latestCursor, firstCursor,
  permissions, reviewed action receipts and MCP discovery state. Initial phase is stopped with no
  generation. mcpConnected indicates authenticated tool discovery during this
  live generation, not a continuously checked transport heartbeat.
- `managementAgent.start`: provider, optional executable, optional
  resumeSessionId, optional mcpEnabled (default true). The response admits
  startup, not completion. Wait for ready/failed. The dedicated cwd is created
  under the runtime directory; no active coding workspace is selected.
- `managementAgent.events`: generation, afterCursor (default 0), limit
  (default 64, 1..256). Returns ordered items with cursor and event,
  nextCursor, latestCursor, firstCursor, hasMore and historyGap. A generation
  change resets cursors. On historyGap, show an explicit missing-history
  indicator; do not pretend the retained log is complete.
- `managementAgent.prompt`: generation, text (nonempty, at most 64 KiB
  UTF-8). Accepted response returns turnId; only one prompt can be queued or
  running. Completion is a matching promptFinished or promptRejected event.
- `managementAgent.cancel`: generation and exact turnId. Cancelling is not
  completion; wait for the matching turn result. The Host ends the connection
  if the adapter does not settle a cancellation within the bounded timeout.
- `managementAgent.permission`: generation, turnId, permissionKey, optional
  optionId. Null optionId means cancelled; choose only a displayed ACP option.
  The Host rejects stale keys, duplicate answers, unknown options and answers
  from a cancelled turn. Pending permissions appear in status even if a
  preceding permission event is no longer retained.
- `managementAgent.stop`: generation. Explicitly stops that generation,
  revokes its management capability immediately and aborts its process task.
- `managementAgent.actionDecision`: generation, originating turnId, actionId
  and explicit approved boolean. Only a local app-role client can decide.
  The request cannot replace any reviewed action fields. Decisions consume
  a proposal exactly once; the receipt distinguishes applied, failed,
  uncertain and declined. Normal end_turn allows a pending proposal to be
  decided while idle; a new prompt, cancellation, abnormal end or stop
  invalidates pending proposals. Pending proposals expire after five minutes.

The event kinds are userPrompt, update (ACP session/update payload, replay
flag during load), permission, permissionAnswered, permissionCancelled,
promptFinished, promptRejected, managementActionResult, and omitted. Events are retained in memory
with a byte/count cap and are not durable yet. The UI should poll only while
needed, reuse the cursor, drain hasMore pages, and render text and structured
ACP tool events without parsing terminal output.

## Management MCP

A tool that fails says why (`management_mcp_errors.rs`): the sentence the Host refused with, that Alera could not be reached and nothing was asked, or that it did not answer and the request may have been carried out. Errors of the database, of files and of other programs are not passed on, and known secrets are masked.

The Host injects a separate stdio MCP server using its own binary and a
generation-bound, ephemeral capability. Only a local CLI connection presenting
the live capability can discover or call its catalog. The capability is never
included in UI status or arguments provided to the CLI process command line.
It is revoked when the generation is stopped or exits.

**Which tools a conversation gets** (`management_tool_access.rs`). `tools/list` only names what the conversation can use: an ordinary one, one with a Bot, and one of the lead get different lists, and what shows or asks something in the group chat is only listed in the conversations of the group chat. One table sorts every tool, and a test fails for one that is not in it. The same table is checked again when a tool is used, so the list is never the protection. The order is fixed, so the list does not change without need. When a Bot becomes the lead or stops being it, its Agent gets the other list between two turns (`management_agent/newer_tools.rs`). Work the lead gave to a Bot is a state of one turn and changes no list; its tools that hand work on are refused when used.

**The editor assistant** has one tool, `alera.propose_edit`, and the server beside its Agent refuses every other, also those it carries out itself. This is for Claude Code; Devin as editor assistant gets no server at all and answers in JSON. See `docs/chat-editor-context-20261231.md`.

**What an Agent knows before it searches for a tool** (`management_mcp_guide.rs`). Most Agents see only the names of the tools and the instructions of the server at first. The instructions say in at most 512 characters what the tools are for and name only what this kind of conversation can use, which the Host tells the server with `ALERA_MANAGEMENT_MCP_CALLER`. The six tools a Bot uses most and `alera.propose_edit` have `_meta` with `anthropic/alwaysLoad`, so Claude Code has them without a search. Only Claude Code gets that mark (`ALERA_MANAGEMENT_MCP_LOADS_FIRST`), because no other program is known to read it. The reasons and numbers are in `docs/tool-loading-evaluation-20261231.md`.

Inventory tools:

- alera.list_projects
- alera.list_workspaces (optional projectId and includeArchived)
- alera.list_tabs (required exact active workspaceId; persisted tabs only)
- alera.list_terminals (optional workspaceId; live metadata, no output)
- alera.list_agent_profiles (public identity, provider, launch mode and revision;
  no configured command or private prompt)

All five accept query, limit and afterId for bounded projection/pagination.
They do not call the generic Host dispatcher, impersonate a terminal agent,
read arbitrary files or execute commands. Existing terminal-backed MCP
remains unchanged.

`alera.branch_favorites` (`branch_favorites_tool.rs`) shows, adds and removes the favorite branches of a registered project, for every conversation. It uses the one list of the Host that the Git Graph and the branch lists show. It writes only over the list it just read and tries again when the user changed a star meanwhile. A branch to add must exist, and one unknown name changes nothing. Every change sends `gitFavoritesChanged`, which desktop, phone and web follow, while GPUI reads the list every few seconds. Remote branches are kept as `origin/topic`, as all apps do now. GPUI used to write `refs/remotes/origin/topic`; GPUI and the tool take both as one favorite and remove both, and stored names are not rewritten. A local branch called `origin/topic` keeps the short name for itself, so its remote namesake needs the full one. Nested repositories of a folder project are not covered.

`alera.list_agent_quotas` is read-only and takes no arguments. It lists every
Agent that can be given work, with each quota period, the remaining share,
the reset time and when the figure was read. A missing figure says why and
is not a guessed number. It uses the same Host snapshot and the same
15-minute cache as the desktop quota view, including while the desktop app
is closed, and it does not start a second fetcher. The reply, the log and
errors carry no account email, token or other secret. When readings of the same period are at least a minute apart, the Host estimates how long the current pace would last for each period on its own (including amount-only balances without a percent limit): each period's `pace` carries `estimate: true`, `status`, `runsOutAt`, `estimatedRemainingMs`, `limitedBy` (`pace` or `reset`), and when a reset time is known, `resetsInMs` and `runsOutBeforeReset`. The Agent row summarizes the earliest period with `soonestRunsOutAt`, `estimatedRemainingMs`, `soonestPeriod`, `soonestLimitedBy`, `paceIsEstimate: true`, and `hasInsufficientPeriods: true` when another period lacks enough history. The pace is a mean over the readings since the last reset in which recent ones count more. The readings are stored in the runtime database and never exposed, and a value that did not change adds no row. Too little history, a past reset with quota left, or a negative usage delta reports `status: "insufficient"` with a reason.
A row with a weekly limit also has a `plan` for using it up until its reset, and the lead is reminded of a quota that would be lost. `howToUse` beside `agents` says how to use the plan. See [Using Up A Weekly Quota](agent-quotas.md#using-up-a-weekly-quota).
`agent_quota_verdict` in `dispatch_reading.rs` is the exhaustion judgment a
later automatic switch can reuse: each period is tagged with `scope`
(`blocking`, `model` or `extra`) and `exhausted`. On one account row, any
exhausted `blocking` period marks the row `exhausted` with the latest reset
time among those exhausted blocking periods; across multiple accounts,
`agent_quota_verdict` picks the earliest recovery. Model-specific limits
(Claude model buckets, Antigravity model groups, Cursor `Auto`/`API`) never
mark the whole Agent exhausted on their own, and paid extra usage or credit
balances (`Extra Usage`, Codex credits) never exhaust plan quota at 0 and
return `unknown` with a reason when plan quota is exhausted while extra
balance remains or is unknown. `unknown`, a stale reading and an estimate
do not count as exhaustion. This tool does not change
`aleraTerminalHostProtocolVersion`.

Lead key-sending tools (`alera.read_terminal_screen`, `alera.send_agent_keys`)
are lead-only: `alera.read_terminal_screen` (read-only) returns the rendered
text screen (not raw ANSI) from `vt100`, a `screenId` that ignores animations
and elapsed timers, and a fail-closed `classification` (`menu`, `dismissOnly`,
`permission`, or `restricted`). `alera.send_agent_keys` accepts 1-16 keys
(`Esc`, `Enter`, `Tab`, `Shift+Tab`, arrow keys, `Backspace`, `Space`, a single
printable character or digit, or `Ctrl+<a-z>`), verifies `screenId` matches
the live screen (returning `sent: false` with the new screen if it changed),
refuses permission approvals, hooks review, ambiguous confirmations, sign-in,
and billing/upgrade confirmations (allowing only `Esc` or `Ctrl+c` to dismiss
quota menus that mention billing/upgrade), and allows folder trust/add-folder
prompts only when every visible path lies inside a registered project or
worktree. A trust question that `folder_trust_prompt.rs` knows word for word is
judged by its own folder only, whatever the task text above it says. Each sent key sequence posts a redacted note in the group chat with
the Agent, keys, and reason, and returns the post-key screen.

Settings and reviewed actions:

- alera.list_settings (query/limit) and alera.get_setting (exact path) read
  49 explicitly reviewed shared desktop settings. Values and saved status
  come from the RuntimeStore, not invented defaults. Destructive confirmations,
  credentials, private endpoints, permission changes, and history-retention
  changes cannot be written through this surface.
- alera.propose_settings accepts up to 12 distinct path/value edits. The Host
  captures actual old values, skips no-ops, validates types and presents the
  immutable diff for approval. Approval uses the existing all-or-nothing
  shared-settings CAS transaction, verifies stored readback and broadcasts
  runtimeSettingsChanged. Stored success is not a desktop rendering ACK.
- alera.propose_open_terminal accepts an exact registered active workspace;
  the Host snapshots its identity and uses existing default-shell creation
  only after approval and scope revalidation.
- alera.propose_resume_session accepts the opaque Claude/Codex accountId
  returned by management history search, plus exact project,
  workspace, profile and canonical provider session UUID. Approval verifies
  the original native source and profile revision, reuses the existing
  history-resume path and avoids duplicate existing tabs. A running new PTY
  does not prove the Agent has finished resuming, and no prompt is injected.
- alera.get_action_status reads the exact generation-bound action receipt.
- alera.propose_agent_message proposes 1-4096 bytes of text for an exact
  running Agent Terminal (workspace, tab and handle). The Host captures
  the PTY instance, verified provider, conversation activation ID and idle
  epoch; approval rechecks all of them and workspace mutation admission.
  It rejects waiting, working, transferred or unverified Agents, and shares
  the existing mobile one-instruction-per-idle-epoch guard. The Host queues
  one bracketed paste with its adjacent deferred submit. It never accepts
  raw terminal control sequences or direct arbitrary shell input.
  A queued receipt is not delivery. Only the original PTY writer's exact
  acknowledgment changes it to delivered, which is not Agent task completion.
  Failed writes, replaced PTYs or missing acknowledgment (60 seconds) leave
  an uncertain result; no automatic replay. Review cards display the exact
  target and full text, including on explicitly authorized mobile Review
  devices. Mobile durable and incremental transcript events retain action
  status only; complete review details are confined to the live review
  surface. Added Host queue/receipt and Flutter review regression coverage.
  The preceding focused Host/core suite passed 35+14 tests, including
  history lookup, cross-device review, writer revocation and durable
  receipt restart. Updated native GPUI acceptance remains pending.
  A revocable 15-second writer permit now checks the observed idle epoch
  immediately before paste and again before the delayed submit. Agent
  presence changes, competing normal input/interrupts/pulses, orchestration
  writes and worktree transfer revoke the permit. Revocation does not poison
  the underlying PTY writer. If paste has already occurred, its contents
  may remain in the target; never automatically clear or submit them.
  This fences observed Host events, not an external Agent state change
  that has not been reported to the Host.
- alera.propose_terminal_input is the shared input entry point for an exact
  registered workspace, terminal tab and live PTY handle. For an ordinary
  shell or custom Agent it accepts bounded single-line literal text, explicit
  Enter (with or without text), or the Host-selected interrupt. A recognized
  Agent's nonempty submit routes to the existing verified idle Agent message
  action; known Agents cannot use raw partial typing or a standalone Enter
  to bypass their idle/approval gate. A recognized Agent interrupt requires
  verified provider identity and the captured observed state.
  The Host revalidates the workspace, persisted tab, PTY instance, input
  ownership and any observed Agent state before admitting the operation.
  Transferred terminals, mobile-owned drivers, conflicting deliveries and
  replaced PTYs are refused. Generic input shares the revocable writer and
  immutable management action receipt; direct/manual approval follows the
  existing Management preference. No arbitrary escape sequences, implicit
  multiline shell execution or automatic retry are accepted. A custom
  process without a Hook has no verified idle state: inspect its output
  before typing. Delivery is not command or Agent task success.
- alera.read_terminal_output reads a bounded UTF-8 cursor page from the exact
  registered live Terminal, including ordinary shells and custom Agents. It
  returns untrusted text and cursor/instance metadata, never claims task
  success, and does not claim the Terminal input driver.
- What a Bot reads of a Terminal with `alera.read_terminal_output`, `alera.read_agent_output` or `alera.read_tab` is cleaned in the MCP process (`terminal_output_cleaning.rs`), so a long page never blocks the Host. Control codes, earlier states of a progress line, repeated lines and rules are removed. Output that draws a screen becomes the lines that are gone, each once, and then the screen as it is at the end. More than 4096 bytes are cut to the start, the end and every line that looks like an error, result, question, confirmation or limit, with one line before and five after it. The answer has `cleaned`, and `note` says how much is missing and how to get it. `raw=true` returns the original, up to 8192 bytes a page, for as long as the scrollback holds it. Cleaned pages of `alera.read_terminal_output` may cover up to 32768 bytes. The same shared tools of an Agent in a Terminal are not changed.
- `alera.list_assignments` with `overview=true` is the short status check (`bot_status_overview.rs`): state, Agent, worktree, last action, `waitsForUser`, quota pause and the first 200 characters of the last words of each open work, then open questions, waiting approvals and the quota left. A text that was already given is replaced by `lastWordsSameAs`. It reads only the quota cache and never starts a lookup, so `quotaNote` says when the figures are missing or old. Work that has not ended has its `workspaceId` and `tabId`, and `handle` only when it differs from `tabId`. The full report is not in it; `alera.get_assignment` still gives that.
- Pi's managed status extension reports explicit initial input readiness
  only with an interactive terminal, a configured model, an idle run and no
  queued messages. A blocking extension UI prompt reports waiting; normal
  input admission resumes only on a subsequent ready observation. Older
  hooks without readiness evidence do not mark a new session idle.
  Classic and the Rust Host share these normalization rules. The isolated
  Windows conformance exercises the actual Pi 1.10.0 TUI, production status
  extension, first verified agentMessage, exact loopback model request,
  settled Hook, a timed real UI confirmation that refuses both a Prompt and
  standalone Enter while waiting and recovers after cancellation, and
  return to the original shell. A local deterministic
  model fixture does not establish production account or provider health.
- alera.search_agent_sessions searches existing bounded Claude/Codex
  history through the local FTS index (up to 20 matches; optional project,
  worktree, provider and account filters). Desktop users must explicitly
  enable historySearchEnabled in Management Agent preferences, disabled
  by default. The configured ACP agent may receive bounded historical
  titles and exact identities, never full transcripts or native file paths.
  Titles are untrusted metadata. Scan work is deferred outside the Host
  actor. Consent revision and the exact live generation/turn are rechecked
  before delivery, and changed worktree identities are excluded. Resume
  still requires a separate reviewed action and native source verification.
  Both search and resume use provider-bound opaque account IDs with a
  configured display label; the Host resolves an ID to exactly one
  configured native account. Raw configuration directory identifiers
  remain internal and are excluded from serialized review receipts.
  Ambiguous or missing accounts fail closed. The new on-disk fixture tests
  search against isolated Codex histories, FTS reuse, foreign account/CWD
  exclusion, original-source lookup and removal, and consent revocation.
  The preceding focused Rust suite passed the scoped native-history
  index, account exclusion, source verification and removal fixture.

Pending proposals remain in a bounded in-memory ledger. Named management
sessions now require a committed SQLite action claim before admitting any
approved effect. The durable ledger retains up to 128 receipts per session
with a 32 KiB maximum individual record. The exact generation, turn, action
and immutable reviewed payload are checked on settlement. Historical queued
or applying records without the original live generation are presented as
uncertain, never restored as approvals or replayed. The original writer may
still settle its own late acknowledgment. Status queries expose up to 16
read-only recent summaries without raw reviewed content; all three panels
display these separately from current approval cards. The interim unscoped
test path has no named receipt persistence. The preceding Rust receipt
store and writer regressions passed; the shared Flutter analysis and six
Widget tests pass, including restart
summary rendering without stale approvals. Proposal creation is not
execution; MCP cannot approve its own requests via the management route.
The local OS user remains the trust boundary; these checks are not a sandbox
for a local provider executable. If an operation has an uncertain receipt,
inspect the actual state before creating another proposal.

### Historical receipt archive

The session status advertises receiptArchiveVersion: 1. The authenticated
desktop and explicitly permitted mobile read-only route actionReceipts
requires a canonical managementSessionId, an optional exact actionId or
exclusive beforeActionId cursor, and a page limit of 1-32 (default 16).
Both clients load pages only on request. Rows are ordered by immutable
createdAt and actionId, with a dedicated SQLite index; late delivery or
task-observation updates cannot move a record between pages. Missing or
pruned cursors return cursorExpired rather than skipping to another
session or silently restarting. Exact lookup cannot retrieve another
session's receipt. The result uses the redacted summary projection only:
no full historical instruction, setting values, report text or native
transcript paths, and no historical approval buttons. Classic/mobile and
native GPUI provide newest/newer/older and exact Action ID lookup, reset
the archive on session changes and do not restore old action admission.
Commit 6d96b76d9 passed 54 focused Rust tests, seven shared Flutter
tests and the native GPUI cargo check.

### Global Management Agent attention

The compact attention RPC is a read-only, authenticated desktop/mobile
surface. It reports pending approval counts and exact named session IDs,
plus up to 32 recently updated durable action outcomes from non-archived
sessions. A global updatedAt/actionId index supports the bounded query.
No transcript, native provider identity, instruction, reviewed setting
value or report text is returned. A native turn end is not task success.
The mobile capability mobileManagementAttentionV1 gates the entry's
additional foreground polling, with the original paired-device and
Host access checks still enforced. The mobile Sheet's narrow route
allowlist also includes the historical actionReceipts read.

Classic, GPUI and mobile entries can poll attention without opening a
conversation or loading its history. The shared Flutter monitor suspends
polling outside the foreground/current route; GPUI polls while its
Management Agent entity is retained by the running Workbench. Both poll
about every three seconds, single-flight, and suppress stale counts on
failed reads. The first valid snapshot is a baseline, not a notification
replay. A changed delivery/result or observed native turn end is counted
once per action, with bounded per-client seen/unread state. The entry
opens the exact pending session first, then an unread result session,
and acknowledges local result indicators for the chosen session. Host
changes discard previous client notification state. These are in-app
indicators, not OS push notifications or a durable unread queue. A bounded
recent snapshot cannot guarantee delivery of every intervening outcome;
the historical receipt archive remains the authoritative read surface.
The attention increment passed 54 focused Rust tests and 9/9 shared
Flutter tests (including baseline, deduplication, exact navigation and
invalid snapshot tests). The attention and initial diagnostic GPUI cargo
check also passed.
