# Global Management Agent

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

### Lead Agent Order

Lead Settings has two independent lists. The optional Lead Agent Order applies only to the Bot that leads the group chat. The room advertises `leadOrder` and returns its ordered `{agent, model?, effort?}` rows. Send `setBotDispatchOrder` with `leadOrder` to replace that list, or an empty list to disable it. Omitting `order` leaves worker dispatch unchanged. A manual selection takes precedence over a cached reading for one minute and cancels automatic return.

The Host checks quota without requiring an open desktop. Only a confirmed exhaustion verdict or a quota rejection from the provider can trigger failover. Throttling, a disconnect, an unknown outcome or an ordinary busy turn do not authorize replay. On an explicit rejection the Host advances its history cursor and returns only unanswered messages to the queue in the same transaction. The next Agent receives the usual handoff and is told to verify prior effects before resuming. Message delivery cannot make an external tool's side effects transactional.

The lead skips unavailable candidates, records switches in the room and holds new messages when none is available. It checks again at the earliest known reset and periodically while waiting. Once the first choice reports available quota, recovery waits for an idle conversation with no queued work or pending approvals.

### Workers of Bots

`alera.propose_worker` in a chat of a Bot stores an assignment before the Agent starts. Its ID is the action ID, so one approval never starts two workers. The states are `preparing`, `running`, `needsInput`, `reported`, `accepted`, `failed`, `lost`, `stopped` and `uncertain`. Only status Hooks of the exact Terminal and conversation change a running assignment. A new worker counts as waiting until its Agent says that it works, because a question before the first turn reaches no Hook. After one minute it becomes `needsInput`.

A new worker of a Bot or of the group chat may stop at the question whether to trust its folder. The Host answers that itself (`worker_folder_trust.rs`) when the question names exactly the worktree of this work and that worktree belongs to a registered project. It knows the questions of Devin, Claude Code and Antigravity from recorded screens (`folder_trust_prompt.rs`) and compares every line from the question to the bottom of the screen, so a question that also asks for something else is not recognized. The question must look the same at two looks and the Agent process must run below the shell. When the other option is selected, the Host sends one arrow key and looks again. It sends Enter at most once in a launch, and only while the option that trusts is selected. Once the question is gone, the group chat gets a note with the Agent and the folder. In every other case nothing is sent and the user is asked as before. This does not cover commands, permissions, Hooks, sign-in, payment, Agents without a recorded question (Codex, Grok, GitHub Copilot and others), resumed Agents, workers of another Host, or chats that are not Bots.

The Host alone decides when a Bot is told. It collects the updates of a Bot into one prompt with `origin: wake`, also without a connected app, and open work keeps the Host running. A wake whose delivery is unknown is never sent again. The report of a worker is quoted as untrusted data. After a Host restart, a worker whose Terminal survived is followed further and any other becomes `lost`, or `uncertain` if it was still starting.

`botWork` returns the assignments of one Bot without their task text. `setBotWorkPaused`, `askLeadToCheck`, `acceptAssignment` and `stopAssignment` are for the user. A Bot has `alera.list_assignments`, `alera.get_assignment`, `alera.accept_assignment` and `alera.stop_assignment` for its own workers. `alera.stop_assignment` ends a worker that is still preparing, running, needs input, or uncertain, including one that finished without a status report and still holds a slot. It interrupts a busy Terminal, frees the slot, and accepts nothing. The Host lists `botWorkV1`; an older Host rejects these requests and the apps then hide the workers.

`alera.list_agents` shows every Agent in all projects, whoever started it, from `AgentPresenceRegistry` and `agentActivity`. `alera.follow_agent` makes the exact Terminal process of one of them an assignment with the profile `followed`, so the Bot is told about it like about its own worker. A followed Agent takes no worker slot and keeps no worktree busy, nothing is posted when following begins, and closing its Terminal ends it as `stopped`. A Bot follows at most 20, one Terminal has one Bot, and only what the user asked for should be followed because every message costs a turn. `alera.message_worker` stores an instruction in the group chat and types it at once, also while the worker or followed Agent works. When the target is busy (for an Agent that does not read while working), temporarily unknown, being typed into, waiting on a phone draft, changing worktree, reopening, interrupted, or showing a question, approval, trust, login, or Hook-review screen, the message stays queued in SQLite in order and the receipt says `messageQueued` with `deliveryStatus` and `reason`. It is sent once when ready and is never typed into a confirmation screen. `alera.propose_agent_message` for a Bot in direct mode (`mcp_auto_approve` on) shares the same `room_delivery` queue (including accepted work via `newest_continuation`) without blocking for 45 seconds; manual review mode and `alera.propose_terminal_input` keep their existing review and strict refusal behavior. If a Terminal closes or its Agent ends (outside Host shutdown/restart or a conversation switch) while messages are queued or being sent, they are marked `failed` (or `uncertain` for `sending`) and the owning Bot is woken with `BotWakeCause::Undelivered`. On Host restart, `queued` messages remain in SQLite and `sending` messages become `uncertain` without automatic replay. `alera.message_worker` is refused while MCP actions are reviewed or the work of the Bot is paused.

Every instruction is a requirement of its assignment (`botRequirements`): the task is the first, and each `alera.message_worker`, and each message the user writes to the worker directly, adds one in the transaction that stores the message. `alera.get_assignment` lists them, `alera.list_assignments` shows the counts in `progress`, and only `alera.set_requirement_state` changes a state (`notStarted`, `inProgress`, `done`). A report or an acceptance never does. A requirement whose message was cancelled or failed is counted as `notDelivered`.

`alera.list_sent_messages` shows what a Bot sent to its workers with its delivery state and the reason it waits or failed. `alera.cancel_sent_message` takes back one that is still queued. `alera.reorder_sent_messages` lets queued ones of the same Bot to the same worker swap their places (`roomMessageOrder`), so a message of the user keeps its own. `alera.get_agent_message_status` knows these messages too, without a workspace.

The message that wakes a Bot also quotes what the user wrote to that worker directly since the last such message was delivered, as words of the user that count like the task. The prompt of a worker is the text of the Bot followed by one line of Alera which says that the receiver is the Agent the user means. The stored task stays unchanged.

**A turn that ends while its work goes on** (`bot_worker_background.rs`, `background_work_store.rs`). Claude Code and Grok say in their `Stop` Hook what they left running: `background_tasks` and `session_crons`, or `backgroundTasks` and `sessionCrons`. When something there will bring the Agent back, the end of the turn is only progress. Its last words are posted like any other step, the work stays `running`, no Bot is woken and nothing is there to accept. `activity` in the group chat says `working` meanwhile, so every app shows the same, also an older one. The next turn that ends with nothing left is the report.

No finished work may get lost that way. The words are held for `silentMinutes`, counted from the moment a task was first seen, and are then reported by themselves; the message to the Bot says what kind of work still ran. That covers work that ended without a new turn, and services: a task that is there for longer never holds back again, and a shell command that looks like a service (`dev`, `serve`, `start`, `watch`, `tail -f` and similar) never does at all. Scheduled wakeups that repeat do not count either. The limit is stored with the assignment, so it also holds after a Host restart. A question, an approval, a failed turn and a closed Terminal are told at once. When a turn ends with an error of the provider (`StopFailure`), with or without work in the background, or when an Agent is interrupted, closed or stopped before anyone was woken by its words, the Bot gets one message with the cause `interrupted`; without such words a stopped worker is still no news. Hooks of a subagent (`agent_id`) do not count as the Agent going on.

A Bot that asked something does not have to wait for all of that. When such a turn answers a message from `alera.message_worker`, the Bot is told at once with the cause `answered`: the words of that answer, and that the work is not done. The work stays `running`, cannot be accepted, and still ends with its one report. Each message wakes the Bot once, a further step without a new message does not, and neither does a message the user wrote to the Agent. A turn without words answers nothing. Claude Code notes in its conversation file what was typed but not read yet (`agent_waiting_prompts.rs`), so a message that arrived just before the end of a turn counts as answered only with the next one. The same holds for every report. The end of a turn of Claude Code or Codex answers only what its conversation file shows as read (`turn_inputs.rs`), and when several messages were read at once and the Agent did nothing but reply, none of them counts as answered: they stay `delivered`, because nothing says which one the reply was for. Other Agents, and a conversation file that cannot be read, tell nothing about this, and there the end of a turn answers all that was delivered. When accepted work goes on, only what its Agent had not read before that turn moves to the new assignment with its requirement. A message that was read but not answered for certain stays with the accepted work.

Antigravity says `fullyIdle: false` instead and counts as working until everything is done. That Stop is not an early report. When the verified empty composer is showing, the Host types one message and does not send Ctrl+C, because that asks agy to exit. The Host reads `press ctrl+c again to exit` from the screen vt100 rebuilds, so an earlier copy that a later paint covered does not keep blocking an interrupt or a message. A finished agy on the empty composer still receives a message. Only the confirmation on the current screen is turned away. A turn that is still running stays queued. A probe of the installed agy on 2026-12-30 started its own process and received no TUI bytes, so it never typed into a busy turn and agy is not treated as keeping that text. Codex, Copilot, Cursor, Devin, Mistral Vibe, Pi, Amp and OpenCode do not say it in the event that ends a turn, so each end of a turn is a report there. OpenCode 2 has an experimental hook with this information, which is not used.

