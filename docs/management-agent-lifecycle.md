# Global Management Agent: Lifecycle And Sessions

## Scope

One Runtime Host owns independently addressed management conversations.
The named-session backend permits at most four occupied ACP processes,
including the interim unscoped Classic conversation. Conversations are
independent of Project, Workspace, worktree, terminal tab and desktop window.
Classic, GPUI and mobile must use the same Host-owned session registry.
Closing a panel does not stop a conversation. A normal Host shutdown/restart
is blocked while a management agent is active.

This increment exposes management inventory and reviewed settings, terminal
creation and exact historical resume proposals. Only an authenticated desktop
decision may apply a proposal. Shell command execution and Agent steering are
not yet exposed. No terminal compatibility mode is implemented. ACP client
filesystem/terminal capabilities are disabled.

## Automatic lifecycle

Desktop and mobile panels have no Start, Stop or Resume. A conversation is durable, its ACP process is not:

- The Agent starts when someone begins to write or sends a message. Browsing a conversation starts nothing. After a failure the panel offers Try Again.
- An Agent that has been idle for ten minutes is closed, and the exact conversation is loaded again with the next message. A turn, a pending approval, a pending configuration change or unsaved history keeps it open. An adapter without session/load is never closed this way.
- When all four slots are taken, the least recently used idle Agent makes room. If none is idle, the request is refused.
- Archiving a conversation closes its idle Agent first and is refused during a turn.
- Explicit model and mode choices are remembered under `management-agent-choices` in the runtime directory and applied again after a load, if the adapter still offers them.

`managementAgent.setSessionInstructions` (desktop only: `managementSessionId`, `botId`, `name`, `purpose`) writes the instructions of a Bot. Its conversations run in `bots/{botId}` of the runtime directory, because Agents may only write inside the folder they run in and all chats of a Bot share one `MEMORY.md`. A conversation that ran before it belonged to a Bot keeps the folder it is stored under. When the text changed, an idle Agent that started earlier is closed, so that it loads the new instructions. The verb is additive and does not change the protocol version.

A status contains `turnElapsedMs` while a turn exists and `null` otherwise, and `promptFinished` events contain `elapsedMs`. Both are additive: clients of an older Host show the finished turn without its duration.

Bots live in the Host. `bots` returns `{revision, bots, schedules}` and `saveBots` replaces the Bots when `expectedRevision` matches, otherwise it fails with `management_bots_revision_conflict`. `createBotSession` creates a chat reserved by a Bot together with its instructions. `saveBotSchedule`, `deleteBotSchedule` and `runBotSchedule` return the whole document, and a schedule never changes `revision`. `switchAgent` continues a stopped or idle chat with another Agent. The next message brings a summary made by the Host (open workers with their reports and the last messages) and points at a file with the whole conversation. The model and mode chosen for each Agent are kept per chat and come back when it is chosen again. What each Agent offers to choose from is remembered in `management-agent-options` when it runs (`known_options.rs`), so `roomLeadOptions` can list the models of the lead and `setRoomLeadOption` can choose one while its Agent is not running. With `load: true` an Agent that never ran is started without a message. Changing the Agent and taking a message back give the provider session up, so the Host allows it one second to close instead of ten. Every change is announced with `managementBotsChanged`. The same methods exist under `mobile.management.` and are advertised to phones as `mobileManagementBotsV1`. All of this is additive.

### Bots Outlive The Host

A conversation goes on when the Host process is replaced or crashes. Its program is a child of a small process of its own, the Worker (`alera __alera-bot-worker`, `rust/alera-cli/src/bot_worker.rs`), and not of the Host.

