# Group chat tools

What the group chat gets next, and the contract between the Host and the apps. Everything here is additive: no protocol version changes, and an app hides what the Host does not list.

## What the Host offers

`room.features` in the answer of `rooms` lists what this Host can do: `attachments`, `close`, `reopen`, `search`, `pins`, `approvals`, `board`, `commands`, `stopAnswer`, `changes`. A missing list means none. Phones get the same list without `close`, `reopen` and `approvals`, and the Host refuses these requests from a phone, as it already does for accepting results and stopping workers.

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
| `stopRoomAnswer` | `botId` | `{"stopped":bool}`, false when its Agent was not in a turn of the group chat |
| `roomChangeDiff` | `messageId`, `path` | `{"diff","truncated"}`, a unified diff of one file |
| `answerWorkerApproval` | `assignmentId`, `approvalId`, `allow` | `{"saved":true}` |

`room.pins` holds the pinned messages, newest pin first, at most 20, each cut at 300 characters.

An assignment, wherever it is returned, adds `updatedAt`, `reportedAt`, `endedAt`, `lastError`, `canClose`, `canReopen` and `approval`. On the board it also has `report`, cut at 300 characters. `approval` is null or `{"id","title","detail","since"}`. It exists only when the Host knows the whole request and can answer exactly that one. Otherwise an app offers only to open the Terminal.

The message with a report has `changes` when the work changed files: `{"files":[{"path","added","removed"}],"more":n,"shared":bool}`, at most 50 files. The Host remembers the commit and the state of the changed files when the work starts, and compares when it reports. It stores the result, so a later change does not rewrite history. `shared` says that another Agent worked in the same worktree meanwhile, so not every change must come from this one.

The event `roomNotice` tells about what no Agent status reports: `{"kind":"failed"|"lost"|"question","id","title","agentName","projectId","projectName","workspaceId","tabId","sessionId"}`. `question` is a choice a Bot put into the group chat.

## Rules

- Only what the user named is closed. The lead has `alera.close_agent` for it. When the Agent is working or waits for an answer in its Terminal, the Host itself puts the question with the choices Close and Keep into the group chat, and closes only on the answer of the user. The lead cannot confirm. An idle Agent is closed at once, also with uncommitted changes in its worktree: they stay, and the lead tells the user how many files that are.
- Closing ends the Agent and its tab. The conversation stays in the history of the Agent and can be opened again.
- An approval is decided by a person only. No MCP tool may answer it, and an answer to a request that is no longer the current one is refused. Nothing is typed into a Terminal whose prompt is not known for certain.
- A message to a Bot that starts with `/` and a command its Agent reported is given to the Agent exactly as written, without the words that otherwise come before a message, and always as a turn of its own. Any other text that starts with `/` is a normal message. A Terminal gets every message as written, but its commands are not known, so there is no list for it.
- The lead may not pin, search for the user or answer approvals.

## In the apps

