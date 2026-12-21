@echo off
setlocal
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Core & Plugins Rebuilder

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\rebuild-core-and-plugins.ps1" %*
set REBUILD_EXIT=%ERRORLEVEL%

if %REBUILD_EXIT% NEQ 0 (
    echo.
    echo ========================================================
    echo   [FAILED] Rebuild exited with code: %REBUILD_EXIT%
    echo ========================================================
    echo.
    pause
    exit /b %REBUILD_EXIT%
)

echo.
pause
exit /b 0
