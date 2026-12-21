@echo off
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Daemon (Core Server)

echo ========================================================
echo   LanMesh Daemon Core Launcher
echo ========================================================
echo.
echo Starting daemon core...
echo Default Web Console: http://127.0.0.1:16850
echo Fallback strategy: 16850 -> 16849 -> dynamic port (if conflict)
echo The Web Console will automatically open in your browser once ready.
echo --------------------------------------------------------

:: Clean old port file so browser launcher waits for fresh startup
if exist "%~dp0data\daemon.port" del /f /q "%~dp0data\daemon.port"

:: Monitor data\daemon.port in background and auto-open browser
start "" /b powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\open-web.ps1" "%~dp0data\daemon.port"

cargo run --bin lan-mesh-daemon
pause