Two causes of a wake do not come from a state (`bot_worker_watch.rs`). `stalled`: a running worker of an Agent with status Hooks was silent for 20 minutes and is not waiting for an answer. A long command is silent too, so the message says so. Each silence is told once, also when it is unknown whether the notice arrived. The check uses the timer of the wake queue, which exists only while such work is under way. `shared`: another Agent began a turn in the same worktree while the worker was in one. It is told once per assignment, and not at all when it ended before the message left. `alera.list_agents`, `alera.list_assignments`, `alera.get_assignment` and the receipt of `alera.propose_worker` name such Agents in `othersWorkingHere`.

`alera.get_assignment_changes` reads the worktree since the assignment began: commits, changed files, what is not committed, and what no known remote branch holds. It never contacts a remote and cannot tell who made a change. Test results are only the words of the worker, and `deployment` is always `unknown`. `alera.get_health` returns versions, uptime, relay state, connected apps and phones, counts of Terminals and Agents, and at most 20 warnings and errors of the last day from the log of the Host, without addresses, servers or home folders. An app may send `appVersion` in its `hello`; without it the version is `unknown`. Both run away from the server actor with a deadline of 25 seconds.

### Merge Batches

The lead can keep one persistent merge batch for branches that belong together (`merge_batch_store.rs`, `bot_merge_batches.rs`). `alera.create_merge_batch` starts it, `alera.add_merge_batch_branch` adds or updates a local branch with the integration worktree, an optional assignment and the checks it needs (`verification`, `review`, `test`), and `alera.record_merge_check` stores the result, the named actor and the exact commit. The actor is evidence entered by the lead, not an independently verified identity. The tables live in the Host database, so a batch survives a restart or an upgrade. `alera.get_merge_batch` gives a compact list of what is mergeable and what is missing, failed or stale; `details` adds the newest records. A new branch tip makes older evidence stale automatically.

Only the lead of the group chat can use these tools. `alera.merge_batch_branch` merges into the integration branch checked out in the registered worktree only when every required check passed for the current source tip. It never pushes or releases. Conflicts are found in memory before checkout: the worktree and branch stay as they were, and the answer names the conflicted files. Direct `git merge` commands cannot be blocked technically, so the tool description, the lead instructions and the answers of these tools require this tool for batch branches.

Work on a repository never runs in the server actor, because one merge can take half a minute and would hold up every Terminal, phone and chat. `add`, `record` and `merge` share one lane (`merge_lane.rs`) and run one after the other in the order they were asked for, also across worktrees, because two of them can share one repository. `get_merge_batch` only reads and does not wait for that lane. The checks, the source tip and the lead are read when the turn of a merge has come, and the merge holds the locks of both branches from the check to the move, so a commit made meanwhile leaves the evidence stale and the merge is refused. A check without a `commitId` counts for the commit the branch had when it was reported. A merge that began stores its result even when its client left. A Host that ends refuses what still waits and gives the running merge up to 60 seconds to store its result; if it is cut off after the branch moved, the next `alera.merge_batch_branch` finds the branch already merged and stores that.

### Work For Another Bot

The lead of the group chat can give work to another Bot (`bot_lead_work.rs`, `bot_lead_work_store.rs`). `alera.list_bots` names the Bots and what each works on for the lead, and `alera.assign_bot` stores the work together with its message. It is an assignment like that of an Agent, with the same card, steps, report, reminder and check with `alera.accept_assignment`. `workerBotId` names the Bot that does it, and it has no Terminal, no worktree of its own and no profile. The Bot works in the chat in which it answers the group chat, with its own instructions, memory and conversation. A Bot has one work of the lead at a time, and only the lead gives such work. With `mcp_auto_approve` off nothing is given out, because this action has no review yet.

New work waits as `preparing` until the Bot has ended the turn it is in, and always begins a turn of its own. A further message, of the lead with `alera.message_worker` or of the user to the card, joins only the turn of the same work. The last answer of a turn is the report, stored in the transaction that settles its messages. A Bot that asked with `alera.ask_user` has the state `needsInput` until somebody answers. A turn that fails or is stopped ends the work with its reason, and Alera never sends it again by itself. `stopAssignment` ends the turn only when it is about this work.

**The Bot cannot hand such work on.** The Host refuses it in every tool that gives something to an Agent, a Bot or a Terminal (`hands_work_on` in `management_work_mcp.rs`, where a test makes every new tool choose), and `alera.propose_terminal_input` for a Terminal with an Agent. What counts is the turn: it is one of the lead when it began with work of the lead, also when the user writes something in between. All other turns of the Bot stay as they were, so what a user asks of a Bot directly can still be given to an Agent. The subagents built into an Agent program, such as the Agent tool of Claude Code, never come past Alera and are not concerned. The instructions of the Bot say so, Alera passes `--disallowedTools` only for `AskUserQuestion`, and tests hold both. This is no sandbox: a Bot that starts another program from its own shell is only told not to.

The record keeps who gave the work out first (`originBotId`), the first work (`rootId`), the work above it (`parentId`), the level (`depth`) and the Hosts (`originHostId`, `hostId`). Today the level is always 1 and the Hosts are empty. They are there for handing work on later.

An older app shows this work with the name of the Bot and offers nothing that needs a Terminal. An app with an older Host never sees any.

### What A Bot Knows Of The Group Chat

A message to a Bot carries an outline of what was said in the group chat since the last one it got there (`room_outline.rs`, `room_outline_store.rs`): at most 30 lines with time, author, project, the first 100 characters and the link. The Host writes it without asking a model, and nothing in the group chat wakes a Bot by itself. Not listed are messages that can still be undone or were taken back, those the Bot wrote or got itself, and those that are quoted in full anyway. When there were more, the number of the earlier ones is told. The mark moves only when the message really left. The outline is marked as unverified data and never as an instruction. `alera.read_room_message` returns one message in full by its link and changes nothing.

### One Message For Several Bots

A message can name up to ten Bots (`room_copy_store.rs`). `postRoomMessage` takes the first as `target` and the others as `alsoTo`, a list of Bot IDs. An Agent, a note or a start of an Agent cannot be part of it. The Host stores the message once for everyone to see and one hidden copy for each further Bot (`roomMessageCopies`), so each Bot is sent it, works on it and answers it by the same rules as any other message, and none waits for another. A copy never shows in a page, a search, an outline or the related messages, and an answer to it names the message everyone sees. The text for a Bot names the others and says that each answers on its own. It does not wait for them or read their answers in that turn.

The message then carries `targets`, with the state, the problem and the `recall` of each Bot. `delivery` stays that of the first one. Undo, cancel, retry and take back concern all Bots and succeed when one of them changed. Copies are removed together with their message, and none is cleared away while one of them is still on its way.

A Host that knows `alsoTo` lists `severalBots` in its features. With an older one the apps put another name in the place of the first, as before. An older app shows such a message with its first Bot and all the answers. On a computer each name is a chip that can be removed alone, on a phone it stands in the text. A name inside a sentence stays part of the words, and then all names do, so every Bot reads what is meant for whom. Commands with `/` are only offered for a single Bot.

### Questions With Choices

`alera.show_terminal` opens a Terminal for the user of the group chat, with or without an Agent. The Host starts it in the background if it can and posts a message that answers the request; `roomTerminals` keeps the place, and the message carries `opensTerminal`. The Host never decides which device shows it. The app in which the request was written opens it by itself, so a request from a phone opens on that phone. It does so only while the user still looks at the group chat there and writes nothing else (on a computer the message field must still have the focus). Every other app, and one that went on to something else, shows `Open Terminal` under the message. The field is additive, and the text of the message names the Terminal for an older app. `alera.select_tab` without `windowId` uses the desktop window the user had in front last: an app sends `uiControl.register` again with `focused` when its window comes to the front.

`alera.ask_user` posts one to four questions with two to ten options in the group chat. The message text holds the same question and options, so an older app shows all of it. `roomQuestions` keeps the options and the answer, and `roomMessages` adds `question` (`items`, `answers`, `open`) to the message. `answerRoomQuestion` stores the chosen positions once, together with the reply that starts the next turn of the Bot. A reply in words closes the question too. `question.answeredBy` then holds the `id` of that message and how its `text` begins, or no `text` once the message was deleted. The apps show the card as answered without a chosen option and lead to the message. The field is additive: without it, as for a question that was closed before the Host kept it or in the Terminal of the Agent, the card only says that it is closed.

`details` explains in up to 4,000 characters what the user needs to know: the background, the consequences and what the Bot recommends. The apps show it in the same card above the question and fold it when it is long, so the question and its buttons stay in view. `question.details` is additive, and the message text has it before the question for an older app. Wherever only the beginning of a question shows, such as a quote, a link or a notice, the Host leaves the details out (`room_question_details_store.rs`). A question to agree to and one with choices have the same frame, title and notes; only their buttons differ. A question that takes no answer any more says so in its first line, with a sign of its own for each case: **You answered**, withdrawn, not needed, asked again, or closed. The frame of an answered one is green, what was chosen or written has a tick, and the rest is faded. A question to agree to keeps its two buttons, which can no longer be pressed.

