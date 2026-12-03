[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Fixture)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$base=Join-Path $repo '.worktrees'
$fixturePath=[IO.Path]::GetFullPath((Join-Path $repo $Fixture))
if(-not $fixturePath.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $fixturePath)){throw 'Use a new ignored .worktrees fixture directory.'}
New-Item -ItemType Directory -Path $fixturePath | Out-Null
$checks=0
function Check($ok,[string]$msg){if(-not $ok){throw "FAIL: $msg"};$script:checks++;Write-Host "PASS: $msg"}
function Reject([scriptblock]$action,[string]$msg){$failed=$false;try{& $action | Out-Null}catch{$failed=$true};Check $failed $msg}
$tokens=$null;$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'release_gpui_final_link.ps1'),[ref]$tokens,[ref]$errors)
Check ($errors.Count -eq 0) 'GPUI publisher parses'
foreach($nameOfFunction in @('Assert-Archive','Get-VerifiedReceipt','Publish-NativeArchive')){
    $fn=$ast.Find({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $nameOfFunction},$true)
    if($null -eq $fn){throw "Missing function $nameOfFunction"}
    . ([scriptblock]::Create($fn.Extent.Text))
}
$PublishConfig=[pscustomobject]@{remoteHost='release-host.example.invalid';remoteDirectory='/srv/releases'}
$SourceCommit='a'*40
$version='gpui-'+$SourceCommit.Substring(0,12)
$name='AleraNative-Final-Link-Kit-'+$SourceCommit.Substring(0,12)+'.zip'
$releaseRoot=$fixturePath
$receiptPath=Join-Path $releaseRoot 'validated.json'
$attempt='attempt-'+('b'*32)
$attemptPath=Join-Path $releaseRoot $attempt
$kit=Join-Path $attemptPath 'kit'
New-Item -ItemType Directory -Path $kit -Force | Out-Null
$manifest=[pscustomobject]@{product='Alera Native';sourceCommit=$SourceCommit;version=$version;architecture='x64';requiresFinalLink=$true}
$utf8=[Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $kit 'kit-manifest.json'),($manifest|ConvertTo-Json),$utf8)
foreach($f in @('sha256sums.json','link.rsp','finalize_native_windows.ps1','finalize.bat','finalize_with_portable_sdk.cmd','alera.exe')){
    [IO.File]::WriteAllText((Join-Path $kit $f),'fixture',$utf8)
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=Join-Path $attemptPath $name
[IO.Compression.ZipFile]::CreateFromDirectory($kit,$zip)
Check ($null -eq (Get-VerifiedReceipt)) 'no receipt does not claim verified archive'
Assert-Archive $zip
Check $true 'Native archive identity and expected entries accepted'
$record=[pscustomobject]@{schemaVersion=1;sourceCommit=$SourceCommit;version=$version;attempt=$attempt;size=(Get-Item $zip).Length;sha256=(Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant();relinkedSize=100;relinkedSha256=('c'*64)}
function Write-Receipt { [IO.File]::WriteAllText($receiptPath,($record|ConvertTo-Json),$utf8) }
Write-Receipt
$verified=Get-VerifiedReceipt
Check ($verified.sha256 -eq $record.sha256 -and $verified.zip -eq $zip) 'validated archive is recovered by exact path and hash'
$oldHash=$record.sha256
$record.sha256='d'*64
Write-Receipt
Reject {Get-VerifiedReceipt} 'wrong hash is rejected'
$record.sha256=$oldHash
$record.attempt='..\outside'
Write-Receipt
Reject {Get-VerifiedReceipt} 'receipt cannot escape release directory'
$record.attempt=$attempt
$record.sourceCommit='e'*40
Write-Receipt
Reject {Get-VerifiedReceipt} 'receipt cannot substitute a different source commit'
$record.sourceCommit=$SourceCommit
Write-Receipt
$wrongZip=Join-Path $attemptPath 'wrong.zip'
$manifest.product='Alera'
[IO.File]::WriteAllText((Join-Path $kit 'kit-manifest.json'),($manifest|ConvertTo-Json),$utf8)
[IO.Compression.ZipFile]::CreateFromDirectory($kit,$wrongZip)
Reject {Assert-Archive $wrongZip} 'Classic archive identity rejected'
$manifest.product='Alera Native'
[IO.File]::WriteAllText((Join-Path $kit 'kit-manifest.json'),($manifest|ConvertTo-Json),$utf8)
[IO.File]::WriteAllText((Join-Path $kit 'AleraNative.exe'),'fixture',$utf8)
$fullZip=Join-Path $attemptPath 'full.zip'
[IO.Compression.ZipFile]::CreateFromDirectory($kit,$fullZip)
Reject {Assert-Archive $fullZip} 'full executable is not a half-compiled kit'
$missingZip=Join-Path $attemptPath 'missing-launcher.zip'
[IO.File]::Delete((Join-Path $kit 'AleraNative.exe'))
[IO.File]::Delete((Join-Path $kit 'finalize.bat'))
[IO.Compression.ZipFile]::CreateFromDirectory($kit,$missingZip)
Reject {Assert-Archive $missingZip} 'kit without BAT launcher rejected'
$missingCmdZip=Join-Path $attemptPath 'missing-portable-launcher.zip'
[IO.File]::WriteAllText((Join-Path $kit 'finalize.bat'),'fixture',$utf8)
[IO.File]::Delete((Join-Path $kit 'finalize_with_portable_sdk.cmd'))
[IO.Compression.ZipFile]::CreateFromDirectory($kit,$missingCmdZip)
Reject {Assert-Archive $missingCmdZip} 'kit without portable CMD launcher rejected'
& (Join-Path $PSScriptRoot 'complete_native_link_kit.ps1') -KitDirectory $kit
$hashes=Get-Content -LiteralPath (Join-Path $kit 'sha256sums.json') -Raw | ConvertFrom-Json
foreach($launcher in @('finalize.bat','finalize_with_portable_sdk.cmd')){
    $entry=@($hashes.files | Where-Object {$_.path -eq $launcher})
    Check ($entry.Count -eq 1 -and $entry[0].sha256 -eq (Get-FileHash -LiteralPath (Join-Path $kit $launcher) -Algorithm SHA256).Hash) "manifest covers exact $launcher bytes"
}
Check (@($hashes.files | Where-Object {$_.path -eq 'sha256sums.json'}).Count -eq 0) 'regenerated hash manifest does not hash itself'
$script:remoteAnswers=@()
$script:remoteCalls=@()
$script:uploads=0
function Remote([string]$Command){
    $script:remoteCalls+=@($Command)
    if($script:remoteAnswers.Count -eq 0){throw "Unexpected remote call: $Command"}
    $answer=$script:remoteAnswers[0]
    $script:remoteAnswers=@($script:remoteAnswers | Select-Object -Skip 1)
    return $answer
}
function Run-Native([string]$Program,[string[]]$Arguments){
    if($Program -ne 'scp.exe'){throw "Unexpected upload program: $Program"}
    $script:uploads++
}
function Reset-Publication([string[]]$Answers){
    $script:remoteAnswers=@($Answers)
    $script:remoteCalls=@()
    $script:uploads=0
}
$hash=('f'*64)
$match="$hash  file"
$good="$match ZIP_OK"
$bad=(('0'*64)+'  file')
Reset-Publication @('ABSENT','PRESENT',$match,$good,'',$good)
Publish-NativeArchive $zip $name $hash
Check ($script:uploads -eq 0 -and $script:remoteAnswers.Count -eq 0 -and @($script:remoteCalls | Where-Object {$_ -match 'mv -nT'}).Count -eq 1 -and @($script:remoteCalls | Where-Object {$_ -match '\bln\s'}).Count -eq 0) 'matching stage reused and promoted with no-clobber rename'
Reset-Publication @('ABSENT','PRESENT',$bad,$good,'',$good)
Publish-NativeArchive $zip $name $hash
Check ($script:uploads -eq 1 -and $script:remoteAnswers.Count -eq 0) 'partial stage replaced only by validated local upload'
Reset-Publication @('PRESENT',$match,$good)
Publish-NativeArchive $zip $name $hash
Check ($script:uploads -eq 0 -and @($script:remoteCalls | Where-Object {$_ -match 'mv -nT'}).Count -eq 0) 'matching final archive is idempotent'
Reset-Publication @('PRESENT',$bad)
Reject {Publish-NativeArchive $zip $name $hash} 'conflicting final archive rejected'
Check ($script:uploads -eq 0 -and $script:remoteCalls.Count -eq 2) 'conflicting final archive never uploaded or promoted'
Reset-Publication @('ABSENT','ABSENT',$match)
Reject {Publish-NativeArchive $zip $name $hash} 'stage without successful ZIP validation rejected'
Check (@($script:remoteCalls | Where-Object {$_ -match 'mv -nT'}).Count -eq 0) 'invalid stage never promoted'
Reset-Publication @('ABSENT','PRESENT',$match,$good,'',"$bad ZIP_OK")
Reject {Publish-NativeArchive $zip $name $hash} 'post-rename digest mismatch rejected'
Reset-Publication @()
Reject {Publish-NativeArchive $zip 'Alera-Final-Link-Kit.zip' $hash} 'GPUI publisher rejects Classic archive name'
Check ($script:remoteCalls.Count -eq 0) 'invalid identity rejected before remote activity'
$previousHash='1'*64
$oldMatch="$previousHash  file"
Reset-Publication @('PRESENT',$oldMatch,'ABSENT',$good,'',$good)
Publish-NativeArchive $zip $name $hash $previousHash
Check ($script:uploads -eq 1 -and @($script:remoteCalls | Where-Object {$_ -match 'sha256sum -c - && timeout 30s mv -fT' -and $_ -match $previousHash}).Count -eq 1 -and $script:remoteAnswers.Count -eq 0) 'explicit matching repair rechecks old digest before replacement'
Reset-Publication @('PRESENT',$bad)
Reject {Publish-NativeArchive $zip $name $hash $previousHash} 'repair refuses a different existing archive'
Check ($script:uploads -eq 0) 'unrelated existing archive is never uploaded over'
$record | Add-Member -NotePropertyName replacesArchiveSha256 -NotePropertyValue $previousHash
Write-Receipt
$repair=Get-VerifiedReceipt
Check ($repair.replacesArchiveSha256 -eq $previousHash) 'validated repair receipt retains original digest'
$record.replacesArchiveSha256='bad'
Write-Receipt
Reject {Get-VerifiedReceipt} 'malformed repair receipt rejected'
$finalizerAst=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'finalize_native_windows.ps1'),[ref]$tokens,[ref]$errors)
Check ($errors.Count -eq 0) 'Native finalizer parses'
foreach($fnName in @('Get-NativeFileVersion','ConvertFrom-NativeVersionText','Select-NativeLinker')){
    $fn=$finalizerAst.Find({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $fnName},$true)
    if(-not $fn){throw "Missing function $fnName"}
    . ([scriptblock]::Create($fn.Extent.Text))
}
function Make-Linker($Name,$Major,$Minor,$Build,$Private,$Text){
    [pscustomobject]@{FullName=$Name;VersionInfo=[pscustomobject]@{FileMajorPart=$Major;FileMinorPart=$Minor;FileBuildPart=$Build;FilePrivatePart=$Private;FileVersion=$Text}}
}
$legacy=Make-Linker 'VS2017' 14 16 27054 0 '14.16.27054.0 built by: cloudtest'
$modern=Make-Linker 'VS2026' 14 51 36257 0 '14.51.36257.0'
$older=Make-Linker 'VS2022' 14 44 35207 0 '14.44.35207.0 built by: release'
$newer=Make-Linker 'Newer toolset' 14 52 1000 0 '14.52.1000.0 internal'
Check ((Get-NativeFileVersion $legacy.VersionInfo) -eq [version]'14.16.27054.0') 'legacy linker version suffix handled numerically'
Check ((ConvertFrom-NativeVersionText '14.16.27054.0 built by: cloudtest') -eq [version]'14.16.27054.0') 'older manifest version suffix accepted'
Check ((Select-NativeLinker @($legacy,$older,$modern,$newer) ([version]'14.51.36257.0')).FullName -eq 'VS2026') 'mixed installed versions select matching build toolset without sort failure'
Check ((Select-NativeLinker @($legacy,$older) ([version]'14.51.36257.0')).FullName -eq 'VS2022') 'no matching toolset falls back to newest numeric version'
Check ((Select-NativeLinker @($legacy) ([version]'14.51.36257.0')).FullName -eq 'VS2017') 'legacy-only detection does not crash'
Reject {ConvertFrom-NativeVersionText 'not a version'} 'invalid manifest version rejected'
Write-Host "PASS: $checks checks; no network, production build or upload"