- The Worker does not understand what it carries. It holds the numbered lines of the program that the Host has not finished with, and a snapshot only the Host can read. The Host changes both with one `Commit`, which also carries what the Agent is told, so a Host that ends at any moment loses nothing and repeats nothing towards the Agent. Everything that knows the vendor stays in the Host, so a new version also uses its new translation.
- The snapshot (`management_native/ledger.rs`, `management_agent/keeping.rs`) holds the turn, waiting messages, open questions, reviewed actions, the model choice and events not saved yet. The generation stays the same, so apps and the management MCP do not see another conversation. It has a format number. A Host that cannot read it closes the program, and the conversation opens again with its next message.
- At startup the Host takes over the Bots before it delivers messages or wakes. A question is never answered by the interruption: it is shown again, also when an answer was clicked but not sent. An action that was being applied becomes `uncertain`.
- What a Bot got is then compared with what was written down (`bot_takeover.rs`), because the snapshot leaves together with every input. A message of the group chat or a notice that was `sending` goes on as delivered, or is queued again when it never arrived. A scheduled run is followed until its turn ends. What a Bot that did not go on got, a message taken back at that moment, and one to a Terminal stay `uncertain`.
- `serve-management` waits up to 45 seconds for the next Host. When a Host ended after a request was sent, only tools marked as read-only are asked again. For any other the Agent is told that the outcome is unknown.
- Without a Host, an idle program ends after 30 minutes and a working one after two hours without output. 64 MiB of unread output make the program wait; nothing is dropped.
- Every deliberate end still ends the program: closing the conversation, a normal Host stop or restart, and the idle limit above. The registry `bot-workers` in the runtime directory holds process ids, port and a token for the Worker, private to the user. The snapshot, which contains the management MCP token, is only in memory.
- A Bot that outlived an update still runs the MCP server of the earlier version and asked for its list of tools only once. The snapshot names the tools a Bot has (`management_agent/newer_tools.rs`), and one that has others than this Host, or was started before that was written down, gets the new ones once. Claude Code exchanges the server between two turns with `mcp_set_servers`: its program, conversation, background work and waiting messages stay. When the new server does not start, the earlier one is started again and the group chat says so. Only when that fails too is the program closed while idle and the same conversation opened again.
- Any other program has to open its conversation again for new tools. That happens after five minutes without activity, also to the lead, never during a turn, a question or an action, and only when the program can be found and can load its conversation. Otherwise it goes on with its earlier tools and the group chat says so. Alera cannot see work such a program left running in the background.
- Different tools change the beginning of what the model reads, so its prompt cache may have to be written again once. A Host with the same version and tools changes nothing.
- `ALERA_BOT_WORKER_PROCESS=0` starts programs as children of the Host again. Probes, Vibe account reading and the unscoped conversation always do.

## Multi-session backend and client contract

The named-session backend now has persistent local SQLite metadata and a
bounded live-run registry. Classic now uses the explicit named-session
contract, with compact selection and an expanded searchable session sidebar.
Desktop managementAgent RPCs remain restricted to authenticated desktop
App clients. GPUI uses the same named-session API through a dedicated
persistent CLI relay; its native cargo check and four headless tests passed.
Mobile uses a distinct, explicit mobile.management namespace and the existing
authenticated direct or encrypted relay transport. Interactive end-to-end
provider and device acceptance remain pending.

- managementAgent.sessions: optional includeArchived; returns persisted
  records plus compact live state and pending approval counts.
- managementAgent.createSession: caller-generated canonical
  managementSessionId (UUID), title, optional provider and mcpEnabled.
  Creation is lazy and retry-safe for the same identity/provider/MCP policy.
- managementAgent.updateSession: managementSessionId, expectedRevision,
  title, pinned, archived. Active sessions must stop before archive.
- managementAgent.sessionStatus: exact managementSessionId, returns record,
  live state, recoveryRequired and canResume.
- managementAgent.startSession: only managementSessionId. Provider and
  native identity cannot be overridden. Native session/new is fenced before
  dispatch; uncertain creation is not silently repeated. Known native IDs
  must use session/load when the adapter supports it.
- managementAgent.sessionHistory: managementSessionId, limit (1..128),
  optional beforeSequence for older pages or afterSequence for incremental
  updates. With neither cursor, return the latest retained chronological
  page; the two cursor directions are mutually exclusive.
  Events that show as a message may carry `at`, in milliseconds since 1970: when it was sent, or when that piece of a reply arrived. An app takes the first piece's. It is saved with the event and is never told to an Agent. Events saved before Host 1.37.0 have none, except a message from the group chat, which takes the time of its room message.
- managementAgent.flushHistory: retry retained unsaved events for a stopped
  resident session. Live sessions checkpoint automatically.
- Existing events, prompt, cancel, permission, stop and actionDecision routes
  require managementSessionId as well as generation for named sessions.
  The interim unscoped RPC cannot address named generations; neither desktop
  panel uses it.

Initial resource limits: 256 stored sessions, four occupied ACP processes,
eight resident named runs, and up to 4096 history events or 8 MiB of retained
history per session. Checkpoint live events every 750 ms in bounded batches,
including prompt text, assistant text, tool summaries and action result
events. Native replay is excluded from saved history. Tool input, output and changed files are saved apart from it, see below.
Explicit stop/normal exit attempt a final flush. After an abrupt Host crash the next
Host takes unsaved events from the Worker of the conversation. Without a Worker
they can be lost.

- A persistent Alera management session ID is independent of the provider's
  native ACP session ID and the live generation. Each session stores its
  provider, title, timestamps, optional pinned workspace context and bounded
  transcript. Reopening a session must not silently create a new provider
  conversation if its native resume is unavailable.
- Each running session owns its own ACP process, event cursor, turn,
  cancellation state and generation-scoped MCP capability. Every prompt,
  approval and action receipt must address the exact session and generation.
  Switching the UI selection must never change the target of a pending action.
