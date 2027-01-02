# External Agents

An external Agent is an Agent that does not run on your computer, such as one inside a chat service. Through the remote MCP endpoint of a self-hosted server it can take work that the lead of the group chat gave it, read and change files of that work's worktree, commit, ask and report. It has no Terminal and it cannot run commands, push or merge.

## Off By Default

Nothing is open until each of these is done:

1. The operator of the server turns external authorization on and registers the application. See [External Authorization](../cloud/deploy/private/README.md#external-authorization-optional).
2. The operator gives the computer `read` or `full` access in its device policy.
3. The owner of the account consents for one computer, read only or with writing.
4. The user of that computer turns external access on in the desktop app and chooses the projects. No project is shared until chosen, and each one is read only unless writing is allowed.
5. The first call of a new connection waits until the user of that computer confirms it. A confirmed Agent is read only unless the user allows writing.

## Permissions

- The narrowest of the consent, the Agent and the project always applies.
- Read only means: see the task and the files of the project, take the work, record progress, ask and report to the lead. Only changing files and committing need writing.
- The Host is told what was consented with each call, shows it on a waiting connection and never goes beyond it.
- Only the desktop app of that computer can open or widen access. A phone or web client can read it and turn it off. Another computer of the account has no access to it at all.
- The lead proposes work only for a worktree created with `skipSetup`, so no setup script or copied file is in it, and you approve it like any other worker.
- A project whose version control holds keys or credentials cannot be shared. Hidden files, files Git ignores, key and credential files, links and your own deny patterns are neither read nor written.
- Hidden as access data too: `*.tfstate`, `*.kubeconfig`, `kubeconfig`, `appsettings.*.json` and `local.settings.json`. A tracked state file or kubeconfig also keeps the project from being shared.
- Read but never written: Agent instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md` and the like, in any folder), Windows programs and scripts (`.cmd`, `.bat`, `.exe`, `.ps1`, `.vbs`, `.wsf`, `.wsh`, `.msc` and the like), a new `.js` file whose name is a command on `PATH` (other `.js` files are source code), `opencode.json` and `opencode.jsonc`, files named `commondir`, the folder `core.hooksPath` names, and any file that would put `HEAD`, `objects` and `refs` together in one folder.
- Build settings may be changed. The lead is told to read the diff first and not to build, and the changed build and script files are named.
- At most 4 calls run at once. A call that timed out or was cancelled keeps its place until its work ends. A `diff` stops after 10 seconds and says `truncated`.
- The audit counts failed calls that are alike on one row, and keeps successful writes and commits apart from other calls.
- A file with more than one name (a hard link) is neither read, searched, shown, changed nor committed, because one of its names may be outside the project. This includes files the project links on purpose. Its name still appears in the file list, and a diff only counts it as hidden.
- A commit runs no hook. It is refused when the repository requires signing, is busy, or is not on the branch of the work.
- An Agent has one work at a time by default, at most four, and one when its connector does not use subagents. Calls are limited for each Agent and recorded in an audit without file contents.

## Taking Away Access

- **Turn It Off**: turning external access off refuses every call.
- **Projects**: removing a project, or its permission to write, applies from the next call.
- **One Connection Or Agent**: revoke it in the desktop app. Revoking an Agent revokes all its connections.
- **At The Server**: revoke the connection on the consent page or in the administration of the server, or turn the device policy off. The computer is told as soon as it is connected, and the server refuses the calls in any case.

A change that had already begun asks once more just before each file or commit lands, and stops when the computer has stored the revocation by then. A revocation made at the server takes effect when it reaches the computer. A claim lasts 30 minutes from its last call, eight hours at most.

## Waking The Agent And Notices

A Slack connector can wake the Agent and post short notices. It is off until you set it up on the computer. It needs a user token with only `chat:write` to wake, and optionally an incoming webhook for notices. Both are kept in the credential store of the system, can only be written, and never reach logs, diagnostics, sync, phones or web clients. Alera sends only fixed sentences with the number of the work to the one configured channel. To revoke the token or webhook, remove the application in Slack.

Work appears in the group chat as soon as it is given, and claiming it changes the same card. A claim whose time ran out shows as waiting to be claimed again.

A wake whose delivery cannot be known is not sent again. When nothing follows a wake for ten minutes, Alera says that the Agent may be waiting for your approval.
