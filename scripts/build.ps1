# ==============================================================================
# LanMesh Desktop (Tauri 2.0 + Rust Core) Release Builder & Packager
# ==============================================================================
[CmdletBinding()]
param(
    [string]$SetVersion = "",
    [ValidateSet("all", "lite", "full")]
    [string]$Edition = "lite",
    [switch]$NoIncrement,
    [switch]$SkipFrontend,
    [switch]$SkipDaemon,
    [switch]$SkipZip,
    [switch]$SkipSign
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$rootDir = (Resolve-Path "$scriptDir\..").Path
Set-Location -Path $rootDir

Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "        LanMesh Desktop (Tauri 2.0 + Rust) Release Builder      " -ForegroundColor Cyan
Write-Host "================================================================" -ForegroundColor Cyan
Write-Host ""

function Set-Utf8NoBomContent($filePath, $text) {
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($filePath, $text, $utf8NoBom)
}

# ------------------------------------------------------------------------------
# 0. Toolchain Check
# ------------------------------------------------------------------------------
Write-Host "[0/5] 检查系统编译工具链..." -ForegroundColor Yellow

if (-not (Get-Command "cargo" -ErrorAction SilentlyContinue)) {
    Write-Host "[ERROR] 未在系统 PATH 中找到 'cargo' (Rust 工具链)!" -ForegroundColor Red
    Write-Host "请先安装 Rust: https://rustup.rs/" -ForegroundColor Red
    exit 1
}

if (-not (Get-Command "pnpm" -ErrorAction SilentlyContinue)) {
    Write-Host "[ERROR] 未在系统 PATH 中找到 'pnpm'!" -ForegroundColor Red
    Write-Host "请先安装 Node.js 与 pnpm: npm install -g pnpm" -ForegroundColor Red
    exit 1
}

$isccPath = $null
if (Get-Command "iscc" -ErrorAction SilentlyContinue) {
    $isccPath = (Get-Command "iscc").Source
} else {
    $candidatePaths = @(
        "C:\Program Files\Inno Setup 7\ISCC.exe",
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    foreach ($cand in $candidatePaths) {
        if (Test-Path $cand) {
            $isccPath = $cand
            break
        }
    }
}

if ($isccPath) {
    Write-Host "  [OK] 检测到 Inno Setup 编译器: $isccPath" -ForegroundColor Green
} else {
    Write-Host "  [INFO] 未检测到 Inno Setup (ISCC.exe)，将生成独立绿色便携包（无需安装，解压即用）" -ForegroundColor Gray
}

# ------------------------------------------------------------------------------
# 1. Version Management & Auto Increment / Reset
# ------------------------------------------------------------------------------
Write-Host ""
Write-Host "[1/5] 处理版本号规则与跨文件同步..." -ForegroundColor Yellow

$versionJsonPath = "$rootDir\version.json"
$state = $null
if (Test-Path $versionJsonPath) {
    try {
        $state = Get-Content -Path $versionJsonPath -Raw -Encoding UTF8 | ConvertFrom-Json
    } catch {
        Write-Host "  [WARN] 读取 version.json 异常，将使用初始默认状态" -ForegroundColor DarkYellow
    }
}

if (-not $state) {
    $state = [PSCustomObject]@{
        version = "1.0.0"
        last_built_version = $null
        last_major = $null
        last_minor = $null
        last_patch = $null
        build_count = 0
        last_build_time = $null
    }
}

# 确定目标版本基准
$targetVerStr = if ($SetVersion) { $SetVersion.Trim() } else { $state.version }
if ($targetVerStr -match '^(\d+)\.(\d+)(?:\.(\d+))?$') {
    $tMajor = [int]$Matches[1]
    $tMinor = [int]$Matches[2]
    $tPatch = if ($Matches[3]) { [int]$Matches[3] } else { 0 }
} else {
    Write-Host "[ERROR] 无效的版本号格式: '$targetVerStr' (应为 Major.Minor 或 Major.Minor.Patch，如 1.0.0)" -ForegroundColor Red
    exit 1
}

# 应用核心规则：
# 1.0.0 起始
# 每次打包最后位自动+1
# 若第一或者第二位变化，第三位归0
$finalMajor = $tMajor
$finalMinor = $tMinor
$finalPatch = $tPatch

if ($NoIncrement) {
    Write-Host "  [Version Rule] --NoIncrement 参数生效，保持当前版本: $tMajor.$tMinor.$tPatch" -ForegroundColor Cyan
} elseif ($null -eq $state.last_built_version) {
    Write-Host "  [Version Rule] 首次打包，初始化为基准版本: $finalMajor.$finalMinor.$finalPatch" -ForegroundColor Cyan
} else {
    $lastMaj = if ($null -ne $state.last_major) { [int]$state.last_major } else { $tMajor }
    $lastMin = if ($null -ne $state.last_minor) { [int]$state.last_minor } else { $tMinor }
    $lastPat = if ($null -ne $state.last_patch) { [int]$state.last_patch } else { 0 }

    if ($finalMajor -ne $lastMaj -or $finalMinor -ne $lastMin) {
        Write-Host "  [Version Auto-Rule] 第一位或第二位发生变更 ($lastMaj.$lastMin -> $finalMajor.$finalMinor)，第三位自动归零！" -ForegroundColor Cyan
        $finalPatch = 0
    } else {
        $finalPatch = $lastPat + 1
        Write-Host "  [Version Auto-Rule] 主次版本未变 ($finalMajor.$finalMinor)，最后一位自动+1 ($lastPat -> $finalPatch)" -ForegroundColor Cyan
    }
}

$buildVersion = "$finalMajor.$finalMinor.$finalPatch"
Write-Host "  >>> 最终打包版本: $buildVersion <<<" -ForegroundColor Green

# 更新并写回 version.json
$state.version = $buildVersion
$state.last_built_version = $buildVersion
$state.last_major = $finalMajor
$state.last_minor = $finalMinor
$state.last_patch = $finalPatch
$state.build_count = [int]$state.build_count + 1
$state.last_build_time = (Get-Date).ToString("yyyy-MM-dd HH:mm:ss")

$stateJson = $state | ConvertTo-Json -Depth 5
Set-Utf8NoBomContent $versionJsonPath $stateJson

# 同步版本号到各工程配置
# 1. 根目录 Cargo.toml
$rootCargoPath = "$rootDir\Cargo.toml"
if (Test-Path $rootCargoPath) {
    $c = Get-Content -Path $rootCargoPath -Raw -Encoding UTF8
    $c = [regex]::Replace($c, '(\[workspace\.package\][\s\S]*?version\s*=\s*")[^"]+(")', { param($m) $m.Groups[1].Value + $buildVersion + $m.Groups[2].Value })
    Set-Utf8NoBomContent $rootCargoPath $c
}

# 2. apps/tauri/src-tauri/Cargo.toml
$tauriCargoPath = "$rootDir\apps\tauri\src-tauri\Cargo.toml"
if (Test-Path $tauriCargoPath) {
    $c = Get-Content -Path $tauriCargoPath -Raw -Encoding UTF8
    $c = [regex]::Replace($c, '(\[package\][\s\S]*?version\s*=\s*")[^"]+(")', { param($m) $m.Groups[1].Value + $buildVersion + $m.Groups[2].Value })
    Set-Utf8NoBomContent $tauriCargoPath $c
}

# 3. apps/tauri/src-tauri/tauri.conf.json
$tauriConfPath = "$rootDir\apps\tauri\src-tauri\tauri.conf.json"
if (Test-Path $tauriConfPath) {
    $c = Get-Content -Path $tauriConfPath -Raw -Encoding UTF8
    $c = [regex]::Replace($c, '("version":\s*")[^"]+(")', { param($m) $m.Groups[1].Value + $buildVersion + $m.Groups[2].Value })
    Set-Utf8NoBomContent $tauriConfPath $c
}

# 4. apps/tauri/package.json
$tauriPkgPath = "$rootDir\apps\tauri\package.json"
if (Test-Path $tauriPkgPath) {
    $c = Get-Content -Path $tauriPkgPath -Raw -Encoding UTF8
    $c = [regex]::Replace($c, '("version":\s*")[^"]+(")', { param($m) $m.Groups[1].Value + $buildVersion + $m.Groups[2].Value })
    Set-Utf8NoBomContent $tauriPkgPath $c
}

# 5. installer.iss
$issPath = "$rootDir\installer.iss"
if (Test-Path $issPath) {
    $c = Get-Content -Path $issPath -Raw -Encoding UTF8
    $c = [regex]::Replace($c, '(#define\s+MyAppVersion\s*")[^"]+(")', { param($m) $m.Groups[1].Value + $buildVersion + $m.Groups[2].Value })
    Set-Utf8NoBomContent $issPath $c
}

Write-Host "  [OK] 项目各模块版本号已同步更新为 $buildVersion" -ForegroundColor Green

# 1.2 读取打包分发配置 pack-config.json (人脸模型下载地址、自动更新等)
$packConfigPath = "$rootDir\pack-config.json"
if (Test-Path $packConfigPath) {
    try {
        $packConfig = Get-Content -Path $packConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($packConfig.face_models -and $packConfig.face_models.download_url) {
            $env:LANMESH_FACE_MODELS_URL = $packConfig.face_models.download_url
            Write-Host "  [Config] 载入人脸模型分发地址: $($packConfig.face_models.download_url)" -ForegroundColor Green
        }
        if ($packConfig.updater -and (Test-Path $tauriConfPath)) {
            $confRaw = Get-Content -Path $tauriConfPath -Raw -Encoding UTF8 | ConvertFrom-Json
            if (-not $confRaw.plugins) { $confRaw | Add-Member -MemberType NoteProperty -Name "plugins" -Value ([PSCustomObject]@{}) }
            if (-not $confRaw.plugins.updater) { $confRaw.plugins | Add-Member -MemberType NoteProperty -Name "updater" -Value ([PSCustomObject]@{}) }
            if ($packConfig.updater.endpoint) {
                $confRaw.plugins.updater.endpoints = @($packConfig.updater.endpoint)
            }
            if ($packConfig.updater.pubkey) {
                $confRaw.plugins.updater.pubkey = $packConfig.updater.pubkey
            }
            $confJson = $confRaw | ConvertTo-Json -Depth 10
            Set-Utf8NoBomContent $tauriConfPath $confJson
            Write-Host "  [Config] 同步自动更新端点: $($packConfig.updater.endpoint)" -ForegroundColor Green
        }
    } catch {
        Write-Host "  [WARN] 读取 pack-config.json 异常: $_" -ForegroundColor DarkYellow
    }
}

# ------------------------------------------------------------------------------
# 1.1 Clean Output Directory (Vite-style emptyOutDir)
# ------------------------------------------------------------------------------
$distBaseDir = "$rootDir\dist"
if (Test-Path $distBaseDir) {
    Write-Host "  [Clean] 类似 Vite emptyOutDir: 正在清空 dist 目录中上一版本的全部历史残留..." -ForegroundColor Cyan
    Get-ChildItem -Path $distBaseDir -Force | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "  [OK] dist 目录已完全清空，准备打包新版本: $buildVersion" -ForegroundColor Green
} else {
    New-Item -ItemType Directory -Path $distBaseDir -Force | Out-Null
}

# ------------------------------------------------------------------------------
# 2. Build Frontend (Vue 3 + Tailwind + PrimeVue)
# ------------------------------------------------------------------------------
Write-Host ""
Write-Host "[2/5] 编译前端界面资产 (Vue 3 + PrimeVue v4)..." -ForegroundColor Yellow

if ($SkipFrontend) {
    Write-Host "  [SKIP] 跳过前端构建 (--SkipFrontend)" -ForegroundColor DarkGray
} else {
    Push-Location "$rootDir\apps\tauri"
    try {
        if (-not (Test-Path "node_modules")) {
            Write-Host "  正在安装前端依赖 (pnpm install)..." -ForegroundColor Cyan
            & pnpm install
            if ($LASTEXITCODE -ne 0) { throw "pnpm install 失败" }
        }
        Write-Host "  执行前端生产环境构建 (pnpm run build)..." -ForegroundColor Cyan
        & pnpm run build
        if ($LASTEXITCODE -ne 0) { throw "前端 pnpm run build 构建失败" }
    } finally {
        Pop-Location
    }
    Write-Host "  [OK] 前端资产编译成功" -ForegroundColor Green
}

# ------------------------------------------------------------------------------
# 3. Build Core Daemon (Rust lan-mesh-daemon)
# ------------------------------------------------------------------------------
Write-Host ""
Write-Host "[3/5] 编译后台核心守护进程 (lan-mesh-daemon)..." -ForegroundColor Yellow

if ($SkipDaemon) {
    Write-Host "  [SKIP] 跳过 Daemon 构建 (--SkipDaemon)" -ForegroundColor DarkGray
} else {
    & cargo build --release -p mesh-daemon
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ERROR] 后台核心守护进程编译失败!" -ForegroundColor Red
        exit 1
    }
    if (-not (Test-Path "$rootDir\target\release\lan-mesh-daemon.exe")) {
        Write-Host "[ERROR] 未在 target\release 下找到 lan-mesh-daemon.exe!" -ForegroundColor Red
        exit 1
    }
    Write-Host "  [OK] 后台核心守护进程编译成功: target\release\lan-mesh-daemon.exe" -ForegroundColor Green
}

