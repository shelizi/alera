#requires -Version 7.0
<#
.SYNOPSIS
Replaces the running Alera Runtime Host with another build without closing its terminals and Bots.

.DESCRIPTION
Without -Apply this only checks and rehearses; nothing running is touched.
See docs/runtime-host-hot-switch.md.

.EXAMPLE
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera
pwsh -File tool/development/switch_runtime_host.ps1 -NewBuild F:\builds\alera -Apply
#>
[CmdletBinding()]
param(
    # Folder with the new Alera.exe. It must not be the folder of a build in use.
    [string]$NewBuild = (Join-Path $PSScriptRoot '..\..\build\windows\x64\runner\Release'),
    [switch]$Apply,
    # Continue although Host work that is neither a terminal nor a kept Bot would be interrupted.
    [switch]$InterruptOtherWork,
    # Switch although a batch merge of the lead may be running. It can leave a repository half merged.
    [switch]$InterruptRunningMerge,
    [string]$RuntimeDir = (Join-Path $env:APPDATA 'dev.leynier\Alera\terminal_host'),
    [string]$BackupRoot = (Join-Path $env:LOCALAPPDATA 'Alera\host-switch-backups'),
    # A runtime.sqlite of a backup whose older group chat messages come back while no Host runs.
    # Only for a new Host of version 1.33 or later. See docs/room-message-restore.md.
    [string]$RestoreRoomMessages,
    # Start only the Host and leave every app alone. For isolated tests.
    [switch]$HostOnly
)
$ErrorActionPreference = 'Stop'

function Get-AleraProcess {
    # One snapshot, so parents, children and start times agree with each other.
    Get-CimInstance Win32_Process
}
function Get-Identity($process) {
    # Windows reuses process ids, so an id alone does not prove survival.
    "$($process.ProcessId)|$($process.CreationDate.Ticks)"
}
function Get-Descendant($all, $id) {
    foreach ($child in $all | Where-Object { $_.ParentProcessId -eq $id -and $_.ProcessId -ne $id }) {
        $child
        Get-Descendant $all $child.ProcessId
    }
}
function Find-RuntimeHost($all) {
    $all | Where-Object {
        $_.CommandLine -match ' runtime-host ' -and
        $_.CommandLine.Contains($RuntimeDir, [StringComparison]::OrdinalIgnoreCase)
    }
}
function Get-LiveTerminal($all) {
    foreach ($file in Get-ChildItem (Join-Path $RuntimeDir 'pty-workers') -Filter *.json -ErrorAction Ignore) {
        $record = Get-Content -LiteralPath $file.FullName -Raw | ConvertFrom-Json
        $worker = $all | Where-Object {
            $_.ProcessId -eq $record.workerPid -and $_.CommandLine -match '__alera-terminal-pty-worker'
        }
        $shell = $all | Where-Object ProcessId -EQ $record.shellPid
        if ($worker -and $shell) {
            [pscustomobject]@{
                SessionId = $record.sessionId; Folder = $record.workingDirectory
                Worker = $worker; Shell = $shell; Schema = $record.schemaVersion
            }
        }
    }
}

function Get-LiveBot($all) {
    foreach ($file in Get-ChildItem (Join-Path $RuntimeDir 'bot-workers') -Filter *.json -ErrorAction Ignore) {
        # The Host can remove a record at any moment.
        $record = Get-Content -LiteralPath $file.FullName -Raw -ErrorAction Ignore | ConvertFrom-Json -ErrorAction Ignore
        $worker = $all | Where-Object {
            $record -and $_.ProcessId -eq $record.workerPid -and $_.CommandLine -match '__alera-bot-worker'
        }
        $program = $all | Where-Object { $record -and $_.ProcessId -eq $record.programPid }
        if ($worker -and $program) {
            [pscustomobject]@{ SessionId = $record.sessionId; Worker = $worker; Program = $program }
        }
    }
}
# What stands against ending the Host because of a batch merge, or nothing.
function Get-MergeBlock {
    $found = & $python (Join-Path $PSScriptRoot 'find_running_merges.py') (Join-Path $RuntimeDir 'runtime.sqlite') 2>&1
    if ($LASTEXITCODE -eq 0) { return }
    if ($LASTEXITCODE -eq 3) {
        "A branch merge may be running. Wait until it finishes; a lock that stays without a merge was left by a crash. Locks: $($found -join ', ')"
    }
    else { "Running branch merges could not be checked: $(($found | Select-Object -Last 3) -join ' ')" }
}
function Assert-NoRunningMerge($outcome) {
    $block = Get-MergeBlock
    if (-not $block) { return }
    if ($InterruptRunningMerge) { Write-Warning $block; return }
    throw "$block Pass -InterruptRunningMerge to switch anyway. $outcome"
}
function Test-KeepsBot($file) {
    # Hosts before 1.8.0 do not know these Workers and would start each Bot again.
    [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($file)).Contains('__alera-bot-worker')
}

