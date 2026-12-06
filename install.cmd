@echo off
rem Double-click to install dirdash for your Windows account (no admin needed).
rem It runs install.ps1 from this folder. "-ExecutionPolicy Bypass" applies to this one run
rem only, because Windows blocks scripts downloaded from the internet; it changes no settings.
setlocal
if not exist "%~dp0install.ps1" goto not_extracted
if not exist "%~dp0dirdash.exe" if not exist "%~dp0Cargo.toml" goto not_extracted
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1"
set "rc=%errorlevel%"
if not "%rc%"=="0" (
    echo.
    echo  The installation did not finish. See the message above.
)
goto done

:not_extracted
echo.
echo  install.cmd needs the other files from the dirdash zip, and they are not here.
echo  You probably opened it from inside the zip file.
echo  Right-click the zip, choose "Extract All...", then double-click install.cmd
echo  in the extracted folder.
set "rc=1"

:done
echo.
pause
exit /b %rc%
