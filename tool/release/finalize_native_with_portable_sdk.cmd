@echo off
setlocal EnableExtensions DisableDelayedExpansion
if not defined ALERA_WINDOWS_SDK_ROOT if exist "D:\Windows Kits\10\Lib\" set "ALERA_WINDOWS_SDK_ROOT=D:\Windows Kits\10"
call "%~dp0finalize.bat" "%~1"
exit /b %ERRORLEVEL%
