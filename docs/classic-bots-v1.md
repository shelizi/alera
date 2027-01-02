# Bots

A Bot is a persistent assistant with its own name, picture, purpose, Agent and conversations. The section sits above **Projects** in the left sidebar of both desktop apps (Classic and GPUI), and the project tree always stays available below it. This page describes Classic; the GPUI app behaves the same unless noted.

## Conversations

* **New Bot** asks for a name, an optional purpose, a picture and an Agent, or starts from a template. The user's default management Agent is preselected when it is available. Forms, schedules and questions about a Bot open as a dialog over the work area in both desktop apps.
* Every Bot gets its own conversations. The first one is its Home Chat, and **New Chat** adds more. A conversation of another Bot or of Management Agent is never linked or reused. The conversation ID is reserved before the Host request, so an interrupted creation continues with the same conversation.
* The group chat is pinned as an icon before the tabs of the Workspace, at the same place in every Project and also without one. It cannot be closed or moved, and shows how many messages are new or how many Agents wait for you. With split panes only the upper left pane has it. Clicking a Bot opens its Home Chat in the same tab, and the list beside the chat leads to the others.
* The chat covers the panes and leaves the tabs along their upper edge in reach. Any file or Terminal tab, and anything in the sidebar, leads back, also the one that was shown last. The conversation, its Agent and the draft stay. The last chat is saved in `management-bot-tabs-v1.json` (GPUI: `management-bot-tabs-gpui-v1.json`).
* A file of a message opens in a tab: in the Workspace when it belongs to a worktree, otherwise beside the pinned chat. Those tabs are not saved. Closing a tab returns to the one shown before it, and the pinned chat counts as one. Close Tab, Next Tab and Previous Tab act on the chat and these files while one of them is on screen.
* After a restart Alera shows the last file or Terminal, not the chat. A chat that was archived or removed is explained and never replaced by another one. Drafts are kept in memory only.
* The Management Agent dock remains for quick questions. Selecting a chat there that is open in a tab switches to the tab, so a conversation never has two composers.
* The dock opens with the group chat until another conversation is chosen in it. The last choice is kept in `terminal_host/management-dock-v1.json` and opens again, also after a restart. When that conversation is archived or removed, the dock opens with the group chat. While the page in the main work area shows the group chat, the dock opens with a conversation. The page and the phone keep their own choice.
* On Windows, **Pop Out** in the header of the dock moves it into a window of its own with the same conversation and draft, and **Dock** moves it back. **Keep on Top** holds that window above other programs and is on at first. It opens at the right edge of the screen that Alera is on. Its place and size, **Keep on Top** and whether it floats are kept in `terminal_host/management-window-v1.json`, and a place that is on no screen any more is moved back into view. The window stays when the main window is minimized or hidden, closes when Alera quits and only opens again when asked for. Opening a Terminal or a page from it brings the main window to the front. Files dropped on its message box are attached.
* `Ctrl+Alt+M` opens or closes the dock or the window, whichever was used last, while Alera is in front. In any other program on Windows the same keys always use the floating window: a press opens it, brings it to the front, or closes it when it has the keyboard, which then returns to the program used before. It can be changed or disabled in the keyboard settings, which also say when another program has it. A refused shortcut is tried again when it is changed and when Alera comes to the front. It keeps working in Alera while another program has it. macOS, Linux and `--alera-legacy-detached-tabs` have the shortcut only in Alera, and not the window.
* Archiving or deleting a Bot archives the conversations made for it and closes their tabs. Conversations that an earlier version had linked to a Bot stay untouched.

## Group chat

**Group Chat** in the icon bar at the far left opens the group chat in the main work area. The same entry is above the session list of Management Agent. It is one chat for all projects: you write, hand out work and get reports in the same place. Choose a project at the top to show only the messages about it. **Open in a Tab** moves the chat to the main work area. What a Bot tells an Agent is folded into one line with the Agent, the start of the message, its state and the way to its session. A click shows all of it. Paired phones show the same chat when the desktop gives them access to Management Agent.