Write-Host ""
Write-Host "[3.5/5] 编译并同步原生插件与 WorkBuddy 专家包 (Release)..." -ForegroundColor Yellow
& "$scriptDir\rebuild-core-and-plugins.ps1" -Release -SkipDaemon
if ($LASTEXITCODE -ne 0) {
    Write-Host "[ERROR] 原生插件或 WorkBuddy 专家包构建失败!" -ForegroundColor Red
    exit $LASTEXITCODE
}

# ------------------------------------------------------------------------------
# 4. Build Desktop Executable (Tauri / LanMesh.exe)
# ------------------------------------------------------------------------------
Write-Host ""
Write-Host "[4/5] 编译桌面客户端可执行程序 (Tauri 官方生产嵌入打包)..." -ForegroundColor Yellow

Push-Location "$rootDir\apps\tauri"
try {
    Write-Host "  执行 Tauri 生产环境打包: pnpm tauri build --no-bundle" -ForegroundColor Cyan
    & pnpm tauri build --no-bundle
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ERROR] Tauri 桌面客户端编译失败!" -ForegroundColor Red
        exit 1
    }
} finally {
    Pop-Location
}

$rawExe = "$rootDir\target\release\LanMesh.exe"
if (-not (Test-Path $rawExe)) {
    # 兼容若 target 直接输出了其它名字
    if (Test-Path "$rootDir\target\release\lan-mesh-tauri.exe") {
        Copy-Item -Path "$rootDir\target\release\lan-mesh-tauri.exe" -Destination $rawExe -Force
    } else {
        Write-Host "[ERROR] 未在 target\release 下找到编译产物 LanMesh.exe!" -ForegroundColor Red
        exit 1
    }
}

