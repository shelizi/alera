[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$KitDirectory)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$kit=(Resolve-Path -LiteralPath $KitDirectory).Path
$utf8=[Text.UTF8Encoding]::new($false)
foreach($required in @('kit-manifest.json','link.rsp','alera.exe')){
    if(-not (Test-Path -LiteralPath (Join-Path $kit $required) -PathType Leaf)){throw "Missing Native kit input: $required"}
}
if(@(Get-ChildItem -LiteralPath $kit -Recurse -File | Where-Object {$_.Name -ieq 'AleraNative.exe' -or $_.Name -ieq 'alera-gpui-desktop.exe'}).Count){throw 'Refuse to package a completed Native UI executable'}
$m=Get-Content -LiteralPath (Join-Path $kit 'kit-manifest.json') -Raw | ConvertFrom-Json
if($m.product -ne 'Alera Native' -or $m.architecture -ne 'x64' -or $m.requiresFinalLink -ne $true){throw 'Not a Native final-link kit'}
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
[IO.File]::WriteAllText((Join-Path $kit 'README.txt'),$readme,$utf8)
$entries=@(Get-ChildItem -LiteralPath $kit -Recurse -File | Where-Object {$_.FullName -ne (Join-Path $kit 'sha256sums.json')} | Sort-Object FullName | ForEach-Object {
    [pscustomobject]@{path=$_.FullName.Substring($kit.Length+1).Replace('\','/');size=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash}
})
[IO.File]::WriteAllText((Join-Path $kit 'sha256sums.json'),(@{schemaVersion=1;files=$entries}|ConvertTo-Json -Depth 6),$utf8)
Write-Host "NATIVE_KIT_LAUNCHERS_READY files=$($entries.Count)"
