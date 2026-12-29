# Runs every step that has no result yet, one at a time, only with enough free memory.
$S=$PSScriptRoot; $b="$S\measure_rust_build.ps1"; $R='D:\c\bm'; $res="$R\results.txt"; if(-not(Test-Path $res)){''>$res}
$dbg=@{CARGO_PROFILE_DEV_DEBUG='line-tables-only'}; $lld=@{CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER='rust-lld.exe'}; $inc=@{CARGO_INCREMENTAL='1'}
$scc=@{RUSTC_WRAPPER=$env:SCCACHE_EXE;SCCACHE_DIR="$R\scc-cache"}
$sets=@{ base=@(); dbg=@($dbg); inc=@($inc); dbginc=@($dbg,$inc); lld=@($dbg,$lld); inclld=@($dbg,$inc,$lld); scc1=@($dbg,$scc); scc2=@($dbg,$scc) }
$from=@{ inc='base'; dbginc='dbg'; lld='dbg'; inclld='dbg' }
$steps=@('base first','dbg first')
foreach($round in 0,1,2){ foreach($n in 'base','dbg','inc','dbginc','lld','inclld'){ $steps+="$n build$round"; $steps+="$n test$round" } }
$steps+='scc1 first','scc2 first'
function Free { (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory/1MB }
foreach($s in $steps){ if(Select-String $res -SimpleMatch "[$s]" -Quiet){ continue }
  $n,$step=$s -split ' '
  while((Free) -lt 13){ Start-Sleep 20 }
  if($step -eq 'first'){ if(Test-Path "$R\$n"){ Remove-Item "$R\$n" -Recurse -Force } ; if($n -like 'scc*'){ & $scc.RUSTC_WRAPPER --stop-server *>$null } }
  elseif($from[$n] -and -not (Test-Path "$R\$n\copied")){ robocopy "$R\$($from[$n])" "$R\$n" /E /DCOPY:DAT /COPY:DAT /MT:4 /NFL /NDL /NJH /NJS /NP | Out-Null; 'x' > "$R\$n\copied" }
  $e=@{}; foreach($x in $sets[$n]){ foreach($k in $x.Keys){$e[$k]=$x[$k]} }
  $text='@{'+(($e.Keys | % { "$_='$($e[$_])'" }) -join ';')+'}'
  $arg= if($step -eq 'first'){'first'} else { $step -replace '\d','' }
  $out=pwsh -NoProfile -Command "& '$b' -Name $n -Target '$R\$n' -Steps $arg -Jobs 3 -Env $text" 2>&1 | Out-String
  "[$s] $($out.Trim() -replace '\r?\n',' | ')" | Tee-Object $res -Append
}
if(-not(Select-String $res -SimpleMatch '[stats]' -Quiet)){ $env:SCCACHE_DIR=$scc.SCCACHE_DIR; "[stats] "+((& $scc.RUSTC_WRAPPER --show-stats) -join "`n") | Tee-Object $res -Append; & $scc.RUSTC_WRAPPER --stop-server *>$null }
'PLAN DONE'
