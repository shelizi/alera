# Shared, side-effect-free archive validation helpers for coordinated desktop releases.
function Get-DesktopZipEntries($Archive) {
    $entries=@{}
    foreach($entry in $Archive.Entries){
        $name=$entry.FullName.Replace('\','/')
        if($name -match '(^/|^[A-Za-z]:|(^|/)\.\.?(/|$)|[<>:"|?*\x00-\x1f]|//)'){throw "Unsafe ZIP entry: $name"}
        if($name.EndsWith('/')){continue}
        if(-not $name -or $entries.ContainsKey($name)){throw "Duplicate or empty ZIP entry: $name"}
        $entries[$name]=$entry
    }
    return $entries
}
function Read-DesktopZipJson($Entry){
    if($null -eq $Entry){throw 'Missing ZIP JSON entry'}
    $reader=[IO.StreamReader]::new($Entry.Open())
    try{return ($reader.ReadToEnd() | ConvertFrom-Json)}finally{$reader.Dispose()}
}
function Get-DesktopEntryHash($Entry){
    if($null -eq $Entry){throw 'Missing ZIP entry to hash'}
    $stream=$Entry.Open()
    try{return (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant()}finally{$stream.Dispose()}
}
function Get-DesktopArchiveInfo([string]$Zip,[string]$Commit,[string]$Edition,[string]$Version,[string]$ExpectedSha,[switch]$VerifyAll,[switch]$GhosttyPreview,[switch]$GhosttyDefaultPreview,[switch]$RequireCheckpointWorker){
    if($Commit -notmatch '^[a-f0-9]{40}$' -or $Edition -notin @('Classic','GPUI')){throw 'Invalid desktop archive identity'}
    if($GhosttyDefaultPreview -and -not $GhosttyPreview){throw 'Default Ghostty preview requires explicit preview validation'}
    if($GhosttyPreview -and $Edition -ne 'GPUI'){throw 'Ghostty preview only supports Native GPUI'}
    $file=Get-Item -LiteralPath $Zip -ErrorAction Stop
    $sha=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if($ExpectedSha -and ($ExpectedSha -notmatch '^[a-f0-9]{64}$' -or $sha -ne $ExpectedSha)){throw "$Edition archive SHA-256 mismatch"}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $a=[IO.Compression.ZipFile]::OpenRead($file.FullName)
    try{
        $entries=Get-DesktopZipEntries $a
        $m=Read-DesktopZipJson $entries['kit-manifest.json']
        if($m.sourceCommit -ne $Commit -or $m.architecture -ne 'x64'){throw "$Edition source or architecture mismatch"}
        if($Edition -eq 'Classic'){
            if($m.product -ne 'Alera' -or $m.version -ne $Version -or $m.outputExecutable -ne 'Alera.exe'){throw 'Classic manifest identity mismatch'}
            $cli='payload/resources/alera/alera.exe'
            $required=@('finalize_windows.ps1','finalize_with_portable_sdk.cmd','AleraFinal.vcxproj','payload/data/app.so','CHANGELOG.md',$cli,'sha256sums.json')
            $records=@(Read-DesktopZipJson $entries['sha256sums.json'])
            if($entries.ContainsKey('Alera.exe') -or $entries.ContainsKey('payload/Alera.exe')){throw 'Completed Classic UI executable in Final-Link archive'}
        }else{
            $expectedNativeVersion='gpui-'+$Commit.Substring(0,12)
            if($GhosttyPreview){$expectedNativeVersion+='-ghostty-1.0.2'}
            if($GhosttyDefaultPreview){$expectedNativeVersion+='-default'}
            if($m.product -ne 'Alera Native' -or $m.version -ne $expectedNativeVersion -or $m.requiresFinalLink -ne $true){throw 'GPUI manifest identity mismatch'}
            $hasGhostty=$null -ne $m.PSObject.Properties['ghosttyVt']
            if([bool]$GhosttyPreview -ne $hasGhostty -or [bool]$GhosttyPreview -ne $entries.ContainsKey('ghostty-vt.dll')){throw 'GPUI archive backend identity mismatch'}
            if($GhosttyPreview){
                # Only the explicit local preview caller may opt in. The
                # standard coordinated publisher still rejects preview kits.
                $selection=if($GhosttyDefaultPreview){'default-preview'}else{'opt-in'}
                Assert-GhosttyVtKitArchive $a $m.ghosttyVt $selection
            }
            $cli='alera.exe'
            $required=@('finalize.bat','finalize_with_portable_sdk.cmd','finalize_native_windows.ps1','link.rsp',$cli,'sha256sums.json')
            $records=@((Read-DesktopZipJson $entries['sha256sums.json']).files)
            if(@($entries.Keys | Where-Object {$_ -match '(?i)(^|/)(AleraNative|alera-gpui-desktop)\.exe$'}).Count){throw 'Completed GPUI UI executable in Final-Link archive'}
        }
        $worker=if($Edition -eq 'Classic'){'payload/resources/alera/alera-terminal-checkpoint.exe'}else{'alera-terminal-checkpoint.exe'}
        $hasWorker=$entries.ContainsKey($worker)
        if($RequireCheckpointWorker -or $hasWorker){$required+=@($worker)}
        foreach($r in $required){if(-not $entries.ContainsKey($r)){throw "$Edition ZIP missing $r"}}
        $seen=@{}
        foreach($record in $records){
            $path=([string]$record.path).Replace('\','/')
            if(-not $entries.ContainsKey($path) -or $seen.ContainsKey($path) -or $record.sha256 -notmatch '^[a-fA-F0-9]{64}$' -or $record.size -ne $entries[$path].Length){throw "$Edition invalid hash record $path"}
            $seen[$path]=$record
            if(($VerifyAll -or $path -eq $cli -or $path -eq $worker) -and (Get-DesktopEntryHash $entries[$path]) -ne $record.sha256){throw "$Edition entry hash mismatch: $path"}
        }
        foreach($path in $entries.Keys){
            if($path -ne 'sha256sums.json' -and -not $seen.ContainsKey($path)){throw "$Edition unmanifested ZIP entry: $path"}
        }
        if(-not $seen.ContainsKey($cli)){throw "$Edition CLI not covered by manifest"}
        if($hasWorker -and (-not $seen.ContainsKey($worker) -or $entries[$worker].Length -le 0)){throw "$Edition checkpoint worker not covered by manifest"}
        return [pscustomobject]@{edition=$Edition;zip=$file.FullName;sha256=$sha;size=$file.Length;sourceCommit=$Commit;version=$m.version;cliEntry=$cli;cliSha256=([string]$seen[$cli].sha256).ToLowerInvariant();cliSize=$entries[$cli].Length;workerEntry=if($hasWorker){$worker}else{$null};workerSha256=if($hasWorker){([string]$seen[$worker].sha256).ToLowerInvariant()}else{$null};workerSize=if($hasWorker){$entries[$worker].Length}else{0}}
    }finally{$a.Dispose()}
}
function Copy-DesktopSharedCli($Info,[string]$Destination){
    if(Test-Path -LiteralPath $Destination){throw 'Shared CLI output already exists'}
    $a=[IO.Compression.ZipFile]::OpenRead($Info.zip)
    try{
        $entries=Get-DesktopZipEntries $a
        $entry=$entries[$Info.cliEntry]
        if((Get-DesktopEntryHash $entry) -ne $Info.cliSha256){throw 'Shared CLI changed before extraction'}
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$Destination,$false)
    }finally{$a.Dispose()}
    if((Get-FileHash -LiteralPath $Destination -Algorithm SHA256).Hash -ne $Info.cliSha256){throw 'Extracted shared CLI hash mismatch'}
}
function Assert-DesktopPair($Classic,$Native){
    if($Classic.sourceCommit -ne $Native.sourceCommit -or $Classic.cliSha256 -ne $Native.cliSha256 -or $Classic.cliSize -ne $Native.cliSize){throw 'Both desktop editions must use identical CLI bytes from the same pinned source'}
    if($Classic.workerSha256 -ne $Native.workerSha256 -or $Classic.workerSize -ne $Native.workerSize){throw 'Both desktop editions must use identical terminal checkpoint worker bytes'}
}
function Copy-DesktopSharedCheckpointWorker($Info,[string]$Destination){
    if(-not $Info.workerEntry -or -not $Info.workerSha256){throw 'Verified Classic checkpoint worker missing'}
    if(Test-Path -LiteralPath $Destination){throw 'Shared checkpoint worker output already exists'}
    $a=[IO.Compression.ZipFile]::OpenRead($Info.zip)
    try{
        $entries=Get-DesktopZipEntries $a
        $entry=$entries[$Info.workerEntry]
        if((Get-DesktopEntryHash $entry) -ne $Info.workerSha256){throw 'Shared checkpoint worker changed before extraction'}
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$Destination,$false)
    }finally{$a.Dispose()}
    if((Get-FileHash -LiteralPath $Destination -Algorithm SHA256).Hash -ne $Info.workerSha256){throw 'Extracted checkpoint worker hash mismatch'}
}
function Get-DesktopSharedRuntimeKey([string]$Short,$Info){
    $key=$Short+'-dual-'+$Info.cliSha256.Substring(0,16)
    if($Info.workerSha256){$key+='-'+$Info.workerSha256.Substring(0,16)}
    return $key
}
function New-DesktopBundle([string]$Output,$Classic,$Native){
    Assert-DesktopPair $Classic $Native
    if(Test-Path -LiteralPath $Output){throw 'Bundle destination already exists'}
    $out=[IO.Compression.ZipFile]::Open($Output,[IO.Compression.ZipArchiveMode]::Create)
    try{
        foreach($info in @($Classic,$Native)){
            if((Get-FileHash -LiteralPath $info.zip -Algorithm SHA256).Hash -ne $info.sha256){throw 'Edition archive changed before bundle creation'}
            $src=[IO.Compression.ZipFile]::OpenRead($info.zip)
            try{
                $entries=Get-DesktopZipEntries $src
                foreach($name in @($entries.Keys | Sort-Object)){
                    $target=$out.CreateEntry(($info.edition+'/'+$name),[IO.Compression.CompressionLevel]::Optimal)
                    $input=$entries[$name].Open()
                    $outputStream=$target.Open()
                    try{$input.CopyTo($outputStream)}finally{$outputStream.Dispose();$input.Dispose()}
                }
            }finally{$src.Dispose()}
        }
        $manifest=[ordered]@{schemaVersion=1;product='Alera Desktop';architecture='x64';version=$Classic.version;sourceCommit=$Classic.sourceCommit;requiresFinalLink=$true;sharedCliSha256=$Classic.cliSha256;editions=@(
            [ordered]@{name='Classic';directory='Classic';version=$Classic.version;sourceArchiveSha256=$Classic.sha256;launcher='Classic/finalize_with_portable_sdk.cmd';cli='Classic/'+$Classic.cliEntry},
            [ordered]@{name='GPUI';directory='GPUI';version=$Native.version;sourceArchiveSha256=$Native.sha256;launcher='GPUI/finalize.bat';cli='GPUI/'+$Native.cliEntry}
        )}
        if($Classic.workerSha256){$manifest.sharedCheckpointWorkerSha256=$Classic.workerSha256}
        foreach($item in @(
            @{name='desktop-release.json';content=($manifest|ConvertTo-Json -Depth 8)},
            @{name='README.txt';content="Alera Desktop Final-Link Kit (Windows x64) version $($Classic.version). Extract the entire archive. Classic: open Classic\finalize_with_portable_sdk.cmd (portable SDK/v143). GPUI: open GPUI\finalize.bat (compatible MSVC x64/SDK). Each edition retains its own runtime layout and integrity manifest. Both contain the exact same CLI binary, built once. No completed UI executable is included. Both editions share the runtime host; do not send concurrent raw input to the same PTY."}
        )){
            $entry=$out.CreateEntry($item.name)
            $writer=[IO.StreamWriter]::new($entry.Open(),[Text.UTF8Encoding]::new($false))
            try{$writer.Write($item.content)}finally{$writer.Dispose()}
        }
    }finally{$out.Dispose()}
    return (Get-FileHash -LiteralPath $Output -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Assert-DesktopBundle([string]$Zip,$Classic,$Native,[string]$ExpectedSha){
    Assert-DesktopPair $Classic $Native
    if((Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash -ne $ExpectedSha){throw 'Bundle SHA-256 mismatch'}
    $a=[IO.Compression.ZipFile]::OpenRead($Zip)
    try{
        $entries=Get-DesktopZipEntries $a
        $m=Read-DesktopZipJson $entries['desktop-release.json']
        if($m.product -ne 'Alera Desktop' -or $m.sourceCommit -ne $Classic.sourceCommit -or $m.version -ne $Classic.version -or $m.sharedCliSha256 -ne $Classic.cliSha256 -or $m.requiresFinalLink -ne $true){throw 'Bundle manifest identity mismatch'}
        if($Classic.workerSha256 -and ($null -eq $m.PSObject.Properties['sharedCheckpointWorkerSha256'] -or $m.sharedCheckpointWorkerSha256 -ne $Classic.workerSha256)){throw 'Bundle checkpoint worker identity mismatch'}
        $expectedCount=2
        foreach($info in @($Classic,$Native)){
            $src=[IO.Compression.ZipFile]::OpenRead($info.zip)
            try{
                $original=Get-DesktopZipEntries $src
                $expectedCount+=$original.Count
                foreach($name in $original.Keys){
                    $dest=$entries[$info.edition+'/'+$name]
                    if($null -eq $dest -or $dest.Length -ne $original[$name].Length -or (Get-DesktopEntryHash $dest) -ne (Get-DesktopEntryHash $original[$name])){throw "Bundle differs from verified $($info.edition) input: $name"}
                }
            }finally{$src.Dispose()}
        }
        if($entries.Count -ne $expectedCount -or -not $entries.ContainsKey('README.txt')){throw 'Unexpected bundle entries'}
    }finally{$a.Dispose()}
}