# 移除带有 tauri 字样的旧临时可执行文件，确保文件名彻底无 tauri
if (Test-Path "$rootDir\target\release\lan-mesh-tauri.exe") {
    Remove-Item -Path "$rootDir\target\release\lan-mesh-tauri.exe" -Force -ErrorAction SilentlyContinue
}

# 创建带版本号的可执行文件: LanMesh-<version>.exe
$versionedExeName = "LanMesh-$buildVersion.exe"
$versionedExePath = "$rootDir\target\release\$versionedExeName"
Copy-Item -Path $rawExe -Destination $versionedExePath -Force

Write-Host "  [OK] 桌面端可执行程序编译成功: $versionedExeName" -ForegroundColor Green

# ------------------------------------------------------------------------------
# 5. Assemble Distribution Package & Portable Directory
# ------------------------------------------------------------------------------
Write-Host ""
Write-Host "[5/5] 组装发布包 (独立绿色便携包与分发产物)..." -ForegroundColor Yellow

$distBaseDir = "$rootDir\dist"
$distLiteDir = "$distBaseDir\lite"
$distFullDir = "$distBaseDir\full"
$distPackageDir = "$distLiteDir\LanMesh-$buildVersion"

if (-not (Test-Path $distBaseDir)) {
    New-Item -ItemType Directory -Path $distBaseDir -Force | Out-Null
}
# 再次清除除当前构建版本之外的历史旧文件与旧包 (保证 dist 绝对纯净)
Get-ChildItem -Path $distBaseDir -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -notlike "*$buildVersion*" -and $_.Name -notin @("lite", "full") } | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue

