[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Fixture)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'local_publish_config.ps1')
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$root=[IO.Path]::GetFullPath((Join-Path $repo $Fixture))
if(-not $root.StartsWith((Join-Path $repo '.worktrees')+'\',[StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $root)){throw 'Use a new ignored .worktrees fixture.'}
New-Item -ItemType Directory -Path $root | Out-Null
$keys=@('REMOTE_HOST','REMOTE_DIRECTORY','CONTAINER_NAME','CONTAINER_DIRECTORY','HEALTH_BASE_URL','LOGIN_ROUTE','DOWNLOAD_ROUTE')
$saved=@{}
$checks=0
function Check($ok,[string]$message){if(-not $ok){throw "FAIL: $message"};$script:checks++;Write-Host "PASS: $message"}
function Reject([scriptblock]$action,[string]$message){$failed=$false;try{& $action | Out-Null}catch{$failed=$true};Check $failed $message}
$path=Join-Path $root '.alera-release.local.json'
$example=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'local_publish_config.example.json') -Raw
try{
    foreach($k in $keys){$n="ALERA_RELEASE_$k";$saved[$n]=[Environment]::GetEnvironmentVariable($n,'Process');[Environment]::SetEnvironmentVariable($n,$null,'Process')}
    Reject {Get-ReleasePublishConfig -RepoRoot $root} 'missing local settings fail closed'
    [IO.File]::WriteAllText($path,$example,[Text.UTF8Encoding]::new($false))
    $c=Get-ReleasePublishConfig -RepoRoot $root
    Check ($c.remoteHost -eq 'release-host.example.invalid' -and $c.remoteDirectory -eq '/srv/releases' -and $c.containerDirectory -eq '/srv/served') 'generic JSON configuration loads'
    $env:ALERA_RELEASE_REMOTE_HOST='other.example.invalid'
    $c=Get-ReleasePublishConfig -RepoRoot $root
    Check ($c.remoteHost -eq 'other.example.invalid') 'environment overrides file'
    $c=Get-ReleasePublishConfig -RepoRoot $root -Overrides @{remoteHost='explicit.example.invalid'}
    Check ($c.remoteHost -eq 'explicit.example.invalid') 'explicit option overrides environment'
    Reject {Get-ReleasePublishConfig -RepoRoot $root -Overrides @{remoteHost='-oProxyCommand=bad'}} 'SSH option injection rejected'
    Reject {Get-ReleasePublishConfig -RepoRoot $root -Overrides @{remoteDirectory='/srv/releases;echo bad'}} 'shell fragments rejected'
    Reject {Get-ReleasePublishConfig -RepoRoot $root -Overrides @{containerDirectory='/srv/../private'}} 'path traversal rejected'
    Reject {Get-ReleasePublishConfig -RepoRoot $root -Overrides @{healthBaseUrl='https://name:pass@example.invalid'}} 'URL userinfo rejected'
    Reject {Get-ReleasePublishConfig -RepoRoot $root -Overrides @{containerName='release;echo bad'}} 'container name validated'
    [IO.File]::WriteAllText($path,'{"schemaVersion":2}',[Text.UTF8Encoding]::new($false))
    Reject {Get-ReleasePublishConfig -RepoRoot $root} 'unknown schema rejected'
    [IO.File]::WriteAllText($path,'{"schemaVersion":1,"unexpected":"value"}',[Text.UTF8Encoding]::new($false))
    Reject {Get-ReleasePublishConfig -RepoRoot $root} 'unknown property rejected'
    Remove-Item -LiteralPath $path
    $c=$example | ConvertFrom-Json
    $properties=@('remoteHost','remoteDirectory','containerName','containerDirectory','healthBaseUrl','loginRoute','downloadRoute')
    for($i=0;$i -lt $keys.Count;$i++){[Environment]::SetEnvironmentVariable("ALERA_RELEASE_$($keys[$i])",[string]$c.PSObject.Properties[$properties[$i]].Value,'Process')}
    $c=Get-ReleasePublishConfig -RepoRoot $root
    Check ($c.downloadRoute -eq '/download/releases') 'environment-only configuration works'
    Write-Host "PASS: $checks local publish configuration checks"
}finally{
    foreach($n in $saved.Keys){[Environment]::SetEnvironmentVariable($n,$saved[$n],'Process')}
}
