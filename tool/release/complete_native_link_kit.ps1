[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$KitDirectory)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'ghostty_vt_windows_sdk.ps1')
$kit=(Resolve-Path -LiteralPath $KitDirectory).Path
$utf8=[Text.UTF8Encoding]::new($false)
foreach($required in @('kit-manifest.json','link.rsp','alera.exe')){
    if(-not (Test-Path -LiteralPath (Join-Path $kit $required) -PathType Leaf)){throw "Missing Native kit input: $required"}
}
if(@(Get-ChildItem -LiteralPath $kit -Recurse -File | Where-Object {$_.Name -ieq 'AleraNative.exe' -or $_.Name -ieq 'alera-gpui-desktop.exe'}).Count){throw 'Refuse to package a completed Native UI executable'}
$m=Get-Content -LiteralPath (Join-Path $kit 'kit-manifest.json') -Raw | ConvertFrom-Json
if($m.product -ne 'Alera Native' -or $m.architecture -ne 'x64' -or $m.requiresFinalLink -ne $true){throw 'Not a Native final-link kit'}
if($null -ne $m.PSObject.Properties['terminalCheckpointWorker']){
    if($m.terminalCheckpointWorker -ne 'alera-terminal-checkpoint.exe' -or -not (Test-Path -LiteralPath (Join-Path $kit 'alera-terminal-checkpoint.exe') -PathType Leaf)){throw 'Missing declared terminal checkpoint worker'}
}
$ghostty=Get-Content -LiteralPath (Join-Path $kit 'link.rsp') -Raw
$needsGhostty=$ghostty -match '(?im)^(?:[^\r\n]*[\\/])?"?ghostty-vt\.lib"\s*$'
$hasMetadata=$null -ne $m.PSObject.Properties['ghosttyVt']
if($needsGhostty -ne $hasMetadata){throw 'Native Ghostty kit metadata/linker mismatch'}
if($hasMetadata){
    $isDefault=$m.version -eq ('gpui-'+$m.sourceCommit.Substring(0,12)+'-ghostty-1.0.2-default')
    $expected=if($isDefault){'default-preview'}else{'opt-in'}
    if($m.ghosttyVt.selection -cne $expected){throw 'Ghostty VT kit selection/version mismatch'}
    if($m.ghosttyVt.version -ne $script:GhosttyVtVersion -or $m.ghosttyVt.archiveSha256 -ne $script:GhosttyVtArchiveSha){throw 'Ghostty VT kit SDK identity mismatch'}
    foreach($member in $script:GhosttyVtMembers | Where-Object {$_.name -ne 'ghostty-vt.lib'}){
        Assert-GhosttyVtMember (Join-Path $kit $member.name) $member
    }
    $imports=@(Get-ChildItem -LiteralPath (Join-Path $kit 'inputs') -Recurse -File -Filter 'ghostty-vt.lib')
    if(-not $imports.Count){throw 'Ghostty VT kit import library missing'}
    foreach($import in $imports){Assert-GhosttyVtMember $import.FullName ($script:GhosttyVtMembers | Where-Object {$_.name -eq 'ghostty-vt.lib'})}
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'finalize_native_windows.ps1') -Destination (Join-Path $kit 'finalize_native_windows.ps1') -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'finalize_native.bat') -Destination (Join-Path $kit 'finalize.bat') -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'finalize_native_with_portable_sdk.cmd') -Destination (Join-Path $kit 'finalize_with_portable_sdk.cmd') -Force
$readme=@'
Alera Native (GPUI) Windows x64 Final-Link Kit

1. Extract the complete ZIP into a writable directory.
2. Double-click finalize.bat. It finds the Microsoft x64 linker and
   Windows SDK libraries from the current Developer Prompt / EWDK or
   installed Visual Studio C++ Build Tools and SDK.
3. On successful completion, launch AleraNative.exe next to alera.exe.

Portable SDK: run finalize_with_portable_sdk.cmd. It uses the SDK in
D:\Windows Kits\10 if present. Set ALERA_WINDOWS_SDK_ROOT to use a
different SDK root, ALERA_WINDOWS_SDK_VERSION to pin a version, and
ALERA_NATIVE_LINKER to pin a Microsoft x64 linker. A compatible MSVC
toolchain is still required. The build-machine linker version is in
kit-manifest.json; older toolsets are not guaranteed to link this kit.

To verify the extracted files without linking, run finalize.bat verify.
For unattended use, set ALERA_FINALIZER_NO_PAUSE=1 before calling
either launcher. The PowerShell finalizer also accepts -VerifyOnly,
-Linker, -WindowsSdkRoot and -WindowsSdkVersion.

No Rust compiler, Cargo, Flutter, Dart, source checkout or network
download is required for the final link. The Microsoft toolchain itself
is not bundled. alera.exe is the required matching CLI / Runtime Host,
not the GPUI UI executable. The kit intentionally excludes AleraNative.exe.

Native is an independent experimental manual preview. It does not replace
Classic or install an updater. Both share the Runtime Host; avoid concurrent
raw input into the same PTY.
'@
if($hasMetadata){
    $readme += @'

Ghostty VT 1.0.2 runtime, debug symbols and redistribution license are
included and covered by the kit SHA-256 manifest. Keep ghostty-vt.dll
beside the relinked AleraNative.exe, including in fallback mode.
'@
    if($m.ghosttyVt.selection -eq 'default-preview'){
        $readme += @'

Ghostty is the default engine in this local candidate build. To revert:
  $env:ALERA_GPUI_GHOSTTY_VISIBLE='0'
  Remove-Item Env:ALERA_GPUI_GHOSTTY_MIRROR -ErrorAction SilentlyContinue
  .\AleraNative.exe
'@
    }else{
        $readme += @'

To use the opt-in engine:
  $env:ALERA_GPUI_GHOSTTY_VISIBLE='1'; .\AleraNative.exe
'@
    }
}
[IO.File]::WriteAllText((Join-Path $kit 'README.txt'),$readme,$utf8)
$entries=@(Get-ChildItem -LiteralPath $kit -Recurse -File | Where-Object {$_.FullName -ne (Join-Path $kit 'sha256sums.json')} | Sort-Object FullName | ForEach-Object {
    [pscustomobject]@{path=$_.FullName.Substring($kit.Length+1).Replace('\','/');size=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash}
})
[IO.File]::WriteAllText((Join-Path $kit 'sha256sums.json'),(@{schemaVersion=1;files=$entries}|ConvertTo-Json -Depth 6),$utf8)
Write-Host "NATIVE_KIT_LAUNCHERS_READY files=$($entries.Count)"