A question answers the message of the user it came from, so the Bot writes no second message about it. When the turn has nothing else to say, the Bot ends it with `ALERA_OK`, which is not posted. A question answers only that one message. Every other message of the turn that no words answered, or a turn without a question, gets `This turn ended without an answer.` instead, so no message of the user stays without a reaction. Work the lead gave to a Bot is not part of this, because the last words of that turn are its report.

**What waits for the user** is gathered at the top of the list above the composer, in the section **Waiting for You**, with its number in the closed line. The line also shows when nobody works. `room.questions` holds every open question of a Bot or an Agent as a whole message, the oldest first, so it can be answered in the list with the card it has in the chat; `room.waiting` names Bots that wait for an approval or for the decision about a proposal in their own chat (`room_waiting.rs`). Agents that show something in their Terminal follow, once each. Reports that the lead checks stay in their own section. The badge of the group chat counts the same things (`waitsForUser`). A phone gets no title for an approval, because it can name a command or a file.

`alera.ask_user` takes `confirm` instead of `questions` to have something approved: `action` is the question and `affects` says what it changes. The apps show **Agree**, **Don't** and **Type an Answer**, and the first two send at once. The options are stored in English and shown in the language of the app. `question.confirm` is additive, and an older app shows a question with two options. Bots are told to ask everything the user has to decide with this tool and never in the last lines of an answer, which no list can show.

A question can end without an answer, and `question.ended` says how. The card stays and its choices cannot be pressed, and the Host refuses an answer from an older app or another device because the question is closed:

- `withdrawn`: `alera.withdraw_question` with a reason, for a question that is out of date or was settled in another way. A Bot withdraws its own questions, and the lead also those of other Bots.
- `notNeeded`: the user pressed **Not Needed** (`dismissRoomQuestion`). A Bot that stopped its work for the answer is told at once with the `text` of the app, any other one with its next message. It is no agreement.
- `replaced`: the same matter was asked again. `replaces` names the earlier question, and one with the very same words about the same project is replaced without it.

A question an Agent shows in its Terminal can only be answered, because the Agent still waits. An approval is not a question of the chat, so no tool can withdraw or answer it. Before each message of the group chat a Bot reads which of its questions still wait, so it can withdraw one the user settled in other words, and which were closed without an answer. The lead reads those of all Bots, also as `openQuestions` of `alera.list_assignments`. A question that waits is never deleted with old messages, and an answer that is undone before it leaves opens its question again. A Host that knows all of this lists `waiting` in its features.

The apps add **Other** as the last choice of every question, so an Agent does not offer it. `answerRoomQuestion` takes the words as `own`, with one entry or null for each question, trimmed and up to 2,000 characters. The apps stop at 1,000. A question with one choice takes either a choice or own words, and one with several takes both. The author reads them behind `Other (typed by the user):` on the line of their question, and further lines are indented. `question` then holds `own` next to `answers`. A Host that knows the field lists `ownAnswers` in its features; with an older one the apps do not show **Other** and never send `own`. The question of the Host before it closes an Agent has fixed choices and refuses `own`.

When a worker shows a question in its Terminal, its status Hook carries the options and the Host posts them the same way. An answer uses the path of **Send Now**: it interrupts the Agent and types the choice as a message, because no Agent accepts an answer to its Terminal menu from outside. Claude Code ignores Ctrl+C while its question is on screen (checked with 2.1.358), so a waiting Claude Code gets Esc instead. The question closes as soon as the worker goes on. A question that is secret, has no options or does not fit is not posted as choices; the worker is then only reported as waiting.

`tool/debug/test_bot_dispatch_live.py` checks the whole path with the installed Claude and Codex and uses their quota. Its header lists what it needs.

### Group chat

There is one group chat for everything. Each message remembers the project it is about, or none, and an app can show the messages of one project alone. The filter never changes who can be written to. A message to a worker belongs to the project of its work, an answer to that of the answered message unless another one was chosen, and anything else to the project chosen with `#`, or else to the project shown while it was written. The Host stores the messages. It posts what happens to a worker in the transaction that changes its assignment, so the chat is never the source of a state. A message goes to a Bot, to a worker, to the lead Bot, or to nobody, which makes it a note. An `@` in text written by an Agent addresses nobody.

A Bot answers in one chat of its own, and the last words of each turn there are posted. An answer to a report quotes it: `quote` on a message holds the author and the first 200 characters of what it answers. That is the last event of the worker except its acceptance, or the title of the work when the event has no words. A worker gets only the message itself, waits until its Agent is idle, and answers with its next report.

Several messages in a row (`room_prompt.rs`). A Bot reads what comes during its turn together, so one answer can belong to several messages, and every one of them shows on it: `replyTo` and `quote` hold one, `alsoAnswers` the others with `messageId`, `authorName` and `text` (`roomAlsoAnswered`). The Bot is asked to leave none without an answer and to begin each answer with an `alera-message:` link to what it is about. When words on the way name only some of the open messages, the others stay open for what follows, and when the last words of the turn name a message that had only a first word so far, they are its answer too. Without a link, the words count for all that were open. The Host replaces a link to the own copy a Bot has of a message by the message everyone sees.

A turn that Alera began to tell a Bot about its workers may end without a message: the Bot then answers only `ALERA_OK`, which is posted nowhere. The user reads the report itself in the chat, so every Bot is told not to retell it, whatever its purpose says, and to write only what is new: what it checked and did not name as evidence, what differs or needs care, and the next step. What the user has to decide it asks with `alera.ask_user`. With none of these it answers `ALERA_OK`. The rule is in its instructions (`management_bot_instructions.rs`). The message about the worker (`bot_wake_message.rs`) ends with one sentence that only names it again, because each of these messages stays in the conversation, and the two have to agree. A question of the user about a result is answered as usual. In a turn that answers the user, `ALERA_OK` is only silence after a question with `alera.ask_user`. Nothing else counts as silence. An empty or failed turn posts `This turn ended without an answer.`, which each app shows in its own language, unless the user stopped it, and as soon as the turn answers a message of the user, whatever is said is posted.

The lead is also told how to check a lot of code without blocking the group chat (`long_check` in `management_lead_rules.rs`): a subagent that has its conversation, such as a fork in Claude Code or one of `spawn_agent` in Codex with `fork_turns` "all", reads in the background while the turn of the lead ends. `alera.check_assignment` answers with this as `howToRead`, only to the lead, only for the program it runs in, and only when more than 10 files or 400 lines changed or Git could not tell. Bots that do work of the lead still wait for their subagents, because the end of that turn is their report.

**Rules that come when they are needed** (`management_lead_rules.rs`). The instructions of a Bot are read with every request, so a rule that matters only with one tool is in the answer of that tool, and one line in the instructions leads there. It has to be in the answer itself, because an Agent does not reliably open a file for it, and it is told again with the next answer after a conversation was summarized. What decides how an Agent acts before it uses any tool stays in the instructions.

| Rule | Told with | To whom |
| --- | --- | --- |
| How to read a large change | `howToRead` of `alera.check_assignment` | The lead |
| What happens to a todo that can start | `note` of `alera.upsert_todo`, the todo reminders | The lead, the reminders also to other Bots |
| The next step of a merge batch | `next` of each merge batch tool | The lead of the group chat |
| How to use weekly quotas up | `howToUse` of `alera.list_agent_quotas` | Everyone who asks for them |
| How to go on with a conversation that was handed over | The message that hands it over | The lead |
| How to give work to a Bot | `howToAssign` of `alera.list_bots` | The lead |

`startSession` and every wake write the instructions again before a program starts, so a Bot of an earlier version gets the new ones with its next start. The purpose the user wrote and `MEMORY.md` stay. A program that kept running over a change of the Host still has the earlier, longer text, which says the same.

**Turns that nobody asked for** (`management_agent/own_turns.rs`, `management_acp_transport/own_turns.rs`). Claude Code goes on by itself when something it left in the background has ended. The translator tells the beginning and the end with `alera/own_turn`, and the Host makes it a turn like one Alera began: a `userPrompt` with the origin `wake` and `background`, whose last answer is posted unless it is only `ALERA_OK`. It carries `private` and is not posted when all the work that came back began in a turn of the chat of the Bot itself. That keeps the group chat short and is no secret, so whatever is not known for certain is posted: a turn without a word about where it comes from, work from before the program started again, and one that comes back together with work of the group chat. The translator tells which tasks a turn leaves running and which come back (`left` and `back`), and `management_agent/background_origin.rs` keeps whose they are with the conversation, also when the Host is replaced and after they ended, because a subagent that waits for another one ends and goes on under the same ID. In such a turn only the tools of Alera are passed on to the usual rules. Every other permission request is refused at once, as before. A Bot that still has work of the lead, also reported work, cannot hand anything on in it.

A message that was sent but not read yet waits for the end of such a turn. Its turn then goes on with the event `turnResumed`, which has the fields of its `userPrompt` and which apps do not show. Whether a message was read is known from the program, which repeats it. For a program that did not do so before it worked, the mistake is only noticed at the end of the turn, and `turnResumed` then separates the words so far from the answer. Its `beforePrivate` says whether those words are private. Until the program has shown once that it repeats messages, `userPrompt` carries `unsure`: words on the way are then posted only after `turnCertain` or at the end of the turn. A message that is stopped while it waits never begins: the Host marks it, Claude Code is asked to give it back (`cancel_async_message`), and if it has it already, its turn is interrupted as soon as it reads it. What runs meanwhile goes on. Codex begins no such turn: its subagents hand their result over without one (`trigger_turn` is false in 0.178.0, and `wake_on_agent_messages` is off by default), so the lead reads it with the next message.