* The list of conversations beside it names the Home Chat of each Bot after the Bot. A conversation can be renamed and pinned there.
* A picture or file whose path a Bot or a worker wrote opens like an attachment.
* Closing an Agent asks first only while it works. Afterwards Alera says how many files are not committed. They stay as they are.
* `@` lists the Bots, the workers that can go on, and the Agent profiles, in every project. A profile starts a new Agent with the message as its task. If several worktrees are free, one has to be chosen first. The button beside it chooses the model and the thinking level for this start only. Installed Agents are listed too, below the profiles.
* `#` lists the projects and says which one a message is about, whatever the filter shows. It also narrows where a new Agent starts. A worker always stays in the project of its work.
* **Reply** writes to the author of a message. A message that names nobody goes to the **Lead**, or stays a note when there is none.
* There is one lead. Alera creates it when it starts, and **Set Up Lead** at the top brings back an archived one, and **Lead: ...** opens its settings: name, instructions, Agent, model and **Ask Before Starting Workers**, which is an instruction and not a lock. Claude Code and Codex are recommended, other Agents are not fully tested in this role.
* Another Agent takes over the instructions, memory, conversation and running work of the lead, and the model last used with that Agent comes back. The models of another Agent that was never used load after saving. **Open Lead Chat** shows the chat in which the lead answers.
* While a message goes to the lead, the button beside **Send** names its model and changes the Agent, model, effort and other options at once, like in a chat with a Bot. If the lead never ran, opening it starts the Agent without a message, so it reports its models. The lead cannot be changed while it is answering.
* With an older Host the lead is only named and cannot be changed, or its model can only be chosen in its own chat.
* A Bot or a worker can ask with choices. Several questions have a tab each and are shown one at a time. Every tab can be opened and every answer changed until they are sent, and **Review** lists all of them before **Send Answer**. **Other** is the last choice of every question and opens a field for your own answer. It is needed there before you can go on, and with several choices it can be given besides them. What is chosen or written stays when the chat is read again, scrolled away or left. Choose one or several options and press **Send Answer**, or use **Reply** to answer all of it in your own words. Answering a worker interrupts what it shows in its Terminal and types the answer.
* The lead knows all Agents, also those you started. Ask it to follow one, and it hears when that Agent finishes, needs an answer or fails, and can give it another instruction.
* A message to a busy worker waits. **Send Now** interrupts the worker and gives it the message. When the state of the worker is unknown, nothing is interrupted: the message goes out if its Terminal shows an empty prompt, or stays in the queue and the reason is shown.
* A report appears on the work card. The list above the composer links to work that still needs acceptance. Use **Ask the Lead to Check** when a lead or Bot is responsible for review. The card shows the review status and acceptance evidence. When you are responsible for the work, use the completion action offered by the card. The same controls are available on paired clients with full management access where supported by the Host.
* The lead keeps a Host-persisted **Lead Todo List** (up to 100 items, short single-line title up to 80 characters, optional expandable details up to 500 characters) separate from an Agent's in-memory plan, and can schedule countdown or cron reminders that arrive in the group chat.
* Group chat messages can be searched (including fuzzy search when supported). **Dispatch Order** and **Lead Agent Order** configure quota-aware worker selection and lead failover, alongside worker limits, report format, and unchecked-report reminders. Detected model menus are available in order rows.
* The lead can track multi-branch integrations with persistent merge batches (`alera.create_merge_batch`, `alera.add_merge_batch_branch`, `alera.record_merge_check`, `alera.get_merge_batch`, `alera.merge_batch_branch`); see [Merge Batches](management-agent-bots.md#merge-batches).
* With a self-hosted server and approved peer computers under **Settings > Other Computers**, you can dispatch from Group Chat. With compatible Hosts and MCP auto-approval, the lead can also send work to a chosen computer and follow up. Supported Hosts can transfer attachments (`peerFilesV1`, 25 MiB per file and 1 GiB per source; a group chat message allows up to 10 attachments, while the cross-host protocol allows up to 20). See [Work From Other Computers](peer-access.md) for permissions and known limits.

Standing rules preserve user instructions when the lead starts a fresh conversation. They can be reviewed or disabled in lead settings. See [Standing Rules](lead-new-conversation.md#standing-rules).

## Purpose and memory

The purpose is given to the Agent as its instructions. The Host writes it to `AGENTS.md` (and a `CLAUDE.md` that refers to it) in the folder of the Bot, next to a `MEMORY.md` that all chats of the Bot share and that the Agent may update. A changed purpose reaches an open chat by itself: an idle Agent is closed and loads the instructions with the next message, and a running turn finishes first.

Bots saved by an earlier version, where the purpose was only a local note, ask once before the text is shared.

## Starting and stopping

There is nothing to start or stop. See the lifecycle section of `management-agent-lifecycle.md`.

## Dropping paths

Dragging a worktree or a file from the sidebars onto the chat composer inserts its absolute path at the caret as plain text. Paths with spaces are wrapped in backticks. Nothing is sent, and neither the working folder nor the permissions of the Agent change. The GPUI app accepts worktrees.

## Worktree bookmarks

**Choose Worktree** saves an optional destination for a chat, and **Go to Worktree** opens exactly that worktree without creating a Terminal. A removed, archived or replaced worktree is never substituted. The bookmark does not change where the Agent runs.

## Reading and writing in a chat

The conversation is one centered column. Messages of the user are bubbles at the right and answers are plain text. The line below a message says how long its turn runs or ran: **Working for ...**, then **Worked for ...**, **Interrupted after ...** or **Failed after ...**. Every turn that is over folds to the last words of the Agent, and that line opens the steps before and after them. Notes of the app stay visible either way. An answer has its actions (copy, quote, fork, back to its top) only once the turn is over.

Consecutive tool calls and the thoughts between them are one sentence such as "Read 2 files and ran 3 commands", which counts failed calls and opens to the single steps. The last line of a running turn says what the Agent does now.

* A message appears at once, also while its Agent is still being opened. A message that was not handed over returns to the composer. When it is unknown whether it arrived, that is stated and nothing is sent again by itself.
* While a turn runs, further messages wait in a queue of up to 20. They are sent one at a time after a turn that ended normally. After a stop or an error the queue is paused until **Resume** or the next direct message. The queue is kept in memory only, so closing the app discards it. It advances only while its chat is open in a tab or in the visible dock.
* The view follows the newest text until the reader scrolls up. A round button then leads back to the latest message.
* Up and Down in an empty composer recall earlier messages of the chat.
* Agents deliver answers in large pieces. The app reveals them at an even pace on a timer, not once per display frame. Reduced motion shows them at once.

### What the Agent did

* **Thought** opens the reasoning text, for Agents that report it.
* An opened tool line shows its input, its output and one card per changed file. The line itself counts added and removed lines. The Host saves these details for calls made since this version, cuts very long ones and keeps at most 24 MB per chat, dropping the oldest.
* Below the answer, a card lists the files that the turn changed. A file opens to its changes.
* **Tasks** above the composer shows the plan of the Agent while something in it is open. The ring beside **Send** shows how full the context is. Both appear only when the Agent reports them.

### Writing

* `Enter` sends, or queues while the Agent works. `Ctrl+Enter` (`Cmd+Enter` on macOS) stops the running turn and sends at once, or sends the first queued message when nothing is written. `Shift+Enter` and `Alt+Enter` start a new line. `Esc` closes suggestions, leaves an edit, or else stops the running turn.
* The hand at the left sets what the Agent may do without asking, for Agents that offer it. The button at the right names the model and opens everything else about who answers: Agent, model, effort and other options of the Agent.
* A permission request of the Agent takes the place of the composer until it is answered. The draft and the queue stay. `Esc` does not answer it. Proposals of Alera itself are reviewed above the composer.
* `/` at the start of a message lists the commands of the Agent, once it is open. `@` finds files in the worktree chosen for the chat and inserts the whole path. Without a chosen worktree on this computer it finds nothing.
* A message can hold 10 attachments. The desktop picks, pastes and drops files and passes their location, so a file must still exist when it is sent. The phone uploads up to 10 MB per file into the folder of the Bot. Pictures are shown to Agents that accept them, and others get a link.
* **Send Now** on a queued message stops the running turn and sends that message next. No Agent accepts a message inside a running turn through ACP.

### Going back and branching

* **Edit and Send Again** on an earlier message removes it and everything after it, but only once the new version is sent. Files that the Agent changed are not restored. GPUI asks for confirmation instead and then removes them at once, with the message back in the composer.
* **Fork** continues in a new chat of the same Bot, either before a message, which is then in the composer, or after an answer. The original chat is untouched.
* Both start a new native Agent session. As with **Change Agent**, the Agent gets what was said until then as a file and does not take over its earlier internal state.

### Finding

* `Ctrl+F` (`Cmd+F` on macOS) or **Find in Chat** in the chat menu searches the whole chat, including earlier pages. Tool input and output are not searched.
* In a wide chat, the marks at the right edge lead to each message of the user.

Classic, the GPUI desktop and the paired phone follow the same rules. The phone has no `@` files, pasting of files or marks at the edge, and a message edited there loses attachments that are files of the computer.

## Changing the Agent of a chat

**Change Agent** in the chat menu continues the same chat with another Agent. The visible history stays. The Host writes the earlier conversation to a file in the folder of the Bot, and the new Agent is pointed to it with the first message, so it reads what was said but does not take over the native session, model or mode of the previous Agent. A running reply has to finish or be stopped first. Choosing another Agent behind the model button below the message box does the same in a Bot chat; it is off while the Agent works. In the Management Agent dock that starts a new session instead.

Tool calls an Agent makes for itself while it starts, such as its own startup hooks, are not shown in the chat.

## Schedules

**Schedules** in the Bot menu gives a Bot tasks to do on its own: every hour, day, weekday or week, once, or with a custom cron expression.

* All runs of a schedule continue in one chat, which is created with the first run. **Run Now** starts a run at once.
* The Host runs schedules, not the app window. An enabled schedule keeps the Host alive, but nothing runs while the computer is off or the Host is stopped. A run up to 12 hours late is caught up once, and an older one is marked as missed.
* A run waits up to 10 minutes for a busy chat. A run that was interrupted by a Host restart is marked as failed and never repeated by itself.
* Permission requests are not answered for the user. The schedule and the Bot then show that the chat needs an answer.
* Times use the time zone of the computer that runs the Host.

## Delegating to an Agent

With Alera MCP enabled, a Bot can propose to start an Agent for a task in a Workspace (`alera.propose_worker`). The review card names the Workspace, the Agent profile, the model and thinking level if the Bot chose them, and the exact task, and nothing starts before it is approved, unless Alera MCP actions are set to apply automatically.

The Host records every worker a Bot starts and follows it through the status Hooks of its Agent. When a worker reports, waits for an answer for a minute, says nothing in the first minute after its start, fails or loses its Terminal, the Host sends its Bot one message, also while no app is open. That message is an ordinary turn and uses the plan of the Bot's Agent. Limits per Bot: four workers at a time (2, 4, 6, 8 or no limit, one setting for all Bots under **Workers at the Same Time** in the settings of the lead), one worker per Workspace, 200 automatic turns a day (10 to 1000, one setting for all Bots), and a pause after three failures in a row. When the computer is short of memory, the Host refuses the start and tells the Bot to ask the user first. A report is not a success: the Bot or the user accepts it separately. Agents whose status Hooks are off can still be started, but do not report. Claude Code and Codex may first ask whether to trust a new folder or changed Hooks. Only the user answers that, in the Terminal of the worker; until then the worker shows as needing input.

Both desktop apps show each worker as one card below the answer that started it. The card stays current and offers **Open Agent**, **Reply**, **Accept** and **Stop**. **Reply** writes to the Bot, which passes it on. **Stop** interrupts the Agent and leaves its Terminal open. The Bot list shows how many workers are active, and the menu of a Bot pauses or resumes them. Messages from the Host to the Bot appear as one folded line. With an older Host these parts stay hidden.

## On the phone

The chat button of a paired Host opens its Bots: chats, new Bots, editing, archiving, schedules and changing the Agent. Access follows the paired mobile management setting of the desktop Management Agent. Read-only access shows Bots and chats without changing them. Worktree bookmarks, search and manual order are desktop only. The menu of a chat holds everything for it, including Remove Chat. Sending hides the keyboard, and a chat keeps its edit, attachments and open details while another app is in front. Unsent text, attachments and queued messages stay until the app closes or the Host is removed, also after leaving the pages of the Host. Only Agents that are installed on the computer are offered.

## Storage

The Host keeps Bots and schedules in its database, so both desktop apps and paired phones see the same list. An edit made from an outdated copy is applied once more to the current one instead of replacing it. The files of earlier versions (`management-bots-v1.json` and `management-bots-gpui-v1.json`) are imported once and left in place.
