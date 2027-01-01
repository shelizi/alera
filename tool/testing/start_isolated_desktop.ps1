#Requires -Version 7
# Starts a desktop build for a test without anything of the user: no home folder,
# no login, no variables of this terminal and no real Agent on PATH.
# See docs/isolated-desktop-testing.md.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('classic', 'gpui')]
    [string]$App,
    [Parameter(Mandatory = $true)]
    [string]$Executable,
    # Where the test data of each run is kept.
    [Parameter(Mandatory = $true)]
    [string]$RunsRoot,
    # The ALERA_E2E_SUPPORT_DIR built into a Classic test app.
    [string]$ClassicSupportDir,
    # launch.json of an earlier run, to open the same test data again.
    [string]$RelaunchOf,
    # Runs every check and starts nothing.
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'

# The folder a path really leads to, through every junction and link on the way.
function Resolve-Folder([string]$Path) {
    $full = [System.IO.Path]::GetFullPath($Path)
    $root = [System.IO.Path]::GetPathRoot($full)
    $current = $root
    foreach ($part in $full.Substring($root.Length).Split('\', [System.StringSplitOptions]::RemoveEmptyEntries)) {
        $current = Join-Path $current $part
        if (Test-Path -LiteralPath $current) {
            $target = (Get-Item -LiteralPath $current -Force).ResolveLinkTarget($true)
            if ($target) { $current = $target.FullName }
        }
    }
    return $current.TrimEnd('\')
}

function Test-Within([string]$Path, [string]$Parent) {
    return ($Path + '\').StartsWith($Parent + '\', [System.StringComparison]::OrdinalIgnoreCase)
}

# Asked of Windows, not of USERPROFILE, which this script and its caller may change.
function Get-UserHome {
    $sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $key = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid"
    return Resolve-Folder ([System.Environment]::ExpandEnvironmentVariables((Get-ItemProperty $key).ProfileImagePath))
}

# A test home must not be the home of the user, hold it, or lie in a folder of an Agent there.
function Assert-NotUserHome([string]$Path) {
    $real = Get-UserHome
    $test = Resolve-Folder $Path
    if (Test-Within $real $test) {
        throw "The test home would still be the user's own folder ($real); refusing to start."
    }
    $owned = '.claude', '.codex', '.gemini', '.cursor', '.grok', '.vibe', '.copilot', '.config', 'AppData\Roaming', 'AppData\Local\Alera'
    foreach ($name in $owned) {
        if (Test-Within $test (Join-Path $real $name)) {
            throw "The test home lies in the user's $name folder; refusing to start."
        }
    }
}

# Only a debug Host built with isolated-host-conformance keeps the account login in its runtime
# folder and honours ALERA_TEST_HOME. A release Host reads the login store of Windows.
function Assert-IsolatedHost([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "The Host of this app is missing: $Path" }
    & $Path whisper-model-fixture-download --help *> $null
    if ($LASTEXITCODE -ne 0) {
        throw "This Host cannot be isolated: build it in debug with --features isolated-host-conformance and put it at $Path."
    }
}

$exe = (Get-Item -LiteralPath $Executable).FullName
if ([System.IO.Path]::GetExtension($exe) -ine '.exe') { throw "Executable must be an .exe file: $Executable" }
$hostPath = if ($App -eq 'gpui') { 'alera.exe' } else { 'resources\alera\alera.exe' }
Assert-IsolatedHost (Join-Path (Split-Path -Parent $exe) $hostPath)

$runs = [System.IO.Path]::GetFullPath($RunsRoot).TrimEnd('\')
Assert-NotUserHome $runs

$earlier = $null
if ($RelaunchOf) {
    $source = Convert-Path -LiteralPath $RelaunchOf
    if (-not (Test-Within $source $runs)) { throw 'RelaunchOf must be a launch.json below RunsRoot.' }
    $earlier = Get-Content -LiteralPath $source -Raw | ConvertFrom-Json
    if ($earlier.app -ne $App -or $earlier.executable -ine $exe) { throw 'RelaunchOf belongs to another app or executable.' }
    foreach ($directory in @($earlier.profile_dir, $earlier.runtime_dir, $earlier.gpui_state_dir)) {
        if (-not $directory -or -not (Test-Within (Resolve-Folder $directory) (Resolve-Folder $runs)) -or
            -not (Test-Path -LiteralPath $directory -PathType Container)) {
            throw "RelaunchOf names test data that is missing or outside RunsRoot: $directory"
        }
    }
    $running = Get-Process -Id $earlier.process_id -ErrorAction SilentlyContinue
    if ($running -and $running.Path -ieq $exe) {
        throw "The earlier test app still runs (PID $($earlier.process_id)); quit it first."
    }
}

$support = $null
if ($App -eq 'classic') {
    if (-not $ClassicSupportDir -or -not [System.IO.Path]::IsPathFullyQualified($ClassicSupportDir)) {
        throw 'Classic needs the absolute ALERA_E2E_SUPPORT_DIR built into the app.'
    }
    $support = [System.IO.Path]::GetFullPath($ClassicSupportDir)
    Assert-NotUserHome $support
    # A Debug build carries the Dart code as a kernel, a Release build as data\app.so.
    $code = 'data\flutter_assets\kernel_blob.bin', 'data\app.so' |
        ForEach-Object { Join-Path (Split-Path -Parent $exe) $_ } |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
        Select-Object -First 1
    if (-not $code) { throw 'The Dart code of the Classic app is missing.' }
    $text = [System.Text.Encoding]::UTF8.GetString([System.IO.File]::ReadAllBytes($code))
    if (-not ($text.Contains($support) -or $text.Contains($support.Replace('\', '/')))) {
        throw 'This Classic app was not built with that support folder; it would use the data of the user.'
    }
    if (-not $earlier -and (Test-Path -LiteralPath $support) -and (Get-ChildItem -LiteralPath $support -Force)) {
        throw "The support folder already holds data: $support"
    }
    if ($earlier -and $earlier.classic_support_dir -ine $support) { throw 'RelaunchOf belongs to another support folder.' }
}

if ($CheckOnly) {
    'CHECKS_PASSED'
    return
}

$runRoot = Join-Path $runs (Join-Path (Get-Date -Format 'yyyyMMdd-HHmmss') $App)
if (Test-Path -LiteralPath $runRoot) { throw "Run folder already exists: $runRoot" }
$testHome = if ($earlier) { $earlier.profile_dir } else { Join-Path $runRoot 'profile' }
$runtime = if ($earlier) { $earlier.runtime_dir } else { Join-Path $runRoot 'runtime' }
$state = if ($earlier) { $earlier.gpui_state_dir } else { Join-Path $runRoot 'gpui-state' }
$roaming = Join-Path $testHome 'AppData\Roaming'
$local = Join-Path $testHome 'AppData\Local'
foreach ($directory in $runRoot, $testHome, $runtime, $state, $roaming, $local, (Join-Path $testHome 'AppData\LocalLow')) {
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
}
Assert-NotUserHome $testHome

$before = @{}
Get-ChildItem env: | ForEach-Object { $before[$_.Name] = $_.Value }
try {
    # Whatever names a login, an Agent or another Alera does not reach the test.
    $private = '^(ALERA|CLAUDE|CODEX|ANTHROPIC|OPENAI|GEMINI|GOOGLE|ANTIGRAVITY|COPILOT|XAI|GROK|MISTRAL|VIBE|DEVIN|OPENCODE|AMP|CURSOR)|(_API_KEY|_TOKEN|_SECRET|_AUTH|_CREDENTIALS)$'
    $before.Keys | Where-Object { $_ -match $private } | ForEach-Object { Remove-Item "env:$_" }
    $agents = 'claude', 'codex', 'gemini', 'copilot', 'agy', 'grok', 'devin', 'opencode', 'opencode2', 'vibe', 'vibe-acp', 'pi', 'cursor-agent', 'amp'
    $env:PATH = ($env:PATH -split ';' | Where-Object { $_ } | Select-Object -Unique | Where-Object {
            $folder = $_
            -not ($agents | Where-Object {
                    $agent = $_
                    'exe', 'cmd', 'bat', 'ps1' | Where-Object { Test-Path (Join-Path $folder "$agent.$_") -ErrorAction SilentlyContinue }
                })
        }) -join ';'
    $env:USERPROFILE = $testHome
    $env:HOME = $testHome
    $env:APPDATA = $roaming
    $env:LOCALAPPDATA = $local
    $env:ALERA_FLAVOR = 'dev'
    $env:ALERA_TEST_HOME = $testHome
    $env:ALERA_TEST_ISOLATED_HOST = '1'
    $env:ALERA_RUNTIME_DIR = $runtime
    $env:ALERA_GPUI_STATE_DIR = $state
    $process = Start-Process -FilePath $exe -WorkingDirectory (Split-Path -Parent $exe) -PassThru `
        -RedirectStandardOutput (Join-Path $runRoot 'stdout.log') -RedirectStandardError (Join-Path $runRoot 'stderr.log')
} finally {
    Get-ChildItem env: | Where-Object { -not $before.ContainsKey($_.Name) } | ForEach-Object { Remove-Item "env:$($_.Name)" }
    foreach ($name in $before.Keys) { Set-Item "env:$name" $before[$name] }
}

$manifest = [ordered]@{
    app = $App
    executable = $exe
    process_id = $process.Id
    started_local = (Get-Date).ToString('o')
    run_root = $runRoot
    profile_dir = $testHome
    runtime_dir = $runtime
    gpui_state_dir = $state
    classic_support_dir = $support
}
$manifest | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $runRoot 'launch.json') -Encoding utf8NoBOM
"ISOLATED_APP_PID=$($process.Id)"
"RUN_ROOT=$runRoot"