if (-not (Test-Path $distLiteDir)) {
    New-Item -ItemType Directory -Path $distLiteDir -Force | Out-Null
}
if (Test-Path $distPackageDir) {
    Remove-Item -Path $distPackageDir -Recurse -Force
}
New-Item -ItemType Directory -Path $distPackageDir -Force | Out-Null

# 拷贝桌面客户端：目录内保留唯一的标准 LanMesh.exe，避免目录和安装包内重复打包双份 71MB
Copy-Item -Path $rawExe -Destination "$distPackageDir\LanMesh.exe" -Force
# 同时在 dist 根目录下输出一份独立的带版本号主程序: LanMesh-<version>.exe
Copy-Item -Path $versionedExePath -Destination "$distBaseDir\$versionedExeName" -Force

# 拷贝核心守护进程
Copy-Item -Path "$rootDir\target\release\lan-mesh-daemon.exe" -Destination "$distPackageDir\lan-mesh-daemon.exe" -Force

# 随包内置 MSVC x64 CRT 运行库，确保未安装 VC++ Redist 的目标电脑也能直接运行 lan-mesh-daemon.exe
$crtDlls = @("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll", "concrt140.dll")
$crtSearchDirs = @()
foreach ($vsBase in @("C:\Program Files\Microsoft Visual Studio", "C:\Program Files (x86)\Microsoft Visual Studio")) {
    if (Test-Path $vsBase) {
        $foundDirs = Get-ChildItem -Path $vsBase -Directory -Recurse -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\VC\\Redist\\MSVC\\[^\\]+\\x64\\Microsoft\.VC\d+\.CRT$' -and $_.FullName -notmatch '\\onecore\\' } |
            Sort-Object FullName -Descending |
            Select-Object -ExpandProperty FullName
        if ($foundDirs) { $crtSearchDirs += $foundDirs }
    }
}
$crtSearchDirs += "$env:SystemRoot\System32"

