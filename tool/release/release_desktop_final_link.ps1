[CmdletBinding()]
param([switch]$Plan)
$ErrorActionPreference='Stop'
$arguments=@('-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'release_windows_final_link.ps1'),'-Both')
if($Plan){$arguments+='-Plan'}
& powershell.exe @arguments
exit $LASTEXITCODE
