[CmdletBinding()]
param(
    [string]$FlutterPath,
    [string]$CargoScratchDirectory,
    [switch]$NoSccache,
    [switch]$CheckOnly,
    [switch]$CheckpointWorkerOnly,
    # Full local Release only, not the Final-Link publishing workflow.
    [switch]$NinjaLocalRelease
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform(
    [System.Runtime.InteropServices.OSPlatform]::Windows
)) {
    throw 'This script only supports Windows.'
}

$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$requiredRustToolchain = '1.98.0'

# WebView2 comes in as MSBuild .targets files of NuGet packages. Only the Visual
# Studio generator can import them, so a Ninja build of the runner cannot link.
$generatedPlugins = Join-Path $repoRoot 'windows\flutter\generated_plugins.cmake'
if ($NinjaLocalRelease -and (Test-Path -LiteralPath $generatedPlugins -PathType Leaf) -and
    (Select-String -LiteralPath $generatedPlugins -SimpleMatch 'webview_all_windows' -Quiet)) {
    throw '-NinjaLocalRelease cannot build this tree: the webview_all_windows plugin links WebView2 through MSBuild .targets files, which only the Visual Studio generator reads. Run the script without -NinjaLocalRelease.'
}

function Write-Step([string]$Message) {
    Write-Host "`n==> $Message" -ForegroundColor Cyan
}

function Get-EnvironmentValue([string]$Name) {
    $item = Get-Item -LiteralPath "Env:$Name" -ErrorAction SilentlyContinue
    if ($null -eq $item) {
        return $null
    }
    return [string]$item.Value
}

function Restore-EnvironmentValue([string]$Name, [string]$Value) {
    if ($null -eq $Value) {
        Remove-Item -LiteralPath "Env:$Name" -ErrorAction SilentlyContinue
    }
    else {
        Set-Item -LiteralPath "Env:$Name" -Value $Value
    }
}

function Resolve-FlutterExecutable {
    if ($FlutterPath) {
        return (Resolve-Path -LiteralPath $FlutterPath -ErrorAction Stop).Path
    }

    $localFlutter = Join-Path $repoRoot '.tools\flutter\bin\flutter.bat'
    if (Test-Path -LiteralPath $localFlutter -PathType Leaf) {
        return (Resolve-Path -LiteralPath $localFlutter).Path
    }

    $flutter = Get-Command flutter -ErrorAction SilentlyContinue
    if ($null -eq $flutter) {
        throw 'Flutter was not found. Pass -FlutterPath or add Flutter to PATH.'
    }
    return $flutter.Source
}

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $false)][string[]]$Arguments = @()
    )

    & $FilePath @Arguments
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        throw "Command failed with exit code ${exitCode}: $FilePath $($Arguments -join ' ')"
    }
}

function Resolve-CMakeExecutable {
    $cmake = Get-Command cmake.exe -ErrorAction SilentlyContinue
    if ($null -ne $cmake) {
        return $cmake.Source
    }

    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
        $installations = @(& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
        foreach ($installation in $installations) {
            $candidate = Join-Path ([string]$installation).Trim() 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                return (Resolve-Path -LiteralPath $candidate).Path
            }
        }
    }

    throw 'cmake.exe was not found. Install the Visual Studio C++ desktop workload.'
}

function Get-CMakeCacheValue([string]$CachePath, [string]$Key) {
    if (-not (Test-Path -LiteralPath $CachePath -PathType Leaf)) {
        return $null
    }

    $line = Get-Content -LiteralPath $CachePath |
        Where-Object { $_ -match "^$([regex]::Escape($Key)):[^=]+=.*$" } |
        Select-Object -First 1
    if ($null -eq $line) {
        return $null
    }
    return (($line -split '=', 2)[1]).Trim()
}

function Ensure-ReleaseCMakeConfiguration {
    $cmakeBuildDirectory = Join-Path $repoRoot 'build\windows\x64'
    $cachePath = Join-Path $cmakeBuildDirectory 'CMakeCache.txt'
    if (-not (Test-Path -LiteralPath $cachePath -PathType Leaf)) {
        return
    }

    $generator = Get-CMakeCacheValue $cachePath 'CMAKE_GENERATOR'
    if ([string]::IsNullOrWhiteSpace($generator)) {
        throw "Could not read CMAKE_GENERATOR from $cachePath"
    }
    $platform = Get-CMakeCacheValue $cachePath 'CMAKE_GENERATOR_PLATFORM'
    if ([string]::IsNullOrWhiteSpace($platform) -and $generator -like 'Visual Studio*') {
        $platform = 'x64'
    }

    Write-Step "Ensuring Release CMake configuration ($generator)"
    $cmake = Resolve-CMakeExecutable
    $arguments = @('-S', (Join-Path $repoRoot 'windows'), '-B', $cmakeBuildDirectory, '-G', $generator)
    if (-not [string]::IsNullOrWhiteSpace($platform)) {
        $arguments += @('-A', $platform)
    }
    Invoke-Checked -FilePath $cmake -Arguments $arguments

    $releaseProject = Join-Path $cmakeBuildDirectory 'runner\Alera.vcxproj'
    if (-not (Test-Path -LiteralPath $releaseProject -PathType Leaf)) {
        throw "Release CMake configuration did not generate $releaseProject. Check ALERA_FLAVOR and rerun."
    }
}