$copiedCrt = @()
foreach ($dllName in $crtDlls) {
    foreach ($dir in $crtSearchDirs) {
        $srcDll = Join-Path $dir $dllName
        if (Test-Path $srcDll) {
            Copy-Item -Path $srcDll -Destination (Join-Path $distPackageDir $dllName) -Force
            $copiedCrt += $dllName
            break
        }
    }
}
if ($copiedCrt.Count -gt 0) {
    Write-Host "  [OK] 已内置 MSVC x64 运行库 DLL: $($copiedCrt -join ', ')" -ForegroundColor Green
} else {
    Write-Host "  [WARN] 未找到 MSVC x64 运行库 DLL，目标机若未装 VC++ 运行库可能无法启动 Daemon" -ForegroundColor DarkYellow
}

# 拷贝 OCR 模型资源 (仅打包高效轻量的 Mobile 蒸馏模型 ~16MB，不打包 203MB 的 Server 超大模型)
if (Test-Path "$rootDir\models\ocr") {
    $distOcr = "$distPackageDir\models\ocr"
    New-Item -ItemType Directory -Path $distOcr -Force | Out-Null
    Get-ChildItem -Path "$rootDir\models\ocr" -File | Where-Object { $_.Name -notlike "*_server.onnx" } | ForEach-Object {
        Copy-Item -Path $_.FullName -Destination $distOcr -Force
    }

    # 也同步至 target\release 确保本地运行可用
    $releaseOcr = "$rootDir\target\release\models\ocr"
    if (-not (Test-Path $releaseOcr)) { New-Item -ItemType Directory -Path $releaseOcr -Force | Out-Null }
    Get-ChildItem -Path "$rootDir\models\ocr" -File | Where-Object { $_.Name -notlike "*_server.onnx" } | ForEach-Object {
        Copy-Item -Path $_.FullName -Destination $releaseOcr -Force
    }
}

# 拷贝 bin 目录 (保留 ffmpeg 等基础组件；mpv 已分离，支持按需独立下载)
if (Test-Path "$rootDir\bin") {
    $distBin = "$distPackageDir\bin"
    New-Item -ItemType Directory -Path $distBin -Force | Out-Null
    Get-ChildItem -Path "$rootDir\bin" | Where-Object { $_.Name -ne "mpv" } | ForEach-Object {
        Copy-Item -Path $_.FullName -Destination $distBin -Recurse -Force
    }
}

