@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem FasterMP test build: puts this folder's sixm.dll and sixm_host.dll in your mods folder, keeping
rem the ones there as *.release-backup ("*.release-none" where there was none).
rem "test-install.bat undo" puts them back. Both are all or nothing: a step that fails puts back
rem what it changed, and the backups stay until the release is back whole, so it can be run again.
rem Usage: test-install.bat [undo] ["mods folder"]   (or drop the mods folder on this file)

set "HERE=%~dp0"
set "MODE=install"
if /i "%~1"=="undo" (set "MODE=undo" & shift)
set "MODS=%~1"
if not defined MODS if exist "%HERE%mods-folder.txt" set /p MODS=<"%HERE%mods-folder.txt"
if not defined MODS if exist "%LOCALAPPDATA%\larp\mods\sixm.dll" set "MODS=%LOCALAPPDATA%\larp\mods"
if not defined MODS (
  echo Where is your mods folder, the one with sixm.dll in it? Paste its path and press Enter.
  set /p MODS=Mods folder: 
)
if not defined MODS goto :nofolder
set "MODS=%MODS:"=%"
if "%MODS:~-1%"=="\" set "MODS=%MODS:~0,-1%"
if not exist "%MODS%\sixm.dll" goto :nofolder

tasklist /fi "imagename eq larp.exe" 2>nul | find /i "larp.exe" >nul && goto :running

if /i "%MODE%"=="undo" goto :undo

for %%F in (sixm.dll sixm_host.dll) do if not exist "%HERE%%%F" (echo %%F is missing next to this file: extract the whole zip first.& goto :fail)

rem 1. The release, kept once: a second install must not back up a test build over it.
for %%F in (sixm.dll sixm_host.dll) do call :keep %%F || goto :fail
rem 2. Both new files next to the old ones first, so the swap below is two renames.
for %%F in (sixm.dll sixm_host.dll) do (
  copy /y "%HERE%%%F" "%MODS%\%%F.test-new" >nul || (call :unstage & echo Couldn't copy %%F into the mods folder. Nothing was changed.& goto :fail)
)
rem 3. The swap; if the second fails, the first goes back.
for %%F in (sixm.dll sixm_host.dll) do (
  move /y "%MODS%\%%F.test-new" "%MODS%\%%F" >nul || (call :unstage & call :restore & echo Couldn't put %%F in place. Is the game closed? The release was put back.& goto :fail)
)
> "%HERE%mods-folder.txt" echo %MODS%
echo.
echo Test build installed in %MODS%.
echo Start the game as usual: "TEST BUILD PR #..." shows at the bottom left while it runs.
echo It never updates itself. To go back to the release: test-install.bat undo
goto :done

:undo
if not exist "%MODS%\sixm.dll.release-backup" (
  echo No release backup in %MODS%: nothing to put back.
  echo Reinstall FasterMP with the launcher, or download sixm-mod-p11.zip from the latest release.
  goto :fail
)
call :restore || (echo Couldn't put the release back whole. Is the game closed? Nothing was lost: run this again.& goto :fail)
rem Only now that both are back: the backups go.
for %%F in (sixm.dll sixm_host.dll) do (
  del "%MODS%\%%F.release-backup" 2>nul
  del "%MODS%\%%F.release-none" 2>nul
)
echo.
echo The release is back in %MODS%. It updates itself to the newest release at the next start.
goto :done

rem Keeps %1 as it was before the first install: a copy, or a note that there was none.
:keep
if exist "%MODS%\%~1.release-backup" exit /b 0
if exist "%MODS%\%~1.release-none" exit /b 0
if exist "%MODS%\%~1" (
  copy /y "%MODS%\%~1" "%MODS%\%~1.release-backup" >nul || (echo Couldn't back up %~1.& exit /b 1)
) else (
  > "%MODS%\%~1.release-none" echo The release had no %~1 here: test-install.bat undo removes the test one.
)
exit /b 0

rem Puts both back as kept, keeping the backups; fails if either couldn't be.
:restore
set "BAD="
for %%F in (sixm.dll sixm_host.dll) do (
  if exist "%MODS%\%%F.release-backup" copy /y "%MODS%\%%F.release-backup" "%MODS%\%%F" >nul || set "BAD=1"
  if exist "%MODS%\%%F.release-none" if exist "%MODS%\%%F" del "%MODS%\%%F" >nul 2>&1
  if exist "%MODS%\%%F.release-none" if exist "%MODS%\%%F" set "BAD=1"
)
if defined BAD exit /b 1
exit /b 0

:unstage
for %%F in (sixm.dll sixm_host.dll) do del "%MODS%\%%F.test-new" 2>nul
exit /b 0

:nofolder
echo That isn't a mods folder with sixm.dll in it. Install FasterMP first, then run this again
echo with your mods folder (for Larp-based runners usually bin\mods), or drop that folder on this file.
goto :fail
:running
echo Close the game first, then run this again.
goto :fail
:fail
echo.
pause
exit /b 1
:done
echo.
pause
exit /b 0
