@echo off
setlocal enabledelayedexpansion
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Release Builder (Tauri 2.0)

call "%~dp0build.bat" %*
exit /b %ERRORLEVEL%
