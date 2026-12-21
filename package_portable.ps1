# package_portable.ps1 - 便携测试包一键生成脚本

$ErrorActionPreference = "Stop"

$distDir = "$PWD/dist_lan_mesh"
if (Test-Path $distDir) { Remove-Item -Path $distDir -Recurse -Force }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

$srcExe = "$PWD/target/debug/lan-mesh-daemon.exe"
if (-not (Test-Path $srcExe)) {
    Write-Host "错误: 找不到 $srcExe，请先执行 cargo build" -ForegroundColor Red
    exit 1
}

Copy-Item -Path $srcExe -Destination "$distDir/lan-mesh-daemon.exe" -Force

# 启动脚本 A：普通轻节点启动
$startClientBat = @"
@echo off
chcp 65001 > nul
title LanMesh 节点 [轻量客户端/任务委托]
echo 正在启动 LanMesh 节点 (Port: 16850)...
lan-mesh-daemon.exe --name "Laptop-Node" --port 16850 --data-dir ".\data"
pause
"@
[System.IO.File]::WriteAllText("$distDir/start_client.bat", $startClientBat, [System.Text.Encoding]::UTF8)

# 启动脚本 B：算力代工节点启动（开启本地大模型/GPU代工）
$startWorkerBat = @"
@echo off
chcp 65001 > nul
title LanMesh 节点 [AI算力代工服务节点]
echo 正在启动 LanMesh 算力服务节点 (Port: 16850, 开启算力外溢代工)...
lan-mesh-daemon.exe --name "AI-Compute-Worker" --port 16850 --data-dir ".\data" --enable-compute
pause
"@
[System.IO.File]::WriteAllText("$distDir/start_compute_worker.bat", $startWorkerBat, [System.Text.Encoding]::UTF8)

# 说明文档
$readme = @"
# LanMesh 双机局域网实机联调说明

### 1. 拷贝与运行
- 把本目录 `dist_lan_mesh` 拷贝到另一台电脑上（或者两台电脑各放一份）；
- **主机 A**：双击 `start_compute_worker.bat`（作为算力服务节点，若本地有 Ollama 则会自动接入代工）；
- **主机 B**：双击 `start_client.bat`（作为普通轻量节点）。

### 2. 自动对等发现与互通
- 只要两台电脑连接在同一个路由器/WiFi 下，程序内置的 mDNS 与 UDP 广播会**全自动发现对方并建立连接**；
- 控制台会实时打印 `[LAN_INTERACTION]` 对等发现与握手信息。

### 3. 如何查看日志
- **控制台终端**：窗口直接实时滚动输出所有网络通信与任务日志；
- **本地日志文件**：自动保存在当前目录下的 `data\logs\daemon.log`，所有跨机交互均带 `[LAN_INTERACTION]` 标签；
- **浏览器查看**：浏览器打开 `http://127.0.0.1:16850/api/v1/system/logs?filter=LAN_INTERACTION` 即可实时查看过滤日志。
"@
[System.IO.File]::WriteAllText("$distDir/README_TEST.md", $readme, [System.Text.Encoding]::UTF8)

Write-Host "便携测试包生成完毕: $distDir" -ForegroundColor Green
Get-ChildItem -Path $distDir | Format-Table Name, Length, LastWriteTime
