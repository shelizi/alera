[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$prepare = Join-Path $PSScriptRoot 'prepare_windows_build_storage.ps1'
$testDrive = @(
    [IO.DriveInfo]::GetDrives() |
        Where-Object { $_.IsReady -and $_.DriveType -eq [IO.DriveType]::Fixed } |
        Sort-Object AvailableFreeSpace -Descending
)[0]
if ($null -eq $testDrive) { throw 'No ready local fixed drive is available for build-storage tests' }
$testRoot = Join-Path $testDrive.RootDirectory.FullName "alera-build-storage-tests\$([guid]::NewGuid().ToString('N'))"
$repo = Join-Path $testRoot 'source'
$storage = Join-Path $testRoot 'outputs'
$scratch = Join-Path $testRoot 'c'

New-Item -ItemType Directory -Path (Join-Path $repo 'build') -Force | Out-Null
Set-Content -LiteralPath (Join-Path $repo 'pubspec.yaml') -Value 'name: alera_storage_test'
Set-Content -LiteralPath (Join-Path $repo 'build\retained.txt') -Value 'preserve existing output'
& $prepare -RepoRoot $repo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0
$cargoTarget = Join-Path $scratch 't'
$cargoConfigText = (Get-Content -LiteralPath (Join-Path $repo '.cargo\config.toml') -Raw).Replace("`r`n", "`n")
if (-not $cargoConfigText.Contains("target-dir = '$($cargoTarget.Replace('\', '/'))'")) {
    throw 'Cargo config did not select the shared target directory'
}
if (-not $cargoConfigText.Contains('[profile.dev]') -or
    -not $cargoConfigText.Contains("debug = 'line-tables-only'") -or
    -not $cargoConfigText.Contains('incremental = true')) {
    throw 'Cargo config did not enable the measured dev build settings'
}
$rustTarget = Get-Item -LiteralPath (Join-Path $repo 'rust\target') -Force
if ($rustTarget.LinkType -ne 'Junction' -or [IO.Path]::GetFullPath([string]$rustTarget.Target).TrimEnd('\') -ne $cargoTarget) {
    throw 'Rust target was not redirected to the shared target directory'
}
Write-Host 'PASS: Cargo dev storage uses the shared target with incremental and line-tables-only settings'
$build = Get-Item -LiteralPath (Join-Path $repo 'build') -Force
if ($build.LinkType -ne 'Junction') { throw 'Build output was not redirected' }
if ((Get-Content -LiteralPath (Join-Path ([string]$build.Target) 'retained.txt')).Trim() -ne 'preserve existing output') {
    throw 'Migration lost existing output'
}
Set-Content -LiteralPath (Join-Path $repo 'build\new-output.txt') -Value 'written through checkout'
if (-not (Test-Path -LiteralPath (Join-Path ([string]$build.Target) 'new-output.txt'))) {
    throw 'Checkout writes did not reach external storage'
}
& $prepare -RepoRoot $repo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0
& $prepare -RepoRoot $repo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 -CheckOnly
Write-Host 'PASS: migration preserves output, writes land on external root storage, and preparation is idempotent'

$metadata = Get-Content -LiteralPath (Join-Path $repo '.cargo\alera-build-storage.json') -Raw | ConvertFrom-Json
if ($metadata.storageRoot -ne $storage -or $metadata.cargoScratchDirectory -ne $scratch) {
    throw 'Prepared storage metadata did not preserve the selected roots'
}
if ($metadata.environment.ALERA_BUILD_STORAGE_ROOT -ne $storage -or
    $metadata.environment.ALERA_CARGOKIT_TEMP_DIR -ne $scratch -or
    $metadata.environment.CARGO_TARGET_DIR -ne $cargoTarget -or
    $metadata.environment.CARGO_PROFILE_DEV_DEBUG -ne 'line-tables-only' -or
    $metadata.environment.CARGO_PROFILE_DEV_INCREMENTAL -ne 'true') {
    throw 'Prepared storage metadata did not expose the selected environment'
}
if ($metadata.environment.PSObject.Properties['CARGO_INCREMENTAL']) {
    throw 'Prepared storage metadata must not force the global CARGO_INCREMENTAL override'
}
Write-Host 'PASS: selected build roots are persisted for Dart/debug tooling'

Set-Content -LiteralPath $build.FullName -Stream com.dropbox.ignored -Value 0
$failed = $false
try { & $prepare -RepoRoot $repo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 -CheckOnly }
catch {
    if ($_.Exception.Message -notlike 'Dropbox ignore attribute is missing:*') { throw }
    $failed = $true
}
if (-not $failed) { throw 'Accepted a generated directory without Dropbox ignore' }
& $prepare -RepoRoot $repo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0
if ([string](Get-Content -LiteralPath $build.FullName -Stream com.dropbox.ignored) -ne '1') {
    throw 'Did not repair the Dropbox ignore attribute on an existing junction'
}
& $prepare -RepoRoot $repo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 -CheckOnly
Write-Host 'PASS: missing Dropbox ignore is detected and repaired on existing junctions'

$failed = $false
$dropboxStorage = Join-Path $testDrive.RootDirectory.FullName 'Dropbox\alera-storage-test'
try { & $prepare -RepoRoot $repo -StorageRoot $dropboxStorage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 }
catch { $failed = $true }
if (-not $failed) { throw 'Accepted build storage inside a Dropbox path' }
Write-Host 'PASS: Dropbox paths are rejected regardless of drive letter'

$oldStorageRoot = $env:ALERA_BUILD_STORAGE_ROOT
$oldScratchRoot = $env:ALERA_CARGOKIT_TEMP_DIR
try {
    $env:ALERA_BUILD_STORAGE_ROOT = $storage
    $env:ALERA_CARGOKIT_TEMP_DIR = $scratch
    & $prepare -RepoRoot $repo -MinimumFreeSpaceGB 0 -CheckOnly
}
finally {
    if ($null -eq $oldStorageRoot) { Remove-Item Env:ALERA_BUILD_STORAGE_ROOT -ErrorAction SilentlyContinue }
    else { $env:ALERA_BUILD_STORAGE_ROOT = $oldStorageRoot }
    if ($null -eq $oldScratchRoot) { Remove-Item Env:ALERA_CARGOKIT_TEMP_DIR -ErrorAction SilentlyContinue }
    else { $env:ALERA_CARGOKIT_TEMP_DIR = $oldScratchRoot }
}
Write-Host 'PASS: environment overrides select any fixed-drive root without a D: dependency'

$lockedRepo = Join-Path $testRoot 'locked-source'
New-Item -ItemType Directory -Path (Join-Path $lockedRepo 'build') -Force | Out-Null
Set-Content -LiteralPath (Join-Path $lockedRepo 'pubspec.yaml') -Value 'name: alera_storage_test'
$stream = [IO.File]::Open((Join-Path $lockedRepo 'build\build.lock'), [IO.FileMode]::Create, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
try {
    $failed = $false
    try { & $prepare -RepoRoot $lockedRepo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 }
    catch { $failed = $true }
    if (-not $failed) { throw 'Migrated a locked build directory' }
    if ((Get-Item -LiteralPath (Join-Path $lockedRepo 'build')).LinkType) { throw 'Changed a locked directory' }
}
finally { $stream.Dispose() }
Write-Host 'PASS: an active build lock prevents migration'

$configRepo = Join-Path $testRoot 'configured-source'
New-Item -ItemType Directory -Path (Join-Path $configRepo '.cargo') -Force | Out-Null
Set-Content -LiteralPath (Join-Path $configRepo 'pubspec.yaml') -Value 'name: alera_storage_test'
$config = Join-Path $configRepo '.cargo\config.toml'
Set-Content -LiteralPath $config -Value '[net]'
$failed = $false
try { & $prepare -RepoRoot $configRepo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 }
catch { $failed = $true }
if (-not $failed -or (Get-Content -LiteralPath $config).Trim() -ne '[net]') { throw 'Overwrote existing Cargo configuration' }
if (Test-Path -LiteralPath (Join-Path $configRepo 'build')) { throw 'Mutated directories before detecting a Cargo configuration conflict' }
Write-Host 'PASS: existing Cargo configuration is preserved before any migration'

$legacyRepo = Join-Path $testRoot 'legacy-source'
New-Item -ItemType Directory -Path (Join-Path $legacyRepo '.cargo') -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $legacyRepo 'rust') -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $legacyRepo 'cloud') -Force | Out-Null
Set-Content -LiteralPath (Join-Path $legacyRepo 'pubspec.yaml') -Value 'name: alera_storage_test'
$legacySharedTarget = Join-Path $scratch 't'
New-Item -ItemType Directory -Path $legacySharedTarget -Force | Out-Null
New-Item -ItemType Junction -Path (Join-Path $legacyRepo 'rust\target') -Target $legacySharedTarget | Out-Null
New-Item -ItemType Junction -Path (Join-Path $legacyRepo 'cloud\target') -Target $legacySharedTarget | Out-Null
$legacyConfigText = "# Local Alera Windows build storage; generated by prepare_windows_build_storage.ps1.`n[build]`ntarget-dir = '$($legacySharedTarget.Replace('\', '/'))'`nincremental = false`n"
[IO.File]::WriteAllText((Join-Path $legacyRepo '.cargo\config.toml'), $legacyConfigText, [Text.UTF8Encoding]::new($false))
& $prepare -RepoRoot $legacyRepo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0
$legacyCargoTarget = Join-Path $scratch 't'
foreach ($linkPath in @((Join-Path $legacyRepo 'rust\target'), (Join-Path $legacyRepo 'cloud\target'))) {
    $link = Get-Item -LiteralPath $linkPath -Force
    if ($link.LinkType -ne 'Junction' -or [IO.Path]::GetFullPath([string]$link.Target).TrimEnd('\') -ne $legacyCargoTarget) {
        throw "Legacy Cargo target link did not stay on the shared target: $linkPath"
    }
}
if (-not (Test-Path -LiteralPath $legacySharedTarget -PathType Container)) {
    throw 'Preparation removed the legacy shared Cargo target'
}
$legacyConfigText = (Get-Content -LiteralPath (Join-Path $legacyRepo '.cargo\config.toml') -Raw).Replace("`r`n", "`n")
if (-not $legacyConfigText.Contains("target-dir = '$($legacyCargoTarget.Replace('\', '/'))'") -or
    -not $legacyConfigText.Contains('incremental = true')) {
    throw 'Legacy generated Cargo config was not migrated'
}
& $prepare -RepoRoot $legacyRepo -StorageRoot $storage -CargoScratchDirectory $scratch -MinimumFreeSpaceGB 0 -CheckOnly
Write-Host 'PASS: legacy generated Cargo config migrates while shared-target links stay in place'

$cleanupScript = Join-Path $PSScriptRoot 'clear_windows_cargo_incremental_caches.ps1'
$incremental = Join-Path $legacyCargoTarget 'debug\incremental'
$session = Join-Path $incremental 'alera-test\s-one'
New-Item -ItemType Directory -Path $session -Force | Out-Null
Set-Content -LiteralPath (Join-Path $session 'cache.bin') -Value 'incremental cache'
$keptArtifact = Join-Path $legacyCargoTarget 'debug\deps\keep.txt'
New-Item -ItemType Directory -Path (Split-Path -Parent $keptArtifact) -Force | Out-Null
Set-Content -LiteralPath $keptArtifact -Value 'keep non-incremental artifacts'
$listOutput = & $cleanupScript -RepoRoot $legacyRepo -CargoScratchDirectory $scratch 2>&1 | Out-String -Width 4096
if (-not $listOutput.Contains($incremental) -or -not $listOutput.Contains('List only')) {
    throw 'Incremental cache cleanup did not list the cache before deletion'
}
if (-not (Test-Path -LiteralPath $incremental -PathType Container)) {
    throw 'List-only cleanup removed the incremental cache'
}
& $cleanupScript -RepoRoot $legacyRepo -CargoScratchDirectory $scratch -Delete
if (Test-Path -LiteralPath $incremental) { throw 'Incremental cache was not deleted' }
if (-not (Test-Path -LiteralPath $keptArtifact -PathType Leaf)) { throw 'Cleanup removed non-incremental Cargo artifacts' }
Write-Host 'PASS: incremental cache cleanup lists first and deletes only incremental output'
