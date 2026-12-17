@echo off
setlocal
if not exist "%~dp0sixm-launcher.exe" (
  echo Extract the full FasterMP Launcher ZIP before running this file.
  pause
  exit /b 2
)
rem With no options: the window, on its own (this command window closes).
if "%~1"=="" (
  start "" "%~dp0sixm-launcher.exe"
  exit /b 0
)
"%~dp0sixm-launcher.exe" %*
set "code=%errorlevel%"
if not "%code%"=="0" pause
exit /b %code%