# 拷贝默认内置插件: 蓝脉·图片编辑 (com.lanmesh.image-editor，若存在本地或同级 lan-mesh-pro 私有仓)
$proRepoDir = Join-Path (Split-Path -Parent $rootDir) "lan-mesh-pro"
$imgSrcDir = "$rootDir\plugins\lanmesh-image-editor"
if (-not (Test-Path $imgSrcDir)) {
    $imgSrcDir = Join-Path $proRepoDir "plugins\lanmesh-image-editor"
}
$imgExePath = "$imgSrcDir\target\release\lanmesh-image-editor.exe"
if (Test-Path $imgExePath) {
    $imgDstDir = "$distPackageDir\plugins\com.lanmesh.image-editor"
    New-Item -ItemType Directory -Path "$imgDstDir\bin" -Force | Out-Null
    Copy-Item -Path "$imgSrcDir\manifest.toml" -Destination "$imgDstDir\manifest.toml" -Force
    if (Test-Path "$imgSrcDir\AGENT_MANUAL.md") { Copy-Item -Path "$imgSrcDir\AGENT_MANUAL.md" -Destination "$imgDstDir\AGENT_MANUAL.md" -Force }
    if (Test-Path "$imgSrcDir\README.md") { Copy-Item -Path "$imgSrcDir\README.md" -Destination "$imgDstDir\README.md" -Force }
    if (Test-Path "$imgSrcDir\ui") { Copy-Item -Path "$imgSrcDir\ui" -Destination "$imgDstDir\ui" -Recurse -Force }
    if (Test-Path "$imgSrcDir\luts") {
        if (Test-Path "$imgDstDir\luts") { Remove-Item -Path "$imgDstDir\luts" -Recurse -Force }
        Copy-Item -Path "$imgSrcDir\luts" -Destination "$imgDstDir\luts" -Recurse -Force
    }
    Copy-Item -Path $imgExePath -Destination "$imgDstDir\bin\lanmesh-image-editor.exe" -Force
    foreach ($pluginCrt in @("vcruntime140.dll", "vcruntime140_1.dll")) {
        $srcPluginCrt = Join-Path $distPackageDir $pluginCrt
        if (Test-Path $srcPluginCrt) {
            Copy-Item -Path $srcPluginCrt -Destination "$imgDstDir\bin\$pluginCrt" -Force
        }
    }
    Write-Host "  [OK] 已打包默认内置插件: com.lanmesh.image-editor" -ForegroundColor Green
}

# 拷贝打包分发配置 pack-config.json
if (Test-Path "$rootDir\pack-config.json") {
    Copy-Item -Path "$rootDir\pack-config.json" -Destination "$distPackageDir\pack-config.json" -Force
}

# 创建绿色便携一键启动脚本 start.bat (UTF-8 无 BOM)
$startBatContent = @"
@echo off
chcp 65001 >nul
cd /d "%~dp0"
title LanMesh

:: 检查后台 Daemon 是否已运行，未运行则自动启动
tasklist /fi "imagename eq lan-mesh-daemon.exe" 2>nul | find /i "lan-mesh-daemon.exe" >nul
if %ERRORLEVEL% NEQ 0 (
    echo [LanMesh] 正在启动核心守护进程 (lan-mesh-daemon.exe)...
    start "LanMesh Core Daemon" /b "lan-mesh-daemon.exe"
    timeout /t 1 /nobreak >nul
)

:: 启动桌面客户端
echo [LanMesh] 正在启动客户端 LanMesh.exe...
start "" "LanMesh.exe"
"@
Set-Utf8NoBomContent "$distPackageDir\start.bat" $startBatContent

# 创建便携包说明文档 README.txt (UTF-8 无 BOM)
$readmeContent = @"
================================================================================
  LanMesh 局域网分布式空间与算力协同平台 (版本: $buildVersion)
================================================================================

【运行方式】
- 直接双击运行 "LanMesh.exe" 或 "start.bat" 即可开启 LanMesh。
- 首次运行时，Windows 防火墙若弹出提示，请勾选“专用网络”并允许通过，以便局域网内其他设备发现此节点。

