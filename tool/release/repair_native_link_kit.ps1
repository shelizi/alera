[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^[a-f0-9]{40}$')][string]$SourceCommit,
    [Parameter(Mandatory=$true)][string]$OriginalZip,
    [Parameter(Mandatory=$true)][ValidatePattern('^[a-f0-9]{64}$')][string]$OriginalSha256
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$short=$SourceCommit.Substring(0,12)
$version="gpui-$short"
$name="AleraNative-Final-Link-Kit-$short.zip"
$old=(Resolve-Path -LiteralPath $OriginalZip).Path
if(-not $old.StartsWith($repo+'\',[StringComparison]::OrdinalIgnoreCase) -or [IO.Path]::GetFileName($old) -ne $name){throw 'Original ZIP must be the named Native archive in this repository.'}
$root=Join-Path $repo ".worktrees\gpui-final-link-releases\$short"
$receipt=Join-Path $root 'validated.json'
$lock=[IO.File]::Open((Join-Path $repo 'build\gpui-final-link.lock'),[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
try{
    $previousReceipt=$null
    if(Test-Path -LiteralPath $receipt){
        $previousReceipt=Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
        if($previousReceipt.schemaVersion -ne 1 -or $previousReceipt.sourceCommit -ne $SourceCommit -or
           $previousReceipt.version -ne $version -or $previousReceipt.attempt -notmatch '^attempt-[a-f0-9]{32}$' -or
           $previousReceipt.sha256 -ne $OriginalSha256 -or $previousReceipt.size -ne (Get-Item -LiteralPath $old).Length){
            throw 'Existing receipt does not match the exact archive being repaired.'
        }
        $previousZip=Join-Path (Join-Path $root $previousReceipt.attempt) $name
        if(-not [string]::Equals($previousZip,$old,[StringComparison]::OrdinalIgnoreCase)){throw 'Repair must start from the archive recorded in the current verified receipt.'}
    }
    if((Get-FileHash -LiteralPath $old -Algorithm SHA256).Hash -ne $OriginalSha256){throw 'Original validated archive digest mismatch'}
    Write-Host 'ORIGINAL_ARCHIVE_HASH_OK'
    $attempt='attempt-'+[guid]::NewGuid().ToString('N')
    $run=Join-Path $root $attempt
    $kit=Join-Path $run 'kit'
    $verify=Join-Path $run 'relink-verification'
    $zip=Join-Path $run $name
    New-Item -ItemType Directory -Path $run -Force | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($old,$kit)
    $manifest=Get-Content -LiteralPath (Join-Path $kit 'kit-manifest.json') -Raw | ConvertFrom-Json
    if($manifest.sourceCommit -ne $SourceCommit -or $manifest.version -ne $version -or $manifest.product -ne 'Alera Native'){throw 'Source identity mismatch'}
    & (Join-Path $kit 'finalize_native_windows.ps1') -VerifyOnly
    $before=Get-Content -LiteralPath (Join-Path $kit 'sha256sums.json') -Raw | ConvertFrom-Json
    & (Join-Path $PSScriptRoot 'complete_native_link_kit.ps1') -KitDirectory $kit
    $after=Get-Content -LiteralPath (Join-Path $kit 'sha256sums.json') -Raw | ConvertFrom-Json
    $unchanged=0
    foreach($e in $before.files){
        if($e.path -in @('README.txt','finalize_native_windows.ps1','finalize.bat','finalize_with_portable_sdk.cmd')){continue}
        $match=@($after.files | Where-Object {$_.path -eq $e.path})
        if($match.Count -ne 1 -or $match[0].sha256 -ne $e.sha256 -or $match[0].size -ne $e.size){throw "Existing input changed: $($e.path)"}
        $unchanged++
    }
    Write-Host "ORIGINAL_INPUTS_UNCHANGED count=$unchanged"
    [IO.Compression.ZipFile]::CreateFromDirectory($kit,$zip,[IO.Compression.CompressionLevel]::Optimal,$false)
    $a=[IO.Compression.ZipFile]::OpenRead($zip)
    try{
        foreach($required in @('finalize.bat','finalize_with_portable_sdk.cmd','finalize_native_windows.ps1','alera.exe','sha256sums.json','kit-manifest.json','link.rsp')){
            if($null -eq $a.GetEntry($required)){throw "ZIP missing $required"}
        }
        if(@($a.Entries | Where-Object {$_.Name -ieq 'AleraNative.exe' -or $_.Name -ieq 'alera-gpui-desktop.exe'}).Count){throw 'ZIP contains final UI executable'}
    }finally{$a.Dispose()}
    [IO.Compression.ZipFile]::ExtractToDirectory($zip,$verify)
    Write-Host 'REPAIRED_ZIP_EXTRACTED'
    $oldLib=$env:LIB
    $oldLinker=$env:ALERA_NATIVE_LINKER
    $oldPause=$env:ALERA_FINALIZER_NO_PAUSE
    $oldSdkRoot=$env:ALERA_WINDOWS_SDK_ROOT
    $oldSdkVersion=$env:ALERA_WINDOWS_SDK_VERSION
    $oldWindowsSdkDir=$env:WindowsSdkDir
    try{
        $env:ALERA_FINALIZER_NO_PAUSE='1'
        $env:LIB=$null
        $env:ALERA_NATIVE_LINKER=$null
        $env:ALERA_WINDOWS_SDK_ROOT=$null
        $env:ALERA_WINDOWS_SDK_VERSION=$null
        $env:WindowsSdkDir=$null
        Push-Location $verify
        try{
            & cmd.exe /d /c finalize_with_portable_sdk.cmd verify
            if($LASTEXITCODE -ne 0){throw 'Portable CMD verification failed'}
            & cmd.exe /d /c finalize.bat
            if($LASTEXITCODE -ne 0){throw 'Automatic BAT final link failed'}
        }finally{Pop-Location}
    }finally{
        $env:LIB=$oldLib
        $env:ALERA_NATIVE_LINKER=$oldLinker
        $env:ALERA_FINALIZER_NO_PAUSE=$oldPause
        $env:ALERA_WINDOWS_SDK_ROOT=$oldSdkRoot
        $env:ALERA_WINDOWS_SDK_VERSION=$oldSdkVersion
        $env:WindowsSdkDir=$oldWindowsSdkDir
    }
    $exe=Get-Item -LiteralPath (Join-Path $verify 'AleraNative.exe') -ErrorAction Stop
    $sha=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $size=(Get-Item -LiteralPath $zip).Length
    $utf8=[Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText("$zip.sha256","$sha  $name"+[Environment]::NewLine,[Text.Encoding]::ASCII)
    $r=[pscustomobject]@{schemaVersion=1;sourceCommit=$SourceCommit;version=$version;attempt=$attempt;size=$size;sha256=$sha;relinkedSize=$exe.Length;relinkedSha256=(Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash;replacesArchiveSha256=$OriginalSha256}
    $tmp="$receipt.$PID.tmp"
    [IO.File]::WriteAllText($tmp,($r|ConvertTo-Json),$utf8)
    if($previousReceipt){
        $backup=Join-Path $run 'previous-validated.json'
        [IO.File]::Replace($tmp,$receipt,$backup)
    }else{
        [IO.File]::Move($tmp,$receipt)
    }
    Write-Host "REPAIRED_GPUI_KIT_VERIFIED source=$SourceCommit size=$size sha256=$sha originalInputCount=$unchanged"
    Write-Host "RELINKED_EXE_SIZE=$($exe.Length)"
    Write-Host "REPAIRED_ARCHIVE=$zip"
    Write-Host "RECEIPT=$receipt"
}finally{$lock.Dispose()}