- **Entries**: the words of the user, the answer of a Bot to the user, and the report of an Agent each have a ground of their own (blue bubble at the right, purple card, teal card with a thick edge). `ManagementEntryKind` in `management_colors.dart` holds the rule, and GPUI follows it.
- **Heading**: every entry has the same order: who, project, time, `Copy` and `Reply` in the first line inside of its ground, then the words, then what became of it.
- **Progress**: with `Show Everything Live`, what an Agent says while it still works is a slate card with a thin edge, three dots and the words `Progress, Not the Result`, always shown in full. It is a message of a worker without `event`. What a Bot is saying right now has the same ground, and turns purple when it becomes its answer.
- **Undo**: a message that is held shows `Sending…` and `Undo`, which brings text, files and recipient back into the composer, before anything written since. `How Replies Appear` has the switch `Undo Sending`. Once its reader has the message, `Take Back` stands beside its state, later only in the menu, and the message then says `Asked to Ignore This`.
- **Messages to Agents**: what a Bot tells an Agent is folded into one quiet line: Agent, first line of the text, state, time, `Open Agent` and the arrow that unfolds it. A click elsewhere on the line unfolds it too. A message that failed or may be lost has a color, and its problem and buttons show without unfolding. What was unfolded stays so while the chat is open, and whoever jumps to a message finds it unfolded.
- **Files**: pictures show in the message, other files as a chip. A click opens a picture enlarged, and text, Markdown, PDF, Mermaid and icons as a preview. What Alera cannot show goes to its own program, and a program is only shown in its folder, never started. The desktop apps open a preview in a tab, phones over the chat. Phones get the content through `attachmentContent`, never a path.
- **Working line**: one line such as `3 Working · 1 Waiting for Your Answer`. It opens a list with one row per active work: state, Agent, title, project and worktree, time, `Close`, `Open`. Where it is narrow, project and worktree are in a second line. The cards of the board name both too. Those waiting come first. The button `Board` in it opens the board.
- **Board**: takes the place of the messages while it is open. Four columns, or four sections where the width is below 700: `Queued` (`preparing`), `In Progress` (`running`, `needsInput`, `uncertain`), `To Check` (`reported`), `Done` (`accepted`, `failed`, `stopped`, `lost`). A card and a row of the working list share one widget for state, time, `Close`, `Reopen`, `Open` and the approval.
- **Approval**: a card in the messages area directly above the working line, with who asks, the whole request in a scrollable monospaced block, `Deny` and `Allow`. Nothing is preselected and Enter does not allow.
- **Search**: a button in the header opens a field with filters for author, project and time. A result opens the message with what it belongs to.
- **Pins**: `Pin Message` and `Unpin Message` in the menu of a message. The pins are one line above the messages that opens into a list.
- **Attachments**: a button, paste and drop as in the chat of a Bot. Files of the computer are attached, what is dragged inside Alera writes its path.
- **Stopping an answer**: while the lead writes, the send button of an empty composer stops it, as in the chat of a Bot. A row of a Bot in the working list has `Stop` too.
- **Changed files**: a report shows the card with changed files that the chat of a Bot has after a turn. A file opens its difference below.
- **Commands**: `/` at the start of a message lists the commands of whoever gets it, as in the chat of a Bot: of the lead when nobody is named, else of the named Bot.
- **Sidebar**: a project dropped on the composer is chosen like with `#`. A worktree chooses its project, and is also the place to start when a new Agent is addressed. An Agent of the sidebar that can be written to becomes the recipient, and otherwise its project is chosen.
- **First view**: the small window at the lower right opens with the group chat. Once the user chose another conversation, the last one is remembered, also after a restart. If it is gone, the group chat opens.
- **Floating window**: the small window at the lower right can become a window of its own, for working beside other programs.
  - `Pop Out` in its header moves it out with the same conversation and draft. `Dock` in the floating window moves it back. A conversation never has two composers. It is the same panel, not a second one.
  - `Keep on Top` in its header holds it above the windows of other programs. It is on at first. The window never takes the keyboard by itself, not even for a new message.
  - It first opens at the right edge of the screen that Alera is on. Place, size, `Keep on Top` and whether it floats are remembered. A place that is no longer on any screen is moved back into view.
  - It appears in the taskbar and stays when the main window is minimized or hidden. Whatever leads to a Terminal brings the main window to the front. It closes when Alera quits, and only opens again when the user asks.
  - `Ctrl+Alt+M` is the one shortcut for it, on macOS with the Control key, because Command+Option+M minimizes every window there. In both windows of Alera it opens the panel where it was last, brings it to the front when it is behind, and closes it when it has the keyboard.
  - In any other program on Windows the same keys (`toggleManagementAgentAnywhere`) always use the floating window: a press opens it with the keyboard in the composer, brings it to the front when it is behind or elsewhere, and closes it when it has the keyboard, which then returns to the program used before. It can be changed or cleared in the shortcut settings, which both apps share. When Windows refuses it, because another program or the other Alera app has it, the settings say so beside the shortcut, and the keys still work in Alera: a keyboard hook takes them back while a window of Alera is in front, and only then. Clearing it leaves the one in Alera (`toggleManagementAgent`), which can be changed on its own. One press never does both. A refused shortcut is tried again when it is changed and when Alera comes to the front. It is released when Alera quits.
- **Notifications**: the existing notifications of Agent states stay the only source for done and waiting. `roomNotice` adds what they lack. Selecting it opens the group chat.
- **Scrolling**: someone who scrolled up keeps the exact place while messages arrive, live replies grow or a message above changes its height. Someone at the end stays at the end in all these cases. A button leads back to the end and says that there is something new.
- **Message rail**: the group chat has the same rail for quick jumps at the right as the chat of a Bot, with the messages of the user.
- **Selecting text**: on a computer a selection reaches across lines, paragraphs, lists and code of a message, and copying gives plain text with its line breaks.

## One set of parts for both kinds of chat

The chat of a Bot shows the history of an Agent with its tools and thoughts, the group chat shows messages of many. They keep their own controllers and stores, because their data differ. Everything the user sees and touches in the same way is one part used by both, in each app: the composer with its keys, commands, attachments, paste and drop, the list that keeps its place with the button to the latest message, the rail, selecting and copying, Markdown, the approval and the card of changed files. A part gets its data and callbacks from outside and knows neither kind of chat. The group chat adds the recipient, the project, the work and the board around these parts.

A part is moved out of the chat of a Bot with its behavior and tests unchanged, never written a second time. The composer comes last, in a step of its own, once the parts above are merged.