- The session registry should support create, select, rename, pin, search,
  archive and explicit stop. Switching sessions is not cancellation.
  Lazy startup and a bounded number of running sessions keep idle resource
  usage low; do not stop a running turn or silently discard pending approvals.
- Store session metadata, conversation history and action receipts locally in
  SQLite. Keep credentials ephemeral. Report whether an interrupted turn was
  completed, cancelled or has an unknown outcome; never automatically replay
  an uncertain mutation after recovery.
- The default Classic panel is now compact (400 x 520 logical pixels, clamped
  to the viewport) with an in-place expanded mode (900 x 760). The expanded
  layout shows a searchable session sidebar; a compact selector permits
  switching in the smaller view. An optional detached window
  should observe the same Host-owned sessions, not launch a duplicate agent.
- Classic retains per-session drafts and scroll positions independently of
  panel size or visibility. The pure Dart client/cache uses exact scoped RPC
  targets and combines a latest-first durable page with incremental history
  and live generation/cursor events. Native replay and persisted/live
  duplicates are excluded. Older pages are loaded on demand. The per-Host
  in-memory cache retains four recently used sessions, with up to 4096
  events or 4 MiB of serialized character units each. The UI preserves
  independent pending prompt submissions and requires acknowledgement of
  unknown outcomes before manual retry. Session creation retries reuse
  the same UUID. Pending approvals are shown in the open session list;
  collapsed-dock unread indicators and notification integration remain
  planned. Pending permission controls require a fresh live response.
- The default Agent preference applies to new sessions only. Existing
  sessions keep their provider identity. Agent-initiated session creation or
  delegation must be explicit and bounded; no recursive unbounded spawning.

### Change notices for idle chats

A session view with `changesAnnounced` promises the event `managementSessionChanged` for everything that `sessions` and `sessionStatus` show of a conversation that does not work. It carries only `managementSessionId`, goes to the desktop apps and to phones that may read conversations, and is additive.

- `management_agent/announcing.rs` tells what a running Agent changes: its phase, questions, waiting messages, configuration, the connection of its tools and how it ended, also when a turn began without the app. What an idle Agent reports, such as a suggestion, late words or its usage, is collected for up to 750 ms. The first saved messages after a turn began or ended are told once, because the list is sorted by them. Streamed words are never told; whoever shows a working Agent asks for them at its own pace.
- The Host itself tells about changes of the record (title, pin, Agent, going back, a renamed Bot), of a receipt, and of the time until the prompt cache ends.
- The shared chat of Classic, the phone and the browser then asks about an idle chat every 15 seconds instead of every 1.8, which finds what a lost notice left out. A notice about the chat on screen is followed at once, one about another chat within 1.8 seconds. It also asks at once after a reconnect and when the app comes back to the screen. Without the promise, without the events, after an error, while a proposal is open (it expires by itself), or while a message of the user is on its way, it asks every 1.8 seconds as before.
- GPUI follows the same rules in its dock and in the chat tabs, with its own pace of 0.65 seconds whenever they do not apply. `native-management-bridge` passes the events on and says so with `announcesChanges` in its `connected` frame; without it the app keeps asking. The panels are never told: each compares the journal of the relay (`management_session_changes.rs`) with what it has read, so no view updates another. A quiet panel sends no request and draws nothing, but still does the local steps that otherwise follow an answer (`chat_changes.rs`).
- A new field in either answer that can change while the Agent does not work MUST be told as well, or it shows up to 15 seconds late.

The Bot list and the group chat work the same way (`management_change_notices.rs` in the Host).

- `bots` with `changesAnnounced` promises `managementBotsChanged` for everything in that answer: Bots, schedules with their last run, and which Bot leads. It carries only `revision`, which does not grow when a schedule or the lead changes, so an app reads again whatever the number is. It goes to the desktop apps and to phones that may ask for `bots`. Titles, phases and waiting questions of the chats come from `sessions` and are told by `managementSessionChanged`.
- Classic, the phone and the browser then ask every 16 seconds instead of every 4 (`ManagementBotsController.poll`). They ask at once after a notice about a Bot or one of its chats, but at most once a second, and after a reconnect or when the app comes back to the screen. A notice during a running look causes another one. Without the promise in `bots` and in every conversation, or after an error, they ask every 4 seconds as before.
- `room.changesAnnounced` in `rooms` promises `roomsChanged` for everything the group chat shows. That includes what its Agents do, and the projects, worktrees and Agents that work can start with, which `notice_room_after` derives from the events about those. The shared group chat then catches up every minute instead of every 10 seconds, or every 30 on a touch device. It keeps the old pace while the lead is signed out or no Agent can lead, because that is solved outside Alera. Projects of other computers are looked for as often as before.
- Whoever changes a Bot, a schedule or the lead MUST save first and call `notice_bots` or `notice_lead` after it. A new field of `rooms` that can change MUST be followed by `notice_room`.
- GPUI does not follow these two notices yet.