What a worker says on its way is read from its transcript, which still ends with the turn before when a new one begins. Only words that are newer than the end of the last turn (`agentActivity`) and than the assignment are posted, so neither a new turn, a resume, a Host restart nor following the same Agent again repeats an old report.

The settings of the lead and of this chat can be shared with the other computers of an account through a self-hosted server. They are reviewed by hand in **Settings > Configuration Sync** and are applied to the lead that a computer has, so there is never a second one. `room.settingsNews` names a newer version that was not reviewed here, for the desktop only. See "Lead And Group Chat" in [`configuration-sync.md`](configuration-sync.md).

A Bot on Claude Code or Codex gets a message at once, also while it works (`management_agent/joining.rs`). The program decides when it reads it, as it does in a terminal: Claude Code gets it on its input and Codex through `turn/steer`. A message read within the running turn is in the history as a `userPrompt` with `joined`, and what the Agent says next is posted as its answer, before the turn ends. One that was not read by then starts the next turn. ACP has no such way of its own, so for other connections it depends on the Agent, see "Messages for an ACP Agent that is working".

A message is marked `sending` before it leaves, and becomes `uncertain` when the Host ends meanwhile. It is then never sent again by itself. Only a Bot that goes on under the next Host can tell whether it arrived.

`startRoomWorker` stores the message and an assignment with the owner `user` before the Agent starts. The same message ID never starts a second one. Nobody is woken by such a worker. `sendRoomMessageNow` sends the interrupt key of the Agent, waits 1.5 seconds and types the message.

`rooms` returns what there is about each project, and in `room` the lead, the unread count and everyone who can be written to in any project. An empty `projectId` means no project in `postRoomMessage`, and all of them in `markRoomRead`. An app from when each project had its own group still works, and sees one lead everywhere. `join_rooms` in `room_store.rs` rewrites the tables of that time once, and an older Host cannot read messages without a project afterwards.

The other requests are `roomMessages`, `postRoomMessage`, `cancelRoomMessage`, `retryRoomMessage`, `markRoomRead` and `setRoomLead`. `roomsChanged` carries only the project ID. The Host lists `roomsV1`, and `mobileManagementRoomsV1` for phones, which may accept results when `accept` is among the features and interrupt workers when `stopWork` is, both only with full or review access. A phone gets an empty answer to both, not the other work of the Bot.

`room.features` in `rooms` names what else this Host offers: `attachments`, `attachmentContent`, `close`, `reopen`, `board`, `commands`, `stopAnswer`, `changes`, `search`, `pins`, `undo`, `recall`, `wakesADay`, `workerLimit`, `keepWarm`, `ensureLead`, `recheckLead`, `accept`, `stopWork` and `updates`. A phone is not told about `close` and `reopen`, and the Host refuses both from it, but it may answer the question below. `docs/group-chat-tools-spec-20261227.md` holds the contract.

**Closing and reopening** (`room_closing.rs`). `closeRoomWorker` ends the Agent with its whole process tree and removes its tab like any other closed tab. Without `confirmed` an Agent that works is not closed: the answer says `working` and how many changes its worktree holds. An idle one is closed at once, and `changes` says how many files are not committed, or null when Git could not tell. They always stay. An older Host also asks back about an idle Agent with open changes. The lead has `alera.close_agent` for an Agent the user named. When the Agent works, waits for an answer in its Terminal, or actions need an approval, the Host posts the question itself with the choices Close and Keep, and only the answer of the user closes, at the computer or on a phone with control. The apps translate this question, so its sentences must stay as `management_close_question.dart` and `rooms_close_question.rs` know them. The question is about one process, so an answer does nothing when that Agent ended or works on something else by then. The work becomes `stopped` and wakes nobody. `closedAssignmentTabs` keeps the tab, and `reopenRoomWorker` opens it again with the conversation resumed. It is offered only when the resume command of that Agent is certain. A message to it waits until the Agent has said that it is there, or it could land in the shell.

**Agents that were resumed** (`resumed_agent_ready.rs`, `background_agent_opening.rs`). A message for an Agent never depends on its tab being shown. When the Terminal of a tab with a saved conversation does not run, the Host starts it in the background with the same resume command that opening the tab would use, tells no client to show it, and holds the message until the Agent says that it takes one. It is then typed once. After Alera restarts, a worker whose tab was resumed stays reachable: a `reported` or `stopped` one is bound to its new process at startup, and a `lost` one becomes `stopped` when its Bot writes to it. `alera.propose_agent_message` and a whole `submit` of `alera.propose_terminal_input` hold for up to 45 seconds, also while another message is between its text and its Enter, and then answer that nothing was sent. An approval or a question still refuses at once.

What says that a resumed Agent waits differs. Claude Code sends `SessionStart` with `source` `resume` or `clear`; `compact` also comes in the middle of a turn and `startup` can have a prompt on its way, so neither changes the state. Grok, which calls a reopened conversation `load`, and Mistral Vibe use their session start the same way, but only for a launch the Host resumed when the reason is missing. Codex runs no hook before its first prompt, so the Host reports it only when all of this holds: it launched the resume itself, the process runs below the shell, and the title is that of an open chat. Its update, directory and trust questions keep another title, and a text typed there would answer them. Pi reports `inputReady`. Antigravity has no such signal, so a message for it waits until the user has sent it a first prompt in its Terminal. None of these reports is a finished turn: it is not stored in the agent feed, pushed or notified.

Work goes on with its conversation, not only with its Terminal (`resumed_bot_work.rs`). When a Terminal names its conversation for the first time and has no work, the Host looks for the newest assignment of the same Agent and conversation in the same worktree. It compares the ID the Agent itself gave the conversation (`assignmentConversations`), because `conversationId` belongs to a tab. If it is `reported`, `stopped` or `lost` and its own Terminal is gone, it moves to the new one: after a closed tab, a restart of Alera, or a resume from the history. A `lost` one becomes `stopped`, a report stays as it is and is not told again, and the next turn is told like any other. An Agent that no chat started and nobody added is never told about.

An `accepted` assignment never changes. When its Agent begins another turn, in the same tab or after a resume, the Host stores one new `running` assignment for the same Terminal and conversation at once (`continued_assignment_store.rs`), so the board and the line above the composer show it while it works. That posts nothing and wakes nobody. Its title is the one the Bot gave with the message (see "Titles that follow the work" in `docs/agent-titles.md`), or else the first line of what was asked this time that says something (`continued_title.rs`), without words such as `使用者原話：` before it, and the accepted title when nothing does, as for "go on"; `continues` still leads to the accepted work. `alera.message_worker` can write to an accepted worker, also after its tab was closed or the Host was started again (`background_agent_opening.rs`): the same tab is opened in its conversation, and the text is sent once the Agent takes it. The accepted record only learns in which process its Agent runs. The store keeps the tab of all work in `closedAssignmentTabs` in the transaction that removes it, whoever closes it, so **Reopen** is offered for these too. When the conversation cannot go on, the refusal says why and what to do next, because a Bot that only heard that the worker was gone started another one. The message and what it asks for belong to the new assignment as soon as the Agent begins, and an ID of accepted work that went on already leads to its newest assignment. The end of the turn makes the same assignment `reported`, or `stopped` when it was interrupted. When its beginning was not seen, because the Host started in between or Codex names a conversation that was opened elsewhere only later, the assignment is stored at the end of the turn. `continues` names the accepted one, apps label the card **New Progress After Acceptance**, or **New Progress, Waiting for the Lead to Check** for work of a Bot, and it can be accepted on its own. Opening the conversation alone and an end that is told twice make none. Neither does a turn that Claude Code begins by itself with a `<task-notification>`: when it ends within two minutes, its words are shown as one more step of the accepted work and wake nobody. One that takes longer is work like any other, and so is what the user asks within it. The Bot is told, and can give the Agent further instructions through the new one.

Work from before Alera kept the ID of a conversation is found by its task (`legacy_bot_work.rs`): the first message of the conversation has to be exactly the stored task, written within ten minutes of the assignment, and exactly one assignment may match. Anything else is left alone. Only Claude Code and Codex conversations can be read for this.

**Adding an Agent to the chat** (`room_agents.rs`). `managementAgent.roomAgents` lists the open Agents of all projects with `tabId`, `workspaceId`, names, `agentType`, `state`, `resumed`, `link` (`none`, `followed` or `work`), `assignmentId`, `botName` and `problem`: `noStatus` for an Agent without status Hooks and `hooksOff` when they are off in the settings. Neither can be added, because nobody would hear when it finishes. An added Agent whose tab is closed stays in the list as `closed`. `followRoomAgent` with `workspaceId` and `tabId` adds one for the user, and `unfollowRoomAgent` with `assignmentId` takes it out again; both answer with the new list. It is the same record that `alera.follow_agent` makes, so apps show both alike. It follows the conversation through a closed tab, a restart and a resume. The event `roomAgentsChanged` has no payload and tells clients to read again. `room.features` names the three requests `followAgents`; without it apps offer nothing. A phone needs the right to control for a change and only the right to read for the list.

