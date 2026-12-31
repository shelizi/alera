# Global Management Agent: Apps And Remaining Work

### Tool details, attachments, rewind and forks

A session view with `chatVersion` 1 supports everything below. All of it is additive.

- `live.commands`, `live.plan`, `live.usage` and `live.imagesSupported` carry what the Agent last reported. Null means it reported nothing.
- Tool updates carry `files` with a path and line counts. `agent_thought_chunk` text is saved like answers.
- managementAgent.toolDetail: managementSessionId, generation and toolCallId. Returns input, output, `truncated` and one unified patch per file, or null. Details are bounded per call and to 24 MB per session, oldest first.
- managementAgent.prompt: optional attachments, at most 10, each a `path` (desktop clients only) or the `id` of an upload. The text may then be empty.
- managementAgent.uploadAttachment: uploadId, name, offset and base64 data in parts of at most 512 KiB, 10 MB per file. Parts must arrive in order.
- managementAgent.attachmentContent: `ref`, `offset` (0 when missing) and exactly one of `messageId` (group chat) or `managementSessionId`. Returns name, size, offset, base64 data of at most 512 KiB, and `next`, the offset of the following part or null. Only a file recorded with that message or conversation is read, up to 25 MB, beside the Host. A folder, a file that is gone, is too large or changed since its first part was read is refused with a sentence for the user. A `path` is never accepted. `room.features` names it `attachmentContent`, and an attachment with a `ref` can be read.
- managementAgent.rewindSession: expectedRevision plus the generation and cursor of a user prompt. It removes that prompt and everything after it, raises `historyEpoch` in the record and is refused while a turn runs. A client that sees a new epoch drops its cached transcript.
- managementAgent.forkBotSession: sourceSessionId, a caller-generated managementSessionId, title and optionally the place of a user prompt. The new session gets the history before that prompt, or all of it.

Paired phones need at least read-only access for toolDetail and attachmentContent, and control access for the rest.

## Native GPUI management panel

- The bottom-right status bar opens a native GPUI entity independently of
  the active workspace. Compact and expanded dimensions match Classic
  (400 x 520 and 900 x 760, clamped to the viewport). The expanded layout
  has a searchable session sidebar; the compact layout has a session picker.
- The dedicated hidden native-management-bridge CLI command uses the
  authenticated local App connection and bounded newline JSON envelopes.
  Only explicitly allowlisted named management requests are forwarded. The
  list is the request table of the Host (`server/request_table/`), which also
  holds the fields and how long to wait.
  Live controls require canonical session and generation UUIDs; arbitrary
  Host RPCs, the interim unscoped start, arbitrary shell commands and
  caller-supplied native resume IDs are rejected. The relay never starts a
  Host, and failures are not automatically retried. A request outside its
  allowlist is refused alone; only a broken or replayed envelope ends the
  relay. The room requests share the rows of the phone; a test names what
  only a phone may send.
- GPUI holds one lazy persistent relay per opened Workbench panel; polling
  is dormant when the panel is collapsed. Background requests use a bounded
  response frame and deadlines. Scope/selection epochs reject stale UI
  results. A failed request drops the relay so a later read can reconnect.
- The UI-independent Rust cache uses up to four session caches with 4096
  events or 4 MiB of serialized data per cache. It merges latest-first
  durable pages, older pages and incremental live events by exact
  generation/cursor. The panel retains separate drafts and scroll handles,
  with explicit warnings for uncertain prompt and creation results.
- The panel contains create/rename/pin/archive, default Agent preferences,
  adapter paths, start/resume/stop, prompt/cancel, history paging and live
  permission and action review controls. Approval is disabled when complete
  review details are unavailable. The Host remains the authority for
  action admission and receipts. No Terminal fallback is introduced.
- Four headless GPUI management cache/relay tests and the native Cargo check
  pass. Pointer/keyboard/IME, viewport, process cleanup and end-to-end Host/provider
  acceptance remain required. Collapsed-dock unread badges and notifications
  are not implemented yet.

## Mobile management center

Mobile is a first-class client of the same Host-owned multi-session registry,
not a separate ACP runtime. Classic, GPUI and mobile share persistent session
IDs, conversation history, live status, permissions and action receipts.
No provider credential, adapter executable or management MCP capability needs
to be copied onto the phone.

- The global Host bottom bar opens the Management Agent sheet at the full
  available height, with a control for a compact one (72%, but full height
  above a keyboard). On a phone its buttons share the row of the conversation
  and the status line appears only when something needs attention; expanded tablet layouts use a searchable two-pane session/conversation
  view. The compact selector includes a search dialog. Closing the sheet
  does not send stop or cancel to the Host.
