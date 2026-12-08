[CmdletBinding()]
param(
    [ValidatePattern('^[0-9a-f]{40}$')][string]$SourceCommit,
    [ValidatePattern('^[a-f0-9]{64}$')][string]$ReplaceArchiveSha256,
    [switch]$NoPublish,
    [string]$SharedClassicArchive,
    [ValidatePattern('^[a-f0-9]{64}$')][string]$SharedClassicSha256,
    [string]$DesktopVersion,
    [string]$GhosttySdkArchive,
    [switch]$GhosttyDefaultPreview,
    [switch]$Plan
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$utf8=[Text.UTF8Encoding]::new($false)
. (Join-Path $PSScriptRoot 'desktop_final_link_artifacts.ps1')
. (Join-Path $PSScriptRoot 'local_publish_config.ps1')
. (Join-Path $PSScriptRoot 'ghostty_vt_windows_sdk.ps1')
function Git-Text([string[]]$Argv){
    $out=@(& git.exe -C $repo @Argv)
    if($LASTEXITCODE -ne 0){throw "Git failed: $($Argv -join ' ')"}
    return ($out -join [Environment]::NewLine).Trim()
}
function Run-Native([string]$Exe,[string[]]$Argv){
    & $Exe @Argv
    if($LASTEXITCODE -ne 0){throw "$Exe failed ($LASTEXITCODE)"}
}
function Cargo-Logged([string[]]$Argv,[string]$Log){
    $old=$ErrorActionPreference
    $ErrorActionPreference='Continue'
    try{
        & cargo.exe @Argv 2>&1 | ForEach-Object {$_.ToString()} | Tee-Object -FilePath $Log | ForEach-Object {
            if($_ -match '^"[^"]*link\.exe" '){Write-Host 'Captured MSVC final-link invocation'}else{Write-Host $_}
        }
        $code=$LASTEXITCODE
    }finally{$ErrorActionPreference=$old}
    if($code -ne 0){throw "Cargo failed ($code); inspect $Log"}
}
function Remote([string]$Command){
    $old=$ErrorActionPreference
    $ErrorActionPreference='Continue'
    try{
        $output=@(& ssh.exe $PublishConfig.remoteHost $Command)
        $code=$LASTEXITCODE
    }finally{$ErrorActionPreference=$old}
    if($code -ne 0){throw "Remote verification failed ($code)."}
    return ($output -join [Environment]::NewLine).Trim()
}
function Publish-NativeArchive([string]$Zip,[string]$Name,[string]$Sha,[string]$ReplacesSha) {
    if($Name -notmatch '^AleraNative-Final-Link-Kit-[a-f0-9]{12}\.zip$' -or $Sha -notmatch '^[a-f0-9]{64}$'){throw 'Invalid Native archive identity'}
    $base=$PublishConfig.remoteDirectory
    $stable="$base/$Name"
    # Content-addressed staging allows retries to reuse an already uploaded
    # archive, but never trust a partial stage without verifying its hash.
    $stage="$base/.$Name.uploading-$Sha"
    $prefix='^'+[regex]::Escape($Sha)+'\s'
    $exists=Remote "if test -e '$stable'; then echo PRESENT; else echo ABSENT; fi"
    $replaceExisting=$false
    $uploadNeeded=$exists -eq 'ABSENT'
    if($exists -eq 'PRESENT'){
        $existing=Remote "timeout 180s sha256sum '$stable'"
        if($existing -notmatch $prefix){
            if($ReplacesSha -notmatch '^[a-f0-9]{64}$' -or $existing -notmatch ('^'+[regex]::Escape($ReplacesSha)+'\s')){throw 'Native version path already contains different bytes; refusing overwrite'}
            $replaceExisting=$true
            $uploadNeeded=$true
        }
    }elseif($exists -ne 'ABSENT'){throw 'Unexpected remote existence result'}
    if($uploadNeeded){
        $stagedExists=Remote "if test -f '$stage'; then echo PRESENT; elif test -e '$stage'; then echo INVALID; else echo ABSENT; fi"
        $reuse=$false
        if($stagedExists -eq 'PRESENT'){
            $existingStage=Remote "timeout 180s sha256sum '$stage'"
            $reuse=$existingStage -match $prefix
        }elseif($stagedExists -ne 'ABSENT'){throw 'Invalid staging path; refusing upload'}
        if($reuse){Write-Host 'Reusing exact previously uploaded Native staging archive.'}
        else{Run-Native scp.exe @($Zip,"$($PublishConfig.remoteHost):$stage")}
        $staged=Remote "timeout 180s sha256sum '$stage' && timeout 240s unzip -t '$stage' >/dev/null && echo ZIP_OK"
        if($staged -notmatch $prefix -or $staged -notmatch 'ZIP_OK'){throw 'Remote stage hash or ZIP verification failed'}
        # BusyBox mv -nT supports the target filesystem; unlike hard links it
        # does not require link permission. Refuse an existing destination,
        # including a directory; verify the final hash even if mv skips a file.
        if($replaceExisting){
            # Explicit, receipt-bound correction of the same archive only.
            # Recheck the old hash immediately before replacement.
            $null=Remote "printf '%s\n' '$ReplacesSha  $stable' | timeout 180s sha256sum -c - && timeout 30s mv -fT '$stage' '$stable'"
        }else{
            $null=Remote "timeout 30s mv -nT '$stage' '$stable'"
        }
    }
    $published=Remote "timeout 180s sha256sum '$stable' && timeout 240s unzip -t '$stable' >/dev/null && echo ZIP_OK"
    if($published -notmatch $prefix -or $published -notmatch 'ZIP_OK'){throw 'Published Native archive verification failed'}
}

function Assert-Archive([string]$Zip){
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive=[IO.Compression.ZipFile]::OpenRead($Zip)
    try{
        if(@($archive.Entries | Where-Object {$_.Name -ieq 'AleraNative.exe' -or $_.Name -ieq 'alera-gpui-desktop.exe'}).Count){throw 'Final UI executable unexpectedly present in transfer kit'}
        foreach($entry in @('kit-manifest.json','sha256sums.json','link.rsp','finalize_native_windows.ps1','finalize.bat','finalize_with_portable_sdk.cmd','alera.exe')){
            if($null -eq $archive.GetEntry($entry)){throw "Missing package entry $entry"}
        }
        $reader=[IO.StreamReader]::new($archive.GetEntry('kit-manifest.json').Open())
        try{$m=$reader.ReadToEnd() | ConvertFrom-Json}finally{$reader.Dispose()}
        if($m.product -ne 'Alera Native' -or $m.sourceCommit -ne $SourceCommit -or $m.version -ne $version -or $m.architecture -ne 'x64' -or $m.requiresFinalLink -ne $true){throw 'Native manifest identity mismatch'}
        if($null -ne $m.PSObject.Properties['terminalCheckpointWorker']){
            if($m.terminalCheckpointWorker -ne 'alera-terminal-checkpoint.exe' -or $null -eq $archive.GetEntry('alera-terminal-checkpoint.exe')){throw 'Missing declared terminal checkpoint worker'}
        }
        $previewBase="gpui-"+$SourceCommit.Substring(0,12)+"-ghostty-1.0.2"
        $previewExpected=$version -in @($previewBase,($previewBase+'-default'))
        $expectedSelection=if($version -eq ($previewBase+'-default')){'default-preview'}else{'opt-in'}
        $hasGhostty=$null -ne $m.PSObject.Properties['ghosttyVt']
        $hasDll=$null -ne $archive.GetEntry('ghostty-vt.dll')
        if($previewExpected -ne $hasGhostty -or $previewExpected -ne $hasDll){throw 'Native preview backend identity mismatch'}
        if($previewExpected){
            Assert-GhosttyVtKitArchive $archive $m.ghosttyVt $expectedSelection
        }
    }finally{$archive.Dispose()}
}
function Get-VerifiedReceipt {
    if(-not (Test-Path -LiteralPath $receiptPath -PathType Leaf)){return $null}
    $r=[IO.File]::ReadAllText($receiptPath) | ConvertFrom-Json
    if($r.schemaVersion -ne 1 -or $r.sourceCommit -ne $SourceCommit -or $r.version -ne $version -or
        $r.attempt -notmatch '^attempt-[a-f0-9]{32}$' -or $r.sha256 -notmatch '^[a-f0-9]{64}$' -or $r.size -le 0 -or
        $r.relinkedSha256 -notmatch '^[a-fA-F0-9]{64}$' -or $r.relinkedSize -le 0){
        throw 'Invalid validated GPUI receipt; inspect rather than rebuilding or replacing it.'
    }
    $zip=Join-Path (Join-Path $releaseRoot $r.attempt) $name
    $item=Get-Item -LiteralPath $zip -ErrorAction Stop
    if($item.Length -ne [long]$r.size -or (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $r.sha256){throw 'Validated local archive hash mismatch.'}
    Assert-Archive $zip
    $replaces=$null
    $previous=$r.PSObject.Properties['replacesArchiveSha256']
    if($previous){
        $replaces=[string]$previous.Value
        if($replaces -notmatch '^[a-f0-9]{64}$' -or $replaces -eq $r.sha256){throw 'Invalid replacement digest in verified repair receipt.'}
    }
    return [pscustomobject]@{zip=$zip;size=$item.Length;sha256=$r.sha256;replacesArchiveSha256=$replaces}
}
if((Git-Text @('branch','--show-current')) -ne 'main'){throw 'Run from the local main checkout.'}
$main=Git-Text @('rev-parse','main')
if(-not $SourceCommit){$SourceCommit=$main}
$short=$SourceCommit.Substring(0,12)
$version="gpui-$short"
$name="AleraNative-Final-Link-Kit-$short.zip"
$ghosttyPreview=Get-GhosttyPreviewIdentity $SourceCommit $GhosttySdkArchive ([bool]$NoPublish) $ReplaceArchiveSha256 ([bool]$GhosttyDefaultPreview)
if($ghosttyPreview){
    $GhosttySdkArchive=$ghosttyPreview.archive
    $version=$ghosttyPreview.version
    $name=$ghosttyPreview.name
}
$shared=$null
if($SharedClassicArchive -or $SharedClassicSha256 -or $DesktopVersion){
    if(-not $NoPublish -or -not $SharedClassicArchive -or -not $SharedClassicSha256 -or $DesktopVersion -notmatch '^\d+\.\d+\.\d+\+\d+$'){throw 'Shared CLI requires verified Classic archive, exact desktop version, SHA-256 and build-only mode.'}
    $shared=Get-DesktopArchiveInfo $SharedClassicArchive $SourceCommit 'Classic' $DesktopVersion $SharedClassicSha256 -RequireCheckpointWorker
}
$cacheKey=if($shared){Get-DesktopSharedRuntimeKey $short $shared}else{$short}
if($ghosttyPreview){$cacheKey+=$ghosttyPreview.cacheSuffix}
$releaseRoot=Join-Path $repo ".worktrees\gpui-final-link-releases\$cacheKey"
$receiptPath=Join-Path $releaseRoot 'validated.json'
$hasReceipt=Test-Path -LiteralPath $receiptPath -PathType Leaf
if($ReplaceArchiveSha256 -and ($NoPublish -or -not $hasReceipt)){throw 'Replacement requires a validated repair receipt; never rebuild to replace an existing archive.'}
if($SourceCommit -ne $main){
    & git.exe -C $repo merge-base --is-ancestor $SourceCommit $main
    if($LASTEXITCODE -ne 0 -or (-not $hasReceipt -and -not $shared)){throw 'An older commit may only resume a verified local GPUI archive that belongs to main history.'}
}
$tools=@('tool/release/release_gpui_final_link.ps1','tool/release/export_native_link_inputs.ps1','tool/release/finalize_native_windows.ps1','tool/release/complete_native_link_kit.ps1','tool/release/finalize_native.bat','tool/release/finalize_native_with_portable_sdk.cmd','tool/release/desktop_final_link_artifacts.ps1','tool/release/local_publish_config.ps1','tool/release/ghostty_vt_windows_sdk.ps1')
if(Git-Text (@('status','--porcelain','--')+$tools)){throw 'Commit reviewed GPUI release tools before running.'}
if($Plan){
    [pscustomobject]@{sourceCommit=$SourceCommit;version=$version;archive=$name;hasValidatedArchive=$hasReceipt;backend=if($GhosttyDefaultPreview){'ghostty-default-preview'}elseif($ghosttyPreview){'ghostty-preview'}else{'alacritty'};mode=if($hasReceipt){'verify-existing'}elseif($NoPublish){'build-relink-local'}else{'build-relink-and-upload'}} | ConvertTo-Json
    return
}
if(-not $NoPublish){$PublishConfig=Get-ReleasePublishConfig -RepoRoot $repo}
# Share the original GPUI prototype's lock and target caches, never Classic's
# publication path. A managed process deadline bounds the entire operation.
$lockPath=Join-Path $repo 'build\gpui-final-link.lock'
if(-not (Test-Path -LiteralPath (Split-Path $lockPath -Parent))){New-Item -ItemType Directory -Path (Split-Path $lockPath -Parent) | Out-Null}
try{$lock=[IO.File]::Open($lockPath,[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)}
catch{throw 'Another GPUI final-link release is running; reattach to it rather than starting another.'}
try{
    $verified=Get-VerifiedReceipt
    if($ReplaceArchiveSha256 -and ($null -eq $verified -or $verified.replacesArchiveSha256 -ne $ReplaceArchiveSha256)){
        throw 'Explicit replacement digest does not match the validated repair receipt.'
    }
    if($null -ne $verified){
        Write-Host "Recovering validated archive $version without compilation or relinking."
    }else{
        if(-not $shared -and (Git-Text @('rev-parse','main')) -ne $SourceCommit){throw 'Main changed before build; preview again.'}
        $attempt='attempt-'+[guid]::NewGuid().ToString('N')
        $run=Join-Path $releaseRoot $attempt
        New-Item -ItemType Directory -Path $run -Force | Out-Null
        $tree=Join-Path $repo ('.worktrees\gpui-native-src-'+$short+'-'+$attempt.Substring(8,8))
        Write-Host "Native GPUI release: $version source=$SourceCommit"
        Run-Native git.exe @('-C',$repo,'worktree','add','--detach',$tree,$SourceCommit)
        $nativeTarget=Join-Path $repo 'build\gpui-final-link-native-target'
        $cliTarget=Join-Path $repo 'build\gpui-final-link-cli-target'
        if($ghosttyPreview){
            # Do not invalidate the normal production Native build cache.
            $nativeTarget=Join-Path $repo 'build\gpui-final-link-ghostty-native-target'
        }
        $nativeLog=Join-Path $run 'native-link.log'
        $cliLog=Join-Path $run 'cli-build.log'
        Push-Location $tree
        try{
            Write-Host '==> Compile optimized Windows x64 GPUI; retain actual linker inputs'
            $nativeArgs=@('+1.98.0','rustc','--manifest-path','desktop_gpui/Cargo.toml','--release','--locked','--bin','alera-gpui-desktop','--target','x86_64-pc-windows-msvc','--target-dir',$nativeTarget)
            $previousGhosttyLib=$env:GHOSTTY_VT_LIB_DIR
            try{
                if($ghosttyPreview){
                    $env:GHOSTTY_VT_LIB_DIR=New-GhosttyVtImportDirectory $GhosttySdkArchive (Join-Path $run 'ghostty-import')
                    $nativeArgs+=@('--features',$ghosttyPreview.feature)
                }
                Cargo-Logged ($nativeArgs+@('--','-C','save-temps','--print','link-args')) $nativeLog
            }finally{$env:GHOSTTY_VT_LIB_DIR=$previousGhosttyLib}
            $exe=Join-Path $nativeTarget 'x86_64-pc-windows-msvc\release\alera-gpui-desktop.exe'
            if(-not (Test-Path -LiteralPath $exe -PathType Leaf)){throw 'Missing compiled GPUI binary'}
            $importsGhostty=@(Get-NativePeImports $exe) -contains 'ghostty-vt.dll'
            if($importsGhostty -ne [bool]$ghosttyPreview){throw 'Compiled Native executable imports an unexpected backend'}
            if($shared){
                Write-Host '==> Reuse validated Classic Runtime CLI; skip duplicate Cargo build'
                $cli=Join-Path $run 'shared-alera.exe'
                Copy-DesktopSharedCli $shared $cli
                $checkpointWorker=Join-Path $run 'shared-alera-terminal-checkpoint.exe'
                Copy-DesktopSharedCheckpointWorker $shared $checkpointWorker
            }else{
                Write-Host '==> Compile matching Runtime CLI sidecar from the same source'
                # Native voice input requires the CPU baseline. Reuse the
                # installed Visual Studio CMake if it is not already on PATH.
                $oldPath=$env:PATH
                $oldGenerator=$env:CMAKE_GENERATOR
                try{
                    if(-not (Get-Command cmake.exe -ErrorAction SilentlyContinue)){
                        $vswhere=Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
                        if(-not (Test-Path -LiteralPath $vswhere)){throw 'CMake is required to compile the local Whisper sidecar'}
                        $vs=@(& $vswhere -latest -products '*' -format json | ConvertFrom-Json)
                        if($vs.Count -ne 1){throw 'Visual Studio CMake installation unavailable'}
                        $cmake=Join-Path $vs[0].installationPath 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin'
                        if(-not (Test-Path -LiteralPath (Join-Path $cmake 'cmake.exe'))){throw 'Visual Studio CMake missing'}
                        $env:PATH="$cmake;$env:PATH"
                        if(-not $env:CMAKE_GENERATOR){
                            if(([version]$vs[0].installationVersion).Major -eq 18){$env:CMAKE_GENERATOR='Visual Studio 18 2026'}
                            else{$env:CMAKE_GENERATOR='Visual Studio 17 2022'}
                        }
                    }
                    Cargo-Logged @('+1.98.0','build','--manifest-path','rust/Cargo.toml','-p','alera-cli','--bin','alera','--release','--locked','--features','local-whisper','--target','x86_64-pc-windows-msvc','--target-dir',$cliTarget) $cliLog
                }finally{$env:PATH=$oldPath;$env:CMAKE_GENERATOR=$oldGenerator}
                $cli=Join-Path $cliTarget 'x86_64-pc-windows-msvc\release\alera.exe'
                if(-not (Test-Path -LiteralPath $cli -PathType Leaf)){throw 'Missing CLI sidecar'}
                # Compile the same xterm core as Classic/mobile from the
                # pinned submodule, without building a Flutter frontend.
                Run-Native git.exe @('-C',$tree,'submodule','update','--init','--','third_party/xterm')
                $dart=(Get-Command dart -ErrorAction Stop).Source
                $package=Join-Path $tree 'tool\terminal_checkpoint_worker_package'
                Push-Location $package
                try{Run-Native $dart @('pub','get','--enforce-lockfile')}finally{Pop-Location}
                $checkpointWorker=Join-Path $run 'alera-terminal-checkpoint.exe'
                Run-Native $dart @('compile','exe',"--packages=$(Join-Path $package '.dart_tool\package_config.json')",(Join-Path $tree 'tool\terminal_checkpoint_worker.dart'),'-o',$checkpointWorker)
                if(-not (Test-Path -LiteralPath $checkpointWorker -PathType Leaf)){throw 'Missing terminal checkpoint worker'}
            }
            # A reused Classic executable must expose the same local-only
            # capability; do not publish an apparently enabled but inert UI.
            $probeText=@(& $cli native-local-dictation --probe --model whisper-base)
            if($LASTEXITCODE -ne 0){throw 'Matching local Whisper CLI capability probe failed'}
            $probe=($probeText -join [Environment]::NewLine) | ConvertFrom-Json
            if($probe.status -ne 'capabilities' -or $probe.available -ne $true){throw 'Matching Runtime CLI was built without local-whisper'}
        }finally{Pop-Location}
        Write-Host '==> Export genuine native Final-Link inputs, excluding compiled UI EXE'
        $kit=Join-Path $run 'kit'
        $ghosttyExport=@{}
        if($ghosttyPreview){$ghosttyExport.GhosttySdkArchive=$GhosttySdkArchive;$ghosttyExport.GhosttySelection=$ghosttyPreview.selection}
        & (Join-Path $PSScriptRoot 'export_native_link_inputs.ps1') @ghosttyExport -LinkLog $nativeLog -OriginalDirectory (Join-Path $tree 'desktop_gpui') -KitDirectory $kit -Version $version -SourceCommit $SourceCommit -CliExe $cli -CheckpointWorkerExe $checkpointWorker -ShortcutScript (Join-Path $tree 'tool\release\install_alera_native_toast_shortcut.ps1')
        $zip=Join-Path $run $name
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        Write-Host '==> Archive and extract independent verification copy'
        [IO.Compression.ZipFile]::CreateFromDirectory($kit,$zip,[IO.Compression.CompressionLevel]::Optimal,$false)
        Assert-Archive $zip
        $verify=Join-Path $run 'relink-verification'
        [IO.Compression.ZipFile]::ExtractToDirectory($zip,$verify)
        Write-Host '==> Relink solely from extracted archive with Microsoft x64 toolchain'
        $line=@(Get-Content -LiteralPath $nativeLog | Where-Object {$_ -match '^"[^"]*link\.exe" '})
        if($line.Count -ne 1){throw 'Expected one native linker invocation'}
        $tokens=[regex]::Matches($line[0],'"(?:[^"\\]|\\.)*"')
        $argv=[string[]](ConvertFrom-Json ('['+($tokens.Value -join ',')+']'))
        $link=$argv[0]
        $msvc=Split-Path (Split-Path (Split-Path (Split-Path $link -Parent) -Parent) -Parent) -Parent
        $sdk=Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\Lib'
        $sdkVersion=Get-ChildItem -LiteralPath $sdk -Directory | Where-Object {
            (Test-Path (Join-Path $_.FullName 'ucrt\x64\ucrt.lib')) -and (Test-Path (Join-Path $_.FullName 'um\x64\kernel32.lib'))
        } | Sort-Object {[version]$_.Name} -Descending | Select-Object -First 1
        if(-not $sdkVersion){throw 'No complete Windows x64 SDK library directory'}
        $env:LIB=(Join-Path $msvc 'lib\x64')+';'+(Join-Path $sdkVersion.FullName 'ucrt\x64')+';'+(Join-Path $sdkVersion.FullName 'um\x64')
        Write-Host "Verification SDK $($sdkVersion.Name)"
        $oldLinker=$env:ALERA_NATIVE_LINKER
        $oldPause=$env:ALERA_FINALIZER_NO_PAUSE
        $oldSdkRoot=$env:ALERA_WINDOWS_SDK_ROOT
        $oldSdkVersion=$env:ALERA_WINDOWS_SDK_VERSION
        try{
            $env:ALERA_NATIVE_LINKER=$link
            $env:ALERA_FINALIZER_NO_PAUSE='1'
            $env:ALERA_WINDOWS_SDK_ROOT=Split-Path (Split-Path $sdkVersion.FullName -Parent) -Parent
            $env:ALERA_WINDOWS_SDK_VERSION=$sdkVersion.Name
            Push-Location $verify
            try{
                Run-Native cmd.exe @('/d','/c','finalize_with_portable_sdk.cmd','verify')
                Run-Native cmd.exe @('/d','/c','finalize.bat')
            }finally{Pop-Location}
        }finally{
            $env:ALERA_NATIVE_LINKER=$oldLinker
            $env:ALERA_FINALIZER_NO_PAUSE=$oldPause
            $env:ALERA_WINDOWS_SDK_ROOT=$oldSdkRoot
            $env:ALERA_WINDOWS_SDK_VERSION=$oldSdkVersion
        }
        $relinked=Get-Item -LiteralPath (Join-Path $verify 'AleraNative.exe') -ErrorAction Stop
        if((@(Get-NativePeImports $relinked.FullName) -contains 'ghostty-vt.dll') -ne [bool]$ghosttyPreview){throw 'Relinked Native executable imports an unexpected backend'}
        $sha=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        $size=(Get-Item -LiteralPath $zip).Length
        [IO.File]::WriteAllText("$zip.sha256","$sha  $name"+[Environment]::NewLine,[Text.Encoding]::ASCII)
        $receipt=[pscustomobject]@{schemaVersion=1;sourceCommit=$SourceCommit;version=$version;attempt=$attempt;size=$size;sha256=$sha;relinkedSize=$relinked.Length;relinkedSha256=(Get-FileHash -LiteralPath $relinked.FullName -Algorithm SHA256).Hash}
        $temporary="$receiptPath.$PID.tmp"
        [IO.File]::WriteAllText($temporary,($receipt|ConvertTo-Json),$utf8)
        [IO.File]::Move($temporary,$receiptPath)
        Write-Host "GPUI_KIT_VERIFIED size=$size sha256=$sha name=$name"
        $verified=[pscustomobject]@{zip=$zip;size=$size;sha256=$sha}
    }
    if($shared){
        $native=Get-DesktopArchiveInfo $verified.zip $SourceCommit 'GPUI' $DesktopVersion $verified.sha256 -GhosttyPreview:([bool]$ghosttyPreview) -GhosttyDefaultPreview:$GhosttyDefaultPreview -RequireCheckpointWorker
        Assert-DesktopPair $shared $native
    }
    if($NoPublish){
        Write-Host "GPUI_LOCAL_ARTIFACT_OK $($verified.zip)"
        return
    }
    Write-Host '==> Publish only the separate versioned Native archive'
    $zip=$verified.zip
    $sha=$verified.sha256
    $size=$verified.size
    Publish-NativeArchive -Zip $zip -Name $name -Sha $sha -ReplacesSha $ReplaceArchiveSha256
    $state=Remote "timeout 10s docker inspect --format '{{.State.Status}}' $($PublishConfig.containerName)"
    if($state -ne 'running'){throw "Native archive published, but file-server state is $state; not restarting services"}
    $container=Remote "timeout 120s docker exec $($PublishConfig.containerName) sha256sum '$($PublishConfig.containerDirectory)/$name'"
    if($container -notmatch ('^'+[regex]::Escape($sha)+'\s')){throw 'Container-visible Native archive hash mismatch'}
    $login=Remote "curl -sS --max-time 10 -o /dev/null -w '%{http_code}' $($PublishConfig.healthBaseUrl)$($PublishConfig.loginRoute)"
    $download=Remote "curl -sS --max-time 10 -o /dev/null -w '%{http_code}' $($PublishConfig.healthBaseUrl)$($PublishConfig.downloadRoute)/$name"
    if($login -ne '200' -or $download -ne '302'){throw "File-server HTTP check failed: login=$login download=$download"}
    Write-Host "NATIVE_PUBLICATION_OK version=$version commit=$SourceCommit size=$size sha256=$sha ZIP_OK login=$login download=$download name=$name"
    Write-Host 'No Classic update, GitHub push/tag, or file-server restart performed.'
}finally{$lock.Dispose()}
