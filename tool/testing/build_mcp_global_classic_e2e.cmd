@echo off
setlocal
rem Build an isolated Classic Debug candidate, never a production release.
rem The live harness also verifies the E2E App ID and embedded support path
rem before launching the binary. The explicit CLI override is supplied there.
if "%~1"=="" exit /b 2
for %%I in ("%~dp0..\..") do set "ROOT=%%~fI"
set "FIXTURE_NAME=%~1"
python -c "import os,re,sys; sys.exit(0 if re.fullmatch(r'mcp-global-e2e-[a-z0-9-]{1,80}',os.environ['FIXTURE_NAME']) else 2)"
if errorlevel 1 exit /b %ERRORLEVEL%
pushd "%ROOT%"
for /f "delims=" %%P in ('python -c "import os; from pathlib import Path; print((Path('build/windows') / os.environ['FIXTURE_NAME'] / 'e2e_support').resolve().as_posix())"') do set "SUPPORT=%%P"
if not defined SUPPORT exit /b 2
if exist "%SUPPORT%" exit /b 3
set "ALERA_FLAVOR=dev"
set "ALERA_E2E_DESKTOP=1"
set "ALERA_E2E_REUSE_CLI=1"
set "CommonProgramFiles=C:\Program Files\Common Files"
set "CommonProgramW6432=C:\Program Files\Common Files"
set "CommonProgramFiles(x86)=C:\Program Files (x86)\Common Files"
set "PROGRAMDATA=C:\ProgramData"
set "ALLUSERSPROFILE=C:\ProgramData"
call "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat" >nul
if errorlevel 1 exit /b %ERRORLEVEL%
if not defined FLUTTER_ROOT for /f "delims=" %%F in ('where flutter.bat 2^>nul') do if not defined FLUTTER_ROOT for %%D in ("%%~dpF..") do set "FLUTTER_ROOT=%%~fD"
if not exist "%FLUTTER_ROOT%\bin\cache\dart-sdk\bin\dart.exe" exit /b 4
rem Flutter owns generated_config.cmake. Do not hand-edit it or copy an old kernel.
if "%ALERA_E2E_USE_GENERATED_CONFIG%"=="1" goto verify_generated_config
call "%FLUTTER_ROOT%\bin\flutter.bat" build windows --debug --config-only --no-pub --dart-define=ALERA_E2E_DESKTOP=1 "--dart-define=ALERA_E2E_SUPPORT_DIR=%SUPPORT%"
if errorlevel 1 exit /b %ERRORLEVEL%
goto configure_ninja
:verify_generated_config
rem Flutter config-only may emit valid configuration before MSBuild FileTracker
rem fails. Resume only with the exact isolated support path and E2E define.
python -c "import base64,os; from pathlib import Path; t=Path('windows/flutter/ephemeral/generated_config.cmake').read_text(encoding='utf-8'); v=[base64.b64decode(x).decode('utf-8') for x in t.split('DART_DEFINES=',1)[1].split(chr(34),1)[0].split(',')]; assert 'ALERA_E2E_DESKTOP=1' in v and 'ALERA_E2E_SUPPORT_DIR='+os.environ['SUPPORT'] in v"
if errorlevel 1 exit /b %ERRORLEVEL%
:configure_ninja
set "CMAKE_GENERATOR=Ninja"
set "CMAKE_GENERATOR_x86_64_pc_windows_msvc=Ninja"
set "CL=/FS"
set "CFLAGS=/FS"
set "CXXFLAGS=/FS"
set "_CL_=/Z7 /FS"
set "CARGO_BUILD_JOBS=4"
set "BUILD=%ROOT%\build\windows\mcp-global-classic-ninja"
cmake -S "%ROOT%\windows" -B "%BUILD%" -G "Ninja Multi-Config" -DFLUTTER_TARGET_PLATFORM=windows-x64
if errorlevel 1 exit /b %ERRORLEVEL%
cmake --build "%BUILD%" --config Debug --parallel 4
if errorlevel 1 exit /b %ERRORLEVEL%
cmake --install "%BUILD%" --config Debug
if errorlevel 1 exit /b %ERRORLEVEL%
if not exist "%BUILD%\runner\Debug\alera-dev.exe" exit /b 5
if not exist "%BUILD%\runner\Debug\data\flutter_assets\kernel_blob.bin" exit /b 6
if not exist "%BUILD%\runner\Debug\alera_native.dll" exit /b 7
if not exist "%BUILD%\runner\Debug\code_forge.dll" exit /b 8
echo ISOLATED_MCP_CLASSIC_READY=%BUILD%\runner\Debug
popd
exit /b 0