$RuntimeDir = (Resolve-Path -LiteralPath $RuntimeDir).Path
$NewBuild = (Resolve-Path -LiteralPath $NewBuild).Path
$app = Join-Path $NewBuild 'Alera.exe'
$newHost = Join-Path $NewBuild 'resources\alera\alera.exe'
if (-not (Test-Path -LiteralPath $newHost)) { throw "No Host found at $newHost" }
if (-not $HostOnly -and -not (Test-Path -LiteralPath $app)) { throw "No app found at $app" }
$python = (Get-Command python -ErrorAction Ignore).Source
if (-not $python) { throw 'Python is needed for the rehearsal and the database backup.' }

$restore = Join-Path $PSScriptRoot 'restore_room_messages.py'
if ($RestoreRoomMessages) {
    $RestoreRoomMessages = (Resolve-Path -LiteralPath $RestoreRoomMessages).Path
    & $python $restore --database (Join-Path $RuntimeDir 'runtime.sqlite') --from $RestoreRoomMessages
    if ($LASTEXITCODE -ne 0) { throw 'The messages of the backup cannot be restored. Nothing was changed.' }
}

Write-Host '1/5 Checking the running Host and its terminals'
$all = Get-AleraProcess
$oldHost = @(Find-RuntimeHost $all)
if ($oldHost.Count -ne 1) { throw "Expected one running Host for $RuntimeDir, found $($oldHost.Count)." }
$oldHost = $oldHost[0]
$oldExe = $oldHost.ExecutablePath
$terminals = @(Get-LiveTerminal $all)
$bots = @(Get-LiveBot $all)
$keepsBots = Test-KeepsBot $newHost
Write-Host "    Host $($oldHost.ProcessId): $oldExe"
foreach ($terminal in $terminals) {
    Write-Host "    terminal $($terminal.SessionId.Substring(0, [Math]::Min(8, $terminal.SessionId.Length)))  $($terminal.Folder)"
}
foreach ($bot in $bots) { Write-Host "    Bot conversation $($bot.SessionId.Substring(0, 8))" }
if ($terminals | Where-Object Schema -NE 2) { throw 'A terminal uses an unknown recovery format.' }
$workerIds = @($terminals.Worker.ProcessId) + @(if ($keepsBots) { $bots.Worker.ProcessId })
$other = @($all | Where-Object {
        $_.ParentProcessId -eq $oldHost.ProcessId -and $_.CreationDate -ge $oldHost.CreationDate -and
        $_.ProcessId -notin $workerIds -and $_.Name -ne 'conhost.exe'
    })
$mergeBlock = Get-MergeBlock
if ($mergeBlock) {
    Write-Warning $mergeBlock
    if ($Apply -and -not $InterruptRunningMerge) {
        throw 'Pass -InterruptRunningMerge to switch anyway. Nothing was changed.'
    }
}
else { Write-Host '    no branch merge is running' }
if ($other | Where-Object CommandLine -Match '__pty-job-bootstrap|__alera-terminal-pty-worker') {
    throw 'A terminal of this Host has no recovery record, so it would be closed. Nothing was changed.'
}
if ($other) {
    Write-Warning "This work belongs to the Host itself and would be interrupted: $(($other | ForEach-Object { "$($_.Name) ($($_.ProcessId))" }) -join ', ')"
    if ($Apply -and -not $InterruptOtherWork) {
        throw 'Wait until it finishes, or pass -InterruptOtherWork. Nothing was changed.'
    }
}

