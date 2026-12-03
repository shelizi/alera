[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Fixture)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$fixtureRoot=Join-Path $repo '.worktrees'
$fixture=[IO.Path]::GetFullPath((Join-Path $repo $Fixture))
if (-not $fixture.StartsWith($fixtureRoot+'\',[StringComparison]::OrdinalIgnoreCase) -or (Test-Path $fixture)) { throw 'Use a new ignored .worktrees test directory.' }
$checks=0
function Assert-True($ok,[string]$message) {
    if (-not $ok) { throw "FAIL: $message" }
    $script:checks++
    Write-Host "PASS: $message"
}
function Git([string[]]$Arguments) {
    $out=@(& git.exe -C $fixture @Arguments)
    if ($LASTEXITCODE -ne 0) { throw "Fixture git failed: $($Arguments -join ' ')" }
    return ($out -join [Environment]::NewLine).Trim()
}
function Run-Release([string[]]$Arguments=@(),[switch]$ExpectFailure) {
    $ErrorActionPreference='Continue'
    $out=@(& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $entry @Arguments 2>&1)
    $code=$LASTEXITCODE
    $msg=$out -join [Environment]::NewLine
    if ($ExpectFailure) { if ($code -eq 0) { throw "Expected failure: $msg" } }
    elseif ($code -ne 0) { throw "Unexpected failure: $msg" }
    return $msg
}
function Write-Text([string]$Path,[string]$Text) { [IO.File]::WriteAllText($Path,$Text,[Text.UTF8Encoding]::new($false)) }

New-Item -ItemType Directory -Path (Join-Path $fixture 'tool\release') -Force | Out-Null
Git @('init','-b','main') | Out-Null
Git @('config','user.name','Release Test') | Out-Null
Git @('config','user.email','release-test@example.invalid') | Out-Null
Git @('config','commit.gpgsign','false') | Out-Null
$entry=Join-Path $fixture 'tool\release\release_windows_final_link.ps1'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'release_windows_final_link.ps1') -Destination $entry
$stub=Join-Path $fixture 'tool\release\publish_windows_final_link.ps1'
Write-Text $stub @'
param([string]$ExpectedCommit,[string]$ExpectedVersion,[switch]$ProtectStableVersion,[switch]$AllowSamePublishedCommit,[string]$ReceiptPath,[switch]$VerifyPublishedOnly,[string]$ExpectedSha256)
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$hash='a'*64
if ($VerifyPublishedOnly) {
    if ($ReceiptPath -or $ProtectStableVersion -or $ExpectedSha256 -ne $hash -or $env:ALERA_TEST_HEALTH_FAIL -eq '1') { exit 21 }
    $m=(git.exe -C $root show "$($ExpectedCommit):tool/release/prepared_release.json") | ConvertFrom-Json
    if ($ExpectedVersion -ne "$($m.desktop.releaseVersion)+$($m.desktop.buildNumber)") { exit 22 }
    Write-Host 'VERIFY_ONLY'
    exit 0
}
if (-not $ProtectStableVersion -or -not $ReceiptPath -or $ExpectedCommit -ne ((git.exe -C $root rev-parse HEAD).Trim())) { exit 12 }
$m=Get-Content (Join-Path $root 'tool/release/prepared_release.json') -Raw | ConvertFrom-Json
if ($ExpectedVersion -ne "$($m.desktop.releaseVersion)+$($m.desktop.buildNumber)") { exit 13 }
if ($env:ALERA_TEST_PUBLISH_FAIL -eq '1') { exit 19 }
if ($env:ALERA_TEST_EXPECT_RESUME -eq '1' -and -not $AllowSamePublishedCommit) { exit 20 }
if ($env:ALERA_TEST_POST_UPLOAD_FAIL -eq '1') {
    $receipt=@{schemaVersion=1;commit=$ExpectedCommit;version=$ExpectedVersion;sha256=$hash;size=1024}
    [IO.File]::WriteAllText($ReceiptPath,($receipt | ConvertTo-Json))
    exit 23
}
exit 0
'@
$pub=Join-Path $fixture 'pubspec.yaml'
$meta=Join-Path $fixture 'tool\release\prepared_release.json'
Write-Text $pub "name: alera$([Environment]::NewLine)version: 1.2.3+8$([Environment]::NewLine)"
Write-Text $meta '{"schemaVersion":1,"sourceSha":"old","channel":"stable","desktop":{"shouldRelease":true,"artifactVersion":"1.2.2","releaseVersion":"1.2.2","buildNumber":7,"tag":"v1.2.2","previousTag":"v1.2.1"},"mobile":{"shouldRelease":false,"artifactVersion":"9.0.0","buildNumber":999}}'
$dirty=Join-Path $fixture 'notes.txt'
Write-Text $dirty 'original'
Git @('add','.') | Out-Null
Git @('commit','-m','release: v1.2.2') | Out-Null
$before=Git @('rev-parse','HEAD')
Write-Text $dirty 'uncommitted user work'
Write-Text (Join-Path $fixture 'untracked.txt') 'keep'
$gitDir=Git @('rev-parse','--absolute-git-dir')
$pending=Join-Path $gitDir 'alera-final-link-pending.json'
$preview=Run-Release @('-Plan')
Assert-True ($preview -match '"version":\s*"1.2.4"' -and (Git @('rev-parse','HEAD')) -eq $before -and -not (Test-Path $pending)) 'plan is read-only and handles stale metadata'
$env:ALERA_TEST_PUBLISH_FAIL='1'
$failed=Run-Release -ExpectFailure
$prepared=Git @('rev-parse','HEAD')
Assert-True ($failed -match 'publisher failed' -and $prepared -ne $before -and (Test-Path $pending)) "failed publisher retains commit and pending record: $failed"
$m=Get-Content $meta -Raw | ConvertFrom-Json
Assert-True ($m.sourceSha -eq $before -and $m.desktop.tag -eq 'v1.2.4' -and $m.desktop.buildNumber -eq 9 -and $m.desktop.previousTag -eq 'v1.2.2') 'release identity and first-parent marker match'
Assert-True ($m.mobile.artifactVersion -eq '9.0.0' -and $m.mobile.buildNumber -eq 999 -and (Get-Content $dirty -Raw) -eq 'uncommitted user work' -and (Test-Path (Join-Path $fixture 'untracked.txt'))) 'mobile and preexisting user files preserved'
$env:ALERA_TEST_PUBLISH_FAIL='0'
$env:ALERA_TEST_EXPECT_RESUME='1'
$null=Run-Release
Assert-True ((Git @('rev-parse','HEAD')) -eq $prepared -and -not (Test-Path $pending)) 'retry uses same commit and clears pending state'
$env:ALERA_TEST_EXPECT_RESUME='0'
$null=Run-Release
$second=Git @('rev-parse','HEAD')
Assert-True ($second -ne $prepared -and (Get-Content $pub -Raw) -match 'version: 1.2.5\+10') 'new run after success increments version'
Assert-True ((Git @('tag','--list')) -eq '' -and (Git @('remote')) -eq '') 'no tags or remotes'
Git @('add','notes.txt') | Out-Null
$null=Run-Release -ExpectFailure
Assert-True ((Git @('rev-parse','HEAD')) -eq $second -and (Git @('diff','--cached','--name-only')) -eq 'notes.txt') 'staged changes block release'
Git @('restore','--staged','notes.txt') | Out-Null
$lock=[IO.File]::Open((Join-Path $gitDir 'alera-final-link-release.lock'),[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
try {
    $blocked=Run-Release -ExpectFailure
    Assert-True ($blocked -match 'Another one-command' -and (Git @('rev-parse','HEAD')) -eq $second) 'concurrent run blocked'
} finally { $lock.Dispose() }
Git @('checkout','-b','other') | Out-Null
$null=Run-Release -ExpectFailure
Assert-True ((Git @('rev-parse','HEAD')) -eq $second) 'non-main rejected'
Git @('checkout','main') | Out-Null
$env:ALERA_TEST_PUBLISH_FAIL='1'
$null=Run-Release -ExpectFailure
$third=Git @('rev-parse','HEAD')
Git @('commit','--allow-empty','-m','chore: advance main') | Out-Null
$advanced=Git @('rev-parse','HEAD')
$env:ALERA_TEST_PUBLISH_FAIL='0'
$null=Run-Release -ExpectFailure
Assert-True ($advanced -ne $third -and (Git @('rev-parse','HEAD')) -eq $advanced -and (Test-Path $pending)) 'advanced main cannot publish stale pending commit'
# A historical release can only be reconciled with the validated hash, never rebuilt.
$bad=Run-Release @('-RecoverPublishedSha256',('b'*64)) -ExpectFailure
Assert-True ((Test-Path $pending) -and (Git @('rev-parse','HEAD')) -eq $advanced) 'wrong recovery hash leaves pending intact'
$good=Run-Release @('-RecoverPublishedSha256',('a'*64))
Assert-True ($good -match 'VERIFY_ONLY' -and -not (Test-Path $pending) -and (Git @('rev-parse','HEAD')) -eq $advanced) 'historical release reconciliation does not rebuild or advance main'
$env:ALERA_TEST_POST_UPLOAD_FAIL='1'
$null=Run-Release -ExpectFailure
$receiptCommit=Git @('rev-parse','HEAD')
$env:ALERA_TEST_POST_UPLOAD_FAIL='0'
$env:ALERA_TEST_HEALTH_FAIL='1'
$null=Run-Release -ExpectFailure
Assert-True ((Test-Path $pending) -and (Git @('rev-parse','HEAD')) -eq $receiptCommit) 'failed verification retains promoted release receipt'
$env:ALERA_TEST_HEALTH_FAIL='0'
$recovered=Run-Release
Assert-True ($recovered -match 'VERIFY_ONLY' -and -not (Test-Path $pending) -and (Git @('rev-parse','HEAD')) -eq $receiptCommit) 'promoted receipt retries verification without upload or version bump'
$tokens=$null; $errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'publish_windows_final_link.ps1'),[ref]$tokens,[ref]$errors)
Assert-True ($errors.Count -eq 0) 'publisher parses'
$guard=$ast.Find({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Assert-StableVersion'},$true)
if ($null -eq $guard) { throw 'Missing stable version guard.' }
. ([scriptblock]::Create($guard.Extent.Text))
$script:Ssh='fake'; $RemoteHost='fake'
$same='a'*40; $other='b'*40
$script:stableRaw='{"product":"Alera","version":"1.2.4+9","sourceCommit":"'+$same+'"}'
function Invoke-Checked { param($FilePath,$Arguments,[switch]$Capture) return $script:stableRaw }
$AllowSamePublishedCommit=$false
Assert-StableVersion -RemotePath '/fake' -Version '1.2.5+10' -Commit $other
Assert-True $true 'newer version allowed'
foreach ($version in @('1.2.3+8','1.2.4+9','1.2.5+9')) {
    $rejected=$false
    try { Assert-StableVersion -RemotePath '/fake' -Version $version -Commit $other } catch { $rejected=$true }
    Assert-True $rejected "stale/reused version $version rejected"
}
$AllowSamePublishedCommit=$true
Assert-StableVersion -RemotePath '/fake' -Version '1.2.4+9' -Commit $same
Assert-True $true 'same-version recovery only for matching commit'
$script:stableRaw='NO_STABLE'
Assert-StableVersion -RemotePath '/fake' -Version '1.2.4+9' -Commit $same
Assert-True $true 'first release permitted'
# Execute real health-check function with fake command responses.
foreach ($name in @('Get-FileServerState','Assert-ServedPackage')) {
    $fn=$ast.Find({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name},$true)
    if ($null -eq $fn) { throw "Missing health function $name" }
    . ([scriptblock]::Create($fn.Extent.Text))
}
$ContainerName='release-service'
$ContainerDirectory='/srv/served'
$HealthBaseUrl='http://127.0.0.1:8080'
$LoginRoute='/login'
$DownloadRoute='/download/releases'
$script:expectedHash='A'*64
$script:fakeState='running'
$script:startCount=0
$script:loginCode='200'
$script:downloadCode='302'
$script:hashCode=$script:expectedHash
function Start-Sleep { param([int]$Seconds) }
function Invoke-FileServerCommand([string]$Command) {
    switch -Regex ($Command) {
        'docker inspect' { return $script:fakeState }
        'docker start' { $script:startCount++; $script:fakeState='running'; return 'file-server' }
        'docker exec' { return "$script:hashCode  $ContainerDirectory/Alera-Final-Link-Kit.zip" }
        '/login$' { return $script:loginCode }
        '/download/' { return $script:downloadCode }
        default { throw "Unexpected command: $Command" }
    }
}
Assert-ServedPackage $script:expectedHash
Assert-True ($script:startCount -eq 0) 'healthy file server verified without restart or start'
$script:fakeState='exited'
Assert-ServedPackage $script:expectedHash
Assert-True ($script:startCount -eq 1) 'stopped container started exactly once'
$script:loginCode='503'
$rejected=$false
try { Assert-ServedPackage $script:expectedHash } catch { $rejected=$true }
Assert-True ($rejected -and $script:startCount -eq 1) 'unhealthy HTTP fails closed without restarting'
$script:loginCode='200'; $script:hashCode='B'*64
$rejected=$false
try { Assert-ServedPackage $script:expectedHash } catch { $rejected=$true }
Assert-True ($rejected -and $script:startCount -eq 1) 'container hash mismatch fails closed without restarting'
$script:hashCode=$script:expectedHash; $script:downloadCode='404'
$rejected=$false
try { Assert-ServedPackage $script:expectedHash } catch { $rejected=$true }
Assert-True ($rejected -and $script:startCount -eq 1) 'missing protected route fails closed'
$script:downloadCode='302'; $script:fakeState='dead'
$rejected=$false
try { Assert-ServedPackage $script:expectedHash } catch { $rejected=$true }
Assert-True ($rejected -and $script:startCount -eq 1) 'dead container requires investigation rather than forced restart'
# Simulate another release line having allocated a newer desktop version and
# the cached fork containing an independently larger build number.
$mainBefore=Git @('rev-parse','HEAD')
$localVersionBefore=Get-Content $pub -Raw
Git @('checkout','-b','parallel-release') | Out-Null
Write-Text $pub "name: alera$([Environment]::NewLine)version: 1.2.20+40$([Environment]::NewLine)"
Git @('commit','--only','-m','release: v1.2.20','--','pubspec.yaml') | Out-Null
$tagged=Git @('rev-parse','HEAD')
Git @('tag','-a','v1.2.20','-m','fixture release') | Out-Null
Write-Text $pub "name: alera$([Environment]::NewLine)version: 1.2.19+50$([Environment]::NewLine)"
Git @('commit','--only','-m','chore: cached fork','--','pubspec.yaml') | Out-Null
Git @('update-ref','refs/remotes/fork/main','HEAD') | Out-Null
# An unrelated upstream release family must not change the fork allocation.
Write-Text $pub "name: alera$([Environment]::NewLine)version: 9.9.9+999$([Environment]::NewLine)"
Git @('commit','--only','-m','release: v9.9.9','--','pubspec.yaml') | Out-Null
Git @('tag','-a','v9.9.9','-m','upstream fixture release') | Out-Null
Git @('checkout','main') | Out-Null
$collisionPlan=Run-Release @('-Plan')
Assert-True ($collisionPlan -match '"version":\s*"1.2.21"' -and $collisionPlan -match '"build":\s*51') 'divergent release tag and cached fork set version/build floors; unrelated upstream series ignored'
Assert-True ((Git @('rev-parse','HEAD')) -eq $mainBefore -and (Get-Content $pub -Raw) -eq $localVersionBefore -and (Git @('rev-parse','v1.2.20^{}')) -eq $tagged -and -not (Test-Path $pending)) 'collision preview preserves main, tags and pending state'
$null=Run-Release
Assert-True ((Get-Content $pub -Raw) -match 'version: 1.2.21\+51' -and (Git @('rev-parse','v1.2.20^{}')) -eq $tagged) 'normal release skips allocated version without moving tag'
# Exercise the coordinated wrapper, not only archive helper functions.
$dual=Join-Path $fixture 'tool\release\publish_desktop_final_link.ps1'
Write-Text $dual @'
param([string]$ExpectedCommit,[string]$ExpectedVersion)
$root=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$manifest=(& git.exe -C $root show "$($ExpectedCommit):tool/release/prepared_release.json")|ConvertFrom-Json
if($LASTEXITCODE -ne 0 -or $ExpectedVersion -ne "$($manifest.desktop.releaseVersion)+$($manifest.desktop.buildNumber)"){exit 31}
if($env:ALERA_TEST_DUAL_PIN -and $env:ALERA_TEST_DUAL_PIN -ne $ExpectedCommit){exit 32}
if($env:ALERA_TEST_DUAL_FAIL -eq '1'){exit 33}
Write-Host "DUAL_STUB_OK $ExpectedCommit"
exit 0
'@
Git @('add','--','tool/release/publish_desktop_final_link.ps1') | Out-Null
Git @('commit','--only','-m','fixture dual publisher','--','tool/release/publish_desktop_final_link.ps1') | Out-Null
$dualBefore=Git @('rev-parse','HEAD')
$dualPlan=Run-Release @('-Both','-Plan')
Assert-True ($dualPlan -match '"edition":\s*"dual"' -and (Git @('rev-parse','HEAD')) -eq $dualBefore -and -not (Test-Path $pending)) 'dual plan reserves no version or pending state'
$env:ALERA_TEST_DUAL_FAIL='1'
$failedDual=Run-Release @('-Both') -ExpectFailure
$dualCommit=Git @('rev-parse','HEAD')
$dualPending=Get-Content -LiteralPath $pending -Raw|ConvertFrom-Json
Assert-True ($failedDual -match 'Dual-edition publisher failed' -and $dualPending.edition -eq 'dual' -and $dualPending.sourceCommit -eq $dualBefore -and $dualCommit -ne $dualBefore) 'failed coordinated release retains its exact version and mode'
$blockedSingle=Run-Release -ExpectFailure
Assert-True ($blockedSingle -match 'another edition mode' -and (Git @('rev-parse','HEAD')) -eq $dualCommit) 'single release cannot consume a pending dual release'
$blockedRecovery=Run-Release @('-RecoverPublishedSha256',('a'*64)) -ExpectFailure
Assert-True ($blockedRecovery -match 'Resume a dual-edition release' -and (Test-Path $pending)) 'single-edition recovery cannot clear dual pending state'
Write-Text (Join-Path $fixture 'later.txt') 'later source change'
Git @('add','--','later.txt')|Out-Null
Git @('commit','--only','-m','later work','--','later.txt')|Out-Null
$laterHead=Git @('rev-parse','HEAD')
$env:ALERA_TEST_DUAL_PIN=$dualCommit
$dualRetryPlan=Run-Release @('-Both','-Plan')
Assert-True ($dualRetryPlan -match ('"Head":\s*"'+$dualCommit+'"') -and (Git @('rev-parse','HEAD')) -eq $laterHead) 'dual retry plan pins the prepared ancestor despite later main commits'
$env:ALERA_TEST_DUAL_FAIL='0'
$retry=Run-Release @('-Both')
Assert-True ($retry -match ('DUAL_STUB_OK '+$dualCommit) -and $retry -match 'Verified coordinated internal publication' -and (Git @('rev-parse','HEAD')) -eq $laterHead -and -not (Test-Path $pending)) 'dual retry resumes exact prior commit without version bump and clears pending only on success'
$env:ALERA_TEST_DUAL_PIN=$null
$env:ALERA_TEST_DUAL_FAIL=$null
# Explicitly defer a locally verified historical dual build while allowing
# a new release. Incomplete/corrupt builds must never be deferred.
$env:ALERA_TEST_DUAL_FAIL='1'
$null=Run-Release @('-Both') -ExpectFailure
$oldDual=Git @('rev-parse','HEAD')
$oldPendingText=Get-Content -LiteralPath $pending -Raw
$oldPending=$oldPendingText|ConvertFrom-Json
$oldVersion="$($oldPending.version)+$($oldPending.build)"
$oldShort=$oldDual.Substring(0,12)
Write-Text (Join-Path $fixture 'newer.txt') 'newer source'
Git @('add','--','newer.txt')|Out-Null
Git @('commit','--only','-m','newer source','--','newer.txt')|Out-Null
$newer=Git @('rev-parse','HEAD')
$deferred=Join-Path $gitDir "alera-final-link-deferred-$($oldPending.version)-$oldDual.json"
$blocked=Run-Release @('-Both','-DeferPrevious') -ExpectFailure
Assert-True ($blocked -match 'no validated combined archive' -and (Get-Content -LiteralPath $pending -Raw) -ceq $oldPendingText -and -not (Test-Path $deferred)) 'deferral refuses an older incomplete build'
$oldDir=Join-Path $fixture ".worktrees\desktop-final-link-releases\$oldShort"
New-Item -ItemType Directory -Path $oldDir -Force|Out-Null
$oldZip=Join-Path $oldDir ("Alera-Desktop-Final-Link-Kit-v"+$oldVersion.Replace('+','-build')+"-$oldShort.zip")
Write-Text $oldZip 'fixture of previously validated combined artifact'
$oldHash=(Get-FileHash -LiteralPath $oldZip -Algorithm SHA256).Hash.ToLowerInvariant()
$oldReceipt=Join-Path $oldDir 'validated.json'
$receipt=[ordered]@{schemaVersion=1;sourceCommit=$oldDual;version=$oldVersion;sha256=('0'*64);size=(Get-Item -LiteralPath $oldZip).Length}
Write-Text $oldReceipt ($receipt|ConvertTo-Json)
$blocked=Run-Release @('-Both','-DeferPrevious') -ExpectFailure
Assert-True ($blocked -match 'SHA-256 mismatch' -and -not (Test-Path $deferred) -and (Get-Content -LiteralPath $pending -Raw) -ceq $oldPendingText) 'deferral refuses corrupt prior artifact'
$receipt.sha256=$oldHash
Write-Text $oldReceipt ($receipt|ConvertTo-Json)
$env:ALERA_TEST_DUAL_FAIL='0'
$success=Run-Release @('-Both','-DeferPrevious')
$newRelease=Git @('rev-parse','HEAD')
Assert-True ($success -match 'PREVIOUS_REMOTE_VERIFICATION_DEFERRED' -and $success -match 'Verified coordinated internal publication' -and (Get-Content -LiteralPath $deferred -Raw) -ceq $oldPendingText -and -not (Test-Path $pending)) 'deferral retains exact previous record and completes new release'
Assert-True ((Git @('rev-parse',"$newRelease^")) -eq $newer -and (Get-FileHash -LiteralPath $oldZip -Algorithm SHA256).Hash -eq $oldHash -and (Test-Path $oldReceipt)) 'new release builds latest main and preserves prior validated artifact'
$env:ALERA_TEST_DUAL_FAIL=$null
Write-Host "PASS: $checks checks; no actual build, SSH, upload or push."
Write-Host "Retained disposable fixture: $fixture"
