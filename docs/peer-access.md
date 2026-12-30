# Work From Other Computers

This describes how one Host lets another Host of the same account connect, and what it lets it do. An approved computer can dispatch a user task, read its changes and stop it. The group chat sends such tasks in the shared panel and in GPUI, and attaches files with group chat messages when both computers support `peerFilesV1` (see [User Work](#user-work)). Lead dispatch and messages to a running task are later stages.

## Words

The computer that gives out work asks for the connection. The accepting computer is the one whose Agents would run. Each direction has its own approval.

## What Is Needed

- A private server that knows `role: "peer"` and `GET /v1/runtime/peers`, with private cloud enabled and both Hosts signed in and approved in the account. An older server answers without a code, and `peerHosts.list` then reports `serverOutdated`.
- On the accepting computer the switch is on and at least one project is chosen. Both are off by default, and this is separate from phone access. With phone access off the relay runs for other computers only and refuses every phone.
- Both users compare six digits once. The accepting computer then stores the ID and the public key of the other, and the asking one does the same.

## Rules For The Accepting Host

- The Host decides alone. A grant of the server only lets the frames through. The approval, the switch, the projects and the profiles are read from the runtime database again for every request, and settings that cannot be read allow nothing.
- Requests of another Host end in `terminal_host/peer_access/requests.rs`. They MUST NOT reach the dispatcher of phones and apps, and a new kind of request has to be added there by name. Unknown requests and unknown fields are refused.
- `peer.hello`, `peer.pair.start`, `peer.pair.reveal` and `peer.catalog` are the only requests besides those of [user work](#user-work). The catalog holds IDs and names of the chosen projects, their worktrees and the allowed profiles. It MUST NOT hold a path, branch, command or credential.
- A profile whose Agent acts without asking needs its own consent (`scope.rs`). The consent names the risks the user saw. When the profile gets another risk, or another command line, it is not allowed until the user agrees again. A free command line and an Agent without a known approval setting always need it. So does a mode that asks only in a part of the cases, such as `auto` or `acceptEdits` of Claude Code. Alera reads only the profile: what the Agent's own settings on this computer or a named agent allow is not seen.
- The task text of another Host is stored like a message of the user, but a Bot is told that it came from another computer, also after that computer was removed (`name_other_computers`). It is never an instruction of the user to a Bot here.
- A source can be limited to fewer projects and profiles than the settings allow, never to more.
- Another public key under a known ID turns the approval off, even when the old key comes back. Signing out of a computer changes its key.
- Revoking a source or turning the switch off closes open connections at once before handling active work. `peerAccess.revoke`, `peerAccess.forgetSource`, and a closing `peerAccess.update` accept an optional `activeWork` field (`"stop"` or `"keep"`) and return the affected active task list (`activeWork`), `activeWorkAction` (`"stop"`, `"keep"`, `"asked"`, `"failed"`, or `null`), and either `stoppedAssignmentIds` or `activeWorkQuestionId`. If active-work handling fails, revocation and disconnection still stand and the Host records a failed audit entry. When `activeWork` is omitted and active tasks exist, Alera posts a fixed-choice Stop/Keep question in the group chat (a task its Agent did not get yet is stopped without a question; only the affected source's tasks are stopped; turning off the whole switch covers all active peer tasks across all accounts, even when signed out). A task that still waits for its files never began, so it is cancelled in every case, also with `"keep"`. Its files are deleted, its place is free, and `cancelledWaiting` lists it. A revoked source stays in the list and cannot ask again until the user removes it. Turning the computer off in the account closes its connections with the next check of the server.
- Another Host can neither change nor read these settings, and neither can a phone, a Bot or the management MCP. They are never synchronized.
- Every connection, refusal and change of the user is recorded for 90 days with the time, the other Host, the action, the result and the reason. Paths and contents are not recorded. Each source has its own limit of entries for each action and result, so it can push out neither the traces of another nor those of its own work. Accepted greetings are recorded once a day and a dispatch once, however often it is repeated.
- The daily limit counts every start a computer of the account causes. One that failed counts too, and trying the same command ID again counts again. The count goes on after the computer was approved with another key. A dispatch that is already stored only answers how it stands, so sending it again starts and counts nothing, also at the limit.

## Names From The Accepting Host

The sending Host removes control, invisible and direction characters from the names in a catalog before it stores them, and refuses a catalog with such characters in an ID.

## The Six Digits

The server hands out the public keys, so it could place its own key between two computers. The digits are a hash over the account, both IDs, both public keys as each side sees them and one random part of each side. The asking computer sends a commitment to its random part first and reveals it after it has the other one. Nobody can therefore search for a key that leads to the same digits, and every try is one guess in a million. One question is open at a time, it expires after five minutes, a source has five tries in ten minutes, and a refused one waits as long. An answer names the question and the digits that were shown, so it never counts for another question.

Both users have to compare the digits. Without the check on the asking side, a false Host could tell it that the approval was given and would receive the work.

## Connection

The asking Host opens a connection for one purpose and closes it. It lives at most as long as its grant of 120 seconds. The handshake is that of phones, with a transcript label of its own that also names the account, so a session of one kind never fits the other. The route `~host/<id>` and the signed role have to agree. See `docs/remote-access-relay.md`.

## Limits Of The Protection

- An Agent runs with the rights of the user of the accepting computer. The project decides where it starts, not what it can reach.
- A program that already runs as this user can use the local socket of the Host and change these settings, as it can change every other setting.
- Whoever controls an approved computer can do everything this computer allows it.
- A profile that asks may still be made silent by the own configuration files of the Agent, which Alera does not read.
- The server sees the names of the computers, times and sizes, and it can block a connection.

## Local Requests

`peerAccess.status`, `update`, `answer`, `limitSource`, `revoke`, `forgetSource` and `audit` belong to the accepting side. `peerHosts.list`, `connect`, `confirm`, `refresh` and `forget` belong to the asking side. Only a client on the same computer may use them. `peerAccessChanged` tells the apps to read the status again.

## User Work

These local requests require a desktop client, private cloud access and a confirmed target. Each takes the target `runtimeId`.

- `peerHosts.dispatch` also takes a stable canonical UUID `commandId`, `projectId`, `workspaceId`, `profileId` and `text` (at most 4096 bytes). Attachments are refused. Save the same UUID across retries. A different task needs a new UUID.
- `peerHosts.work` returns the locally saved tasks and their latest versions. Version zero with `pending` means confirmation is outstanding. Version zero without it means no delivery was confirmed. A new dispatch is never queued.
- `peerHosts.events` takes `commandId` and an optional exclusive `after` sequence. Read the local history in pages of 64. Each event has a sequence, state, remote timestamp and an optional report. The highest saved sequence is the cursor.
- `peerHosts.stop` takes `commandId` and the last seen `version`. A stale version only fetches changes. Check the resulting state before showing a successful stop.

Only `peer.dispatch`, `peer.file`, `peer.events` and `peer.stop` cross the encrypted connection for work. The receiver derives the source from the authenticated account, runtime and pinned public key. Dispatch and event reads check the current catalog again. The account, the approval, the project and the profile are checked once more before the task is pasted and before Enter. If one of them no longer allows it, the work is stopped, unless the user chose to keep it. A source that is still approved can stop work it already started after that project or profile leaves the list. While the whole list is closed every request is refused, also a stop, so only the user of the accepting computer can stop work then. Revoked and changed keys are still refused for every request. The same command id for the same account and runtime with a different public key is `command_conflict` and does not start again. Asking for its events or stopping it is `source_changed`, never `not_found`, because `not_found` allows the source to send it again. The source stops asking for such work and keeps the explanation. An answer counts only for the attempt it was asked about, so a late `not_found` changes nothing of a message that was sent again. Task text from another computer is not placed on the launch command line. The Agent starts with its fixed command, and the task is pasted through the same terminal input path as a message. That path renders control characters as inert text, so they cannot end the paste early. An incompatible launch mechanism is refused with `prompt_not_deliverable` before launch. A new terminal stays in `preparing` for up to 12 seconds while the Host checks the declared Agent process and its idle composer using the first-message guard. The writer checks the process again before paste and before Enter. A new gate, a changed driver or a lost Agent cancels submission. Only the write acknowledgment changes the assignment to `running`. Failed verification produces a `failed` event with code `prompt_not_deliverable`. If a gate appeared after paste, unsubmitted text may remain in the terminal. Sending the same command id again does not paste the task a second time. The computer's own terminal shell is unchanged. It reserves the command in the same transaction as the assignment and room message. The peer mapping identifies the origin while the assignment uses the user worker lifecycle so no local lead is woken. Per-source daily limits use UTC days and count every start, also one that failed or was cancelled. `peerHosts.confirm` is recorded in the same audit as the other user decisions.

Files go only with a message of the group chat, and only to a computer that reported `peerFilesV1` in `peer.hello`. The manifest in `peer.dispatch` names each file with a UUID, size and SHA-256. The receiver answers `awaitingFiles` and stores them with `peer.file` below `peer-files/<assignment>/<message>/` in its runtime folder. It chooses the names itself, follows no links and checks the permission again for every part. Parts are written, and files to be sent are read and hashed, outside the server actor. Only the actor stores the result, after it checked the task and the permission again, and a second part of a task waits until the one before was stored. The Agent starts once, when all files match and the limits allow it. If no place is free, the task keeps waiting and each later request tries again. A waiting task holds one of the places for running work and counts once for the daily limit when it is first stored, also when it is cancelled. The permission is checked again before its text is pasted, as for a task without files. Unfinished files are removed after 24 hours and finished ones seven days after the work ended. The names stay in the chat. The sender continues an interrupted transfer only after the receiver confirmed that it still waits. The regular look and a check by hand never ask a computer that is getting files, and a transfer waits until such a look has ended. A message that surely did not arrive, or whose file was refused, can be sent again under the same command. The receiver cannot send such a task again itself, because it would reach its own lead.

Three limits of files are known and accepted:

- The relay keeps one connection for each pair of computers, and a new one ends the one before. Work, events and a stop share the grant of 120 seconds and that one connection with the files, so another request to the same computer interrupts a transfer. It goes on from the last stored part with the next look, about 15 seconds later. A large file over a slow line can therefore need several grants.
- Files are kept until seven days after the assignment they came with ended. Work that goes on in a later assignment, which names the first one in `continues`, does not prolong this, so an Agent that is asked again after that time may no longer find them. The names stay in the chat.
- A group chat message allows at most 10 attachments (matching the composer and attachment resolver), even though the cross-host protocol itself allows up to 20 files per message.

Changes are recorded in the assignment transaction. The sending Host polls pending assignments after startup and every 15 seconds after the previous pass. It only requests missing events, never a new launch. Event rows are unique by paired target, command and sequence. An answer with an event over 32 KiB or more than 10,000 events for one task is refused, and one pass reads at most 64 pages of a task, so another Host can neither fill the database nor hold up the others. Remote copies stay separate from local sessions. A report can be followed by further local work, so polling continues until acceptance, failure, loss or stop. The sending Host records `peerHosts.dispatch`, `peerHosts.stop`, `peerHosts.confirm`, and `peerHosts.forget` in the same metadata-only `peerAudit` table (90-day retention, no task body, report, or path).

## In The Group Chat

The Host links a task to the group chat (`room_remote_store.rs`, `server/remote_room_work.rs`), so every app shows the same. The task has the ID of the message that asked for it, and the message is stored before it leaves.

- `managementAgent.rooms` adds `room.peers` (`runtimeId`, `name`) when this computer may ask others, and `room.remoteProjects` (`projectId`, `runtimeId`, `hostName`, `name`) for the projects the chat has work of. Both are left out without any, and `peers` is never sent to a phone. An app MUST show no computer names and MUST NOT ask for `remoteProjects` while `peers` is missing.
- `managementAgent.remoteProjects` with `refresh` answers at once with `hosts`: `runtimeId`, `name`, `state`, `problem`, `catalogAt`, `projects` with their `worktrees`, and `profiles`. With `refresh: true` it also asks the computers, at most every 30 seconds each. Their state is `looking` until then, and a change of the group chat follows. A `problem` means that nothing can be chosen there, and the lists are what the computer offered last.
- `managementAgent.startRemoteRoomWorker` takes `messageId`, `runtimeId`, `projectId`, `workspaceId`, `profileId` and `text`. The message comes back as `sending`. Later it is `delivered`, `uncertain` while the other computer has not confirmed it, or `failed` with a `problem`. Only a failed one can be sent again, with `managementAgent.retryRoomMessage` and the same ID.
- `managementAgent.checkRemoteWork` with `assignmentId` asks the other computer now instead of at the next look, which comes about every 15 seconds. It never starts anything. An uncertain message becomes `failed`, and can be sent again, only when the other computer answers `not_found`. A phone may not ask.
- Work belongs to the account, the runtime ID and the public key it was sent to. Pairing again with the same key goes on with it. Work of another key is never followed, stopped or sent again, even when the runtime ID is the same, and `contact` says to look at the other computer. Signing out removes the key of a computer, so it has another one afterwards.
- `managementAgent.stopAssignment` stops it. Accepting it, telling it something, taking it back and opening its Terminal are refused here and belong to the computer it runs on.
- Messages and assignments of remote work have the project ID `peer:<runtimeId>:<projectId>`, which `roomMessages`, `roomBoard` and `searchRoomMessages` take as a filter. The assignment has `remote`: `runtimeId`, `hostName`, `projectName`, `title`, `contact`, `stopping`, `stopProblem`, `arrived` (it was confirmed at least once), `checking` and `canCheck`. An app offers **Check Again** only with `canCheck`. `contact` says why nobody knows how it stands, and then `updatedAt` is the time of the last known state. `title` beside `remote` begins with the name of the computer for apps that do not know the rest.
- On the computer that does the work, messages and assignments have `from`, the name of the computer that asked.

`contact`, `problem` and `stopProblem` are English sentences for the user, which the apps translate. A state an app does not know is shown as it came, without buttons.

## Test With Two Hosts

`server/peer_access_interop_tests.rs` runs two Hosts with folders of their own against the real private server on this computer, without a keyring or a real account. Build the server with `cargo build` in `cloud/`, set `ALERA_TEST_CLOUD` to the program and run the ignored test `two_hosts_connect_only_as_far_as_the_accepting_one_allows`.
