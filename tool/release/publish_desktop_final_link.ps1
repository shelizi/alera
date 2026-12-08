[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedCommit,
    [Parameter(Mandatory=$true)][ValidatePattern('^\d+\.\d+\.\d+\+\d+$')][string]$ExpectedVersion
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
. (Join-Path $PSScriptRoot 'desktop_final_link_artifacts.ps1')
. (Join-Path $PSScriptRoot 'local_publish_config.ps1')
function Invoke-ReleaseChild([string]$Script,[string[]]$Arguments){
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot $Script) @Arguments
    if($LASTEXITCODE -ne 0){throw "$Script failed ($LASTEXITCODE). Existing validated artifacts are retained."}
}
function Write-LocalReceipt([string]$Path,$Receipt){
    $tmp="$Path.$PID.tmp"
    [IO.File]::WriteAllText($tmp,($Receipt|ConvertTo-Json -Depth 8),[Text.UTF8Encoding]::new($false))
    [IO.File]::Move($tmp,$Path)
}
function Invoke-Remote([string]$Command){
    $previous=$ErrorActionPreference
    $ErrorActionPreference='Continue'
    try{
        $output=@(& ssh.exe $PublishConfig.remoteHost $Command)
        $code=$LASTEXITCODE
    }finally{$ErrorActionPreference=$previous}
    if($code -ne 0){throw "Remote desktop release operation failed ($code)."}
    return ($output -join [Environment]::NewLine).Trim()
}
function Publish-DesktopBundle([string]$Zip,[string]$Name,[string]$Sha){
    if($Name -notmatch '^Alera-Desktop-Final-Link-Kit-v\d+\.\d+\.\d+-build\d+-[a-f0-9]{12}\.zip$' -or $Sha -notmatch '^[a-f0-9]{64}$'){throw 'Invalid combined archive identity'}
    $root=$PublishConfig.remoteDirectory
    $stable="$root/$Name"
    $stage="$root/.$Name.uploading-$Sha"
    $pattern='^'+[regex]::Escape($Sha)+'\s'
    $state=Invoke-Remote "if test -f '$stable'; then echo PRESENT; elif test -e '$stable'; then echo INVALID; else echo ABSENT; fi"
    if($state -eq 'PRESENT'){
        $found=Invoke-Remote "timeout 180s sha256sum '$stable'"
        if($found -notmatch $pattern){throw 'Existing coordinated release has different bytes; refusing replacement.'}
    }elseif($state -eq 'ABSENT'){
        $stageState=Invoke-Remote "if test -f '$stage'; then echo PRESENT; elif test -e '$stage'; then echo INVALID; else echo ABSENT; fi"
        $reuse=$false
        if($stageState -eq 'PRESENT'){
            $reuse=(Invoke-Remote "timeout 180s sha256sum '$stage'") -match $pattern
        }elseif($stageState -ne 'ABSENT'){throw 'Invalid remote staging path.'}
        if(-not $reuse){
            & scp.exe $Zip "$($PublishConfig.remoteHost):$stage"
            if($LASTEXITCODE -ne 0){throw 'Desktop bundle upload failed.'}
        }else{Write-Host 'Reusing exact remote staged desktop bundle.'}
        $validated=Invoke-Remote "timeout 180s sha256sum '$stage' && timeout 240s unzip -t '$stage' >/dev/null && echo ZIP_OK"
        if($validated -notmatch $pattern -or $validated -notmatch 'ZIP_OK'){throw 'Combined staging verification failed.'}
        # Only the combined archive becomes visible, never a half-published pair.
        $null=Invoke-Remote "timeout 30s mv -nT '$stage' '$stable'"
    }else{throw 'Invalid combined destination.'}
    $published=Invoke-Remote "timeout 180s sha256sum '$stable' && timeout 240s unzip -t '$stable' >/dev/null && echo ZIP_OK"
    if($published -notmatch $pattern -or $published -notmatch 'ZIP_OK'){throw 'Published combined archive verification failed.'}
    $server=Invoke-Remote "timeout 10s docker inspect --format '{{.State.Status}}' $($PublishConfig.containerName)"
    if($server -ne 'running'){throw 'Bundle is present, but file-server is not running. No automatic restart.'}
    $container=Invoke-Remote "timeout 180s docker exec $($PublishConfig.containerName) sha256sum '$($PublishConfig.containerDirectory)/$Name'"
    if($container -notmatch $pattern){throw 'Container-visible desktop bundle hash mismatch.'}
    $login=Invoke-Remote "curl -sS --max-time 10 -o /dev/null -w '%{http_code}' $($PublishConfig.healthBaseUrl)$($PublishConfig.loginRoute)"
    $download=Invoke-Remote "curl -sS --max-time 10 -o /dev/null -w '%{http_code}' $($PublishConfig.healthBaseUrl)$($PublishConfig.downloadRoute)/$Name"
    if($login -ne '200' -or $download -ne '302'){throw "File-server route check failed: login=$login download=$download"}
    Write-Host "DESKTOP_PUBLICATION_OK version=$ExpectedVersion source=$ExpectedCommit sha256=$Sha ZIP_OK login=$login download=$download name=$Name"
}

