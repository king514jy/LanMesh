@echo off
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Node 2 (Peer Test Instance)

echo ========================================================
echo   LanMesh Node 2 Test Instance (For Local Mesh Testing)
echo ========================================================
echo.
echo Launching secondary node on port 16849 (data_node2)...
echo Port: 16849 (Dedicated secondary node)
echo Web Console will open in your browser automatically once ready.
echo --------------------------------------------------------

if not exist "%~dp0data_node2" mkdir "%~dp0data_node2"

:: Clean old port file so browser launcher waits for fresh startup
if exist "%~dp0data_node2\daemon.port" del /f /q "%~dp0data_node2\daemon.port"

:: Monitor data_node2\daemon.port in background and auto-open browser
start "" /b powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\open-web.ps1" "%~dp0data_node2\daemon.port"

cargo run --bin lan-mesh-daemon -- --port 16849 --data-dir "%~dp0data_node2" --name "Node-2-Local"
pause