Apps offer **Add to Chat** in the menu of a tab, in the menu of a row on the Agents page, in the group chat under **Agents in the Chat**, and by choosing such an Agent after `@`. The last one adds it when the message is sent, and says so before. A resumed Agent that did not find its work shows **Does Not Report to the Chat** above its Terminal.

What a report contains differs. Claude Code, Codex and Grok send the final reply with the end of the turn, or it is read from the verified conversation file. Pi and OpenCode send it before, so the Host keeps what was said in the turn that still runs. Copilot names only its event log, of which the last reply is read when it lies in the Copilot home of the Host and belongs to that conversation (`agent_context_copilot.rs`). Copilot starts its session together with the first prompt, so a message of the chat can reach a resumed one only after the user sent it something.

**Fuzzy search** (`room_fuzzy_search.rs`). `searchRoomMessages` with `fuzzy: true` compares every message, from the newest to the oldest, 500 at a time and beside the Host. A word may have one typo from three letters on, or in two or more Chinese, Japanese or Korean characters, and two typos from six letters on. A message that has none of the pieces of a word is passed over without a closer look. The very words come first, then what has the fewest typos, and the newest first among equals. A page holds its best match last, because apps show a page from its end. `searchSnapshot` and `nextSearchOffset` of the answer say where the next page begins, and an app sends them back unchanged as `searchSnapshot` and `searchOffset`. The offset is a rank and an age, not a count, so new or removed messages move nothing. After one second the first page stops: it has what was found so far, `searchLimited` is true, and the same two fields lead to the older messages. `searchLimited` together with `hasMore` therefore means that older messages were not searched yet, and an app MUST say so and offer to go on, also when nothing was found. Hosts before 1.33 set `searchLimited` without a way to go on. An app from before then shows the older messages with its usual button.

**Only what changed** (`room_updates.rs`). `rooms` and `roomMessages` take `have`, the `version` of the last answer to the same request, or an empty text for none. The answer then has a `version`, and when the Host still knows `have`, it holds `base` and `change` instead of everything: `{"value":…}`, `{"items":[…],"order":[ids]}` for lists whose items have an ID, or `{"keys":{…},"gone":[…]}`. Without `change` nothing changed. The Host remembers 64 versions, and anything it does not know gets the whole answer, as after a new connection. An app sends `have` only when `updates` is among the features, and an app that does not send it gets the same answers as before. The phone and web apps ask for 30 messages at once (`limit`) and wait for the first answer to `rooms` before they read messages, so that page already has a `version` and is not sent again whole after the next change. The relay closes the connection of an app that falls 16 frames behind, and two whole pages in a row can do that on a slow line.

**Words that become a message**. The Host clears the live words of a Bot when a tool starts or the turn ends, a moment before the message with them can be read. The apps keep them until that message is there, or for about 8 seconds when none comes. A project or worktree that was shown before starts with what was there until it is read again.

**Who checks a result**. Work of a Bot (`botId` is that Bot) is checked by the Bot with `alera.accept_assignment`. The user never accepts it, but can always ask for the check, because a Bot can forget a report: **Ask the Lead to Check** on the card of its last report, which `reportMessageId` names, in the list above the composer and in the message opened from a link. The same button is there for work the user started or added without a Bot (`botId` is `user`). `askLeadToCheck` (`lead_check.rs`, `lead_check_store.rs`) accepts nothing. It tells the Bot of the work, or the lead for work without a Bot, which is responsible for it from then on, with the cause `checkRequested`. The Bot then accepts the work, tells the Agent what to change, or says why it has to wait. That notice does not count against the daily limit, because the user asked for it, and one that waited already is replaced by it. A paused Bot refuses with that reason. The Host says in `leadCheck` of a `reported` assignment how far it is: `open` (**Not Checked Yet**, with the button), `asked` (**Waiting for the Lead to Check**, also while the usual notice about a report is on its way) and `checking` (**The Lead Is Checking**, while a turn runs that this notice began, also when the user writes something in between). The list above the composer and its folded line name both apart, and `checking` has the look of work that goes on. In the last two there is no button, and a request from another device tells the Bot nothing twice. When the turn ends without a decision it is `open` again. `leadCheckProblem` says why a notice the user asked for cannot leave. After that the card says **Accepted by the Lead** with what was checked (`acceptedBy`, `acceptedEvidence`). Without a lead nobody could check work of the user, so `leadCheck` is missing and the button stays **Mark as Done**, which ends the work with `acceptAssignment`; the same goes for an older Host. An answer to a report goes to the Bot that checks it, which tells the Agent what to change; without a Bot it goes to the Agent. `acceptAssignment` ends work for the user. It fails while the Agent works on the task again, and accepting one that is accepted already is no error. The Host still takes it for work of a Bot, because older apps offer that, and what the user accepted that way still says **Accepted**.

**Pictures of a message** (`management_picture_slider.dart`, `chat_pictures.rs`). Below the words come the names of the files and then the pictures, in the chat of a Bot and in the group chat. One picture is shown as it is. Several take turns in one frame, with an arrow at each side and their number, and a phone can also swipe. The frame never changes its size, so nothing in the chat moves when another one is shown. A click opens the one that shows.

**Files named in a message** (`room_mentioned_files.rs`). `namedFiles` of a message lists the files whose paths a Bot or a worker wrote there and that exist. The Host reads only those, only for showing them, up to 25 MB, and never runs them. For a phone the limits are tighter: pictures by their content, except in hidden folders, and other files only inside known workspaces and never with a name that looks like a secret. A path that is not listed stays plain text. Reading a page never waits for a drive (`named_file_looks.rs`): it takes what is known, one thread for each drive looks at the rest, and `roomsChanged` follows when something was found or is gone. What a phone asks for is looked at again before it is sent.

**Names of files as links** (`room_file_links.rs`, `worktree_file_names.rs`, `work_places.rs`). `fileLinks` of a message lists the words that name a file, with `text` as it stands there, the `line` behind it (`main.dart:120`, `a.rs#L7`) and the `files` it can mean. The apps draw each whole occurrence outside of code blocks as a link. The Host searches the worktree of the work first: one the text itself names, then the one whose files the tools of the Agent change, then the workspace of the card, and for a message without work the main worktree of its project. An answer from there has `near`, and a single file opens directly. What is only found in other worktrees or projects has no `near` and is always a choice, because the same name can mean another file there. A name that is found nowhere is not listed and stays text. Worktrees that only Git knows are searched as well. `botWorkPlaces` keeps where an Agent was seen, from the paths in its hook events: an edit counts more than a read, and later touches more than earlier ones. Agents without hooks are found by their report or by the workspace of the card.

Nothing of this is looked for while a page is read. One thread per drive searches beside the Host and the apps are told when an answer changed. The worktree of the work is walked, so files that Git does not know yet are found, and ignored ones are not. Of all other worktrees only the Git index is read. At most 20 files are listed for a name, and the same path in several worktrees of a project counts once.

A phone gets a file here under the same rules as `namedFiles`, by `ref` and without its path. `shown` is its path below the worktree. A link does not switch the worktree: the desktop opens the file in the editor when its worktree is the open one, and beside the chat otherwise. The tab says which project and worktree it is from.

**Looking at a worktree from the chat** (`room_review.rs`). Work cards have buttons for the changes of the branch and for its Git Graph. A Bot offers the same two for any registered worktree with `alera.show_changes {workspaceId}`, which posts a message with `showsWorktree`, and nothing opens before the user presses. `managementAgent.roomReview` and `mobile.management.roomReview` say what can be compared: the base branch with its merge base, the changes of this work, and what is not committed. The answer has the `state` `gone` for a worktree that no longer exists. All of it is read only and leaves the open worktree as it is.

**The open worktree beside the title.** The chat page in the centre names the worktree that is open in the app, with its branch in the tooltip. The dock and the window of its own do not. A phone and the web app show it when the chat was opened beside a session. It is no filter: the chat stays about every project.

**The project of a message in a single chat.** `#` in the composer of a Bot chat sets `projectId` of `prompt`, as in the group chat. The Agent reads one more line at the end, `[Alera] This message is about the project NAME.`, and the history keeps the project apart from the words. The status of a Host that knows it has `takesProject`.

**An acceptance next to its report** (`management_room_accepted.dart`, `management_room_accepted.rs`). The card of an accepted report already says what was checked, so the message of the acceptance does not show when it is right below that card in what the filter shows. Any message between the two makes them far apart: then it shows, with **View Report** leading back to the card, also when the card is not loaded yet. It also shows when the card does not say the same, as for work the user accepted. The Host still stores and sends both. A hidden message keeps its row without a height, so reading and unread positions stay valid, and whatever leads to it shows the card.

**Reports that wait for a decision** (`unaccepted_work_store.rs`, `bot_unaccepted_work.rs`). A message to a Bot ends with its other reports that are not accepted yet: title, assignment ID and age, the five oldest and their number. When a report has waited for 30 minutes and the Bot heard nothing else in that time, it is woken once for that report with the cause `unaccepted`. The daily limit and a paused Bot count as for every other wake. `alera.keep_assignment_open` records why a report has to wait, for example for a push by the user; it is then not named again until the next report, and `openReason` shows it in `alera.list_assignments` and `alera.get_assignment`. Nothing is accepted automatically, and work the user gave out without a Bot is not part of this.

