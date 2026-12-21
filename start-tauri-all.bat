@echo off
setlocal enabledelayedexpansion
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Multi-Node Test Launcher (Tauri + Node2)

echo ========================================================
echo   LanMesh Multi-Node Auto-Test Launcher (Tauri + Node2)
echo ========================================================
echo.

:: 1. Clean stale processes and port files
echo [1/3] Cleaning stale instances and temporary files...
taskkill /f /im lan-mesh-tauri.exe >nul 2>&1
taskkill /f /im LanMesh.exe >nul 2>&1
taskkill /f /im LanMesh-*.exe >nul 2>&1
taskkill /f /im lan-mesh-daemon.exe >nul 2>&1
ping 127.0.0.1 -n 2 >nul

if not exist "%~dp0data_node2" mkdir "%~dp0data_node2"
if exist "%~dp0data_node2\daemon.port" del /f /q "%~dp0data_node2\daemon.port"

:: 2. Start Node 2 in a separate window
echo.
echo [2/3] Launching Node 2 peer in separate window (Port: 16849)...
start "LanMesh Node 2 (Peer Test)" cmd /k "%~dp0start-node2.bat"

echo Waiting 2 seconds for Node 2 to bind port...
ping 127.0.0.1 -n 3 >nul

:: 3. Launch Node 1 Tauri Desktop
echo.
echo [3/3] Launching primary Tauri Desktop client (Node 1)...
call "%~dp0start-tauri.bat"

if %ERRORLEVEL% NEQ 0 (
    echo.
    echo ========================================================
    echo [ERROR] Launcher exited with error code %ERRORLEVEL%!
    echo ========================================================
    pause
    exit /b %ERRORLEVEL%
)

echo.
echo Process finished.
pause
