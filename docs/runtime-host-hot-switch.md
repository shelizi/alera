# Switching The Runtime Host Without Closing Terminals And Bots

On Windows, `tool/development/switch_runtime_host.ps1` replaces the running Runtime Host with another build while every terminal, the agent inside it and every Bot conversation keep running. It needs PowerShell 7 and Python.

```powershell
# Check and rehearse only. Nothing running is touched.
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera

# Switch.
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera -Apply
```

`-NewBuild` is the folder that holds the new `Alera.exe`; without it, the Release build of the current checkout is used. Put each build in a new folder, because running terminals keep the files of the build that started them in use.

With `-RestoreRoomMessages BACKUP_SQLITE`, older group chat messages come back from a backup in the moment in which no Host runs. See [room-message-restore.md](room-message-restore.md).

## What It Does

1. Finds the Host of the installed profile and lists its terminals and Bot conversations. It refuses to continue when a terminal has no recovery record, or when the Host runs other work that would be interrupted. A Bot conversation is such work when the running Host or the new build is older than 1.8.0. `-InterruptOtherWork` overrides only the latter. It also refuses while a branch merge batch of the lead may be running, because ending the Host then can leave a worktree half merged: `find_running_merges.py` looks for branch lock files in the repositories of the batches, with and without `-Apply`, and again right before the switch. Only `-InterruptRunningMerge` overrides it. A lock that a crash left behind is reported too; remove it after making sure that no Git process works there. A merge that starts in the instant after the last look is not seen.
2. Rehearses the switch from the current Host to the new one in an isolated folder. A build that types startup commands into surviving terminals fails here.
3. Backs up the runtime database and the Claude and Antigravity hook settings to `%LOCALAPPDATA%\Alera\host-switch-backups`.
4. Closes the Alera windows, ends only the old Host process, and opens the new build. Alera's native window is reopened if it was open. Save open editor files first.
5. Compares process ids and start times to confirm that every terminal and Bot conversation survived, asks the new Host which ones it has reconnected and names the others (Hosts before 1.3.1 reconnect a terminal a person opened only when its tab is opened), and restores the hook settings if the new Host removed Alera's hooks.

## Agents That Were Idle

A hook reports only changes, so a new Host first hears nothing from an Agent that waits at its prompt. It looks once for the process of the Agent below each reconnected shell and then for proof that its last turn ended: the end of the transcript of Claude Code or Codex, where a summary that Claude Code wrote while it waited does not count, or for every Agent the mark the last Host left with its finished turn. With both, the Agent takes messages and can be added to the group chat again, usually within seconds, and nobody is told of a new finished turn. An interrupted one is known again as interrupted, and messages to it follow the same rules as before the switch.

An Agent that works can also be silent for minutes, for example while it thinks or shortens its conversation. For Claude Code and Codex the new Host therefore also reads the screen (`agent_work_screen.rs`): the row in which the program itself names `esc to interrupt` proves that it works, and nothing else does. The transcript is read once, but the screen again after each later look at the processes, until the first hook. Such a status ends with a hook, or, when the row is gone, with an ended turn in the transcript that is older than 30 seconds. An Agent that neither proves stays unknown and is never taken for idle.

An Agent that works, waits for an approval or cannot be examined stays unknown until it reports by itself. Messages to it wait and say so, also for work that was stopped, because only the shell may be left there. Hosts up to 1.11.0 leave no mark, so in the first switch from one of them only Claude Code and Codex are recognized. The test is `python tool/debug/test_runtime_host_idle_agents.py OLD_ALERA_EXE [NEW_ALERA_EXE]`, with builds that have the feature `isolated-host-conformance`.

Update Runtime, Force Stop And Quit and `alera runtime stop` are graceful stops: they close every terminal and Bot. If the new Host does not start, the terminals are still running; opening Alera reconnects them.

Switching to a build older than 1.8.0 ends the Bot conversations normally first, because that Host would start a second program for the same conversation. Each one continues with its next message. How Bots go on is described in [management-agent-acp.md](management-agent-acp.md) and tested by `python tool/debug/test_runtime_host_bot_recovery.py OLD_ALERA_EXE [NEW_ALERA_EXE]`.

After changing the script, run `python tool/development/test_switch_runtime_host.py OLD_ALERA_EXE NEW_BUILD_FOLDER [FAULTY_BUILD_FOLDER]`. It switches a private test Host and does not cover closing and reopening the app windows. Recovery itself is described in [terminal-worker-recovery-20261031.md](terminal-worker-recovery-20261031.md).