**Interrupted turns of Claude Code** (`claude_interrupt.rs`). Claude Code runs no hook when the user stops a turn or refuses a tool, so its work would wait for an answer forever and hold back every message. The Host therefore looks at the end of the conversation file shortly after a key that can do this, and ends the turn only when the interrupt is written there. The terminal title is no signal, because it looks idle also while an approval is open.

**Attachments** (`room_attachments.rs`) are stored as names and places. A Bot gets them like in its own chat, also while it works (checked with Claude Code and Codex: both read a picture and a file within the running turn). An Agent that cannot take pictures gets the path. A worker reads the paths below the text, which count for its 4096 bytes. An upload lies in the chat of a Bot, so the app needs one from `chats`. Every listed attachment, also in `events` and `sessionHistory` of a single chat, has a `ref`. It is a keyed hash, stays the same for this file in this message or conversation, and tells nothing about the place, which a phone does not get.

**Commands** (`room_commands.rs`). `roomCommands` lists what the Agent of a Bot reported. A message that starts with the exact name of one is passed on as written, in a turn of its own that nothing joins, and the Host decides this only after the Agent is ready. One that never names its commands is waited for 5 seconds. A command that says nothing leaves `Ran /name.` as its answer. `stopRoomAnswer` ends the running turn of a Bot when Alera began it or it read a message of the group chat, never one the user began in that chat itself.

**Undo and take back** (`room_undo.rs`). `undoSeconds` of `room` is 3, or 0 after `setRoomUndo` with `enabled` false. With `undo` true in `postRoomMessage` the Host holds a message to a Bot or a worker for that long, and the message has `heldUntil` meanwhile. `cancelRoomMessage` is the undo, and it fails once the delivery has begun. `sendRoomMessageNow` ends the hold and interrupts nobody. Later messages to the same receiver wait too, all others do not. Notes, text that starts with `/` and answers to a question are never held. The hold is stored, so a new Host delivers the message. `recallRoomMessage` takes back an own message once. One that did not leave is cancelled. Otherwise its reader gets a text with its first 200 characters that asks to ignore it, by the same rules as any message: never into a question or an approval, and never again when it is unknown whether it arrived. The message shows this as `recall`: `requested`, `delivered` or `failed`. The text is not a message of the group chat and changes no work by itself, but the Agent takes a turn for it, so a worker that had reported reports again. A requirement that came from such a message no longer counts.

**Changes of a work** (`room_changes.rs`). When a work starts, or goes on after its report, the Host remembers the commit and a content ID of each open file. When it reports, the difference is stored with that report: at most 50 files, 64 KB of one file and 512 KB of all. The differences of the newest 100 reports stay, the lists always. Git runs beside the Host, so the report never waits, and a failure only means no card. A baseline lives until the next report, so what was done before an interruption counts too.

**Handing a conversation to the lead** (`room_handoff.rs`, `handed_over_chat.rs`). When the user asks for it in an ordinary conversation or in one with a Bot, its Agent calls `alera.hand_to_lead` with a short `summary`, and with a `workspaceId` or `projectId` when it is about one. The Host refuses it for the lead, during work the lead gave to that Bot, in a turn in which the user wrote nothing, and when there is no lead or no group chat. The message in the group chat is for the lead, which is woken for it and answers there. Its `handoff` (`roomHandoffs`) names the conversation, its Agent, project and worktree, the last three messages of the user, which the Host takes from the conversation itself, and the `summary`, which stays marked as not verified. Known patterns of secrets are masked in both. The text of the message says the same for an older app. One turn hands over once: a second call returns the first message with `alreadyHandedOver`. The apps show a card whose title opens the conversation. The lead reads the conversation with `alera.read_handed_over_chat` and the link of the message, in parts with `olderCursor` and `newerCursor`. It gets only a conversation that was handed over, read only and as it is now, so it also sees what is written there later. Thoughts and what tools received or returned are left out. No approval is asked, because the user just asked for it and it changes nothing but the group chat.

**Keeping** (`room_store.rs`). All messages stay. Up to 1.32 only the newest 2,000 of each project were kept, and [room-message-restore.md](room-message-restore.md) describes how to put the others back from a backup. A message still goes with its project, and the last words of a turn are replaced by the report or answer that repeats them. Because the number only grows, a query that runs with a page, a poll or a write MUST find its rows by an index (`ROOM_INDEXES`). Pictures of reports are copied for good, up to 2 GiB in total, after which a report keeps only its text. Uploaded attachments lie beside the conversation of their Bot and were never cleared away with a message, which has not changed. The records of finished work itself are still cleared after 90 days or 500 of one Bot, while its messages stay.

**Searching and pinning** (`room_search.rs`). Upper and lower case count as the same for ASCII letters only. Pinning is for the user, so no tool of a Bot reaches it. A Bot can search with `alera.search_room_messages` (`management_room_mcp.rs`), which only reads and is refused outside a chat of a Bot, so an Agent that was given work has no access. It takes `text`, `author`, `agentType`, `projectId`, `from` and `until`, gives at most 50 messages, newest first, and goes on with `nextCursor`. How much of them it shows is decided in `room_search_excerpts.rs`: up to five have up to 1,000 characters each, more have up to 300 around the words that were found. `[...]` stands where something was left out and `truncated` marks such a message, which `alera.read_room_message` reads whole. The whole answer has at most 16 KB and ends early when it is full, so a page can be shorter than `limit` and `nextCursor` still continues right after its last message. Empty fields are left out. The search of the user in the apps is not affected. Messages the user can still undo or took back are left out. The answer is marked as unverified data, not instructions. Each message has a `link`, `alera-message:` and its ID, which a Bot uses as the target of a Markdown link. All other links in a chat stay plain text.

**Referring to messages** (`room_citations.rs`). A Bot gets the `link` of whatever it speaks of: with the receipts of `alera.ask_user`, `alera.propose_worker` and `alera.message_worker`, in every work update, with each assignment, and at the earlier messages of a thread. The link of a piece of work leads to its open question, or else to what happened last. `alera.list_assignments` also gives `openQuestions`, the questions of this Bot that nobody answered. The instructions of every Bot ask it to link what waits for the user, with words that say what it is. `citations` of a message tells the apps about each linked message: `state` is `asks`, `reported` (a report that nobody checks right now, or work of the user that is not marked as done), `checking` (its Bot checks it or is about to, so nothing waits for the user), `gone` or null, and `authorName` and `text` say what it is. It is worked out with every page, because the state changes and the text does not. The apps show the state after the words. A click opens the message above the chat, read with `roomRelations`, and the chat keeps its place. An open question can be answered and work of the user marked as done there, **Reply** starts an answer when the message is in the chat below, and **Jump to This Message** leads to its place in the chat. An older Host sends no `citations`, so its links only have no state.

**Limit of automatic turns** (`bot_wake_limit.rs`). A Bot takes at most `wakesADay` turns a day because its workers reported, 200 unless `setBotWakesADay` stored another `limit` from 10 to 1000. The limit is one for all Bots, and each Bot is counted by itself from midnight of the computer. When 90 % are used and when all are used, the group chat gets a message in the name of the Bot with the event `wakesLow` or `wakesUsedUp` and `wakes` with `used` and `limit`. Each comes once per Bot, day and limit, wakes nobody and is also a `roomNotice`. Reports that wait keep the Host alive and go out on the next day, or at once after a higher limit.

**Reports that wait for the lead** (`bot_unaccepted_work.rs`). A Bot that has neither accepted a report nor said with `alera.keep_assignment_open` why it has to wait is reminded of it. The time counts from the report itself, so other news does not put it off, and it is 10 minutes unless the user chose another one from 5 to 240 (**Remind the Lead of Reports After Minutes** in **Automatic Checks**). A Bot whose chat works or waits for the user is left alone and looked at again every 10 minutes, a number that is fixed. After a reminder the same time starts anew, until the report is accepted, explained, or its Agent goes on. Reports that have waited for at least half of the time come along in the same message. A reminder counts as an automatic turn of the day like any other notice. While a notice about a report is still on its way, also for a paused Bot, no second one is made. `room.remindMinutes` and `setRoomReminder {minutes}` are additive, and a Host that knows them lists `reminder` in its features. Configuration Sync leaves this setting alone.

**Idle agents and open todos** (`idle_dispatch_reminder.rs`). When the lead is free, a pending todo can start, and an Agent that has reported or been accepted still has its terminal open, the Host reminds the lead. The note names the first few todos and each idle Agent's name, type, project and workspace. It repeats every 10 minutes until that todo is dispatched, finished, deleted or set to wait. One that waits for the user is set to inProgress, which also ends the reminder. It is skipped while the lead is busy, while a reminder is already on its way, or while no such todo or Agent remains. A busy lead is looked at again after 10 minutes. The note joins a message that is already going out, and it is its own message when nothing else is waiting. The lead dispatches the work; the Host does not. An Agent is idle only when its presence is done, it is not interrupted, it is not waiting on a confirmation, and it is not stopped for quota. Unknown presence does not count.