# A Host started for the rehearsal would edit these files, wherever its data is.
$settings = @("$HOME\.claude\settings.json", "$HOME\.gemini\config\hooks.json") | Where-Object { Test-Path -LiteralPath $_ }
$backup = Join-Path $BackupRoot (Get-Date -Format 'yyyyMMdd-HHmmss')
New-Item -ItemType Directory -Force $backup | Out-Null
function Get-SettingsBackup($file) { Join-Path $backup $file.Replace("$HOME\.", '').Replace('\', '-') }
foreach ($file in $settings) {
    Copy-Item -LiteralPath $file (Get-SettingsBackup $file)
}

Write-Host '2/5 Rehearsing the switch in an isolated folder'
$wasReadOnly = @{}
try {
    foreach ($file in $settings) {
        $item = Get-Item -LiteralPath $file
        $wasReadOnly[$file] = $item.IsReadOnly
        $item.IsReadOnly = $true
    }
    $rehearsal = & $python (Join-Path $PSScriptRoot '..\debug\test_runtime_host_worker_recovery.py') $oldExe $newHost 2>&1
    $rehearsed = $LASTEXITCODE -eq 0
}
finally {
    foreach ($file in $wasReadOnly.Keys) {
        (Get-Item -LiteralPath $file).IsReadOnly = $wasReadOnly[$file]
        if ((Get-FileHash -LiteralPath $file).Hash -ne (Get-FileHash -LiteralPath (Get-SettingsBackup $file)).Hash) {
            Write-Warning "$file changed during the rehearsal. The earlier copy is in $backup"
        }
    }
}
if (-not $rehearsed) {
    $rehearsal | Select-Object -Last 5 | Out-Host
    throw 'The rehearsal failed: this build would disturb running terminals. Nothing was changed.'
}
Write-Host '    passed'

if (-not $Apply) {
    $keptBots = $keepsBots ? $bots.Count : 0
    $verdict = $mergeBlock -and -not $InterruptRunningMerge ? 'Not ready while a branch merge may be running' : 'Ready'
    Write-Host "$($verdict): $($terminals.Count) terminals and $keptBots Bot conversations would be kept. Run again with -Apply to switch."
    Write-Host 'Save open editor files first: Alera windows are closed and reopened.'
    return
}

Write-Host "3/5 Backing up to $backup"
& $python -c 'import sqlite3,sys; s=sqlite3.connect(sys.argv[1]); d=sqlite3.connect(sys.argv[2]); s.backup(d); d.close(); s.close()' (Join-Path $RuntimeDir 'runtime.sqlite') (Join-Path $backup 'runtime.sqlite')
if ($LASTEXITCODE -ne 0) { throw 'The database backup failed. Nothing was changed.' }

Write-Host '4/5 Switching'
# The rehearsal took a while, so look again right before the switch.
$all = Get-AleraProcess
$check = @(Find-RuntimeHost $all)
if ($check.Count -ne 1 -or (Get-Identity $check[0]) -ne (Get-Identity $oldHost)) {
    throw 'The Host changed during the rehearsal. Nothing was changed.'
}
$terminals = @(Get-LiveTerminal $all)
$bots = @(Get-LiveBot $all)
$programs = @($terminals | ForEach-Object { Get-Descendant $all $_.Shell.ProcessId } | Where-Object Name -NE 'conhost.exe')
$known = @($terminals.Worker.ProcessId)
if ($all | Where-Object { $_.ParentProcessId -eq $oldHost.ProcessId -and $_.CommandLine -match '__pty-job-bootstrap|__alera-terminal-pty-worker' -and $_.ProcessId -notin $known }) {
    throw 'A terminal is just starting. Try again in a moment. Nothing was changed.'
}
# Before any window is closed, because a merge can have started since the first look.
Assert-NoRunningMerge 'Nothing was changed.'
$nativeApps = @()
if (-not $HostOnly) {
    # An open app would start its own bundled Host as soon as the old one is
    # gone. Closing it normally could make the Host close every terminal.
    $classic = @($all | Where-Object {
            $_.Name -eq 'Alera.exe' -and $_.ExecutablePath -and
            (Test-Path -LiteralPath (Join-Path (Split-Path $_.ExecutablePath) 'resources\alera\alera.exe'))
        })
    $native = @($all | Where-Object Name -EQ 'AleraNative.exe')
    $nativeApps = @($native.ExecutablePath | Where-Object { $_ } | Select-Object -Unique)
    $bridges = @($all | Where-Object { $_.Name -eq 'alera.exe' -and $_.ParentProcessId -in $native.ProcessId })
    foreach ($process in $classic + $native + $bridges) {
        Stop-Process -Id $process.ProcessId -Force -ErrorAction Ignore
    }
    Start-Sleep -Seconds 1
}
# Ending only this process leaves the terminals running. Every graceful stop,
# restart or update request makes the Host close them first.
Assert-NoRunningMerge "The Host was not ended; open $app again if its window was closed."
Stop-Process -Id $oldHost.ProcessId -Force
if ($bots -and -not $keepsBots) {
    # Two programs must not write to one conversation. These end by themselves,
    # so each conversation continues with its next message.
    Write-Warning "The new Host cannot take over Bots: $($bots.Count) conversations are closed and open again when they are used."
    & $oldExe __alera-stop-bot-workers $RuntimeDir
    if ($LASTEXITCODE -ne 0) { Write-Warning 'Some Bots did not end by themselves.' }
    $bots = @()
}
if ($RestoreRoomMessages) {
    Wait-Process -Id $oldHost.ProcessId -Timeout 15 -ErrorAction Ignore
    & $python $restore --database (Join-Path $RuntimeDir 'runtime.sqlite') --from $RestoreRoomMessages --write
    # The switch goes on either way: the terminals wait for the new Host.
    if ($LASTEXITCODE -ne 0) { Write-Warning 'The messages of the backup were not restored. The database is unchanged.' }
}
$started = Get-Date
# WMI starts it outside this shell, with none of this shell's variables.
if ($HostOnly) {
    $options = $oldHost.CommandLine -replace '^("[^"]*"|\S+)\s+runtime-host\s', '' -replace '--token\s+\S+', "--token $([guid]::NewGuid().ToString('N'))"
    $command = "`"$newHost`" runtime-host-launch $options"
    # An isolated test Host needs the one variable that keeps it away from the
    # agent settings of the user.
    if ($env:ALERA_TEST_ISOLATED_HOST -eq '1') {
        $command = "cmd.exe /d /s /c `"set `"ALERA_TEST_ISOLATED_HOST=1`"&& $command`""
    }
}
else { $command = "`"$app`"" }
$launch = Invoke-CimMethod Win32_Process Create -Arguments @{ CommandLine = $command; CurrentDirectory = $NewBuild }
if ($launch.ReturnValue -ne 0) { Write-Warning "Starting the new build returned $($launch.ReturnValue)." }
$current = $null
while (-not $current -and ((Get-Date) - $started).TotalSeconds -lt 60) {
    Start-Sleep -Seconds 1
    $current = Find-RuntimeHost (Get-AleraProcess) | Where-Object { (Get-Identity $_) -ne (Get-Identity $oldHost) } | Select-Object -First 1
}
if (-not $current) {
    throw "The new Host did not start. The terminals are still running: open $app to reconnect them. Do not restart the computer."
}
Write-Host "    new Host $($current.ProcessId) after $([int]((Get-Date) - $started).TotalSeconds)s"
foreach ($path in $nativeApps) {
    $null = Invoke-CimMethod Win32_Process Create -Arguments @{ CommandLine = "`"$path`""; CurrentDirectory = (Split-Path $path) }
}

Write-Host '5/5 Verifying'
Start-Sleep -Seconds 8
$alive = @(Get-AleraProcess | ForEach-Object { Get-Identity $_ })
$lost = @($terminals | Where-Object { (Get-Identity $_.Worker) -notin $alive -or (Get-Identity $_.Shell) -notin $alive })
$ended = @($programs | Where-Object { (Get-Identity $_) -notin $alive })
foreach ($file in $settings) {
    $copy = Get-SettingsBackup $file
    if ((Get-Content -LiteralPath $copy -Raw) -match 'alera' -and
        (-not (Test-Path -LiteralPath $file) -or (Get-Content -LiteralPath $file -Raw) -notmatch 'alera')) {
        Copy-Item -LiteralPath $copy $file -Force
        Write-Warning "The new Host removed Alera's hooks from $file. They were restored."
    }
}
$lostBots = @($bots | Where-Object { (Get-Identity $_.Worker) -notin $alive -or (Get-Identity $_.Program) -notin $alive })
if ($ended) {
    Write-Warning "Programs that ended meanwhile, possibly on their own: $(($ended | ForEach-Object { "$($_.Name) ($($_.ProcessId))" }) -join ', ')"
}
if ((Get-Item -LiteralPath $current.ExecutablePath).FullName -ne (Get-Item -LiteralPath $newHost).FullName) {
    throw "Another build started the Host: $($current.ExecutablePath)"
}
if ($lost) { throw "$($lost.Count) of $($terminals.Count) terminals were lost: $($lost.SessionId -join ', ')" }
# A surviving terminal is of use only once the new Host serves it again.
$waiting = $terminals
$control = if ($current.CommandLine -match '--control-file\s+(?:"([^"]+)"|(\S+))') { "$($Matches[1])$($Matches[2])" }
for ($attempt = 0; $waiting -and $attempt -lt 5; $attempt++) {
    if ($attempt) { Start-Sleep -Seconds 2 }
    $connected = @(& $python (Join-Path $PSScriptRoot 'list_reconnected_terminals.py') $control)
    $waiting = @($terminals | Where-Object SessionId -NotIn $connected)
}
if ($waiting) {
    Write-Warning "$($waiting.Count) running terminals are not reconnected yet. Open their tabs to reconnect them:"
    foreach ($terminal in $waiting) {
        Write-Warning "  $($terminal.SessionId.Substring(0, [Math]::Min(8, $terminal.SessionId.Length)))  $($terminal.Folder)"
    }
}
if ($lostBots) {
    Write-Warning "$($lostBots.Count) of $($bots.Count) Bot conversations were closed. Each continues with its next message: $($lostBots.SessionId -join ', ')"
}
Write-Host "Done: all $($terminals.Count) terminals kept, $($terminals.Count - @($waiting).Count) reconnected. $($bots.Count - $lostBots.Count) of $($bots.Count) Bot conversations kept. Backup: $backup"
