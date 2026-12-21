@echo off
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Launcher

echo ========================================================
echo   LanMesh All-in-One Launcher (Daemon + Flutter Client)
echo ========================================================
echo.
echo [1/2] Starting core daemon in a separate window...
start "LanMesh Daemon" cmd /k "%~dp0start-daemon.bat"

echo.
echo Waiting 3 seconds for daemon to bind port...
timeout /t 3 /nobreak >nul

echo.
echo [2/2] Starting Flutter Desktop Client in a separate window...
start "LanMesh Flutter Client" cmd /k "%~dp0start-flutter.bat"

echo.
echo Launch commands sent. You may keep or close this window.
echo ========================================================
timeout /t 5