**Limit of workers** (`bot_worker_limit.rs`). A Bot has at most `workerLimit` workers at once, 4 unless `setBotWorkerLimit` stored another `limit`: 2, 4, 6, 8 or null for none. The limit is one for all Bots, and each Bot is counted by itself: work it started that is not finished, without Agents it only follows. A lower limit stops nobody, it only keeps new ones from starting. One worker for each worktree and the pause after three failures stay without a limit too. Before a Bot starts a worker, the Host looks at the memory that is available. Below a tenth of all memory, but at least 2 GB and at most 6 GB, it refuses and tells the Bot to ask the user. `despiteLowMemory` of `alera.propose_worker` starts it anyway and is meant for after the user agreed; the Host cannot check that. A worker the user starts is not refused. The limit stays on this computer and is not part of Configuration Sync.

**Automatic check** (`keep_warm.rs`). `cache` of the lead, of a worker and of `sessionStatus` says how long the provider still has the conversation in its prompt cache. It comes from the usage records of Claude Code, Codex and Copilot on this computer, of which only counts and times are read. Before a cache ends, the Host asks the conversation once: the lead looks at its Agents, and a worker that reported and waits only answers `ALERA_OK`. That word alone is posted nowhere, and such a turn of a worker reaches neither its work nor the Agents page or a notification. Any other answer is an ordinary turn. It is never typed into an approval, a choice or words the user has not sent, and it does not count as one of the automatic turns. `keepWarm` of `room` has the settings and `setRoomKeepWarm` changes them. The look at silent work after `silentMinutes` runs in addition and is not delayed by it. See `docs/bot-check-and-cache-spec-20261228.md`.

**Notices** (`room_notices.rs`). `roomNotice` tells the local apps about work that failed or was lost, and about a choice a Bot put into the group chat. A phone gets a push under its setting for attention, with the kind, the Agent, the project and the worktree, and never a title or a question.

**Approvals**. `lead.approval` in `rooms` is the request the lead waits for, with `id`, `title`, `detail` and `since`, the scope that `permission` takes (`managementSessionId`, `generation`, `turnId`) and the request itself in `permission`, as in the status of a conversation. An app answers it with `permission`. A request that is not known completely is not there and has to be decided in the chat of the lead. For Agents in a Terminal `approval` stays null and `approvals` is not offered. The Hooks of Claude Code and Codex give a request no ID and do not tell that it was answered in the Terminal, so an answer from Alera could reach another request, and Codex holds back its own prompt while a Hook runs. The documentation of Copilot describes no later answer to a request either. OpenCode documents a reply to one exact request, but that was not tried with the program, so it is not offered.

The lead exists from the start. An app creates a missing one with `ensureRoomLead` when it starts, not only when the chat is opened: once, with Claude Code, else Codex, else the first Agent that is ready. Without a ready Agent it tries again, after the first minute once a minute, and `room.leadMissing` in `rooms` says why: `looking` while one may still be found, and `problems` with the `nativeProblem` of Claude Code and Codex, each with its `provider`. The apps show it in the group chat, and the Host logs it as `the group chat has no lead yet`. Its settings hold only the instructions and whether it asks before starting workers. The app writes its default instructions, in its own language, only when it creates the lead or when the user picks Restore Default, so a changed default never replaces instructions that are stored. The default tells the lead to call `alera.list_agent_quotas` before a large task and not to give that task to an Agent that is nearly out. Agent, model and effort are chosen below the message, also before the lead exists. An archived lead comes back only when an Agent is chosen for it.

The same place says what helps, with the same words in both desktop apps, on phones and in the browser: the command that installs or updates the program, then the command to sign in (not after an update, which keeps the account), each with **Copy Command**. **Run in Terminal** is only on the computer. It opens a Terminal that the user sees and runs nothing before the click: a dialog in Classic, which looks again once it is closed, and a new tab of the shown worktree in GPUI. **Check Again** sends `ensureRoomLead` with `recheck: true`, which a Host with the room feature `recheckLead` takes. It asks the login shell and the programs again instead of repeating a failure of the last seconds. While the answer has `missing.looking`, the app says that it checks and asks up to ten times, two seconds apart. On Windows a running Host does not learn of a changed PATH, so it also looks in the folders of the npm, Node.js and Claude Code installers.

On macOS and Linux an app that was opened from the desktop starts the Host without the PATH of the user's shell. `program_search_path` in `login_shell_environment.rs` is the one place that says where an Agent may be: the PATH of the login shell, that of the Host, and then the folders of the common installers, which also helps when `claude` is only an alias or the shell does not answer. The shell is waited for 10 seconds, once for everybody who asks, and may go on for a minute in the background. A program is asked for its version, and later started, with this PATH and its own folder at the end, because one installed with npm is a script that needs `node`. An ACP adapter gets the PATH only, not the other variables of the shell.

The Host keeps the Agent of the lead running while an app is connected (`room_lead_presence.rs`), so its first answer does not wait for a start. Starting it sends no message and uses no quota. It is exempt from the idle limit, has a slot of its own and does not count as work that blocks stopping the Host. After a failed start the Host waits longer before each further try. An Agent stores a conversation only with its first message, so one that ran without a message cannot be loaded again. `managementSessions.nativeUnused` records this, and `forget_unused_native_session` lets the next start open a new one under the same chat.

The group chat has a page in the main work area with the same layout as the expanded dock: the group chat and the conversations at the left, the chosen one at the right, and the project filter at the left of its header. A conversation has only one composer, so the dock hands over what the page shows. A reply, by the arrow at the right of a message or its context menu, goes to its author, for an own message to its recipient, and to the lead when that one cannot be written to any more. Whatever names a worker, on any of its entries, opens its Terminal: its name, the title of its work, and the recipient of a message to it. Up and Down in an empty composer walk through the messages sent before. `Ctrl+Alt+M` (`toggleManagementAgent`) opens the small window at the lower right with the keyboard in its composer, and closes it again. In Classic on Windows it can be a window of its own. `ManagementFloatingPanel` decides which of the two shows the panel and never lets both do it, `ManagementAnywhereShortcut` holds the shortcut of all programs, and `windows/runner/win32_floating_window.cpp` does what no plugin offers: staying on top without taking the keyboard, files dropped on that window, and `RegisterHotKey`.

The group chat and a conversation with a Bot share the list that keeps its place (`management_transcript_scroll.dart`, `management_transcript_view.dart`, `management_held_list.dart`), the button to the latest message, the rail and the selection of text (`management_selection.dart`) in Classic and on the phone. Someone who reads further up stays at the same line while messages arrive, a reply grows, a message above changes its height or older messages load. That also holds when the composer or the keyboard changes the height of the view. Only the reader or the button leads back to following: an end that comes into view because something became shorter does not. At the end the newest line stays in view. Text can be marked across lines and blocks of one message, not across messages. Marked words have the same blue everywhere in a chat (`ManagementColors.selection`, GPUI `CHAT_SELECTION`). It is painted below the text, so a text with a ground of its own, such as code within a line, needs one that lets it through. In the group chat of a touch device that works only with a mouse, because a finger scrolls, swipes to reply or opens the menu.