【文件说明】
- $versionedExeName   : LanMesh 桌面客户端主程序
- LanMesh.exe          : 客户端主程序入口镜像
- lan-mesh-daemon.exe  : 局域网网络与核心数据守护进程
- models\ocr           : 本地高精度 OCR 文字识别模型库
- bin\                 : 多媒体编解码加速组件（如 ffmpeg；专业播放器 mpv 支持按需独立下载）

【数据存储】
- 系统用户配置与索引缓存默认存储于: %LOCALAPPDATA%\LanMesh
- 绿色便携设计，解压即用，无任何外部系统依赖。
"@
Set-Utf8NoBomContent "$distPackageDir\README.txt" $readmeContent

Write-Host "  [OK] 基础精简包目录组装完毕: $distPackageDir" -ForegroundColor Green

function Invoke-PackEdition([string]$editionTag, [string]$editionOutDir, [string]$editionPkgDir) {
    $zipOut = "$editionOutDir\LanMesh-$buildVersion-$editionTag.zip"
    if (-not $SkipZip) {
        Write-Host "  正在打包 [$editionTag] ZIP 绿色压缩包..." -ForegroundColor Cyan
        if (Test-Path $zipOut) { Remove-Item -Path $zipOut -Force }
        Compress-Archive -Path "$editionPkgDir\*" -DestinationPath $zipOut -Force
        Write-Host "  [OK] [$editionTag] ZIP 绿色包生成成功: $zipOut" -ForegroundColor Green
    }

    $installerBaseName = "LanMesh-Setup-$buildVersion-$editionTag"
    $installerOut = "$editionOutDir\$installerBaseName.exe"
    if ($isccPath -and (Test-Path "$rootDir\installer.iss")) {
        Write-Host "  正在使用 Inno Setup 编译 [$editionTag] 单文件安装包..." -ForegroundColor Cyan
        & $isccPath /DMyAppVersion="$buildVersion" /DAppDistDir="$editionPkgDir" /DAppOutputDir="$editionOutDir" /DAppOutputName="$installerBaseName" "$rootDir\installer.iss"
        if ($LASTEXITCODE -eq 0 -and (Test-Path $installerOut)) {
            Write-Host "  [OK] [$editionTag] 单文件安装包生成成功: $installerOut" -ForegroundColor Green
        } else {
            Write-Host "  [WARN] [$editionTag] Inno Setup 编译未完成，绿色便携包可正常使用。" -ForegroundColor DarkYellow
        }
    }
}

$liteZipPath = "$distLiteDir\LanMesh-$buildVersion-lite.zip"
$liteInstallerPath = "$distLiteDir\LanMesh-Setup-$buildVersion-lite.exe"
$fullPkgDir = "$distFullDir\LanMesh-$buildVersion"
$fullZipPath = "$distFullDir\LanMesh-$buildVersion-full.zip"
$fullInstallerPath = "$distFullDir\LanMesh-Setup-$buildVersion-full.exe"

