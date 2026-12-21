# ==============================================================================
# LanMesh - Tauri v2 自动更新 Manifest 生成脚本 (生成 dist/latest.json)
# ==============================================================================
param(
    [string]$DistDir = "$PSScriptRoot\..\dist",
    [string]$BaseDownloadUrl = "",
    [string]$Notes = "LanMesh 最新版本发布与体验优化"
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$rootDir = (Resolve-Path "$PSScriptRoot\..").Path
$versionJsonPath = "$rootDir\version.json"
$packConfigPath = "$rootDir\pack-config.json"

$currentVersion = "1.0.0"
if (Test-Path $versionJsonPath) {
    $vState = Get-Content -Path $versionJsonPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($vState.version) { $currentVersion = $vState.version }
}

$downloadBase = $BaseDownloadUrl
if (-not $downloadBase -and (Test-Path $packConfigPath)) {
    $packConfig = Get-Content -Path $packConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($packConfig.updater -and $packConfig.updater.endpoint) {
        $endpoint = $packConfig.updater.endpoint
        $downloadBase = $endpoint.Substring(0, $endpoint.LastIndexOf("/"))
    }
}
if (-not $downloadBase) {
    $downloadBase = "https://assets.quantumcatt.com/releases"
}

Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "       LanMesh - 生成 Tauri 自动更新清单 (latest.json)          " -ForegroundColor Cyan
Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "当前版本: $currentVersion" -ForegroundColor Yellow
Write-Host "分发基址: $downloadBase" -ForegroundColor Yellow

$platforms = @{}

# 1. 扫描 Windows 安装包与便携包
$winSetup = Get-ChildItem -Path $DistDir -Filter "LanMesh-Setup-$currentVersion.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $winSetup) {
    $winSetup = Get-ChildItem -Path $DistDir -Filter "LanMesh-$currentVersion.zip" -ErrorAction SilentlyContinue | Select-Object -First 1
}
if ($winSetup) {
    $sigFile = "$($winSetup.FullName).sig"
    $sigContent = ""
    if (Test-Path $sigFile) {
        $sigContent = (Get-Content -Path $sigFile -Raw -Encoding UTF8).Trim()
    }
    $platforms["windows-x86_64"] = @{
        url = "$downloadBase/$($winSetup.Name)"
        signature = $sigContent
    }
    Write-Host "  [Windows] 已注册平台安装包: $($winSetup.Name)" -ForegroundColor Green
}

# 2. 扫描 macOS 产物 (aarch64 / x86_64)
$macArm = Get-ChildItem -Path $DistDir -Filter "*$currentVersion*aarch64*.tar.gz" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($macArm) {
    $sigFile = "$($macArm.FullName).sig"
    $sigContent = if (Test-Path $sigFile) { (Get-Content -Path $sigFile -Raw -Encoding UTF8).Trim() } else { "" }
    $platforms["darwin-aarch64"] = @{
        url = "$downloadBase/$($macArm.Name)"
        signature = $sigContent
    }
    Write-Host "  [macOS ARM] 已注册 Apple Silicon 架构包: $($macArm.Name)" -ForegroundColor Green
}

$macIntel = Get-ChildItem -Path $DistDir -Filter "*$currentVersion*x86_64*.tar.gz" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($macIntel) {
    $sigFile = "$($macIntel.FullName).sig"
    $sigContent = if (Test-Path $sigFile) { (Get-Content -Path $sigFile -Raw -Encoding UTF8).Trim() } else { "" }
    $platforms["darwin-x86_64"] = @{
        url = "$downloadBase/$($macIntel.Name)"
        signature = $sigContent
    }
    Write-Host "  [macOS Intel] 已注册 Intel 架构包: $($macIntel.Name)" -ForegroundColor Green
}

$manifest = [ordered]@{
    version = $currentVersion
    notes = $Notes
    pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = $platforms
}

$manifestJson = $manifest | ConvertTo-Json -Depth 5
$outputLatestPath = "$DistDir\latest.json"
[System.IO.File]::WriteAllText($outputLatestPath, $manifestJson, [System.Text.Encoding]::UTF8)

Write-Host ""
Write-Host "[OK] 最新版本清单生成成功: $outputLatestPath" -ForegroundColor Green
Write-Host "后续分发说明:" -ForegroundColor Cyan
Write-Host "  1. 将 dist\ 目录下生成的安装包与 latest.json 一同上传到您的对象存储/CDN 目录" -ForegroundColor Gray
Write-Host "  2. 客户端启动时将自动请求 latest.json 校验版本并静默/提示升级！" -ForegroundColor Gray
