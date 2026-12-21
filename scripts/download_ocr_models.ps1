# LanMesh PaddleOCR v4 模型下载脚本 (PowerShell 版)
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = "Stop"

Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "             LanMesh 离线高精度 OCR 模型下载助手" -ForegroundColor Cyan
Write-Host "             (百度 PaddleOCR v4 Server 级无损模型)" -ForegroundColor Cyan
Write-Host "================================================================" -ForegroundColor Cyan
Write-Host ""
Write-Host "[提示] 请确保已关闭 VPN 或代理软件，直接走国内直连网络下载速度最快。" -ForegroundColor Yellow
Write-Host ""

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$TargetDir = Join-Path $ScriptDir "..\models\ocr"
$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)

if (-not (Test-Path $TargetDir)) {
    New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
}

$Models = @(
    @{
        Name = "ppocr_keys_v1.txt"
        Desc = "官方中英文字典文件"
        Urls = @(
            "https://gitee.com/paddlepaddle/PaddleOCR/raw/release/2.7/ppocr/utils/ppocr_keys_v1.txt",
            "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/release/2.7/ppocr/utils/ppocr_keys_v1.txt"
        )
    },
    @{
        Name = "ch_PP-OCRv4_det_mobile.onnx"
        Desc = "文本检测轻量模型 (约 4.5 MB)"
        Urls = @(
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/det/ch_PP-OCRv4_det_mobile.onnx"
        )
    },
    @{
        Name = "ch_PP-OCRv4_rec_mobile.onnx"
        Desc = "文本识别轻量模型 (约 10.3 MB)"
        Urls = @(
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx"
        )
    },
    @{
        Name = "ch_ppocr_mobile_v2.0_cls.onnx"
        Desc = "方向分类纠偏模型 (约 0.5 MB)"
        Urls = @(
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/cls/ch_ppocr_mobile_v2.0_cls_mobile.onnx"
        )
    }
)

$index = 1
foreach ($item in $Models) {
    $dest = Join-Path $TargetDir $item.Name
    Write-Host "[$index/4] 检查 $($item.Desc) [$($item.Name)]..." -ForegroundColor Green

    if ((Test-Path $dest) -and ((Get-Item $dest).Length -gt 1024)) {
        $sizeMb = [math]::Round((Get-Item $dest).Length / 1MB, 2)
        Write-Host "       [✓] 文件已存在 ($sizeMb MB)，跳过下载。" -ForegroundColor Gray
    } else {
        $downloaded = $false
        foreach ($url in $item.Urls) {
            Write-Host "       正在下载: $url" -ForegroundColor Gray
            # 优先使用系统 curl.exe（带原生进度条）
            & curl.exe -L --progress-bar -o "$dest" "$url"
            if ($LASTEXITCODE -eq 0 -and (Test-Path $dest) -and ((Get-Item $dest).Length -gt 1024)) {
                $downloaded = $true
                Write-Host "       [+] 下载完成！" -ForegroundColor Green
                break
            } else {
                Write-Host "       [!] 此源下载失败，尝试备用源..." -ForegroundColor Yellow
                if (Test-Path $dest) { Remove-Item $dest -Force }
            }
        }
        if (-not $downloaded) {
            Write-Host "       [X] 下载失败，请检查网络连接。" -ForegroundColor Red
        }
    }
    Write-Host ""
    $index++
}

Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "模型检查完毕！存放目录: $TargetDir" -ForegroundColor Cyan
Write-Host ""
Get-ChildItem -Path $TargetDir | Format-Table Name, Length, LastWriteTime
Write-Host "================================================================" -ForegroundColor Cyan
