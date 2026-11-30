[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$LinkLog,
    [Parameter(Mandatory=$true)][string]$OriginalDirectory,
    [Parameter(Mandatory=$true)][string]$KitDirectory,
    [Parameter(Mandatory=$true)][string]$Version,
    [Parameter(Mandatory=$true)][string]$SourceCommit,
    [string]$CliExe,
    [string]$ShortcutScript
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if($SourceCommit -notmatch '^[0-9a-f]{40}$' -or $Version -notmatch '^[0-9A-Za-z][0-9A-Za-z._-]{0,63}$'){throw 'Invalid release identity'}
$origin=(Resolve-Path -LiteralPath $OriginalDirectory).Path
$kit=[IO.Path]::GetFullPath($KitDirectory)
if(Test-Path -LiteralPath $kit){throw 'Kit directory already exists'}
$utf8=[Text.UTF8Encoding]::new($false)
$line=@(Get-Content -LiteralPath $LinkLog | Where-Object {$_ -match '^"[^"]*link\.exe" '})
if($line.Count -ne 1){throw "Expected exactly one printed MSVC link invocation, found $($line.Count)"}
$tokens=[regex]::Matches($line[0],'"(?:[^"\\]|\\.)*"')
if(($tokens.Value -join ' ') -ne $line[0].Trim()){throw 'Unsupported Rust link argument format'}
$argv=[string[]](ConvertFrom-Json ('['+($tokens.Value -join ',')+']'))
if($argv.Count -lt 3 -or [IO.Path]::GetFileName($argv[0]) -ne 'link.exe'){throw 'Expected an MSVC link command'}
$linker=$argv[0]
New-Item -ItemType Directory -Path (Join-Path $kit 'inputs') -Force | Out-Null
$script:seq=0
$script:copied=@{}
$script:dirMap=@{}
function Resolve-Input([string]$Path){
    $candidate=if([IO.Path]::IsPathRooted($Path)){$Path}else{Join-Path $origin $Path}
    return (Resolve-Path -LiteralPath $candidate -ErrorAction Stop).Path
}
function Is-SystemLibPath([string]$Path){return $Path -match '(?i)[\\/](Microsoft Visual Studio|Windows Kits)[\\/]'}
function New-InputDir([string]$Prefix){
    $script:seq++
    $rel='inputs\'+$Prefix+$script:seq.ToString('D4')
    New-Item -ItemType Directory -Path (Join-Path $kit $rel) -Force | Out-Null
    return $rel
}
function Copy-Input([string]$Path){
    $src=Resolve-Input $Path
    if(-not (Test-Path -LiteralPath $src -PathType Leaf)){throw "Not an input file: $src"}
    if(Is-SystemLibPath $src){
        if([IO.Path]::GetExtension($src) -ne '.lib'){throw 'Unexpected SDK/VS input other than library'}
        return [IO.Path]::GetFileName($src)
    }
    if($script:copied.ContainsKey($src)){return $script:copied[$src]}
    $name=[IO.Path]::GetFileName($src)
    if($name -notmatch '^[a-zA-Z0-9_.+-]+$'){throw "Unsupported linker input filename: $name"}
    $rel=(New-InputDir 'f')+'\'+$name
    Copy-Item -LiteralPath $src -Destination (Join-Path $kit $rel)
    $script:copied[$src]=$rel
    return $rel
}
function Copy-LibDirectory([string]$Path){
    $src=Resolve-Input $Path
    if(Is-SystemLibPath $src){return ''}
    if($script:dirMap.ContainsKey($src)){return $script:dirMap[$src]}
    $rel=New-InputDir 'd'
    foreach($file in @(Get-ChildItem -LiteralPath $src -File | Where-Object {$_.Extension -in @('.lib','.a')})){
        if($file.Name -notmatch '^[a-zA-Z0-9_.+-]+$'){throw "Unsupported library filename: $($file.Name)"}
        Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $kit ($rel+'\'+$file.Name))
    }
    $script:dirMap[$src]=$rel
    return $rel
}
$rsp=[Collections.Generic.List[string]]::new()
$outCount=0
foreach($arg in $argv[1..($argv.Count-1)]){
    if($arg -match '(?i)^/OUT:'){$rsp.Add('/OUT:AleraNative.exe');$outCount++;continue}
    if($arg -match '(?i)^/(DEBUG(?::.*)?|PDB:.*|PDBALTPATH:.*|NATVIS:.*)$'){continue}
    if($arg -match '(?i)^/LIBPATH:(.+)$'){
        $dir=Copy-LibDirectory $Matches[1]
        if($dir){$rsp.Add('/LIBPATH:'+$dir)}
        continue
    }
    if($arg -match '(?i)^/(WHOLEARCHIVE|DEF|MANIFESTINPUT|MANIFESTFILE|IMPLIB):(.+)$'){
        $flag=$Matches[1];$value=$Matches[2]
        if($flag -in @('MANIFESTFILE','IMPLIB')){throw "Unexpected extra linker output: $flag"}
        if($value -match '^[a-zA-Z0-9_.+-]+$' -and $flag -eq 'WHOLEARCHIVE'){$rsp.Add($arg)}
        else{$rsp.Add('/'+$flag+':'+(Copy-Input $value))}
        continue
    }
    if($arg.StartsWith('@')){throw 'Nested response file not supported'}
    if(-not $arg.StartsWith('/') -and ($arg -match '[\\/]' -or [IO.Path]::IsPathRooted($arg))){$rsp.Add((Copy-Input $arg));continue}
    if($arg -match '[A-Za-z]:[\\/]|\\\\|[\r\n"]'){throw 'Unmapped machine-local linker argument'}
    $rsp.Add($arg)
}
if($outCount -ne 1 -or $script:copied.Count -lt 1){throw 'No unique executable output or compiled inputs'}
[IO.File]::WriteAllLines((Join-Path $kit 'link.rsp'),[string[]]@($rsp | ForEach-Object {'"'+$_+'"'}),[Text.Encoding]::ASCII)
if($CliExe){Copy-Item -LiteralPath $CliExe -Destination (Join-Path $kit 'alera.exe')}
if($ShortcutScript){Copy-Item -LiteralPath $ShortcutScript -Destination $kit}
$linkInfo=(Get-Item -LiteralPath $linker).VersionInfo
$linkVersion=[version]::new($linkInfo.FileMajorPart,$linkInfo.FileMinorPart,$linkInfo.FileBuildPart,$linkInfo.FilePrivatePart)
$m=@{schemaVersion=1;product='Alera Native';appId='dev.leynier.alera.native';architecture='x64';version=$Version;sourceCommit=$SourceCommit;channel='native-final-link-preview';executable='AleraNative.exe';requiresFinalLink=$true;rustToolchain='1.98.0';msvcLinkerVersion=$linkVersion.ToString();updateMode='manual-preview-only';sharedRuntimeHost=$true}
[IO.File]::WriteAllText((Join-Path $kit 'kit-manifest.json'),($m|ConvertTo-Json),$utf8)
& (Join-Path $PSScriptRoot 'complete_native_link_kit.ps1') -KitDirectory $kit
Write-Host "LINK_INPUTS_OK copied=$($script:copied.Count) version=$Version"
Write-Host "LINKER=$linker"
