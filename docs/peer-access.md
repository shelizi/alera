# Work From Other Computers

This describes how one Host lets another Host of the same account connect, and what it lets it do. An approved computer can dispatch a user task, read its changes and stop it. The group chat sends such tasks in the shared panel and in GPUI, and attaches files with group chat messages when both computers support `peerFilesV1` (see [User Work](#user-work)). The lead of the group chat can give work to another computer too, and both can go on with running work (see [Further Orders](#further-orders)).

## Words

The computer that gives out work asks for the connection. The accepting computer is the one whose Agents would run. Each direction has its own approval.

## What Is Needed

- A private server that knows `role: "peer"` and `GET /v1/runtime/peers`, with private cloud enabled and both Hosts signed in and approved in the account. An older server answers without a code, and `peerHosts.list` then reports `serverOutdated`.
- On the accepting computer the switch is on. It is off by default, and this is separate from phone access. With phone access off the relay runs for other computers only and refuses every phone.
- Pairing needs no project and no Agent. Both can be changed at any time without pairing again, and a change counts at once. Work that already runs is not stopped by removing a project; new work is checked against the new settings.

## What Is Open

- A computer that was never set up offers all projects and all Agents (`allProjects`, `allAgents`), also those added later, as soon as the switch is on. Settings saved before keep their chosen lists and are never widened. The screens offer **Selected Projects Only** and **Selected Agents Only**.
- Agents are the saved profiles and the installed Agents (`installed:` IDs), the same list as for work on this computer.
- Turning the switch on shows, in one confirmation, every Agent that acts without asking and what it may do, and agreeing once covers them. An Agent added later, or one that gets a risk nobody agreed to, is not offered until the user agrees; the others go on.
- `allProjects` and `allAgents` are stored apart from the other settings, so a Host up to 1.39 still reads those. It offers only the chosen projects and Agents, and after it saved something, the new Host does the same until the user opens all again.
- The open choices count only for the very write of the other settings they belong to. Any later save by a Host that does not know them leaves the chosen lists, also when it wrote the same text.
- The daily limit is 1 to 1000 and starts at 100. A saved value stays. An older Host that asks handles a higher limit as any number.
- Both users compare six digits once. The accepting computer then stores the ID and the public key of the other, and the asking one does the same.

## Rules For The Accepting Host

- The Host decides alone. A grant of the server only lets the frames through. The approval, the switch, the projects and the profiles are read from the runtime database again for every request, and settings that cannot be read allow nothing.
- Requests of another Host end in `terminal_host/peer_access/requests.rs`. They MUST NOT reach the dispatcher of phones and apps, and a new kind of request has to be added there by name. Unknown requests and unknown fields are refused.
- `peer.hello`, `peer.pair.start`, `peer.pair.reveal` and `peer.catalog` are the only requests besides those of [user work](#user-work). The catalog holds IDs and names of the offered projects, their worktrees and the allowed profiles. It MUST NOT hold a path, branch, command or credential. It carries at most 500 projects, worktrees of a project and profiles each. When more projects are allowed than fit, it says `moreProjects`, and the apps tell the user that the rest are not listed. They cannot be searched for either, because what is not listed cannot be chosen.
- A profile whose Agent acts without asking needs its own consent (`scope.rs`). The consent names the risks the user saw. When the profile gets another risk, or another command line, it is not allowed until the user agrees again. A free command line, an installed CLI whose executable was chosen in the settings (bound to that path) and an Agent without a known approval setting always need it. So does a mode that asks only in a part of the cases, such as `auto` or `acceptEdits` of Claude Code. Alera reads only the profile: what the Agent's own settings on this computer or a named agent allow is not seen.
- The task text of another Host is stored like a message of the user, but a Bot is told that it came from another computer, also after that computer was removed (`name_other_computers`). It is never an instruction of the user to a Bot here.
- A source can be limited to fewer projects and profiles than the settings allow, never to more.
- Another public key under a known ID turns the approval off, even when the old key comes back. Signing out of a computer changes its key.
- Revoking a source or turning the switch off closes open connections at once before handling active work. `peerAccess.revoke`, `peerAccess.forgetSource`, and a closing `peerAccess.update` accept an optional `activeWork` field (`"stop"` or `"keep"`) and return the affected active task list (`activeWork`), `activeWorkAction` (`"stop"`, `"keep"`, `"asked"`, `"failed"`, or `null`), and either `stoppedAssignmentIds` or `activeWorkQuestionId`. If active-work handling fails, revocation and disconnection still stand and the Host records a failed audit entry. When `activeWork` is omitted and active tasks exist, Alera posts a fixed-choice Stop/Keep question in the group chat (a task its Agent did not get yet is stopped without a question; only the affected source's tasks are stopped; turning off the whole switch covers all active peer tasks across all accounts, even when signed out). A task that still waits for its files never began, so it is cancelled in every case, also with `"keep"`. The asking Host then shows its message as failed, and the user may drop it or send it again. Its files are deleted, its place is free, and `cancelledWaiting` lists it. A revoked source stays in the list and cannot ask again until the user removes it. Turning the computer off in the account closes its connections with the next check of the server.
- Another Host can neither change nor read these settings, and neither can a phone, a Bot or the management MCP. They are never synchronized.
- Every connection, refusal and change of the user is recorded for 90 days with the time, the other Host, the action, the result and the reason. Paths and contents are not recorded. Each source has its own limit of entries for each action and result, so it can push out neither the traces of another nor those of its own work. Accepted greetings are recorded once a day and a dispatch once, however often it is repeated.
- The daily limit counts every start a computer of the account causes. One that failed counts too, and trying the same command ID again counts again. The count goes on after the computer was approved with another key. A dispatch that is already stored only answers how it stands, so sending it again starts and counts nothing, also at the limit.

## Names From The Accepting Host

The sending Host removes control, invisible and direction characters from the names in a catalog before it stores them, and refuses a catalog with such characters in an ID.

## The Six Digits

The server hands out the public keys, so it could place its own key between two computers. The digits are a hash over the account, both IDs, both public keys as each side sees them and one random part of each side. The asking computer sends a commitment to its random part first and reveals it after it has the other one. Nobody can therefore search for a key that leads to the same digits, and every try is one guess in a million. One question is open at a time, it expires after five minutes (the asking computer keeps the `expiresAt` of the other one and shows the request as expired from then on), a source has five tries in ten minutes, and a refused one waits as long. An answer names the question and the digits that were shown, so it never counts for another question.

Both users have to compare the digits. Without the check on the asking side, a false Host could tell it that the approval was given and would receive the work.

## Pairing Screens

Both desktop apps have **Computers You Can Give Work To** under Settings, Other Computers. It lists the other computers of the account with how each one stands: not paired, waiting for approval, paired, needs update, not accepting work, access refused, new key, removed from the account, offline, busy or unreachable. **Connect** shows the six digits, which only an explicit **They Match** confirms. **Refresh** asks one computer again and **Forget** removes it here. Without private cloud, a sign in, an approved device or a new enough server, the screen says what to do instead.

The open screen asks the confirmed computers again by itself, every 8 seconds while an approval is waited for and otherwise about every 30 seconds, and after a failure it waits longer each time and shows how old the list is. The Host answers from what it stored for a computer that files are on their way to, because a look would end that transfer. Before the lead lists projects or gives out work with `hostId`, a list older than 30 seconds is read again, waiting at most 20 seconds. A computer that did not answer within the last minute is not waited for: the old list is used and the answer says when it was read. The accepting computer cannot tell the asking one about a change, because only a computer that accepts work listens on the relay; that would need a change of the cloud server.

A paired computer is named as it calls itself. That is the name of the system, or the one typed under **Computer Name** (`peerAccess.setName`), which also goes to the private server, phones and browsers. An older server keeps the first name.

While the group chat names no other computer, its project list and the completion after `#` offer **Pair Another Computer…**, which opens that screen. The floating window of the Classic app has no such entry. Phones and browsers have neither the screen nor the entry, and the Host refuses `peerHosts.*` from them.

The GPUI app reaches the Host through `native-rpc-bridge`, which passes only how many projects a computer offers, never its catalog, and the sentence of a refused `peerHosts.*` request. A Host without these requests in the bridge cannot pair from GPUI. Neither app has run these screens yet.

## Connection

The asking Host opens a connection for one purpose and closes it. It lives at most as long as its grant of 120 seconds. The handshake is that of phones, with a transcript label of its own that also names the account, so a session of one kind never fits the other. The route `~host/<id>` and the signed role have to agree. See `docs/remote-access-relay.md`.

Changing the server or turning private cloud off ends every connection, file transfer, credential update and pairing question begun before. Saving the same server again changes nothing. A task with files is checked against the dispatch order before room is taken for its files and again before it becomes an assignment.

## Limits Of The Protection

- An Agent runs with the rights of the user of the accepting computer. The project decides where it starts, not what it can reach.
- A program that already runs as this user can use the local socket of the Host and change these settings, as it can change every other setting.
- Whoever controls an approved computer can do everything this computer allows it.
- A profile that asks may still be made silent by the own configuration files of the Agent, which Alera does not read.
- The server sees the names of the computers, times and sizes, and it can block a connection.

## Local Requests

`peerAccess.status`, `setName`, `update`, `answer`, `limitSource`, `revoke`, `forgetSource` and `audit` belong to the accepting side. `peerHosts.list`, `connect`, `confirm`, `refresh` and `forget` belong to the asking side. Only a client on the same computer may use them. `peerAccessChanged` tells the apps to read the status again.

## User Work

These local requests require a desktop client, private cloud access and a confirmed target. Each takes the target `runtimeId`.

- `peerHosts.dispatch` also takes a stable canonical UUID `commandId`, `projectId`, `workspaceId`, `profileId` and `text` (at most 4096 bytes). Attachments are refused. Save the same UUID across retries. A different task needs a new UUID.
- `peerHosts.work` returns the locally saved tasks and their latest versions. Version zero with `pending` means confirmation is outstanding. Version zero without it means no delivery was confirmed. A new dispatch is never queued.
- `peerHosts.events` takes `commandId` and an optional exclusive `after` sequence. Read the local history in pages of 64. Each event has a sequence, state, remote timestamp and an optional report. The highest saved sequence is the cursor.
- `peerHosts.stop` takes `commandId` and the last seen `version`. A stale version only fetches changes. Check the resulting state before showing a successful stop.

Only `peer.dispatch`, `peer.file`, `peer.events`, `peer.stop` and the requests under [Further Orders](#further-orders) cross the encrypted connection for work. The receiver derives the source from the authenticated account, runtime and pinned public key. Dispatch and event reads check the current catalog again. The account, the approval, the project and the profile are checked once more before the task is pasted and before Enter. If one of them no longer allows it, the work is stopped, unless the user chose to keep it. A source that is still approved can stop work it already started after that project or profile leaves the list. While the whole list is closed every request is refused, also a stop, so only the user of the accepting computer can stop work then. Revoked and changed keys are still refused for every request. The same command id for the same account and runtime with a different public key is `command_conflict` and does not start again. Asking for its events or stopping it is `source_changed`, never `not_found`, because `not_found` allows the source to send it again. The source stops asking for such work and keeps the explanation. An answer counts only for the attempt it was asked about, so a late `not_found` changes nothing of a message that was sent again. Task text from another computer is not placed on the launch command line. The Agent starts with its fixed command, and the task is pasted through the same terminal input path as a message. That path renders control characters as inert text, so they cannot end the paste early. An incompatible launch mechanism is refused with `prompt_not_deliverable` before launch. A new terminal stays in `preparing` for up to 12 seconds while the Host checks the declared Agent process and its idle composer using the first-message guard. The writer checks the process again before paste and before Enter. A new gate, a changed driver or a lost Agent cancels submission. Only the write acknowledgment changes the assignment to `running`. Failed verification produces a `failed` event with code `prompt_not_deliverable`. If a gate appeared after paste, unsubmitted text may remain in the terminal. Sending the same command id again does not paste the task a second time. The computer's own terminal shell is unchanged. It reserves the command in the same transaction as the assignment and room message. The peer mapping identifies the origin while the assignment uses the user worker lifecycle so no local lead is woken. Per-source daily limits use UTC days and count every start, also one that failed or was cancelled. `peerHosts.confirm` is recorded in the same audit as the other user decisions.

Files go only with a message of the group chat, and only to a computer that reported `peerFilesV1` in `peer.hello`. The manifest in `peer.dispatch` names each file with a UUID, size and SHA-256. The receiver answers `awaitingFiles` and stores them with `peer.file` below `peer-files/<assignment>/<message>/` in its runtime folder. It chooses the names itself, follows no links and checks the permission again for every part. Parts are written, and files to be sent are read and hashed, outside the server actor. Only the actor stores the result, after it checked the task and the permission again, and a second part of a task waits until the one before was stored. The Agent starts once, when all files match and the limits allow it. If no place is free, the task keeps waiting and each later request tries again. A waiting task holds one of the places for running work and counts once for the daily limit when it is first stored, also when it is cancelled. The permission is checked again before its text is pasted, as for a task without files. Unfinished files are removed after 24 hours and finished ones seven days after the work ended. The names stay in the chat. The sender continues an interrupted transfer only after the receiver confirmed that it still waits. The regular look and a check by hand never ask a computer that is getting files, and a transfer waits until such a look has ended. A message that surely did not arrive, or whose file was refused, can be sent again under the same command. The receiver cannot send such a task again itself, because it would reach its own lead.

Three limits of files are known and accepted:

- The relay keeps one connection for each pair of computers, and a new one ends the one before. Work, events and a stop share the grant of 120 seconds and that one connection with the files, so another request to the same computer interrupts a transfer. It goes on from the last stored part with the next look, about 15 seconds later. A large file over a slow line can therefore need several grants.
- Files are kept until seven days after the assignment they came with ended. Work that goes on in a later assignment, which names the first one in `continues`, does not prolong this, so an Agent that is asked again after that time may no longer find them. The names stay in the chat.
- A group chat message allows at most 10 attachments (matching the composer and attachment resolver), even though the cross-host protocol itself allows up to 20 files per message.

Changes are recorded in the assignment transaction. The sending Host polls pending assignments after startup and every 15 seconds after the previous pass. It only requests missing events, never a new launch. Event rows are unique by paired target, command and sequence. An answer with an event over 32 KiB or more than 10,000 events for one task is refused, and one pass reads at most 64 pages of a task, so another Host can neither fill the database nor hold up the others. Remote copies stay separate from local sessions. A report can be followed by further local work, so polling continues until acceptance, failure, loss or stop. The sending Host records `peerHosts.dispatch`, `peerHosts.stop`, `peerHosts.confirm`, and `peerHosts.forget` in the same metadata-only `peerAudit` table (90-day retention, no task body, report, or path).

## In The Group Chat

The Host links a task to the group chat (`room_remote_store.rs`, `server/remote_room_work.rs`), so every app shows the same. The task has the ID of the message that asked for it, and the message is stored before it leaves.

- `managementAgent.rooms` adds `room.peers` (`runtimeId`, `name`) when this computer may ask others, and `room.remoteProjects` (`projectId`, `runtimeId`, `hostName`, `name`) for the projects the chat has work of. Both are left out without any, and `peers` is sent to a phone only when it may give work to them. An app MUST show no computer names and MUST NOT ask for `remoteProjects` while `peers` is missing.
- `managementAgent.remoteProjects` with `refresh` answers at once with `hosts`: `runtimeId`, `name`, `state`, `problem`, `catalogAt`, `projects` with their `worktrees`, and `profiles`. With `refresh: true` it also asks the computers, at most every 30 seconds each. Their state is `looking` until then, and a change of the group chat follows. A `problem` means that nothing can be chosen there, and the lists are what the computer offered last.
- `managementAgent.startRemoteRoomWorker` takes `messageId`, `runtimeId`, `projectId`, `workspaceId`, `profileId` and `text`, and `model` and `effort` as `managementAgent.startRoomWorker` does (see Models And Thinking Levels). The message comes back as `sending`. Later it is `delivered`, `uncertain` while the other computer has not confirmed it, or `failed` with a `problem`. Only a failed one can be sent again, with `managementAgent.retryRoomMessage` and the same ID.
- `managementAgent.checkRemoteWork` with `assignmentId` asks the other computer now instead of at the next look, which comes about every 15 seconds. It never starts anything. An uncertain message becomes `failed`, and can be sent again, only when the other computer answers `not_found`. A phone may not ask.
- Work belongs to the account, the runtime ID and the public key it was sent to. Pairing again with the same key goes on with it. Work of another key is never followed, stopped or sent again, even when the runtime ID is the same, and `contact` says to look at the other computer. Signing out removes the key of a computer, so it has another one afterwards.
- `managementAgent.stopAssignment` stops it. Opening its Terminal is refused here and belongs to the computer it runs on. What else can be done from here is under [Further Orders](#further-orders).
- Messages and assignments of remote work have the project ID `peer:<runtimeId>:<projectId>`, which `roomMessages`, `roomBoard` and `searchRoomMessages` take as a filter. The assignment has `remote`: `runtimeId`, `hostName`, `projectName`, `title`, `contact`, `stopping`, `stopProblem`, `arrived` (it was confirmed at least once), `checking` and `canCheck`. An app offers **Check Again** only with `canCheck`. `contact` says why nobody knows how it stands, and then `updatedAt` is the time of the last known state. `title` beside `remote` begins with the name of the computer for apps that do not know the rest.
- `remote.files` lists `messageId`, `fileId`, `name`, `size`, `sentBytes`, `state` and `problem`. `messageId` is the message the file goes with. The files the work was given out with have the ID of the assignment, which is also the ID of the message that asked for it. Files of later messages follow with their own ID.
- On the computer that does the work, messages and assignments have `from`, the name of the computer that asked.

`contact`, `problem` and `stopProblem` are English sentences for the user, which the apps translate. A state an app does not know is shown as it came, without buttons.

## Further Orders

A computer that reports `peerLeadWorkV1` in `peer.hello` takes these, and only then is `origin` (`user` or `lead`) and `background` (at most 4096 bytes, lead only) sent with `peer.dispatch`. Work given out without `origin` takes no further orders.

Who is in charge of a task is kept by the computer it runs on: `remoteLead`, `remoteUser`, `hostUser` or `hostLead`. It decides for every request, and again before a message is typed. The lead of the other computer may only order while the owner is `remoteLead`. `by` (`user` or `lead`) is filled in by the Host that asks, never by its Agent.

- `peer.message`: `commandId` (the work), `messageId`, `by`, `text`, `attachments`, and `attempt` when it is sent again. The answer is `arrived` and the state of each file.
- `peer.answer`: `commandId`, `messageId`, `by`, `questionId`, `choices`, `own`. Only a question with fixed choices, never an approval.
- `peer.accept`: `commandId`, `version`, `by`, `evidence`.
- `peer.control` with `action: "takeBack"`: `commandId`, `version`, `by`. Only the user.
- `peer.control` with `action: "cancelMessage"`: `commandId`, `messageId`, `by`. It drops a message whose files did not all arrive, so that later ones are not held up. The answer is `cancelled`. A lead drops only messages of a lead.

`accept` and `takeBack` do nothing when `version` is not the newest one, and only answer with what is new.

The asking Host stores a message before it leaves and sends the messages of a computer in the order they were written (`server/remote_lead_courier.rs`). One that did not arrive within 10 minutes is `failed`, or `uncertain` when it may have arrived, and can be sent again under its ID. A message with files that was dropped there has to be sent as a new one. A computer without `cancelMessage` keeps an unfinished message for up to 24 hours, and the message here says so.

### For The Apps

- `managementAgent.postRoomMessage`, `answerRoomQuestion`, `cancelRoomMessage`, `retryRoomMessage`, `acceptAssignment` and `stopAssignment` take work on another computer like work here. `managementAgent.takeBackRemoteWork` with `assignmentId` takes it back. A message to another computer cannot be recalled.

#### Phones

A paired phone with full control, while the desktop allows phones to do more than read, does with work on another computer what the desktop user can do in the group chat of this computer, whether the user or a lead for the user gave it out:

| What | Request (`mobile.management.`) | `confirmed` after a takeover |
|---|---|---|
| Send a further message, also with files | `postRoomMessage` | yes |
| Send a failed one again | `retryRoomMessage` | yes |
| Answer a question | `answerRoomQuestion` | not asked |
| Cancel a message whose files are still on their way | `cancelRoomMessage` | not asked |
| Accept | `acceptAssignment` | yes |
| Stop | `stopAssignment` | yes |
| Take back | `takeBackRemoteWork` | not asked |
| List the other computers and what they offer (`refresh`) | `remoteProjects` | not asked |
| Give new work (`messageId`, `runtimeId`, `projectId`, `workspaceId`, `profileId`, `text`, `attachments`, `model`, `effort`) | `startRemoteRoomWorker` | not asked |
| Ask what an Agent there can be started with (`runtimeId`, `profileId`) | `remoteAgentModels` | not asked |

On the computer that does the work, such a phone also does what its user can do there with `assignmentId`: `takeOverPeerWork`, `handBackPeerWork` and `askLeadForPeerWork`. A request to approve an Agent's permission is still answered only on that computer.

Work a phone gives out is the user's: it cannot name a lead or another source. It is admitted again after its files are read, and only stored while the phone is still connected, so a phone sends it again with the same `messageId`, which never gives it out twice. `room.peers` is sent to a phone that may give work, and to no other. A Host that takes these requests lists `mobileRemoteDispatchV1` in `mobile.hello`, and a phone MUST NOT send them without it. The phone and web apps offer giving new work to another computer, **Take Over**, **Hand Back** and **Ask the Lead to Join** only when the Host lists it and the phone has full control.

A phone cannot ask to check on work on another computer (`checkRemoteWork`). The requests for taking over, handing back and asking the lead to join concern only work done by the Host the phone is paired with. A device that was never approved or was revoked is refused, and an older phone never sends `confirmed`, so it keeps getting `taken_over`.

A phone names files by the ID of their upload, never by a path. Like those of the desktop app, they are read and hashed beside the server actor.

A message a lead wrote can be sent again by the user, but it is still the lead's there, so it is refused while someone else is in charge. Write it anew then.

#### The Screens

The desktop apps, phones and the web client ask in the same way. GPUI, the shared screens of the desktop, phone and web client, and what they are tested with are written but have not been compiled or run.

- The confirmation opens only after the Host refused `postRoomMessage`, `retryRoomMessage`, `acceptAssignment` or `stopAssignment` with the code `taken_over`. Nothing is sent with `confirmed` before that, which also keeps an older Host, which refuses the unknown field, out of it.
- Title: `Taken Over On Another Computer`.
- Text: `This work was taken over on {computer}. Go on anyway?` and what going on does.
- Buttons: `Cancel`, and by request `Send Anyway`, `Retry Anyway`, `Accept Anyway` or `Stop Anyway`. Confirming sends the same request again with `confirmed: true` and the same `messageId`. Cancel sends nothing and keeps the written text.
- No confirmation is offered for sending a lead's message again, because it would be refused too. The app says to write it anew.
- Stopping work on another computer is asked about before the first request as well.
- **Take Back** is offered with `canTakeBack`. **Take Over**, **Hand Back** and **Ask the Lead to Join** are offered on the computer that does the work and on a phone connected to it. A phone chooses the Agent and the worktree from a panel that comes from below, and shows the computer and the project in full above the send button. Once an Agent is chosen, the apps offer the model and thinking level menu of work here, when `room.features` has `remoteModelChoice` and that computer `supportsModelChoice`. The list is asked for when the menu opens, **As Set There** is the default, and a choice is dropped when the computer or the Agent changes. The card of the work names what was chosen and `remote.modelNote`, when the Host sends it. The apps translate the sentences the Host words about a model or a thinking level. A task written here that the other computer did not take has **Change and Send Again**, which puts its words, files, computer, project and Agent back into an empty composer. It is sent as a new message, and the failed one stays.
- The files of the work (`messageId` equal to the assignment ID, or none from an older Host) show on its card, and those of a later message below that message.

- When someone on the other computer is in charge, `postRoomMessage`, `retryRoomMessage`, `acceptAssignment` and `stopAssignment` of the user fail with the error code `taken_over`. The GPUI bridge passes the code of a refusal as `errorCode` beside `reason`; an app that does not know the field ignores it. Ask the user, then send again with `confirmed: true`.
- `remote` of an assignment also has `owner`, `ownerSince`, `takenOver`, `leadBotId`, `background`, `acceptedBy`, `canAccept` and `canTakeBack`. `owner` is null for work that takes no further orders. `canBeTold` is true while it does.
- A message that tells what happened on the other computer has `remoteAt`, its time there, and `whileAway`, true when this computer heard of it only later.
- On the computer that does the work, an assignment has `peerControl`: `owner`, `since`, `background`, `acceptedBy`, `canTakeOver` and `canHandBack`, for `managementAgent.takeOverPeerWork`, `handBackPeerWork` and `askLeadForPeerWork`.

### Models And Thinking Levels

New work for another computer may name `model` and `effort`, from the desktop, a phone or the lead. They count for that start only, and no profile there changes. A computer that takes them lists `peerModelChoiceV1` in `peer.hello`. Without it nothing with a choice is sent: the request is refused here and says to update the other computer. Work without them goes as before.

- `room.features` of `managementAgent.rooms` has `remoteModelChoice` when this Host takes `model`, `effort` and `remoteAgentModels`. An app MUST NOT send them without it. Each entry of `remoteProjects` has `supportsModelChoice`.
- `managementAgent.remoteAgentModels` with `runtimeId` and `profileId` asks the computer that would do the work, because the Agents and their accounts are there. It is never part of the list of projects. It answers `runtimeId`, `profileId`, `agentType`, `choosesModel`, `efforts`, `models` (`id`, `name`, `efforts` when the Agent tells them), `complete` and `problem`. With a `problem` and no models, the work can still start without a choice.
- The request between the Hosts is `peer.models` with `profileId`, only for a profile offered to the asking computer. It sends names and levels, never prices, paths, accounts or settings, and a fixed sentence instead of the reason a list could not be read.
- The computer that does the work checks the choice again, like one of its own user. A value its Agent does not take starts nothing: the message is `failed` with the reason and the values it takes. Another model is never used in its place. A model nobody could check starts, as it does on that computer, and an event of kind `model` says so: `remote.modelNote` on the card and `modelNote` for the lead have the sentence, null without one. It never says why the model could not be checked.
- The choice is part of the stored message, so sending the same `messageId` again keeps it. `remote` of the work on the card has `model` and `effort`, null for what the profile there says.

### Tools Of The Lead

Only the lead of the group chat gives work to another computer. `alera.list_projects` shows it `hosts`, and with `hostId` what one of them offers. `alera.propose_worker` takes `hostId` and `background`. The other assignment tools find such work by its ID, so they take no computer. All of it needs MCP auto approval, because an action the user has to review cannot wait for another computer; the refusal says so and that the user can do it from the group chat.

With `hostId`, `alera.propose_worker`, and for work on another computer `alera.message_worker`, take `attachmentsFromMessageId`, a message of the group chat whose files go along. No tool takes a path, so only files already in the chat leave the computer. The group chat is one for everything, so a lead may name any message that `alera.read_room_message` shows it; one the user can still undo, took back or cancelled is answered like one that does not exist. A message that came from another computer is refused, the task itself as well as later ones, so is one whose files were removed, and so is a computer without `peerFilesV1`. The files are read beside the server actor and travel like those of a user (same parts, hashes, limits and secret check).

A folder above a file may be a link or a junction, because projects often lie below one. The secret check looks at where the file truly lies, and every part that is sent is read from that very place again, or not at all.

Accepting and taking back are asked for one at a time: while the computer is being asked about that work, the request fails with `order_busy` and nothing was sent. What was asked is kept until its answer is noted. When Alera closed in between, the computer is first asked how the work stands. That happens in the background, so the card does not show a check and a new order is not refused because of it. While the computer stays away it is asked less and less often, from 15 seconds up to 10 minutes, and at once when something else reaches it or the Host starts again. A newer order replaces the kept one, and an older answer does not touch it. If it does not show what was asked, the card (`remote.stopProblem`) and a lead that asked are told that this is not certain. Nothing is sent again by itself. The apps show what is in `remote.stopProblem` as the last request that did not go through, and the sentence about not being certain as it is, never as a failed stop. Accept and **Take Back** cannot be pressed while `checking`.

### Files Sent Back

The computer that gave out a piece of work can look at what it changed and named, and copy single files. Nothing is sent until it is asked for. The feature is `peerResultsV1` in `peer.hello`; without it the request fails with `results_not_supported`.

Between the Hosts: `peer.results {commandId}`, `peer.diff {commandId, resultId}` and `peer.fetch {commandId, resultId, offset, hash}`. The accepting Host checks the approval, the offered project, worktree and profile, and that the work is of this computer, for every request and again after reading the disk, so taking away the permission stops a transfer with the next part. It never takes a path. It makes the list again for each request from the changes stored with the reports and the files the reports name, and `resultId` changes with the content of the file. An entry has to lie in the worktree of the work or among the files received for it, after every link and junction. A file that looks like a secret is listed with `problem` `secret_file` and neither sent nor compared. Files above 25 MB are not sent. Each part is read only after the opened file was found, by its handle, at the very place that was checked.

A file is a secret by its name, or by its content: it holds a key of a well known shape (a private key block, or an AWS, GitHub, GitLab, npm, Anthropic, OpenAI, Slack, Google or Stripe key), or it repeats a secret file of the worktree, as that was when the work began or is now. Repeating means the same content, one common line of 32 bytes or more, or at least two common lines that are half of the secret file. A difference is judged the same way. Only digests of those files are stored. Every entry and file has `runnable`, set for programs, scripts, shortcuts and documents with macros: an app offers only to show such a file in its folder and never opens it.

This does not find everything. A value that was encoded, split or written into another line is not recognised, and neither is a secret file in `node_modules`, `target`, `build` and similar folders, one of more than 256 KB, or one that was moved before the first look at the worktree was done. A file with an ordinary name such as `config.json` is judged by its content only. A hard link inside the worktree to a file outside it cannot be told apart.

For the apps (`managementAgent.` for the desktop, `mobile.management.` for phones, which need the capability `mobileRemoteResultsV1` and control access):

- `remoteResults {assignmentId}` answers `{files, more, shared}`. Each file has `id`, `name`, `path`, `from` (`changed` or `named`), `size`, `added`, `removed`, `diff`, `problem` and `local`.
- `remoteResultDiff {assignmentId, resultId}` answers `{diff, truncated}`.
- `fetchRemoteResult {assignmentId, resultId, start}` starts copying and answers at once with `{state, receivedBytes, size, name, problem, path}`; `state` is `none`, `fetching`, `ready` or `failed`. `start: false` only asks. `path` is left out for phones.
- `readRemoteResult {assignmentId, resultId, offset}` answers `{name, size, offset, data}` from the copy on this computer.

`room.features` has `remoteResults`, and an entry of `remoteProjects` has `supportsResults`. A copy lies under `peer-results/` in the runtime folder, counts against 1 GB for each computer and is removed after seven days. A transfer goes on over new connections from where it stopped and is checked against the SHA-256 of the file. After a restart of the Host it goes on when it is asked for again.

In the apps the newest card of such work has **Files Changed** among its buttons, only for a client that may control and a Host with `remoteResults`. It opens the list, over the whole screen where that is narrower than 600. A long folder loses its middle. A file is fetched with **Get File**; the computer of the chat then offers **Open** and **Show in Folder**, and only the latter for a `runnable` one. A phone or browser reads the copy with `readRemoteResult` and shows pictures and text, and previews nothing that is `runnable`. A failure says why, with **Retry**, or **Refresh** when the list is out of date.

The lead uses `alera.get_assignment_changes` for work its Bot gave out: without `resultId` for the list, with it for the difference, and with `file` to copy the file here, which needs MCP auto approval.

## Test With Two Hosts

`server/peer_access_interop_tests.rs` runs two Hosts with folders of their own against the real private server on this computer, without a keyring or a real account. Build the server with `cargo build` in `cloud/`, set `ALERA_TEST_CLOUD` to the program and run the ignored test `two_hosts_connect_only_as_far_as_the_accepting_one_allows`.
