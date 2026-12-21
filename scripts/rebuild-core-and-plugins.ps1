param(
    [switch]$Release,
    [switch]$SkipDaemon
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    $profileName = if ($Release) { "Release" } else { "Debug" }
    Write-Host "========================================================" -ForegroundColor Cyan
    Write-Host "  LanMesh 核心服务 + 原生插件 + WorkBuddy 专家包 一键重编 ($profileName)" -ForegroundColor Cyan
    Write-Host "========================================================" -ForegroundColor Cyan
    Write-Host ""

    # 1. 清理占用进程，防止覆盖 exe 时被锁
    Write-Host "[1/4] 正在检查并结束运行中的 daemon / 图片编辑插件进程..." -ForegroundColor Yellow
    foreach ($procName in @("lan-mesh-daemon", "lanmesh-image-editor")) {
        Get-Process -Name $procName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 400

    # 2. 编译核心后端 mesh-daemon
    Write-Host ""
    $daemonExe = if ($Release) {
        Join-Path $repoRoot "target\release\lan-mesh-daemon.exe"
    } else {
        Join-Path $repoRoot "target\debug\lan-mesh-daemon.exe"
    }
    if ($SkipDaemon) {
        Write-Host "[2/4] 跳过 mesh-daemon 编译 (-SkipDaemon)" -ForegroundColor DarkGray
    } else {
        Write-Host "[2/4] 正在编译核心后端 (mesh-daemon)..." -ForegroundColor Yellow
        if ($Release) {
            & cargo build -p mesh-daemon --release
        } else {
            & cargo build -p mesh-daemon
        }
        if ($LASTEXITCODE -ne 0) {
            throw "mesh-daemon 编译失败 (exit code: $LASTEXITCODE)"
        }
        if (-not (Test-Path $daemonExe)) {
            throw "未找到编译产物: $daemonExe"
        }
    }

    # 3. 编译并同步 蓝脉·图片编辑 插件到 AppData（兼容同级 ../lan-mesh-pro 私有仓；开源仓单独编译时自动跳过）
    Write-Host ""
    Write-Host "[3/4] 正在检查并编译 蓝脉·图片编辑 (lanmesh-image-editor)..." -ForegroundColor Yellow
    $proRepoRoot = Join-Path (Split-Path -Parent $repoRoot) "lan-mesh-pro"
    $imgRoot = Join-Path $repoRoot "plugins\lanmesh-image-editor"
    if (-not (Test-Path $imgRoot)) {
        $imgRoot = Join-Path $proRepoRoot "plugins\lanmesh-image-editor"
    }
    $imgManifest = Join-Path $imgRoot "Cargo.toml"
    $appDataDir = [Environment]::GetFolderPath("ApplicationData")
    $targetDir = Join-Path $appDataDir "LanMesh\plugins\com.lanmesh.image-editor"
    $targetBinDir = Join-Path $targetDir "bin"
    $hasImgPlugin = $false

    if (Test-Path $imgManifest) {
        if ($Release) {
            & cargo build --manifest-path $imgManifest --release
            $imgExe = Join-Path $imgRoot "target\release\lanmesh-image-editor.exe"
        } else {
            & cargo build --manifest-path $imgManifest
            $imgExe = Join-Path $imgRoot "target\debug\lanmesh-image-editor.exe"
        }
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path $imgExe)) {
            throw "lanmesh-image-editor 编译失败 (exit code: $LASTEXITCODE)"
        }

        New-Item -ItemType Directory -Path $targetBinDir -Force | Out-Null
        Copy-Item -Path (Join-Path $imgRoot "manifest.toml") -Destination (Join-Path $targetDir "manifest.toml") -Force
        if (Test-Path (Join-Path $imgRoot "AGENT_MANUAL.md")) {
            Copy-Item -Path (Join-Path $imgRoot "AGENT_MANUAL.md") -Destination (Join-Path $targetDir "AGENT_MANUAL.md") -Force
        }
        $uiSrc = Join-Path $imgRoot "ui"
        $uiDst = Join-Path $targetDir "ui"
        if (Test-Path $uiSrc) {
            if (Test-Path $uiDst) {
                Remove-Item -Path $uiDst -Recurse -Force
            }
            Copy-Item -Path $uiSrc -Destination $uiDst -Recurse -Force
        }
        $lutsSrc = Join-Path $imgRoot "luts"
        $lutsDst = Join-Path $targetDir "luts"
        if (Test-Path $lutsSrc) {
            if (Test-Path $lutsDst) {
                Remove-Item -Path $lutsDst -Recurse -Force
            }
            Copy-Item -Path $lutsSrc -Destination $lutsDst -Recurse -Force
        }
        Copy-Item -Path $imgExe -Destination (Join-Path $targetBinDir "lanmesh-image-editor.exe") -Force
        $hasImgPlugin = $true
    } else {
        Write-Host "  [SKIP] 未检测到闭源插件源码 lanmesh-image-editor（纯开源模式跳过）" -ForegroundColor DarkGray
    }

    # 4. 重新打包 WorkBuddy 专家包（兼容同级 ../lan-mesh-pro 私有仓；开源仓单独编译时自动跳过）
    Write-Host ""
    Write-Host "[4/4] 正在检查并打包 WorkBuddy 专家包..." -ForegroundColor Yellow
    $wbRoot = Join-Path $repoRoot "plugins\workbuddy-lanmesh"
    if (-not (Test-Path $wbRoot)) {
        $wbRoot = Join-Path $proRepoRoot "plugins\workbuddy-lanmesh"
    }
    $distDir = Join-Path $repoRoot "dist"
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
    $zipPath = Join-Path $distDir "lanmesh-workbuddy-plugin.zip"
    $hasWbPlugin = $false

    if (Test-Path $wbRoot) {
        if (Test-Path $zipPath) {
            Remove-Item -Path $zipPath -Force
        }
        Add-Type -AssemblyName System.IO.Compression
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
        try {
            $files = Get-ChildItem -Path $wbRoot -Recurse -File
            foreach ($f in $files) {
                $rel = $f.FullName.Substring($wbRoot.Length).TrimStart('\', '/').Replace('\', '/')
                $entryName = "lanmesh-workbuddy-plugin/$rel"
                [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                    $zip,
                    $f.FullName,
                    $entryName,
                    [System.IO.Compression.CompressionLevel]::Optimal
                ) | Out-Null
            }
        } finally {
            $zip.Dispose()
        }
        $hasWbPlugin = $true
    } else {
        Write-Host "  [SKIP] 未检测到 WorkBuddy 专家包源码（纯开源模式跳过）" -ForegroundColor DarkGray
    }

    $daemonMb = if (Test-Path $daemonExe) { [math]::Round((Get-Item $daemonExe).Length / 1MB, 2) } else { 0 }

    Write-Host ""
    Write-Host "========================================================" -ForegroundColor Green
    Write-Host "  [OK] 全部重编与同步完成 ($profileName)" -ForegroundColor Green
    Write-Host "  - 核心服务: $daemonExe ($daemonMb MB)" -ForegroundColor Green
    if ($hasImgPlugin) {
        $imgMb = [math]::Round((Get-Item (Join-Path $targetBinDir "lanmesh-image-editor.exe")).Length / 1MB, 2)
        Write-Host "  - 图片编辑: $targetBinDir\lanmesh-image-editor.exe ($imgMb MB)" -ForegroundColor Green
    }
    if ($hasWbPlugin) {
        $zipKb = [math]::Round((Get-Item $zipPath).Length / 1KB, 1)
        Write-Host "  - 专家上传包: $zipPath ($zipKb KB)" -ForegroundColor Green
    }
    Write-Host "========================================================" -ForegroundColor Green

    # 5. 同步最新技能到本地 WorkBuddy 目录
    $syncScript = Join-Path $PSScriptRoot "sync-workbuddy-skills.ps1"
    if (Test-Path $syncScript) {
        Write-Host ""
        & $syncScript
    }
} finally {
    Pop-Location
}
