# bench.ps1 -Name base -Target D:\c\bm\base -Steps first,build,test,test1 [-Env @{..}]
param([string]$Name,[string]$Target,[string[]]$Steps,[hashtable]$Env=@{},[string]$Tree='D:\alera-build\worktrees\rust-builds',[int]$Jobs=4)
$ErrorActionPreference='Stop'
if(-not ('JobRun' -as [type])){ Add-Type -TypeDefinition @'
using System;using System.Diagnostics;using System.Runtime.InteropServices;
public static class JobRun{
 [DllImport("kernel32",SetLastError=true)]static extern IntPtr CreateJobObjectW(IntPtr a,string n);
 [DllImport("kernel32",SetLastError=true)]static extern bool AssignProcessToJobObject(IntPtr j,IntPtr p);
 [DllImport("kernel32",SetLastError=true)]static extern bool QueryInformationJobObject(IntPtr j,int c,byte[] b,int l,IntPtr r);
 [DllImport("kernel32")]static extern IntPtr GetCurrentProcess();
 static IntPtr job;
 public static void Join(){job=CreateJobObjectW(IntPtr.Zero,null);if(!AssignProcessToJobObject(job,GetCurrentProcess()))throw new Exception("job "+Marshal.GetLastWin32Error());}
 public static double CpuSeconds(){var b=new byte[48];QueryInformationJobObject(job,1,b,48,IntPtr.Zero);return (BitConverter.ToInt64(b,0)+BitConverter.ToInt64(b,8))/1e7;}
 public static double PeakGB(){var b=new byte[144];QueryInformationJobObject(job,9,b,144,IntPtr.Zero);return BitConverter.ToInt64(b,136)/1073741824.0;}
}
'@ }
[JobRun]::Join()
$env:PATH=(($env:PATH -split ';' | % { $_.TrimEnd('\') } | ? { $_ } | Select-Object -Unique) -join ';')
$env:CARGO_TARGET_DIR=$Target; $env:CARGO_BUILD_JOBS="$Jobs"; $env:CARGO_INCREMENTAL='0'; $env:ALERA_TEST_ISOLATED_HOST='1'
foreach($k in $Env.Keys){ Set-Item "env:$k" $Env[$k] }
Set-Location "$Tree\rust"
$file="$Tree\rust\alera-cli\src\terminal_host\server\room_outline.rs"
$original=[IO.File]::ReadAllText($file)
$i=0
try{
 foreach($step in $Steps){
  if($step -ne 'first' -and $step -ne 'same'){ $i++; $stamp=[DateTime]::Now.Ticks
   $m=[regex]::Match($original,'(?m)^(\s*)(pub\(\S+\) )?(async )?fn [^;{]*\{\r?\n'); [IO.File]::WriteAllText($file,$original.Insert($m.Index+$m.Length,"std::hint::black_box(${stamp}u64);`n")) }
  $cmd= if($step -like 'test*'){ 'test -p alera-cli --bin alera --locked --features alera-cli/isolated-host-conformance -- frame_codec' } else { 'build -p alera-cli --locked' }
  $o=Get-CimInstance Win32_OperatingSystem; $load=(Get-CimInstance Win32_Processor).LoadPercentage; $free=$o.FreePhysicalMemory/1MB
  $c=[JobRun]::CpuSeconds(); $w=[Diagnostics.Stopwatch]::StartNew()
  $log="D:\c\bm\$Name.log"; cmd /c "cargo $cmd > $log 2>&1"; $code=$LASTEXITCODE
  "{0,-10} {1,-6} exit {2} {3,6:n0}s cpu {4,6:n0}s peak {5:n1}GB load {6}% free {7:n1}GB" -f $Name,$step,$code,$w.Elapsed.TotalSeconds,([JobRun]::CpuSeconds()-$c),[JobRun]::PeakGB(),$load,$free
  if($code){ Get-Content $log -Tail 5 }
 }
} finally { [IO.File]::WriteAllText($file,$original) }
"{0,-10} size {1:n1}GB" -f $Name,((Get-ChildItem $Target -Recurse -File | measure Length -Sum).Sum/1GB)
