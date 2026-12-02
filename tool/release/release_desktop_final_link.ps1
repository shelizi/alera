[CmdletBinding()]
param([switch]$Plan,[switch]$DeferPrevious)
$ErrorActionPreference='Stop'
$arguments=@('-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'release_windows_final_link.ps1'),'-Both')
if($Plan){$arguments+='-Plan'}
if($DeferPrevious){$arguments+='-DeferPrevious'}
& powershell.exe @arguments
exit $LASTEXITCODE
