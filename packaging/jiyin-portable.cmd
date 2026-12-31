@echo off
setlocal
if not exist "%~dp0data" mkdir "%~dp0data"
set "JIYIN_DATA_DIR=%~dp0data"
start "" "%~dp0jiyin.exe" %*
endlocal
