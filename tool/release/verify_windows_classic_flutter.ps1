[CmdletBinding()]
param([Parameter(Mandatory = $true)][string]$FlutterPath)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$revision = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'windows_classic_flutter_revision.txt') -Raw).Trim()
if ($revision -notmatch '^[0-9a-f]{40}$') {
    throw 'Invalid Windows Classic Flutter revision pin.'
}

$flutter = (Resolve-Path -LiteralPath $FlutterPath -ErrorAction Stop).Path
$sdkRoot = Split-Path -Parent (Split-Path -Parent $flutter)
# Reject an old checkout BEFORE setting the prebuilt engine override. Never
# pair a different Flutter framework/Dart SDK with the pinned native engine.
$actual = (& git -C $sdkRoot rev-parse HEAD | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $actual -ne $revision) {
    throw "Windows Classic requires Flutter framework $revision (keyboard fix). Supply its SDK using -FlutterPath. Found: $actual"
}

$previous = [Environment]::GetEnvironmentVariable('FLUTTER_PREBUILT_ENGINE_VERSION', 'Process')
try {
    $env:FLUTTER_PREBUILT_ENGINE_VERSION = $revision
    # The initial Windows Flutter call may bootstrap Dart/the tool and print
    # setup output to stdout. Keep that visible without corrupting machine JSON.
    & $flutter --version | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Flutter SDK warm-up failed (exit $LASTEXITCODE)." }
    $raw = (& $flutter --version --machine | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Flutter version verification failed.' }
    if (-not $raw.StartsWith('{') -or -not $raw.EndsWith('}')) {
        throw 'Flutter --version --machine did not return one JSON object.'
    }
    $version = $raw | ConvertFrom-Json -ErrorAction Stop
    if ($version.frameworkRevision -ne $revision -or $version.engineRevision -ne $revision) {
        throw "Windows Classic Flutter framework/engine mismatch. Expected $revision."
    }
}
finally {
    [Environment]::SetEnvironmentVariable('FLUTTER_PREBUILT_ENGINE_VERSION', $previous, 'Process')
}

# Return only the validated pin so callers can set it for their actual build.
Write-Output $revision