# 1) 构建 Full 全量版（先从基础精简目录克隆，再注入 mpv 与 face 模型）
if ($Edition -in @("all", "full")) {
    Write-Host ""
    Write-Host "  正在组装 [full] 全量版目录（内置 mpv 专业播放器 + 人脸识别离线模型）..." -ForegroundColor Cyan
    if (-not (Test-Path $distFullDir)) { New-Item -ItemType Directory -Path $distFullDir -Force | Out-Null }
    if (Test-Path $fullPkgDir) { Remove-Item -Path $fullPkgDir -Recurse -Force }
    Copy-Item -Path $distPackageDir -Destination $fullPkgDir -Recurse -Force

    if (Test-Path "$rootDir\bin\mpv") {
        $fullMpvDir = "$fullPkgDir\bin\mpv"
        New-Item -ItemType Directory -Path $fullMpvDir -Force | Out-Null
        Copy-Item -Path "$rootDir\bin\mpv\*" -Destination $fullMpvDir -Recurse -Force
        Write-Host "  [OK] [full] 已注入高清专业播放器: bin\mpv" -ForegroundColor Green
    } else {
        Write-Host "  [WARN] 未找到 $rootDir\bin\mpv，全量版将不包含内置 mpv" -ForegroundColor DarkYellow
    }

    if (Test-Path "$rootDir\models\face") {
        $fullFaceDir = "$fullPkgDir\models\face"
        New-Item -ItemType Directory -Path $fullFaceDir -Force | Out-Null
        Copy-Item -Path "$rootDir\models\face\*" -Destination $fullFaceDir -Recurse -Force
        Write-Host "  [OK] [full] 已注入人脸识别离线模型: models\face" -ForegroundColor Green
    } else {
        Write-Host "  [WARN] 未找到 $rootDir\models\face，全量版将不包含内置人脸模型" -ForegroundColor DarkYellow
    }

    $fullReadme = $readmeContent -replace "专业播放器 mpv 支持按需独立下载", "已内置专业播放器 mpv 与人脸识别离线模型 (全量离线版)"
    Set-Utf8NoBomContent "$fullPkgDir\README.txt" $fullReadme

    Invoke-PackEdition -editionTag "full" -editionOutDir $distFullDir -editionPkgDir $fullPkgDir
}

# 2) 构建 Lite 精简版
if ($Edition -in @("all", "lite")) {
    Write-Host ""
    Invoke-PackEdition -editionTag "lite" -editionOutDir $distLiteDir -editionPkgDir $distPackageDir
} elseif (Test-Path $distLiteDir) {
    Remove-Item -Path $distLiteDir -Recurse -Force -ErrorAction SilentlyContinue
}

# ------------------------------------------------------------------------------
# Summary Output
# ------------------------------------------------------------------------------
function Format-ArtifactSize([string]$p) {
    if (Test-Path $p) {
        $mb = [math]::Round((Get-Item $p).Length / 1MB, 2)
        return " ($mb MB)"
    }
    return ""
}

Write-Host ""
Write-Host "================================================================" -ForegroundColor Green
Write-Host "                  LanMesh 打包构建圆满完成！                    " -ForegroundColor Green
Write-Host "================================================================" -ForegroundColor Green
Write-Host "当前构建版本 : $buildVersion (模式: $Edition)" -ForegroundColor Cyan
Write-Host "无 'tauri' 字样，已严格执行命名与版本规则。" -ForegroundColor Cyan
Write-Host ""
Write-Host "【产物清单】" -ForegroundColor White
Write-Host " 0. 独立程序 (Target) : target\release\$versionedExeName$(Format-ArtifactSize "$rootDir\target\release\$versionedExeName")" -ForegroundColor Gray
if ($Edition -in @("all", "lite")) {
    Write-Host " [Lite 精简版 - dist\lite\]" -ForegroundColor Yellow
    Write-Host "   - 绿色便携目录      : dist\lite\LanMesh-$buildVersion\" -ForegroundColor Gray
    if (Test-Path $liteZipPath) {
        Write-Host "   - 绿色便携 ZIP 包   : dist\lite\LanMesh-$buildVersion-lite.zip$(Format-ArtifactSize $liteZipPath)" -ForegroundColor Gray
    }
    if (Test-Path $liteInstallerPath) {
        Write-Host "   - 一键安装包        : dist\lite\LanMesh-Setup-$buildVersion-lite.exe$(Format-ArtifactSize $liteInstallerPath)" -ForegroundColor Gray
    }
}
if ($Edition -in @("all", "full")) {
    Write-Host " [Full 全量版 - dist\full\]" -ForegroundColor Yellow
    Write-Host "   - 绿色便携目录      : dist\full\LanMesh-$buildVersion\" -ForegroundColor Gray
    if (Test-Path $fullZipPath) {
        Write-Host "   - 绿色便携 ZIP 包   : dist\full\LanMesh-$buildVersion-full.zip$(Format-ArtifactSize $fullZipPath)" -ForegroundColor Gray
    }
    if (Test-Path $fullInstallerPath) {
        Write-Host "   - 一键安装包        : dist\full\LanMesh-Setup-$buildVersion-full.exe$(Format-ArtifactSize $fullInstallerPath)" -ForegroundColor Gray
    }
}
Write-Host "================================================================" -ForegroundColor Green
Write-Host ""
