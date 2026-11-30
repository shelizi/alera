@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "VERIFY_ARG="
if /I "%~1"=="verify" set "VERIFY_ARG=-VerifyOnly"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0finalize_native_windows.ps1" %VERIFY_ARG%
set "RESULT=%ERRORLEVEL%"
if not "%RESULT%"=="0" echo Final link failed. Review the message above.
if "%RESULT%"=="0" if not defined VERIFY_ARG echo Ready: AleraNative.exe
if not defined ALERA_FINALIZER_NO_PAUSE pause
exit /b %RESULT%
