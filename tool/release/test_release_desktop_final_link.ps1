[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Fixture)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$base=Join-Path $repo '.worktrees'
$root=[IO.Path]::GetFullPath((Join-Path $repo $Fixture))
if(-not $root.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $root)){throw 'Use a new ignored fixture path.'}
New-Item -ItemType Directory -Path $root | Out-Null
. (Join-Path $PSScriptRoot 'desktop_final_link_artifacts.ps1')
Add-Type -AssemblyName System.IO.Compression.FileSystem
$checks=0
function Check($Condition,[string]$Message){
    if(-not $Condition){throw "FAIL: $Message"}
    $script:checks++
    Write-Host "PASS: $Message"
}
function Reject([scriptblock]$Action,[string]$Message){
    $failed=$false
    try{& $Action | Out-Null}catch{$failed=$true}
    Check $failed $Message
}
function Write-Text([string]$Path,[string]$Text){
    New-Item -ItemType Directory -Path (Split-Path -Parent $Path) -Force | Out-Null
    [IO.File]::WriteAllText($Path,$Text,[Text.UTF8Encoding]::new($false))
}
$commit='a'*40
$version='1.2.3+4'
function Make-Kit([string]$Name,[string]$Edition,[string]$Cli,[string]$Source=$commit,[switch]$MissingLauncher,[switch]$Complete,[switch]$BadHash,[string]$Worker,[switch]$BadWorkerHash){
    $dir=Join-Path $root $Name
    New-Item -ItemType Directory -Path $dir | Out-Null
    if($Edition -eq 'Classic'){
        $m=@{product='Alera';sourceCommit=$Source;architecture='x64';version=$version;outputExecutable='Alera.exe'}
        $files=@('finalize_windows.ps1','finalize_with_portable_sdk.cmd','AleraFinal.vcxproj','payload/data/app.so','CHANGELOG.md')
        $cliPath='payload/resources/alera/alera.exe'
        if($Complete){$files+=@('payload/Alera.exe')}
    }else{
        $m=@{product='Alera Native';sourceCommit=$Source;architecture='x64';version=('gpui-'+$Source.Substring(0,12));requiresFinalLink=$true}
        $files=@('finalize.bat','finalize_with_portable_sdk.cmd','finalize_native_windows.ps1','link.rsp','inputs/f0001/object.o')
        $cliPath='alera.exe'
        if($Complete){$files+=@('AleraNative.exe')}
    }
    foreach($f in $files){
        if($MissingLauncher -and $f -eq 'finalize_with_portable_sdk.cmd'){continue}
        Write-Text (Join-Path $dir $f) "fixture $f"
    }
    Write-Text (Join-Path $dir $cliPath) $Cli
    $workerPath=if($Edition -eq 'Classic'){'payload/resources/alera/alera-terminal-checkpoint.exe'}else{'alera-terminal-checkpoint.exe'}
    if($Worker){Write-Text (Join-Path $dir $workerPath) $Worker}
    Write-Text (Join-Path $dir 'kit-manifest.json') ($m|ConvertTo-Json)
    $records=@(Get-ChildItem -LiteralPath $dir -File -Recurse | ForEach-Object {
        [pscustomobject]@{path=$_.FullName.Substring($dir.Length+1).Replace('\','/');size=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash}
    })
    if($BadHash){($records | Where-Object {$_.path -eq $cliPath}).sha256='b'*64}
    if($BadWorkerHash){($records | Where-Object {$_.path -eq $workerPath}).sha256='b'*64}
    if($Edition -eq 'Classic'){
        Write-Text (Join-Path $dir 'sha256sums.json') (ConvertTo-Json -InputObject $records -Depth 5)
    }else{
        Write-Text (Join-Path $dir 'sha256sums.json') (@{schemaVersion=1;files=$records}|ConvertTo-Json -Depth 5)
    }
    $zip=Join-Path $root "$Name.zip"
    [IO.Compression.ZipFile]::CreateFromDirectory($dir,$zip)
    return $zip
}
$cZip=Make-Kit 'classic' 'Classic' 'identical runtime'
$nZip=Make-Kit 'native' 'GPUI' 'identical runtime'
$c=Get-DesktopArchiveInfo $cZip $commit Classic $version '' -VerifyAll
$n=Get-DesktopArchiveInfo $nZip $commit GPUI $version '' -VerifyAll
Assert-DesktopPair $c $n
Check ($c.cliSha256 -eq $n.cliSha256) 'both independent kit layouts validate the exact same CLI'
$extracted=Join-Path $root 'shared-alera.exe'
Copy-DesktopSharedCli $c $extracted
Check ((Get-FileHash -LiteralPath $extracted -Algorithm SHA256).Hash -eq $c.cliSha256) 'GPUI receives exact verified Classic CLI bytes'
$bundle=Join-Path $root 'desktop.zip'
$sha=New-DesktopBundle $bundle $c $n
Assert-DesktopBundle $bundle $c $n $sha
Check ($sha -match '^[a-f0-9]{64}$') 'combined archive retains every original entry byte under independent folders'
$a=[IO.Compression.ZipFile]::OpenRead($bundle)
try{
    $e=Get-DesktopZipEntries $a
    Check ($e.ContainsKey('Classic/finalize_with_portable_sdk.cmd') -and $e.ContainsKey('GPUI/finalize.bat') -and $e.ContainsKey('GPUI/finalize_with_portable_sdk.cmd')) 'both launchers survive the bundle'
    Check ((Get-DesktopEntryHash $e['Classic/payload/resources/alera/alera.exe']) -eq (Get-DesktopEntryHash $e['GPUI/alera.exe'])) 'bundled CLI bytes identical'
}finally{$a.Dispose()}
$wrong=Get-DesktopArchiveInfo (Make-Kit 'different-cli' GPUI 'different runtime') $commit GPUI $version '' -VerifyAll
Reject {Assert-DesktopPair $c $wrong} 'different CLI rejected before publication'
Reject {Get-DesktopArchiveInfo $nZip ('f'*40) GPUI $version ''} 'different source commit rejected'
Reject {Get-DesktopArchiveInfo $cZip $commit Classic '1.2.4+5' ''} 'different Classic version rejected'
Reject {Get-DesktopArchiveInfo $cZip $commit Classic $version ('b'*64)} 'wrong archive digest rejected'
Reject {Get-DesktopArchiveInfo (Make-Kit 'missing' GPUI 'identical runtime' -MissingLauncher) $commit GPUI $version ''} 'missing launcher blocks combined release'
Reject {Get-DesktopArchiveInfo (Make-Kit 'full-classic' Classic 'identical runtime' -Complete) $commit Classic $version ''} 'completed Classic UI executable rejected'
Reject {Get-DesktopArchiveInfo (Make-Kit 'full-native' GPUI 'identical runtime' -Complete) $commit GPUI $version ''} 'completed GPUI UI executable rejected'
Reject {Get-DesktopArchiveInfo (Make-Kit 'bad-cli-hash' GPUI 'identical runtime' -BadHash) $commit GPUI $version ''} 'mismatched shared CLI manifest hash rejected'
Reject {Assert-DesktopBundle $bundle $c $n ('f'*64)} 'wrong combined archive digest rejected'
Reject {New-DesktopBundle $bundle $c $n} 'existing verified bundle cannot be overwritten'
# New kits must carry the helper in the correct CLI directory and reuse
# its exact bytes. Old validated kits are still readable without opt-in.
$cw=Get-DesktopArchiveInfo (Make-Kit 'classic-worker' Classic 'identical runtime' -Worker 'same compiled worker') $commit Classic $version '' -RequireCheckpointWorker
$nw=Get-DesktopArchiveInfo (Make-Kit 'native-worker' GPUI 'identical runtime' -Worker 'same compiled worker') $commit GPUI $version '' -RequireCheckpointWorker
Assert-DesktopPair $cw $nw
Check ($cw.workerSha256 -eq $nw.workerSha256 -and $cw.workerSize -gt 0) 'both kits validate identical checkpoint worker'
$workerExtracted=Join-Path $root 'shared-alera-terminal-checkpoint.exe'
Copy-DesktopSharedCheckpointWorker $cw $workerExtracted
Check ((Get-FileHash -LiteralPath $workerExtracted -Algorithm SHA256).Hash -eq $cw.workerSha256) 'GPUI extracts exact Classic helper bytes'
$workerBundle=Join-Path $root 'desktop-worker.zip'
$workerSha=New-DesktopBundle $workerBundle $cw $nw
Assert-DesktopBundle $workerBundle $cw $nw $workerSha
Check ((Get-DesktopSharedRuntimeKey 'aaaaaaaaaaaa' $cw) -ne (Get-DesktopSharedRuntimeKey 'aaaaaaaaaaaa' $c)) 'worker changes coordinated cache identity'
Check ($workerSha -match '^[a-f0-9]{64}$') 'combined archive verifies helper in both edition layouts'
$wrongWorker=Get-DesktopArchiveInfo (Make-Kit 'different-worker' GPUI 'identical runtime' -Worker 'different worker') $commit GPUI $version '' -RequireCheckpointWorker
Reject {Assert-DesktopPair $cw $wrongWorker} 'mismatched helper rejected before release'
Reject {Assert-DesktopPair $cw $n} 'missing helper in one edition rejected'
Reject {Get-DesktopArchiveInfo $cZip $commit Classic $version '' -RequireCheckpointWorker} 'new Classic release must include helper'
Reject {Get-DesktopArchiveInfo (Make-Kit 'bad-worker-hash' GPUI 'identical runtime' -Worker 'same compiled worker' -BadWorkerHash) $commit GPUI $version '' -RequireCheckpointWorker} 'helper hash checked even without VerifyAll'
# Extract just the publisher function, without running production commands.
$tokens=$null;$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'publish_desktop_final_link.ps1'),[ref]$tokens,[ref]$errors)
Check ($errors.Count -eq 0) 'coordinated publisher syntax'
$fn=$ast.Find({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Publish-DesktopBundle'},$true)
. ([scriptblock]::Create($fn.Extent.Text))
$ExpectedCommit=$commit
$ExpectedVersion=$version
$PublishConfig=[pscustomobject]@{remoteHost='release-host.example.invalid';remoteDirectory='/srv/releases';containerName='release-service';containerDirectory='/srv/served';healthBaseUrl='http://127.0.0.1:8080';loginRoute='/login';downloadRoute='/download/releases'}
$script:remoteAnswers=@()
$script:remoteCalls=@()
function Invoke-Remote([string]$Command){
    $script:remoteCalls+=@($Command)
    if(-not $script:remoteAnswers.Count){throw "Unexpected remote command: $Command"}
    $answer=$script:remoteAnswers[0]
    $script:remoteAnswers=@($script:remoteAnswers|Select-Object -Skip 1)
    return $answer
}
$name='Alera-Desktop-Final-Link-Kit-v1.2.3-build4-aaaaaaaaaaaa.zip'
$match="$sha  file"
$good="$match ZIP_OK"
$script:remoteAnswers=@('ABSENT','PRESENT',$match,$good,'',$good,'running',$match,'200','302')
Publish-DesktopBundle $bundle $name $sha
Check ($script:remoteAnswers.Count -eq 0 -and @($script:remoteCalls|Where-Object {$_ -match 'mv -nT'}).Count -eq 1) 'validated staged pair promoted once as a single archive'
$script:remoteCalls=@()
$script:remoteAnswers=@('PRESENT',('0'*64)+'  file')
Reject {Publish-DesktopBundle $bundle $name $sha} 'different published bundle is never overwritten'
Check ($script:remoteCalls.Count -eq 2) 'conflict rejected before transfer or promotion'
$script:remoteCalls=@()
$script:remoteAnswers=@('ABSENT','PRESENT',$match,$match)
Reject {Publish-DesktopBundle $bundle $name $sha} 'invalid staging ZIP blocks publication'
Check (@($script:remoteCalls|Where-Object {$_ -match 'mv -nT'}).Count -eq 0) 'incomplete pair never becomes visible'
Write-Host "PASS: $checks coordinated desktop release checks; no actual Rust/Flutter build or SSH/upload."
