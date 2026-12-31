# Restoring Group Chat Messages From A Backup

Up to version 1.32 the Host removed all but the newest 2,000 group chat messages of each project. From 1.33 on it keeps all of them. `tool/development/restore_room_messages.py` puts messages that were removed before back from an older `runtime.sqlite`, for example one of `%LOCALAPPDATA%\Alera\host-switch-backups`. It needs only Python 3.

The next Host that starts MUST be 1.33 or later: an older one removes the restored messages again with its next message.

## While Switching The Host

A stop of the Host closes all terminals, so the best moment is a hot switch. The switch first counts, and refuses to begin when the backup cannot be read. It then restores between the end of the old Host and the start of the new one.

```powershell
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera -RestoreRoomMessages BACKUP_SQLITE -Apply
```

When the restore fails, the switch goes on with a warning and an unchanged database.

## By Itself

```powershell
# Only counts. Works while the Host runs.
python tool/development/restore_room_messages.py --database RUNTIME_SQLITE --from BACKUP_SQLITE

# Writes. The Host must be stopped.
python tool/development/restore_room_messages.py --database RUNTIME_SQLITE --from BACKUP_SQLITE --write
```

The database of the installed app is `%APPDATA%\dev.leynier\Alera\terminal_host\runtime.sqlite`. The tool holds the ownership lock of the Host while it writes, so it refuses a running Host and none can start meanwhile. The backup is copied to a temporary folder and never opened itself. Only counts are printed.

## What Comes Back

- Messages keep their ID and sequence, so they return to their old place. With them come their questions, attachments, pictures of reports, recalls, handed over conversations, links to terminals and worktrees, changes, copies and answers to several messages.
- Whatever exists already stays as it is. A second run adds nothing.
- Nothing starts again. A message that was still on its way in the backup becomes uncertain or interrupted, and an open question is closed. Pins, holds, places in a queue and notices do not come back.
- Left out and counted are messages of a project that is gone, those whose place is taken, those that would be unread, a step that became a report, and those newer than the part the old Host cleared away, because they were removed for another reason.
- Files are not in the database. An attachment whose file is gone is shown as before without it. Finished work that the Host has cleared from its list does not come back either, only its messages.

Everything happens in one transaction, which is undone when the rows do not fit together.

## Undo

Before it writes, the tool saves the whole database beside it as `runtime.before-room-restore-<time>.sqlite` and prints the name. With the Host stopped, this puts it back:

```powershell
python tool/development/restore_room_messages.py --database RUNTIME_SQLITE --undo SAVED_SQLITE
```

It also takes back everything that was stored since, which the tool saves first in another file. Delete the saved files when they are no longer needed.

After changing the tool, run `python tool/development/test_restore_room_messages.py`.
