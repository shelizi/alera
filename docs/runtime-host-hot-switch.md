# Switching The Runtime Host Without Closing Terminals And Bots

On Windows, `tool/development/switch_runtime_host.ps1` replaces the running Runtime Host with another build while every terminal, the agent inside it and every Bot conversation keep running. It needs PowerShell 7 and Python.

```powershell
# Check and rehearse only. Nothing running is touched.
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera

# Switch.
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera -Apply
```

`-NewBuild` is the folder that holds the new `Alera.exe`; without it, the Release build of the current checkout is used. Put each build in a new folder, because running terminals keep the files of the build that started them in use.

## What It Does

1. Finds the Host of the installed profile and lists its terminals and Bot conversations. It refuses to continue when a terminal has no recovery record, or when the Host runs other work that would be interrupted. A Bot conversation is such work when the running Host or the new build is older than 1.5.0. `-InterruptOtherWork` overrides only the latter.
2. Rehearses the switch from the current Host to the new one in an isolated folder. A build that types startup commands into surviving terminals fails here.
3. Backs up the runtime database and the Claude and Antigravity hook settings to `%LOCALAPPDATA%\Alera\host-switch-backups`.
4. Closes the Alera windows, ends only the old Host process, and opens the new build. Alera's native window is reopened if it was open. Save open editor files first.
5. Compares process ids and start times to confirm that every terminal and Bot conversation survived, asks the new Host which ones it has reconnected and names the others (Hosts before 1.3.1 reconnect a terminal a person opened only when its tab is opened), and restores the hook settings if the new Host removed Alera's hooks.

Update Runtime, Force Stop And Quit and `alera runtime stop` are graceful stops: they close every terminal and Bot. If the new Host does not start, the terminals are still running; opening Alera reconnects them.

Switching to a build older than 1.5.0 ends the Bot conversations normally first, because that Host would start a second program for the same conversation. Each one continues with its next message. How Bots go on is described in [management-agent-acp.md](management-agent-acp.md) and tested by `python tool/debug/test_runtime_host_bot_recovery.py OLD_ALERA_EXE [NEW_ALERA_EXE]`.

After changing the script, run `python tool/development/test_switch_runtime_host.py OLD_ALERA_EXE NEW_BUILD_FOLDER [FAULTY_BUILD_FOLDER]`. It switches a private test Host and does not cover closing and reopening the app windows. Recovery itself is described in [terminal-worker-recovery-20261031.md](terminal-worker-recovery-20261031.md).
