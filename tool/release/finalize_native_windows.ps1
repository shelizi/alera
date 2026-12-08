[CmdletBinding()]
param([switch]$VerifyOnly,[string]$Linker,[string]$WindowsSdkRoot,[string]$WindowsSdkVersion)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
function Get-NativeFileVersion($Info){
    # FileVersion is localized display text and can include build suffixes.
    # The four numeric VS_FIXEDFILEINFO fields are stable and sortable.
    return [version]::new([int]$Info.FileMajorPart,[int]$Info.FileMinorPart,[int]$Info.FileBuildPart,[int]$Info.FilePrivatePart)
}
function ConvertFrom-NativeVersionText([string]$Value){
    if($Value -notmatch '^\s*(\d+\.\d+\.\d+\.\d+)(?:\s.*)?$'){throw 'Invalid recorded MSVC linker version in kit manifest.'}
    return [version]$Matches[1]
}
function Select-NativeLinker($Candidates,[version]$BuiltVersion){
    return ($Candidates | Sort-Object @{Expression={if($_.VersionInfo.FileMajorPart -eq $BuiltVersion.Major -and $_.VersionInfo.FileMinorPart -eq $BuiltVersion.Minor){0}else{1}}},@{Expression={Get-NativeFileVersion $_.VersionInfo};Descending=$true} | Select-Object -First 1)
}
function Resolve-NativeLinker([string]$ExplicitLinker,[string]$SdkRoot,[string]$SdkVersion){
    if(-not $ExplicitLinker){$ExplicitLinker=$env:ALERA_NATIVE_LINKER}
    if(-not $SdkRoot){$SdkRoot=$env:ALERA_WINDOWS_SDK_ROOT}
    if(-not $SdkVersion){$SdkVersion=$env:ALERA_WINDOWS_SDK_VERSION}
    $configured=@(Get-Command link.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
    $candidates=@()
    if($ExplicitLinker){
        if(-not (Test-Path -LiteralPath $ExplicitLinker -PathType Leaf)){throw 'Configured Microsoft linker was not found.'}
        $candidates=@((Get-Item -LiteralPath $ExplicitLinker))
    }else{
        foreach($p in $configured){
            if($p -match '(?i)\\(?:Hostx64|Hostx86|Hostarm64)\\x64\\link\.exe$'){$candidates+=@(Get-Item -LiteralPath $p)}
        }
        # vswhere finds installed Visual Studio and Build Tools, including
        # custom installation directories. EWDK may already be configured.
        $vswherePaths=@()
        foreach($root in @([Environment]::GetFolderPath('ProgramFilesX86'),[Environment]::GetFolderPath('ProgramFiles'))){
            if($root){$vswherePaths+=@(Join-Path $root 'Microsoft Visual Studio\Installer\vswhere.exe')}
        }
        $vswhere=@($vswherePaths | Where-Object {Test-Path -LiteralPath $_ -PathType Leaf} | Select-Object -First 1)
        if($vswhere.Count){
            $installs=@(& $vswhere[0] -all -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
            foreach($install in $installs){
                if(-not $install){continue}
                $msvc=Join-Path $install 'VC\Tools\MSVC'
                if(Test-Path -LiteralPath $msvc -PathType Container){
                    foreach($toolset in @(Get-ChildItem -LiteralPath $msvc -Directory)){
                        $p=Join-Path $toolset.FullName 'bin\Hostx64\x64\link.exe'
                        if(Test-Path -LiteralPath $p -PathType Leaf){$candidates+=@(Get-Item -LiteralPath $p)}
                    }
                }
            }
        }
    }
    $manifest=Get-Content -LiteralPath (Join-Path $rootDir 'kit-manifest.json') -Raw | ConvertFrom-Json
    $builtVersion=ConvertFrom-NativeVersionText $manifest.msvcLinkerVersion
    $eligible=@($candidates | Where-Object {$_.VersionInfo.OriginalFilename -match '(?i)^link\.exe$' -and $_.FullName -match '(?i)\\(?:Hostx64|Hostx86|Hostarm64)\\x64\\link\.exe$'} | Sort-Object FullName -Unique)
    if(-not $eligible.Count){throw 'No Microsoft x64 linker found. Install Visual Studio C++ Build Tools or open an x64 EWDK Developer Prompt; ALERA_NATIVE_LINKER may specify its full path.'}
    $linkerItem=Select-NativeLinker $eligible $builtVersion
    $link=$linkerItem.FullName
    $selectedVersion=Get-NativeFileVersion $linkerItem.VersionInfo
    if($selectedVersion.Major -ne $builtVersion.Major -or $selectedVersion.Minor -ne $builtVersion.Minor){
        Write-Warning "Selected linker $selectedVersion differs from build linker $builtVersion. Compatibility depends on the MSVC toolset."
    }
    # Only use a prepared x64 environment if it contains the exact selected
    # toolchain's libraries plus both SDK library families. Never pick a
    # non-Microsoft link.exe (for example Git coreutils).
    $msvcRoot=Split-Path (Split-Path (Split-Path (Split-Path $link -Parent) -Parent) -Parent) -Parent
    $vcLib=Join-Path $msvcRoot 'lib\x64'
    if(-not (Test-Path -LiteralPath (Join-Path $vcLib 'libcmt.lib') -PathType Leaf)){throw 'Selected Microsoft x64 linker lacks its matching VC libraries.'}
    $currentLibs=@($env:LIB -split ';' | Where-Object {$_})
    if(-not $SdkRoot -and -not $SdkVersion -and ($currentLibs -contains $vcLib)){
        $ucrt=@($currentLibs | Where-Object {Test-Path -LiteralPath (Join-Path $_ 'ucrt.lib') -PathType Leaf})
        $um=@($currentLibs | Where-Object {Test-Path -LiteralPath (Join-Path $_ 'kernel32.lib') -PathType Leaf})
        if($ucrt.Count -and $um.Count -and @($ucrt | Where-Object {$_ -match '(?i)\\x64\\?$'}).Count -and @($um | Where-Object {$_ -match '(?i)\\x64\\?$'}).Count){
            Write-Host "Microsoft x64 linker $selectedVersion (configured SDK environment)"
            return $link
        }
    }
    $roots=@()
    if($SdkRoot){$roots=@($SdkRoot)}
    else{
        if($env:WindowsSdkDir){$roots+=@($env:WindowsSdkDir)}
        $pf=[Environment]::GetFolderPath('ProgramFilesX86')
        if($pf){$roots+=@(Join-Path $pf 'Windows Kits\10')}
        $roots+=@('D:\Windows Kits\10')
    }
    $sdkCandidates=@()
    foreach($r in $roots){
        if(-not $r){continue}
        $libRoot=Join-Path $r 'Lib'
        if(-not (Test-Path -LiteralPath $libRoot -PathType Container)){continue}
        foreach($d in @(Get-ChildItem -LiteralPath $libRoot -Directory)){
            if($d.Name -notmatch '^\d+\.\d+\.\d+\.\d+$'){continue}
            if($SdkVersion -and $d.Name -ne $SdkVersion){continue}
            if((Test-Path -LiteralPath (Join-Path $d.FullName 'ucrt\x64\ucrt.lib') -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $d.FullName 'um\x64\kernel32.lib') -PathType Leaf)){
                $sdkCandidates+=@($d)
            }
        }
    }
    $sdk=$sdkCandidates | Sort-Object {[version]$_.Name} -Descending | Select-Object -First 1
    if(-not $sdk){throw 'No complete Windows x64 SDK found. Configure ALERA_WINDOWS_SDK_ROOT and optionally ALERA_WINDOWS_SDK_VERSION, or launch from the x64 EWDK environment.'}
    $env:LIB=$vcLib+';'+(Join-Path $sdk.FullName 'ucrt\x64')+';'+(Join-Path $sdk.FullName 'um\x64')
    Write-Host "Microsoft x64 linker $selectedVersion; Windows SDK $($sdk.Name)"
    return $link
}

$rootDir=(Resolve-Path -LiteralPath $PSScriptRoot).Path
$root=$rootDir
$m=Get-Content -LiteralPath (Join-Path $root 'sha256sums.json') -Raw | ConvertFrom-Json
foreach($e in $m.files){
    $p=[IO.Path]::GetFullPath((Join-Path $root ([string]$e.path)))
    if(-not $p.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'Unsafe manifest path'}
    if(-not (Test-Path -LiteralPath $p -PathType Leaf)){throw "Missing input: $($e.path)"}
    if((Get-Item -LiteralPath $p).Length -ne [long]$e.size -or (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne $e.sha256){throw "Input hash mismatch: $($e.path)"}
}
$kitMetadata=Get-Content -LiteralPath (Join-Path $root 'kit-manifest.json') -Raw | ConvertFrom-Json
if($null -ne $kitMetadata.PSObject.Properties['ghosttyVt']){
    foreach($file in @('ghostty-vt.dll','ghostty-vt.pdb','ghostty-vt-LICENSE.txt')){
        $records=@($m.files | Where-Object {$_.path -ceq $file})
        if($records.Count -ne 1){throw "Ghostty runtime is not covered by kit hashes: $file"}
    }
    if($kitMetadata.ghosttyVt.dllSha256 -ne ($m.files | Where-Object {$_.path -ceq 'ghostty-vt.dll'}).sha256){throw 'Ghostty DLL manifest mismatch'}
}
Write-Host 'KIT_HASHES_OK'
if($VerifyOnly){return}
$link=Resolve-NativeLinker $Linker $WindowsSdkRoot $WindowsSdkVersion
$out=Join-Path $root 'AleraNative.exe'
if(Test-Path -LiteralPath $out){throw 'AleraNative.exe already exists. Extract a fresh kit to relink.'}
Push-Location $root
try{
    & $link '@link.rsp'
    if($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $out -PathType Leaf)){throw "Native final link failed: $LASTEXITCODE"}
    $reader=[IO.BinaryReader]::new([IO.File]::OpenRead($out))
    try{
        if($reader.ReadUInt16() -ne 0x5a4d){throw 'Not a PE executable'}
        $reader.BaseStream.Position=0x3c
        $reader.BaseStream.Position=$reader.ReadInt32()
        if($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664){throw 'Expected x64 PE executable'}
    }finally{$reader.Dispose()}
    Write-Host ('NATIVE_RELINK_OK '+(Get-Item -LiteralPath $out).Length+' bytes SHA256='+ (Get-FileHash -LiteralPath $out -Algorithm SHA256).Hash)
}finally{Pop-Location}
