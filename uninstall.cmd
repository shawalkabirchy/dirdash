@echo off
rem Double-click to remove dirdash: the PATH entry, the profile lines, the program and its data.
rem It runs uninstall.ps1 from this folder ("-ExecutionPolicy Bypass" applies to this one run only).
setlocal
if not exist "%~dp0uninstall.ps1" goto not_extracted
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%~dp0uninstall.ps1"
set "rc=%errorlevel%"
goto done

:not_extracted
echo.
echo  uninstall.cmd needs uninstall.ps1 from the dirdash zip, and it is not here.
echo  Right-click the zip, choose "Extract All...", then double-click uninstall.cmd
echo  in the extracted folder.
set "rc=1"

:done
echo.
pause
exit /b %rc%
