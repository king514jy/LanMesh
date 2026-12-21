@echo off
setlocal enabledelayedexpansion
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh Windows Builder

echo [LanMesh] 注意: Flutter 客户端已全面废弃，现已自动转入 Tauri 2.0 桌面端统一构建流程...
call "%~dp0build.bat" %*
exit /b %ERRORLEVEL%
