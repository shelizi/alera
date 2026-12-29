[CmdletBinding()]
param(
    [string]$RepoRoot = (Join-Path $PSScriptRoot '..\..'),
    [string]$CargoScratchDirectory,
    [switch]$Delete
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform(
    [System.Runtime.InteropServices.OSPlatform]::Windows
)) {
    throw 'This script only supports Windows.'
}

function Get-ObjectProperty($Object, [string]$Name) {
    if ($null -eq $Object) { return $null }
    $property = $Object.PSObject.Properties[$Name]
    if ($null -eq $property) { return $null }
    return $property.Value
}

function Get-DirectorySize([string]$Path) {
    $bytes = [int64]0
    foreach ($file in Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue) {
        $bytes += [int64]$file.Length
    }
    return $bytes
}

function Get-IncrementalCacheDirectories([string]$Target) {
    $directories = @()
    foreach ($profile in @('debug', 'release')) {
        $candidate = Join-Path $Target "$profile\incremental"
        if (Test-Path -LiteralPath $candidate -PathType Container) {
            $directories += [IO.Path]::GetFullPath($candidate)
        }
    }
    foreach ($child in @(Get-ChildItem -LiteralPath $Target -Directory -Force -ErrorAction SilentlyContinue)) {
        foreach ($profile in @('debug', 'release')) {
            $candidate = Join-Path $child.FullName "$profile\incremental"
            if (Test-Path -LiteralPath $candidate -PathType Container) {
                $directories += [IO.Path]::GetFullPath($candidate)
            }
        }
    }
    return @($directories | Sort-Object -Unique)
}

if ([string]::IsNullOrWhiteSpace($CargoScratchDirectory)) {
    if (Test-Path -LiteralPath $RepoRoot -PathType Container) {
        $metadataPath = Join-Path $RepoRoot '.cargo\alera-build-storage.json'
        if (Test-Path -LiteralPath $metadataPath -PathType Leaf) {
            $metadata = Get-Content -LiteralPath $metadataPath -Raw | ConvertFrom-Json
            $CargoScratchDirectory = [string](Get-ObjectProperty $metadata 'cargoScratchDirectory')
        }
    }
    if ([string]::IsNullOrWhiteSpace($CargoScratchDirectory) -and $env:ALERA_CARGOKIT_TEMP_DIR) {
        $CargoScratchDirectory = $env:ALERA_CARGOKIT_TEMP_DIR
    }
}
if ([string]::IsNullOrWhiteSpace($CargoScratchDirectory)) {
    throw 'Cargo scratch directory is unknown. Run prepare_windows_build_storage.ps1 first or pass -CargoScratchDirectory.'
}
$CargoScratchDirectory = [IO.Path]::GetFullPath($CargoScratchDirectory).TrimEnd('\')
if ($CargoScratchDirectory -match '(?i)(^|[\\/])Dropbox([\\/]|$)') {
    throw "Refusing to clean caches below Dropbox: $CargoScratchDirectory"
}
$drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($CargoScratchDirectory))
if (-not $drive.IsReady -or $drive.DriveType -ne [IO.DriveType]::Fixed) {
    throw "Cargo scratch must use a ready local fixed drive: $CargoScratchDirectory"
}

$target = Join-Path $CargoScratchDirectory 't'
if (-not (Test-Path -LiteralPath $target -PathType Container)) {
    Write-Output "No Cargo target directory exists: $target"
    return
}

$rows = @(
    foreach ($cache in @(Get-IncrementalCacheDirectories $target)) {
        [pscustomobject]@{
            Cache = $cache
            SizeBytes = Get-DirectorySize $cache
        }
    }
)
if ($rows.Count -eq 0) {
    Write-Output "No Cargo incremental caches found under $target."
    return
}

Write-Output 'Cargo incremental caches:'
foreach ($row in $rows) {
    $sizeGB = [Math]::Round($row.SizeBytes / 1GB, 2)
    Write-Output ("{0,8:N2} GB  {1}" -f $sizeGB, $row.Cache)
}
$totalGB = [Math]::Round((($rows | Measure-Object SizeBytes -Sum).Sum / 1GB), 2)
Write-Output "Total listed size: $totalGB GB"

if (-not $Delete) {
    Write-Output 'List only. Inspect the paths above, then rerun with -Delete to remove them.'
    return
}

foreach ($row in $rows) {
    Remove-Item -LiteralPath $row.Cache -Recurse -Force
    Write-Output "Deleted: $($row.Cache)"
}
Write-Output "Deleted $($rows.Count) incremental cache director$(if ($rows.Count -eq 1) { 'y' } else { 'ies' })."
