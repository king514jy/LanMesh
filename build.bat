@echo off
setlocal
cd /d "%~dp0"
title LanMesh Release Builder

echo [LanMesh] Starting Lite release build process...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build.ps1" -Edition lite %*
set BUILD_EXIT_CODE=%ERRORLEVEL%

if %BUILD_EXIT_CODE% NEQ 0 (
    echo.
    echo ========================================================
    echo   [BUILD FAILED] Build error, exit code: %BUILD_EXIT_CODE%
    echo ========================================================
    echo.
    pause
    exit /b %BUILD_EXIT_CODE%
)

echo.
echo Build finished successfully.
exit /b 0