- Provide session selection, creation, rename, pin, search and archive;
  show provider, execution status, unread changes and pending approval counts.
  Retain independent drafts, scroll positions and selected sessions per
  device. Session selection and panel expansion are local UI preferences,
  not global commands that switch another device's view.
- Desktop Management Agent settings now persist a machine-local
  mobileAccess policy with four levels: disabled (default), readOnly,
  control and review. It applies to existing authenticated paired/relay
  devices on this Host; it is not a per-device grant or cloud-synced
  preference. Each mobile management request checks the current device
  identity and policy. The review level additionally permits explicit
  approval/decline of immutable action and ACP permission requests.
  The phone cannot change this policy, adapter paths, executable or native
  resume identity, or invoke managementMcp.*. New mobile sessions cannot
  enable MCP beyond the saved Host default.
- A question about access (`mobile.management.access`) is answered by `AccessDesk` (`management_access_desk.rs`) where the connection is read, not in the queue of the Host, because a request there can wait up to 15 seconds for the database and clients give up after ten. It reads the settings and the paired device itself. Only when that takes longer than two seconds does it answer with the newest settings this Host read or saved, and only to a device that was confirmed on the same connection. Installed Agents come from the last search, which is repeated in the background. The answer never permits anything: every other request still checks device and policy in the database.
- Capability `mobileManagementAccessEventsV1`: saving the settings, or finding other Agents, sends `managementAccessChanged` without content to every phone and browser that signed in, and they ask again at once. With it they otherwise ask every 45 seconds, and every 3 seconds as long as the last question has no answer. Without it they ask every 3 seconds as before. Revoking a device ends its connections.
- Capability mobileManagementAgentV1 advertises the surface. The access
  response exposes only the management policy and safe provider choices.
  Mobile session views omit the native provider session ID. Below review
  level, full pending action and permission payloads are omitted. Live event
  projection omits native replay and paths of attachments while preserving
  cursors. Tool details are read with toolDetail.
- Allow mobile prompts, streamed replies, cancellation, settings review and
  authorized management actions. The Host remains the sole owner of process
  lifecycle and action admission. Duplicate submissions, stale generations
  and concurrent desktop/mobile decisions must be rejected or reconciled
  with the authoritative receipt, never executed twice.
- The alera_management pure Dart package and alera_management_ui Flutter
  package are now shared by Classic and mobile. Reuse incremental cursor-based delivery, bounded local caches and lazy
  loading of historical messages. Display cached history immediately and
  fetch only missing events after reconnect. Keep separate cache partitions
  for Host identity and management session. If retained events have a gap,
  reconcile from persisted history or clearly mark unavailable history.
- Backgrounding, disconnecting or switching tabs/Hosts on mobile must not stop
  a running management session. Reconnect to the same Host and exact session;
  never silently create another ACP conversation or replay an uncertain
  command or approval. Per-Host memory retains drafts and history during
  sheet collapse and reconnect; it is cleared on identity change or denied
  access. The phone does not persist conversation content to disk in this
  increment. Submission and mutation require a live authenticated connection.
- Reuse the existing notification mechanism for completed tasks, errors and
  pending approvals where available. Avoid duplicate notifications and
  sensitive message contents on the lock screen by default. Notifications
  should navigate to the exact Host/session, with fresh authorization before
  approving anything.
- Current shared Flutter analysis and three widget cases pass: read-only
  controls, scoped submission/draft retention/offline cache, and 320dp
  at 125% text size plus expanded tablet layout. Full mobile integration
  analysis, updated Host authorization tests and device acceptance still
  need confirmation. Remaining acceptance includes swipe/back
  navigation, immediate cached reopening, incremental reconnect, cross-device
  session visibility, independent drafts, duplicate approval rejection,
  stale-Host rejection and background/foreground recovery.

## Remaining work

1. Verify the real adapter discovery and session/new/load with Claude, Codex,
   agy, Devin and Grok. Install or select explicit adapter versions as needed.
2. Validate the implemented multi-session registry, native session binding,
   bounded SQLite checkpoints and cursor-based history. Complete durable
   action receipts, crash recovery and lifecycle acceptance. Default
   provider, local adapter paths and MCP preference are persisted.
3. Verify the implemented Classic, GPUI and mobile named-session panels,
   including actual device/Host reconnect, cross-device decisions and
   reviewed settings/Terminal actions. Add collapsed unread notifications.
4. Verify the new scoped history search; add verified live Terminal input, agent message delivery,
   and command execution/completion tracking. Validate real Terminal and
   history-resume integration; do not equate startup with conversation readiness.
5. Validate process-tree cleanup, restart/recovery and provider-specific
   permission behavior. No compatibility fallback.