$branch=(& git.exe -C $repo branch --show-current).Trim()
if($LASTEXITCODE -ne 0 -or $branch -ne 'main'){throw 'Run from local main.'}
& git.exe -C $repo merge-base --is-ancestor $ExpectedCommit main
if($LASTEXITCODE -ne 0){throw 'Desktop release commit must belong to main history.'}
$pub=(& git.exe -C $repo show "$($ExpectedCommit):pubspec.yaml") -join [Environment]::NewLine
if($LASTEXITCODE -ne 0 -or $pub -notmatch ('(?m)^version: '+[regex]::Escape($ExpectedVersion)+'\r?$')){throw 'Desktop release version does not match the pinned commit.'}
$PublishConfig=Get-ReleasePublishConfig -RepoRoot $repo
$short=$ExpectedCommit.Substring(0,12)
$root=Join-Path $repo ".worktrees\desktop-final-link-releases\$short"
$lockPath=Join-Path $repo 'build\desktop-final-link.lock'
New-Item -ItemType Directory -Path (Split-Path -Parent $lockPath) -Force | Out-Null
try{$lock=[IO.File]::Open($lockPath,[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)}
catch{throw 'Another coordinated desktop release is running.'}
try{
    New-Item -ItemType Directory -Path $root -Force | Out-Null
    $classicZip=Join-Path $root 'Classic.zip'
    $classicReceipt="$classicZip.json"
    if(-not (Test-Path -LiteralPath $classicReceipt)){
        if(Test-Path -LiteralPath $classicZip){throw 'Unreceipted Classic archive exists. Preserve and inspect it before retry.'}
        Write-Host '==> Classic: build one pinned Runtime CLI and Classic frontend'
        Invoke-ReleaseChild 'publish_windows_final_link.ps1' @('-ExpectedCommit',$ExpectedCommit,'-ExpectedVersion',$ExpectedVersion,'-NoPublish','-LocalArchivePath',$classicZip)
    }else{Write-Host '==> Reuse validated Classic build'}
    $c=Get-Content -LiteralPath $classicReceipt -Raw | ConvertFrom-Json
    if($c.schemaVersion -ne 1 -or $c.commit -ne $ExpectedCommit -or $c.version -ne $ExpectedVersion -or $c.sha256 -notmatch '^[a-f0-9]{64}$' -or $c.size -le 0){throw 'Invalid Classic local artifact receipt.'}
    $classic=Get-DesktopArchiveInfo $classicZip $ExpectedCommit 'Classic' $ExpectedVersion $c.sha256 -VerifyAll -RequireCheckpointWorker
    if($classic.size -ne $c.size){throw 'Classic local archive size mismatch.'}
    $nativeKey=Get-DesktopSharedRuntimeKey $short $classic
    $nativeRoot=Join-Path $repo ".worktrees\gpui-final-link-releases\$nativeKey"
    $nativeReceipt=Join-Path $nativeRoot 'validated.json'
    Write-Host '==> GPUI: build its own UI, reuse the exact Classic Runtime CLI'
    Invoke-ReleaseChild 'release_gpui_final_link.ps1' @('-SourceCommit',$ExpectedCommit,'-NoPublish','-SharedClassicArchive',$classic.zip,'-SharedClassicSha256',$classic.sha256,'-DesktopVersion',$ExpectedVersion)
    $n=Get-Content -LiteralPath $nativeReceipt -Raw | ConvertFrom-Json
    if($n.schemaVersion -ne 1 -or $n.sourceCommit -ne $ExpectedCommit -or $n.version -ne ('gpui-'+$short) -or $n.attempt -notmatch '^attempt-[a-f0-9]{32}$' -or $n.sha256 -notmatch '^[a-f0-9]{64}$' -or $n.size -le 0 -or $n.relinkedSha256 -notmatch '^[a-fA-F0-9]{64}$' -or $n.relinkedSize -le 0){throw 'Invalid native final-link validation receipt.'}
    $nativeZip=Join-Path (Join-Path $nativeRoot $n.attempt) "AleraNative-Final-Link-Kit-$short.zip"
    $native=Get-DesktopArchiveInfo $nativeZip $ExpectedCommit 'GPUI' $ExpectedVersion $n.sha256 -VerifyAll -RequireCheckpointWorker
    if($native.size -ne $n.size){throw 'GPUI local archive size mismatch.'}
    Assert-DesktopPair $classic $native
    Write-Host "SHARED_RUNTIME_CLI_OK SHA256=$($classic.cliSha256)"
    Write-Host "SHARED_TERMINAL_CHECKPOINT_OK SHA256=$($classic.workerSha256)"
    $versionName=$ExpectedVersion.Replace('+','-build')
    $name="Alera-Desktop-Final-Link-Kit-v$versionName-$short.zip"
    $bundle=Join-Path $root $name
    $receipt=Join-Path $root 'validated.json'
    if(Test-Path -LiteralPath $receipt){
        $b=Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
        if($b.schemaVersion -ne 1 -or $b.sourceCommit -ne $ExpectedCommit -or $b.version -ne $ExpectedVersion -or $b.classicSha256 -ne $classic.sha256 -or $b.nativeSha256 -ne $native.sha256 -or $b.sharedCliSha256 -ne $classic.cliSha256 -or $b.sha256 -notmatch '^[a-f0-9]{64}$' -or $b.size -ne (Get-Item -LiteralPath $bundle).Length){throw 'Invalid combined archive receipt.'}
        Assert-DesktopBundle $bundle $classic $native $b.sha256
        $sha=$b.sha256
        Write-Host '==> Reuse validated combined archive'
    }else{
        if(Test-Path -LiteralPath $bundle){throw 'Unreceipted combined archive exists. Preserve and inspect before retry.'}
        $tmp=Join-Path $root ("bundle-"+[guid]::NewGuid().ToString('N')+".zip")
        Write-Host '==> Package both independently usable edition folders into one archive'
        $sha=New-DesktopBundle $tmp $classic $native
        Assert-DesktopBundle $tmp $classic $native $sha
        [IO.File]::Move($tmp,$bundle)
        Write-LocalReceipt $receipt ([ordered]@{schemaVersion=1;sourceCommit=$ExpectedCommit;version=$ExpectedVersion;classicSha256=$classic.sha256;nativeSha256=$native.sha256;sharedCliSha256=$classic.cliSha256;sha256=$sha;size=(Get-Item -LiteralPath $bundle).Length})
    }
    Write-Host "DESKTOP_KIT_VERIFIED size=$((Get-Item -LiteralPath $bundle).Length) sha256=$sha name=$name"
    Publish-DesktopBundle $bundle $name $sha
    Write-Host 'Legacy single-edition archives, GitHub, and file-server lifecycle are unchanged.'
}finally{$lock.Dispose()}
