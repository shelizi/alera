# Group chat tools

What the group chat gets next, and the contract between the Host and the apps. Everything here is additive: no protocol version changes, and an app hides what the Host does not list.

## What the Host offers

`room.features` in the answer of `rooms` lists what this Host can do: `attachments`, `close`, `reopen`, `search`, `pins`, `approvals`, `board`, `commands`. A missing list means none. Phones get the same list without `close`, `reopen` and `approvals`, and the Host refuses these requests from a phone, as it already does for accepting results and stopping workers.

All requests have the prefix `managementAgent.`.

| Request | Fields | Answer |
| --- | --- | --- |
| `postRoomMessage`, `startRoomWorker` | adds `attachments`, in the form `promptSession` already takes | the message, with `attachments` in the form a `userPrompt` already has |
| `closeRoomWorker` | `assignmentId`, `confirmed` | `{"closed":true}`, or `{"closed":false,"working":bool,"changes":n}` when the user has to confirm first |
| `reopenRoomWorker` | `assignmentId` | `{"assignment":…}` |
| `searchRoomMessages` | `text`, `author` (`kind` is `user`, `bot` or `worker`, `id` optional, or `agentType`), `projectId`, `from`, `until` (RFC 3339), `beforeSequence`, `limit` (all optional, at least one of the first five) | like `roomMessages` |
| `pinRoomMessage` | `messageId`, `pinned` | `{"saved":true}` |
| `roomBoard` | `projectId` (optional) | `{"assignments":[…]}`, newest change first, at most 100 |
| `roomCommands` | `botId` | `{"commands":[{"name","description","hint"}]}`, as in the status of a conversation, empty while the Agent of the Bot does not run |
| `answerWorkerApproval` | `assignmentId`, `approvalId`, `allow` | `{"saved":true}` |

`room.pins` holds the pinned messages, newest pin first, at most 20, each cut at 300 characters.

An assignment, wherever it is returned, adds `updatedAt`, `reportedAt`, `endedAt`, `lastError`, `canClose`, `canReopen` and `approval`. On the board it also has `report`, cut at 300 characters. `approval` is null or `{"id","title","detail","since"}`. It exists only when the Host knows the whole request and can answer exactly that one. Otherwise an app offers only to open the Terminal.

The event `roomNotice` tells about what no Agent status reports: `{"kind":"failed"|"lost"|"question","id","title","agentName","projectId","projectName","workspaceId","tabId","sessionId"}`. `question` is a choice a Bot put into the group chat.

## Rules

- Only what the user named is closed. The lead has `alera.close_agent` for it. When the Agent is working, or its worktree has uncommitted changes, the Host itself puts the question with the choices Close and Keep into the group chat, and closes only on the answer of the user. The lead cannot confirm.
- Closing ends the Agent and its tab. The conversation stays in the history of the Agent and can be opened again.
- An approval is decided by a person only. No MCP tool may answer it, and an answer to a request that is no longer the current one is refused. Nothing is typed into a Terminal whose prompt is not known for certain.
- A message to a Bot that starts with `/` and a command its Agent reported is given to the Agent exactly as written, without the words that otherwise come before a message, and always as a turn of its own. Any other text that starts with `/` is a normal message. A Terminal gets every message as written, but its commands are not known, so there is no list for it.
- The lead may not pin, search for the user or answer approvals.

## In the apps

- **Entries**: the words of the user, the answer of a Bot to the user, and the report of an Agent each have a ground of their own (blue bubble at the right, purple card, teal card with a thick edge). `ManagementEntryKind` in `management_colors.dart` holds the rule, and GPUI follows it.
- **Working line**: one line such as `3 Working · 1 Waiting for Your Answer`. It opens a list with one row per active work: state, Agent, title, time, `Close`, `Open`. Those waiting come first. The button `Board` in it opens the board.
- **Board**: takes the place of the messages while it is open. Four columns, or four sections where the width is below 700: `Queued` (`preparing`), `In Progress` (`running`, `needsInput`, `uncertain`), `To Check` (`reported`), `Done` (`accepted`, `failed`, `stopped`, `lost`). A card and a row of the working list share one widget for state, time, `Close`, `Reopen`, `Open` and the approval.
- **Approval**: a card in the messages area directly above the working line, with who asks, the whole request in a scrollable monospaced block, `Deny` and `Allow`. Nothing is preselected and Enter does not allow.
- **Search**: a button in the header opens a field with filters for author, project and time. A result opens the message with what it belongs to.
- **Pins**: `Pin Message` and `Unpin Message` in the menu of a message. The pins are one line above the messages that opens into a list.
- **Attachments**: a button, paste and drop as in the chat of a Bot. Files of the computer are attached, what is dragged inside Alera writes its path.
- **Commands**: `/` at the start of a message lists the commands of whoever gets it, as in the chat of a Bot: of the lead when nobody is named, else of the named Bot.
- **Sidebar**: a project dropped on the composer is chosen like with `#`. A worktree chooses its project, and is also the place to start when a new Agent is addressed. An Agent of the sidebar that can be written to becomes the recipient, and otherwise its project is chosen.
- **First view**: the small window at the lower right opens with the group chat. Once the user chose another conversation, the last one is remembered, also after a restart. If it is gone, the group chat opens.
- **Notifications**: the existing notifications of Agent states stay the only source for done and waiting. `roomNotice` adds what they lack. Selecting it opens the group chat.
- **Scrolling**: someone who scrolled up keeps the exact place while messages arrive, live replies grow or a message above changes its height. Someone at the end stays at the end in all these cases. A button leads back to the end and says that there is something new.
- **Message rail**: the group chat has the same rail for quick jumps at the right as the chat of a Bot, with the messages of the user.
- **Selecting text**: on a computer a selection reaches across lines, paragraphs, lists and code of a message, and copying gives plain text with its line breaks.
