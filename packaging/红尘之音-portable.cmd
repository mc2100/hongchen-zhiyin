@echo off
rem Portable launcher for HongChenZhiYin.
rem This file is pure ASCII on purpose: it must parse under any OEM code
rem page. The app exe (possibly non-ASCII named) is found by scanning this
rem folder instead of being hard-coded here; installers, updaters and
rem backup copies are skipped.
setlocal
pushd "%~dp0"
if not exist "data" mkdir "data"
set "JIYIN_DATA_DIR=%~dp0data"
for %%F in ("*.exe") do (
    echo %%~nxF | findstr /I /B /C:"HongChenZhiYin-" >nul
    if errorlevel 1 (
        echo %%~nxF | findstr /I /C:"setup" /C:"uninst" /C:".bak." /C:".old." >nul
        if errorlevel 1 start "" "%%~fF" %*
    )
)
popd
endlocal