function Assert-ReleaseInstallManifest([string]$BuildDirectory = (Join-Path $repoRoot 'build\windows\x64')) {
    $manifestPath = Join-Path $BuildDirectory 'cmake_install.cmake'
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
        throw "CMake install manifest was not generated: $manifestPath"
    }

    $manifest = Get-Content -LiteralPath $manifestPath -Raw
    if ($manifest -notmatch 'runner[/\\]Release[/\\]Alera\.exe') {
        throw 'The active CMake install target is not the Windows Release Alera.exe.'
    }
    if ($manifest -match 'runner[/\\]Release[/\\]alera-dev\.exe') {
        throw 'The active CMake install target still points at alera-dev.exe.'
    }
}

function Build-NinjaLocalRelease([string]$Flutter, [string]$NinjaPath, [string]$ClassicRevision) {
    if ($env:ALERA_E2E_DESKTOP -eq '1' -or $env:ALERA_E2E_REUSE_CLI -eq '1' -or
        $env:ALERA_TEST_ISOLATED_HOST -eq '1') {
        throw 'Refusing a local production build with isolated-test switches.'
    }
    $buildDirectory = Join-Path $repoRoot 'build\windows\production-ninja'
    $generated = Join-Path $repoRoot 'windows\flutter\ephemeral\generated_config.cmake'
    $start = [DateTime]::UtcNow
    $configLog = Join-Path $repoRoot 'build\windows-release-ninja-config.log'
    Write-Step 'Generating pinned Flutter production configuration'
    # Flutter still invokes VS in config-only mode. Accept only the known
    # FileTracker failure and only if fresh production config was generated.
    & $Flutter build windows --release --config-only '--dart-define=ALERA_FLAVOR=release' 2>&1 |
        Tee-Object -FilePath $configLog | Out-Host
    $configExit = $LASTEXITCODE
    if (!(Test-Path -LiteralPath $generated -PathType Leaf) -or
        (Get-Item -LiteralPath $generated).LastWriteTimeUtc -lt $start.AddSeconds(-2)) {
        throw 'Flutter did not produce a fresh production configuration.'
    }
    $config = Get-Content -LiteralPath $generated -Raw
    $match = [regex]::Match($config, 'DART_DEFINES=([^"\r\n]+)')
    if (!$match.Success) { throw 'Flutter configuration has no Dart defines.' }
    $defines = @($match.Groups[1].Value.Split(',') | ForEach-Object {
        [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_))
    })
    if ('ALERA_FLAVOR=release' -notin $defines -or
        @($defines | Where-Object { $_ -match '^ALERA_E2E_' }).Count -ne 0) {
        throw 'Flutter configuration is not production Release.'
    }
    $flutterRoot = [IO.Path]::GetFullPath((Split-Path -Parent (Split-Path -Parent $Flutter)))
    $rootMatch = [regex]::Match($config, 'file\(TO_CMAKE_PATH "([^"]+)" FLUTTER_ROOT\)')
    $generatedRoot = if ($rootMatch.Success) {
        [IO.Path]::GetFullPath($rootMatch.Groups[1].Value.Replace('\\','\'))
    } else { '' }
    if ($generatedRoot -ne $flutterRoot -or
        $env:FLUTTER_PREBUILT_ENGINE_VERSION -ne $ClassicRevision) {
        throw 'Generated Flutter SDK does not match the validated revision.'
    }
    if ($configExit -ne 0) {
        $configureLog = Join-Path $repoRoot 'build\windows\x64\CMakeFiles\CMakeConfigureLog.yaml'
        $frontend = Get-Content -LiteralPath $configLog -Raw
        $diagnostic = if (Test-Path -LiteralPath $configureLog) {
            Get-Content -LiteralPath $configureLog -Raw
        } else { '' }
        if ($frontend -notmatch 'No CMAKE_CXX_COMPILER|compiler identification is unknown|Unable to generate build files' -or
            $diagnostic -notmatch 'MSB4018|FileTracker') {
            throw "Flutter configuration failed for an unrelated reason: $configExit"
        }
        Write-Host 'Verified fresh production config; using Ninja for the broken MSBuild compiler probe.'
    }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs = @(& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
    if ($LASTEXITCODE -ne 0 -or $vs.Count -eq 0) { throw 'MSVC x64 installation not found.' }
    $vcvars = Join-Path ([string]$vs[0]).Trim() 'VC\Auxiliary\Build\vcvars64.bat'
    if (!(Test-Path -LiteralPath $vcvars -PathType Leaf)) { throw 'MSVC developer environment not found.' }
    $vcEnvironment = @(& cmd.exe /d /c ('call "' + $vcvars + '" >nul && set'))
    if ($LASTEXITCODE -ne 0) { throw 'MSVC developer environment initialization failed.' }
    foreach ($line in $vcEnvironment) {
        $separator = $line.IndexOf('=')
        if ($separator -gt 0) {
            $key = $line.Substring(0, $separator)
            if ($key -match '^(PATH|INCLUDE|LIB|LIBPATH|VC.*|VS.*|WindowsSDK.*|WindowsSdk.*|UniversalCRT.*|UCRT.*|ExtensionSdkDir|Framework.*|DevEnvDir|VisualStudioVersion)$') {
                [Environment]::SetEnvironmentVariable($key, $line.Substring($separator + 1), 'Process')
            }
        }
    }
    if (!(Get-Command cl.exe -ErrorAction SilentlyContinue)) { throw 'MSVC cl.exe unavailable after environment setup.' }
    # Cargokit invokes Dart through FLUTTER_ROOT, which Flutter normally
    # exports when it launches CMake itself. Keep the exact validated SDK.
    $env:FLUTTER_ROOT = $flutterRoot
    $cmake = Resolve-CMakeExecutable
    Write-Step 'Building full production Release with MSVC and Ninja'
    Invoke-Checked $cmake @('-S', (Join-Path $repoRoot 'windows'), '-B', $buildDirectory,
        '-G', 'Ninja Multi-Config', '-DFLUTTER_TARGET_PLATFORM=windows-x64', "-DCMAKE_MAKE_PROGRAM=$NinjaPath") | Out-Host
    Assert-ReleaseInstallManifest $buildDirectory
    $release = Join-Path $buildDirectory 'runner\Release'
    Assert-FileAvailable (Join-Path $release 'Alera.exe')
    Assert-FileAvailable (Join-Path $release 'resources\alera\alera.exe')
    Invoke-Checked $cmake @('--build', $buildDirectory, '--config', 'Release', '--parallel', '4') | Out-Host
    Invoke-Checked $cmake @('--install', $buildDirectory, '--config', 'Release') | Out-Host
    Assert-ReleaseInstallManifest $buildDirectory
    foreach ($file in @('Alera.exe','data\app.so','alera_native.dll','code_forge.dll','flutter_windows.dll','resources\alera\alera.exe','resources\alera\alera-terminal-checkpoint.exe')) {
        if (!(Test-Path -LiteralPath (Join-Path $release $file) -PathType Leaf)) {
            throw "Incomplete full production Release: $file"
        }
    }
    $appText = [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes((Join-Path $release 'Alera.exe')))
    if (!$appText.Contains('dev.leynier.alera') -or $appText.Contains('dev.leynier.alera.rope-save-e2e') -or
        $appText.Contains('dev.leynier.alera.dev')) {
        throw 'Unexpected production App ID.'
    }
    Write-Host "LOCAL_NINJA_RELEASE_READY=$release"
    return $release
}

function Assert-FileAvailable([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return
    }

    $stream = $null
    try {
        $stream = [System.IO.File]::Open(
            $Path,
            [System.IO.FileMode]::Open,
            [System.IO.FileAccess]::ReadWrite,
            [System.IO.FileShare]::None
        )
    }
    catch {
        throw "Build output is in use: $Path. Close Alera and its runtime host before rebuilding."
    }
    finally {
        if ($null -ne $stream) {
            $stream.Dispose()
        }
    }
}

# Isolated build/install smoke: validates the very same CMake helper
# target used in the desktop release, without touching a running Alera.
if ($CheckpointWorkerOnly) {
    if ($CheckOnly) { throw 'Choose either CheckOnly or CheckpointWorkerOnly.' }
    $flutter = Resolve-FlutterExecutable
    $flutterRoot = Split-Path -Parent (Split-Path -Parent $flutter)
    $cmake = Resolve-CMakeExecutable
    $smoke = Join-Path $repoRoot 'build\checkpoint-worker-release-smoke'
    $source = Join-Path $repoRoot 'tool\release\tests\terminal_checkpoint_worker'
    $prefix = Join-Path $smoke 'install'
    $sdk = $flutterRoot.Replace('\','/')
    Invoke-Checked $cmake @('-S', $source, '-B', $smoke, "-DALERA_FLUTTER_ROOT=$sdk")
    Invoke-Checked $cmake @('--build', $smoke, '--config', 'Release', '--target', 'alera_terminal_checkpoint_worker')
    Invoke-Checked $cmake @('--install', $smoke, '--config', 'Release', '--prefix', $prefix)
    $worker = Join-Path $prefix 'resources\alera\alera-terminal-checkpoint.exe'
    $dart = Join-Path $flutterRoot 'bin\cache\dart-sdk\bin\dart.exe'
    Invoke-Checked $dart @("--packages=$(Join-Path $repoRoot '.dart_tool\package_config.json')", (Join-Path $repoRoot 'tool\test_terminal_checkpoint_worker.dart'), $worker)
    Write-Host "CHECKPOINT_RELEASE_INSTALL_OK $((Get-FileHash -LiteralPath $worker -Algorithm SHA256).Hash)"
    return
}

if ($env:CI -ne 'true') {
    $prepareStorage = Join-Path $repoRoot 'tool\development\prepare_windows_build_storage.ps1'
    if ([string]::IsNullOrWhiteSpace($CargoScratchDirectory)) {
        & $prepareStorage -RepoRoot $repoRoot -CheckOnly:$CheckOnly
        $CargoScratchDirectory = $env:ALERA_CARGOKIT_TEMP_DIR
    }
    else {
        & $prepareStorage -RepoRoot $repoRoot -CargoScratchDirectory $CargoScratchDirectory -CheckOnly:$CheckOnly
    }
}
elseif ([string]::IsNullOrWhiteSpace($CargoScratchDirectory)) {
    $CargoScratchDirectory = if ($env:ALERA_CARGOKIT_TEMP_DIR) {
        $env:ALERA_CARGOKIT_TEMP_DIR
    }
    else {
        $ciDriveRoot = $env:SystemDrive
        if ([string]::IsNullOrWhiteSpace($ciDriveRoot)) {
            $ciDriveRoot = [IO.Path]::GetPathRoot($repoRoot)
        }
        Join-Path $ciDriveRoot 'c'
    }
}
if ([string]::IsNullOrWhiteSpace($CargoScratchDirectory)) {
    throw 'Cargo scratch directory was not resolved.'
}
$CargoScratchDirectory = [System.IO.Path]::GetFullPath($CargoScratchDirectory)
$flutter = Resolve-FlutterExecutable
$classicFlutterRevision = & (Join-Path $PSScriptRoot 'verify_windows_classic_flutter.ps1') -FlutterPath $flutter
$rustup = Get-Command rustup.exe -ErrorAction SilentlyContinue
if ($null -eq $rustup) {
    throw 'rustup.exe was not found. Install rustup and the pinned Alera Rust toolchain.'
}
$ninja = Get-Command ninja.exe -ErrorAction SilentlyContinue
if ($null -eq $ninja) {
    throw 'ninja.exe was not found. Install Ninja or run tool/development/setup_windows.ps1.'
}

$scratchNative = Join-Path $CargoScratchDirectory 'n'
$scratchSidecar = Join-Path $CargoScratchDirectory 'cli'
New-Item -ItemType Directory -Path $CargoScratchDirectory, $scratchNative, $scratchSidecar -Force | Out-Null

$lockPath = Join-Path $repoRoot 'build\windows-release-build.lock'
New-Item -ItemType Directory -Path (Split-Path -Parent $lockPath) -Force | Out-Null
$lockStream = $null
try {
    $lockStream = [System.IO.File]::Open(
        $lockPath,
        [System.IO.FileMode]::OpenOrCreate,
        [System.IO.FileAccess]::ReadWrite,
        [System.IO.FileShare]::None
    )
}
catch {
    throw "Another Windows Release build is already running for this worktree: $lockPath"
}

$environmentNames = @(
    'ALERA_FLAVOR',
    'ALERA_CARGOKIT_TEMP_DIR',
    'RUSTUP_TOOLCHAIN',
    'RUSTC_WRAPPER',
    'GGML_CCACHE'
    'FLUTTER_PREBUILT_ENGINE_VERSION'
    'FLUTTER_ROOT'
)
$oldEnvironment = @{}
foreach ($name in $environmentNames) {
    $oldEnvironment[$name] = Get-EnvironmentValue $name
}

# The pinned Flutter SDK resolves some development packages differently, and
# every pub get rewrites the lock file. Put back what was there before.
$pubLockPath = Join-Path $repoRoot 'pubspec.lock'
$pubLock = [System.IO.File]::ReadAllBytes($pubLockPath)

$startedAt = Get-Date
try {
    Write-Step 'Checking the pinned Rust toolchain'
    $rustVersion = (& $rustup.Source run $requiredRustToolchain rustc --version 2>&1 | Out-String).Trim()
    $rustExitCode = $LASTEXITCODE
    if ($rustExitCode -ne 0) {
        throw "Rust toolchain $requiredRustToolchain is unavailable: $rustVersion"
    }
    Write-Host $rustVersion
    Write-Host "Ninja: $($ninja.Source)"
    Write-Host "Cargo scratch: $CargoScratchDirectory"

    $env:ALERA_FLAVOR = 'release'
    $env:FLUTTER_PREBUILT_ENGINE_VERSION = $classicFlutterRevision
    $env:ALERA_CARGOKIT_TEMP_DIR = $CargoScratchDirectory
    $env:RUSTUP_TOOLCHAIN = $requiredRustToolchain
    $env:GGML_CCACHE = 'OFF'

    $sccache = Get-Command sccache.exe -ErrorAction SilentlyContinue
    if ($NoSccache) {
        if ((Get-EnvironmentValue 'RUSTC_WRAPPER') -eq 'sccache') {
            Remove-Item -LiteralPath 'Env:RUSTC_WRAPPER' -ErrorAction SilentlyContinue
        }
        Write-Host 'Rust compiler cache: disabled by -NoSccache'
    }
    elseif ($null -ne $sccache) {
        $env:RUSTC_WRAPPER = $sccache.Source
        & $sccache.Source --start-server 2>$null | Out-Null
        Write-Host "Rust compiler cache: $($sccache.Source)"
    }
    else {
        Write-Host 'Rust compiler cache: sccache not found; reusing Cargo build artifacts'
    }

    if ($CheckOnly) {
        Write-Host 'Check only: environment is ready for an incremental Windows Release build.' -ForegroundColor Green
        return
    }

    if ($NinjaLocalRelease) {
        $releaseDir = Build-NinjaLocalRelease $flutter $ninja.Source $classicFlutterRevision
    } else {
        # A new worktree has nothing to check yet: flutter build configures
        # CMake, and the manifest is verified after the build.
        if (Test-Path -LiteralPath (Join-Path $repoRoot 'build\windows\x64\CMakeCache.txt') -PathType Leaf) {
            Ensure-ReleaseCMakeConfiguration
            Assert-ReleaseInstallManifest
        }
        $releaseDir = Join-Path $repoRoot 'build\windows\x64\runner\Release'
        Assert-FileAvailable (Join-Path $releaseDir 'Alera.exe')
        Assert-FileAvailable (Join-Path $releaseDir 'resources\alera\alera.exe')
        Write-Step 'Building Windows Release incrementally'
        Write-Host 'The script intentionally does not run flutter clean; Flutter, CMake, Cargo, and Rust compiler caches are reused.'
        Invoke-Checked -FilePath $flutter -Arguments @(
            'build',
            'windows',
            '--release',
            '--dart-define=ALERA_FLAVOR=release'
        )
        Assert-ReleaseInstallManifest
    }
    $appPath = Join-Path $releaseDir 'Alera.exe'
    $sidecarPath = Join-Path $releaseDir 'resources\alera\alera.exe'
    $checkpointPath = Join-Path $releaseDir 'resources\alera\alera-terminal-checkpoint.exe'
    foreach ($path in @($appPath, $sidecarPath, $checkpointPath)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "Expected Release output was not produced: $path"
        }
    }

    $elapsed = (Get-Date) - $startedAt
    Write-Host "Windows Release build completed in $([int]$elapsed.TotalMinutes)m $($elapsed.Seconds)s." -ForegroundColor Green
    Write-Host 'CMake target: Release/Alera.exe (verified from cmake_install.cmake)'
    Write-Host "App:     $appPath"
    Write-Host "Sidecar: $sidecarPath"
    Write-Host "Checkpoint worker: $checkpointPath"
}
finally {
    [System.IO.File]::WriteAllBytes($pubLockPath, $pubLock)

    foreach ($name in $environmentNames) {
        Restore-EnvironmentValue $name $oldEnvironment[$name]
    }

    if ($null -ne $lockStream) {
        $lockStream.Dispose()
    }
    Remove-Item -LiteralPath $lockPath -Force -ErrorAction SilentlyContinue
}
