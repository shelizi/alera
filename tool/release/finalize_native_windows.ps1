[CmdletBinding()]
param([switch]$VerifyOnly,[string]$Linker)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $PSScriptRoot).Path
$m=Get-Content -LiteralPath (Join-Path $root 'sha256sums.json') -Raw | ConvertFrom-Json
foreach($e in $m.files){
    $p=[IO.Path]::GetFullPath((Join-Path $root ([string]$e.path)))
    if(-not $p.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'Unsafe manifest path'}
    if(-not (Test-Path -LiteralPath $p -PathType Leaf)){throw "Missing input: $($e.path)"}
    if((Get-Item -LiteralPath $p).Length -ne [long]$e.size -or (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne $e.sha256){throw "Input hash mismatch: $($e.path)"}
}
Write-Host 'KIT_HASHES_OK'
if($VerifyOnly){return}
if(-not $Linker){$Linker=(Get-Command link.exe -ErrorAction Stop).Source}
$link=(Get-Item -LiteralPath $Linker).FullName
if((Get-Item -LiteralPath $link).VersionInfo.OriginalFilename -notmatch '(?i)^link\.exe$'){throw 'Use Microsoft link.exe from an x64 VS Developer Command Prompt or EWDK.'}
if(-not $env:LIB){throw 'LIB is not set. Open the x64 VS Developer Command Prompt or EWDK environment.'}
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
