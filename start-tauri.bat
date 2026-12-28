@echo off
setlocal enabledelayedexpansion
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Desktop (Tauri Dev Launcher)

echo ========================================================
echo   LanMesh Desktop (Tauri 2.0 + PrimeVue) Launcher
echo ========================================================
echo.

:: 1. Clean stale processes
echo [1/3] Cleaning stale desktop, daemon, and plugin processes...
taskkill /f /im lan-mesh-tauri.exe >nul 2>&1
taskkill /f /im LanMesh.exe >nul 2>&1
taskkill /f /im LanMesh-*.exe >nul 2>&1
taskkill /f /im lan-mesh-daemon.exe >nul 2>&1
taskkill /f /im lanmesh-image-editor.exe >nul 2>&1
ping 127.0.0.1 -n 2 >nul

:: 2. Unified rebuild of image-editor plugin (synced to AppData) and WorkBuddy expert zip (mesh-daemon is embedded in Tauri)
echo.
echo [2/3] Rebuilding plugins and WorkBuddy expert package...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\rebuild-core-and-plugins.ps1" -SkipDaemon
if %ERRORLEVEL% NEQ 0 (
    echo.
    echo ========================================================
    echo [ERROR] Failed to rebuild plugins!
    echo ========================================================
    pause
    exit /b 1
)

:: Sync OCR models to target\debug for local dev environment
if not exist "%~dp0target\debug\models\ocr" (
    echo Synchronizing OCR models to target\debug\models\ocr...
    mkdir "%~dp0target\debug\models\ocr" >nul 2>&1
    xcopy /e /y /i /q "%~dp0models\ocr\*" "%~dp0target\debug\models\ocr\" >nul
)

:: 3. Launch Tauri dev environment (includes embedded mesh-daemon)
echo.
echo [3/3] Launching Tauri Desktop Dev Environment (Vite + PrimeVue)...
cd /d "%~dp0apps\tauri"

if not exist "node_modules" (
    echo Installing frontend dependencies...
    call pnpm install
    if %ERRORLEVEL% NEQ 0 (
        echo.
        echo ========================================================
        echo [ERROR] pnpm install failed!
        echo ========================================================
        pause
        exit /b 1
    )
)

call pnpm run tauri dev
set TAURI_EXIT_CODE=%ERRORLEVEL%

:: Ensure background core daemon and plugin sidecars are also cleaned up
taskkill /f /im lan-mesh-daemon.exe >nul 2>&1
taskkill /f /im lanmesh-image-editor.exe >nul 2>&1

if %TAURI_EXIT_CODE% NEQ 0 (
    echo.
    echo ========================================================
    echo [ERROR] Tauri dev process exited with error code %TAURI_EXIT_CODE%!
    echo ========================================================
    pause
    exit /b %TAURI_EXIT_CODE%
)

echo.
echo Process finished.
pause
