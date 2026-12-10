[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$GhosttySdkArchive,
    [Parameter(Mandatory=$true)][string]$CliExe,
    [Parameter(Mandatory=$true)][string]$FixtureDirectory,
    [switch]$DefaultPreview
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'ghostty_vt_windows_sdk.ps1')
. (Join-Path $PSScriptRoot 'desktop_final_link_artifacts.ps1')
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$fixture=[IO.Path]::GetFullPath((Join-Path $repo $FixtureDirectory))
$base=[IO.Path]::GetFullPath((Join-Path $repo 'desktop_gpui\target'))
if(-not $fixture.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $fixture)){
    throw 'Use a new fixture under desktop_gpui/target'
}
$cli=(Resolve-Path -LiteralPath $CliExe).Path
$archive=Resolve-GhosttyVtArchive $GhosttySdkArchive
[void][IO.Directory]::CreateDirectory($fixture)
$checks=0
function Check($ok,[string]$message){if(-not $ok){throw "FAIL: $message"};$script:checks++;Write-Host "PASS: $message"}
function Reject([scriptblock]$action,[string]$message){$failed=$false;try{& $action | Out-Null}catch{$failed=$true};Check $failed $message}
$SourceCommit='a'*40
Check ($null -eq (Get-GhosttyPreviewIdentity $SourceCommit '' $false '')) 'ordinary build keeps its existing identity'
Reject {Get-GhosttyPreviewIdentity $SourceCommit $archive $false ''} 'Ghostty preview refuses publication'
Reject {Get-GhosttyPreviewIdentity $SourceCommit $archive $true ('b'*64)} 'Ghostty preview refuses replacement'
Reject {Get-GhosttyPreviewIdentity $SourceCommit $cli $true ''} 'Ghostty preview rejects unrelated SDK archive'
Reject {Get-GhosttyPreviewIdentity $SourceCommit '' $true '' $true} 'default preview requires SDK'
Reject {Get-GhosttyPreviewIdentity $SourceCommit $archive $false '' $true} 'default preview refuses publication'
$identity=Get-GhosttyPreviewIdentity $SourceCommit $archive $true '' ([bool]$DefaultPreview)
$version=$identity.version
$suffix=if($DefaultPreview){'-default'}else{''}
$selection=if($DefaultPreview){'default-preview'}else{'opt-in'}
$feature=if($DefaultPreview){'ghostty-vt-default-preview'}else{'ghostty-vt-experiment'}
Check ($version -eq ('gpui-aaaaaaaaaaaa-ghostty-1.0.2'+$suffix) -and $identity.name -eq ('AleraNative-Ghostty-Final-Link-Kit-aaaaaaaaaaaa-1.0.2'+$suffix+'.zip')) 'preview artifact identity is separate'
Check ($identity.cacheSuffix -eq ('-ghostty-1.0.2-f16ec4c167631e7f'+$suffix)) 'preview receipt cache includes exact SDK identity and startup mode'
Check ($identity.selection -eq $selection -and $identity.feature -eq $feature) 'startup feature matches preview identity'
$import=New-GhosttyVtImportDirectory $archive (Join-Path $fixture 'import')
Check (@(Get-ChildItem -LiteralPath $import -File).Count -eq 1) 'private build input contains only the pinned import library'
Assert-GhosttyVtMember (Join-Path $import 'ghostty-vt.lib') ($script:GhosttyVtMembers | Where-Object {$_.name -eq 'ghostty-vt.lib'})
Check $true 'import library hash verified'
Reject {New-GhosttyVtImportDirectory $archive $import} 'existing import directory is never overwritten'
$oldPath=$env:PATH
try{
    $env:PATH=($env:PATH -split ';' | Where-Object {$_ -notlike '*ghostty-sdk*'}) -join ';'
    $probeExe=Join-Path $fixture 'link-probe.exe'
    $log=Join-Path $fixture 'native-link.log'
    & rustc --edition=2021 --crate-name ghostty_vt_link_probe --print link-args -C save-temps -L "native=$import" (Join-Path $PSScriptRoot 'fixtures\ghostty_vt_link_probe.rs') -o $probeExe | Set-Content -LiteralPath $log -Encoding utf8
    if($LASTEXITCODE -ne 0){throw 'Ghostty native link fixture compile failed'}
    Check (@(Get-NativePeImports $probeExe) -contains 'ghostty-vt.dll') 'compiled fixture really imports Ghostty'
    $kit=Join-Path $fixture 'kit'
    & (Join-Path $PSScriptRoot 'export_native_link_inputs.ps1') -LinkLog $log -OriginalDirectory $repo -KitDirectory $kit -Version $version -SourceCommit $SourceCommit -CliExe $cli -GhosttySdkArchive $archive -GhosttySelection $selection
    $zip=Join-Path $fixture $identity.name
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($kit,$zip,[IO.Compression.CompressionLevel]::Optimal,$false)
    $tokens=$null;$errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'release_gpui_final_link.ps1'),[ref]$tokens,[ref]$errors)
    Check ($errors.Count -eq 0) 'real production builder parses'
    $fn=$ast.Find({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Assert-Archive'},$true)
    . ([scriptblock]::Create($fn.Extent.Text))
    Assert-Archive $zip
    Check $true 'actual production archive validator accepts pinned preview'
    $sha=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $info=Get-DesktopArchiveInfo $zip $SourceCommit 'GPUI' 'fixture' $sha -VerifyAll -GhosttyPreview -GhosttyDefaultPreview:$DefaultPreview
    Check ($info.cliSha256 -eq (Get-FileHash -LiteralPath $cli -Algorithm SHA256).Hash.ToLowerInvariant()) 'verified shared CLI bytes survive preview packing'
    Reject {Get-DesktopArchiveInfo $zip $SourceCommit 'GPUI' 'fixture' $sha -VerifyAll} 'normal coordinated release rejects Ghostty preview'
    Reject {Get-DesktopArchiveInfo $zip $SourceCommit 'GPUI' 'fixture' $sha -VerifyAll -GhosttyPreview -GhosttyDefaultPreview:(!$DefaultPreview)} 'other Ghostty startup mode cannot reuse this kit'
    $manifest=Get-Content -LiteralPath (Join-Path $kit 'kit-manifest.json') -Raw | ConvertFrom-Json
    Check ($manifest.ghosttyVt.selection -eq $selection) 'manifest records startup selection'
    $bad=Join-Path $fixture 'missing-dll.zip'
    Copy-Item -LiteralPath $zip -Destination $bad
    $z=[IO.Compression.ZipFile]::Open($bad,[IO.Compression.ZipArchiveMode]::Update)
    try{$z.GetEntry('ghostty-vt.dll').Delete()}finally{$z.Dispose()}
    Reject {Assert-Archive $bad} 'production validator rejects missing DLL'
    $bad=Join-Path $fixture 'wrong-dll.zip'
    Copy-Item -LiteralPath $zip -Destination $bad
    $z=[IO.Compression.ZipFile]::Open($bad,[IO.Compression.ZipArchiveMode]::Update)
    try{
        $z.GetEntry('ghostty-vt.dll').Delete()
        $entry=$z.CreateEntry('ghostty-vt.dll')
        $stream=$entry.Open()
        try{$stream.WriteByte(0)}finally{$stream.Dispose()}
    }finally{$z.Dispose()}
    Reject {Assert-Archive $bad} 'production validator rejects wrong DLL bytes'
    $extract=Join-Path $fixture 'relink'
    [IO.Compression.ZipFile]::ExtractToDirectory($zip,$extract)
    & (Join-Path $extract 'finalize_native_windows.ps1') -VerifyOnly
    & (Join-Path $extract 'finalize_native_windows.ps1')
    $relinked=Join-Path $extract 'AleraNative.exe'
    Check (@(Get-NativePeImports $relinked) -contains 'ghostty-vt.dll') 'relinked preview imports Ghostty'
    $result=@(& $relinked)
    Check ($LASTEXITCODE -eq 0 -and $result -contains 'GHOSTTY_FINAL_LINK_FIXTURE_OK 1.0.2') 'relinked fixture loads bundled DLL without SDK PATH'
}finally{$env:PATH=$oldPath}
Write-Host "PASS: $checks Ghostty preview checks; local fixture only, no publishing"