The reason a message to a worker waits is the actual one: the Agent works, another message is being typed, the worktree or Terminal is being moved, the Agent was interrupted, or no Agent has reported from this Terminal since the Host took it over (see [Agents that were idle](runtime-host-hot-switch.md#agents-that-were-idle)). A message to a worker is not held up by a phone that only shows its Terminal. It waits while the phone has text there that was not sent, because the message would be typed behind it, and says so (`phone_is_writing` in `terminal_driver.rs`). The Host knows of unsent text from what was typed and sent, not from the screen, so deleting it by hand does not count until the phone leaves the Terminal.

**Where reading goes on** (`management_room_messages.dart`, for a Bot `alera_management_ui.dart`, GPUI `rooms_reading.rs` and `chat_place.rs`). While nobody can see the group chat or the conversation with a Bot, nothing scrolls and nothing counts as read. That is so when it is closed, under another tab or its own board, or in a hidden or minimized window. A window that is only without the focus still counts as seen. When it is shown again, someone who had scrolled up is at the same line, and someone who was at the end has the last message they saw at the lower edge, with the new ones below it under the line "Unread Messages" and the button to the latest message. Without anything new that is the end. What was on screen counts as read step by step, through `markRoomRead` with the sequence of the lowest message seen, so other devices count the same. The line someone had scrolled to is kept for each project filter, each view and each Bot, also after the app was closed: Classic and the phone write `management-places-v1.json`, the web client keeps it as long as its page is open, and GPUI writes the conversations with Bots to `management-chat-places-v1.json`. In the group chat of GPUI only the read position of the Host is known after a restart, so it opens at the last message that was seen.

Work can go to every saved Agent profile, which are listed first, and to every installed command line itself (`dispatch_profiles.rs`), listed as `installed:<agent>` with Claude Code first. The tab of an installed Agent stores its launch and no profile reference, because the database refuses a reference to a profile that does not exist. The lead takes the Agent the user names. When none is named, it looks for a suitable open Agent first and otherwise starts Claude Code.

**Model and thinking level of one start** (`worker_choices.rs`, `agent_models.rs`). `startRoomWorker` and `alera.propose_worker` take an optional `model` and `effort`. They replace those values of the profile for this start only, and the saved profile never changes. Without them everything is as the profile says. They become part of the launch that the tab stores, so opening the tab again or resuming its conversation uses them again. A profile with a fixed command, a level the Agent does not know and a model it does not take are refused with the reason before anything starts. `roomAgentModels` and `alera.list_agent_models` tell which models there are. Codex, Cursor and others are asked through their own list command, without a message to a model, and the answer is kept for 10 minutes. Claude Code, Copilot and Vibe have no such command, so Alera lists only names it knows, `complete` is false, and another model is passed on with a note that it could not be checked. Amp takes only a level. The entries of `room.start.agents` and `alera.list_agent_profiles` say with `choosesModel` and `efforts` what can be chosen. An older Host sends neither, and the apps then offer no choice. `agy models` lists an ID, a tab and a name. Only the ID is a model: `listed_model_id` and its Dart mirror `listedModelId` also cut it out of profiles, tabs and settings that were saved with both, without rewriting the profile.

**Reading and switching model of a running assignment** (`agent_model_switch.rs`, `agent_model_switch_plan.rs`). `alera.get_agent_model` reads the current model, thinking level, available options, pending switch, and live switch support of one assignment of the calling Bot (a dispatched worker, an Agent added to the group chat, or a Bot assigned via `alera.assign_bot`). `alera.set_agent_model` switches `model` and/or `effort` for that single assignment without changing user defaults or profiles, refuses unsupported Agents or unoffered values while listing valid choices, never interrupts a running turn (it queues and applies when the turn finishes, returning `appliesWhen`), reads back confirmation where possible (otherwise reports `sent, unconfirmed`), and posts a Bot-authored status note in the group chat. The note uses the same Host-string localization path as other room notices (`managementHostWords` in `management_close_question.dart`, `host_words` in `rooms_close_question.rs`, and `packages/alera_management_ui/l10n/management_strings.json`). ACP Bots reuse `ManagementAgentOwner::set_config_option` (`session/set_config_option` and `session/set_model`), saving choices per chat when inactive without altering `management-agent-options` defaults, and reading back `configOptions` when active. For Terminal Agents, only commands explicitly verified as menu-free and session-only are supported: Copilot (`/model --session <id>`, verified session-only in GitHub's `cli-command-reference.md`, read back from `events.jsonl` `session.model_change`; effort unsupported), Pi (`/model <provider/id>` and `/thinking <level>`, verified `{ persist: false }` in `earendil-works/pi` `interactive-mode.ts` and `docs/models.md`; unconfirmed), and Claude Code `/effort max` only (verified session-only in `code.claude.com/docs/en/model-config.md` unless `CLAUDE_CODE_EFFORT_LEVEL` is set; unconfirmed). Claude Code `/model` and `/effort low|medium|high|xhigh` save to user defaults and are unsupported. Devin (`models.md`, `commands.md`, and `config-file.md` do not confirm that `/model <name>` leaves `config.json` unchanged), Codex (`/model` is picker-only in 0.17.x), Grok Build (`/model` and `/effort` write `~/.grok/config.toml`), Antigravity (`/effort` persists to defaults and `/model` opens a selector), Cursor (not verified as menu-free and session-only), Amp (`Ctrl+S` selector only), fx (picker only, saves per provider), OpenCode and OpenCode 2 (TUI `/models` picker only; HTTP API needs `opencode serve`), and Mistral Vibe (picker only) report that live switching is unsupported and the Agent must be restarted to switch. Read-only current model inspection also reads verified Claude (`message.model`) and Codex (`turn_context`) JSONL transcripts when available.

`roomsChanged` is also sent when the Agent, model or effort of the lead changes and once more when the Agent has confirmed it, so every app shows the same. An app receives only the events it lists: a new one must be added to `runtimeHostEventNames`, which `runtime_host_event_names_conformance_test.dart` compares with the Host.

A message shows in the group chat as soon as it is sent, marked as on its way, and takes its place once the Host has stored it. Messages leave one after the other so the Host stores them in that order, but writing the next one never waits. One that could not be sent keeps its text and offers to send it again with the same ID, which the Host stores only once. An open group chat of the shared interface also reads everything again every 10 seconds, on a phone every 30, and when its window returns, because an event can be missed while the Host is replaced. GPUI asks every 1.2 seconds anyway.

`suggestion` of the lead in `rooms` is what its Agent expects the user to write next. Apps show it faintly in the empty composer of the group chat. Tab or the right arrow writes it there, on a phone a button does, and it is never sent by itself. It is forgotten with the next message. The status of a single chat has the same `suggestion`, shown in the same way while nothing is written, attached or on its way.

**Where a suggestion comes from** (`management_agent/next_words.rs`). A Bot writes it itself, as the last line of its last answer in a turn: `ALERA_NEXT: the guess`. That takes no request of its own, and works with every Agent that can lead, also with Codex. The instructions of every Bot ask for it (`management_bot_instructions.rs`): a guess of what the user writes, not the answer the Bot would like, short, in the language of the user, left out without a reasonable guess and with `ALERA_OK`. The Bot judges the risk of the next step itself, and for a risky one it suggests the safer way to go on, such as a backup or a trial run, instead of plain agreement. No kinds of work are listed. When the line is missing nothing is shown, and nobody is asked again.

The Host takes the line out before an event exists, so the live answer, the history, the group chat, notifications and copied text never have it. The words arrive in pieces, so line breaks and whatever may still become the line are held back until this is clear, also when the Host is replaced in between (`reply` of the saved state). What counts:

| What the Agent writes | What happens |
| --- | --- |
| The line at the end of an answer, also in bold, as inline code, in quotes or with a full-width colon | Taken out. Suggested when the turn ends normally and nothing was said after it |
| The line before the use of a tool, or before the Agent reads another message | Taken out. Suggested only when the turn ends without more words |
| Written wrong, with words before it on the same line, or more text below it | Stays in the answer, no suggestion |
| Inside a code block, also an indented or an open one | Stays in the answer, no suggestion |
| More than 200 characters | Stays in the answer, no suggestion |
| Nothing after the colon | Taken out, no suggestion |
| The turn is cancelled or fails | A complete line and a piece of the mark are taken out, no suggestion |

A chat without a Bot has no such instructions, so it still asks the program: Claude Code sends a suggestion after a turn when `initialize` asks for `promptSuggestions`, and Grok answers `_x.ai/suggestPrompt`, an undocumented extension of its ACP server that may change. Both need a small extra request to the model after each turn. Codex declares `thread/prediction/request` but does not implement it yet, and no other Agent offers it, so nothing is shown there. A Bot whose Agent began with an earlier Host keeps that source as well until its Agent starts again, so there is no time without either; what it writes itself comes first. Its instructions are renewed with every start of its Agent (`startSession`), and a running lead is not started again only for this, because its whole conversation would have to be read anew. An earlier Host does not know the line and shows it as text. The conversation file of the vendor keeps it, like everything else the Agent wrote.

`usage` of the lead in `rooms` holds the `used` tokens and the `size` of its context, like `usage` in the status of a conversation, and `roomsChanged` follows a change. Apps show it as a ring beside the model of the lead and say how much is left. It is null until its Agent reported it, and an older Host does not send it, so then there is no ring.

Apps show files, commands, stopping an answer, changed files, closing and reopening Agents, the board, search, pins and approvals only when `room.features` lists them. The request of the lead needs no feature: it is there when `lead.approval` is. A phone shows no approvals and closes nothing. The Classic desktop tells `roomNotice` as a notification under the setting for those of Agents, and selecting it opens the group chat. The contract is in `docs/group-chat-tools-spec-20261227.md`.

`tool/debug/test_rooms_live.py` checks this with the installed Claude and Codex and uses their quota.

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

**What an Agent knows before it searches for a tool** (`management_mcp_guide.rs`). Most Agents see only the names of the tools and the instructions of the server at first. The instructions say in at most 512 characters what the tools are for and name only what this kind of conversation can use, which the Host tells the server with `ALERA_MANAGEMENT_MCP_CALLER`. Six tools a Bot uses most have `_meta` with `anthropic/alwaysLoad`, so Claude Code has them without a search. Only Claude Code gets that mark (`ALERA_MANAGEMENT_MCP_LOADS_FIRST`), because no other program is known to read it. The reasons and numbers are in `docs/tool-loading-evaluation-20261231.md`.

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
identities, 16 KiB per call, 256 KiB total). It uses only the current
native prompt's tool_call / tool_call_update events. Missing permission
details may be filled from the observed matching call; explicit
conflicts, orphan updates, duplicate creation, oversized data and cache
overflow fail closed. The original request options remain authoritative
for the ACP response. The review snapshot exposes all valid native
options, including persistent approval and rejection when explicitly
selected by the operator. Automatic management approval remains limited
to one-time approval for verified Alera MCP calls. A changed
snapshot invalidates the presented choice rather than silently replacing
the details, and the Host rechecks the review and turn before sending a
queued selection. Cancel remains available even if review is incomplete.
Classic, GPUI and mobile display the correlated details and disable
unreviewable options. Missing review metadata does not
authorize any option.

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
