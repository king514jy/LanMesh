# ==============================================================================
# LanMesh - 独立人脸识别组件打包脚本 (生成 face-models.zip 供分发上传)
# ==============================================================================
param(
    [string]$OutputDir = "$PSScriptRoot\..\dist"
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$rootDir = (Resolve-Path "$PSScriptRoot\..").Path
$modelsFaceDir = "$rootDir\models\face"

if (-not (Test-Path $modelsFaceDir)) {
    Write-Host "[ERROR] 未找到本地人脸模型目录: $modelsFaceDir" -ForegroundColor Red
    exit 1
}

$detModel = "$modelsFaceDir\det_10g.onnx"
$recModel = "$modelsFaceDir\w600k_r50.onnx"

if (-not (Test-Path $detModel) -or -not (Test-Path $recModel)) {
    Write-Host "[ERROR] 人脸模型目录缺少核心模型文件 (det_10g.onnx 或 w600k_r50.onnx)!" -ForegroundColor Red
    exit 1
}

if (-not (Test-Path $OutputDir)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}

$zipPath = "$OutputDir\face-models.zip"
if (Test-Path $zipPath) {
    Remove-Item -Path $zipPath -Force
}

Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "       LanMesh - 正在压缩独立人脸识别组件包 (face-models.zip)   " -ForegroundColor Cyan
Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "源目录: $modelsFaceDir" -ForegroundColor Yellow
Write-Host "目标包: $zipPath" -ForegroundColor Yellow

# 使用 .NET 压缩，将 models/face 目录下的文件直接压缩到 zip 根级
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($modelsFaceDir, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $false)

$fileSize = (Get-Item $zipPath).Length
$sizeMb = [math]::Round($fileSize / 1MB, 2)

# 生成适配魔搭社区 (ModelScope) 规范的 README 文件 (UTF-8 无 BOM)
$readmePath = "$OutputDir\face-models-README.md"
$readmeContent = @'
# LanMesh 人脸识别离线模型包（face-models.zip）

## 1. 模型概述

`lanmesh-face-models` 是为 **LanMesh 跨端桌面工作台** 打包的**纯本地离线人脸检测与识别 ONNX 模型组件包**。  
所有推理均在用户本机通过 ONNX Runtime 本地完成，**照片与人脸特征数据全程不出本地电脑**，兼顾个人隐私安全与跨设备相册检索效率。

---

## 2. 模型介绍

本仓库提供的 `face-models.zip` 为精简分装包（解压即位于根目录，无多余嵌套文件夹），包含以下 3 个核心 ONNX 模型文件：

| 文件名 | 大致体积 | 模型架构 / 来源 | 核心职责 |
| :--- | :--- | :--- | :--- |
| `det_10g.onnx` | 约 16.1 MB | InsightFace SCRFD-10GF | 人脸检测与 5 点关键点定位（用于人脸对齐裁剪） |
| `w600k_r50.onnx` | 约 166.3 MB | InsightFace WebFace600K ResNet50 | 提取 512 维人脸特征向量（用于人物聚类与以图搜人） |
| `genderage.onnx` | 约 1.26 MB | InsightFace GenderAge | 辅助估计人物年龄段与性别属性 |

`face-models.zip` 压缩包根级结构：

```text
face-models.zip
├── det_10g.onnx
├── w600k_r50.onnx
└── genderage.onnx
```

---

## 3. 模型训练

本仓库**不包含从头训练流程**，所分发权重直接源自 **InsightFace** 开源社区公开发布的预训练模型体系（基于大规模人脸公开数据集训练并导出为标准 ONNX 格式）：

- **检测模型**：SCRFD-10GF（针对高精度与高帧率平衡优化的轻量人脸检测器）；
- **识别模型**：基于 WebFace600K 数据集训练的 ResNet50 骨干网络（ArcFace 损失训练），输出归一化 512 维特征向量；
- **属性模型**：轻量级性别与年龄回归分类网络。

本仓库仅针对桌面客户端离线场景进行**精简筛选、格式校验与单包归档**，未改动原始网络结构与权重参数。

---

## 4. 模型推理

### 4.1 在 LanMesh 客户端中使用（自动下载与推理）
1. LanMesh 桌面端内置了按需下载器，启动人脸相册功能时会自动从本仓库拉取 `face-models.zip` 并解压至应用数据目录；
2. 后台由 Rust 常驻推理引擎调用 **ONNX Runtime** 依次执行：
   - `det_10g.onnx` 检测图像中的人脸框与五官关键点；
   - 仿射变换对齐裁剪出标准人脸区域；
   - `w600k_r50.onnx` 提取 512 维特征向量并写入本地向量索引，支持离线人物聚类与相似度检索。

### 4.2 通用 Python / ONNX Runtime 加载验证示例

```python
import onnxruntime as ort

# 验证三个 ONNX 模型均可正常加载推理
for name in ["det_10g.onnx", "w600k_r50.onnx", "genderage.onnx"]:
    sess = ort.InferenceSession(name, providers=["CPUExecutionProvider"])
    inputs = [(i.name, i.shape) for i in sess.get_inputs()]
    print(f"{name} loaded, inputs={inputs}")
```

---

## 5. 模型效果与适用场景

- **检测与召回表现**：`SCRFD-10GF` 对日常照片、合影、侧脸及中小尺寸人脸均有稳定检出率，在普通桌面 CPU 上单张常规照片检测耗时通常在数十毫秒级；
- **聚类与检索精度**：`WebFace600K ResNet50` 提取的 512 维特征在家庭相册、个人素材库及工作室人像归档场景下具备较高的同人聚簇准确度；
- **适用硬件环境**：无需独立显卡，现代 x86_64（Windows）与 Apple Silicon（macOS）CPU 即可流畅运行；
- **使用边界说明**：极端低照度、重度遮挡或超远景极小人脸场景下，识别准确度会有所下降；本组件仅用于个人或团队本地相册管理与检索。

---

## 6. 许可与致谢

- 模型权重与网络结构致谢 [InsightFace](https://github.com/deepinsight/insightface) 开源项目；
- 使用或再分发本模型包时，请同时遵守 InsightFace 原项目及对应数据集的相关许可协议（非商业研究/个人学习或按原协议授权范围使用）。
'@
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($readmePath, $readmeContent, $utf8NoBom)

Write-Host ""
Write-Host "[OK] 人脸识别组件包压缩完成: $zipPath ($sizeMb MB)" -ForegroundColor Green
Write-Host "[OK] 魔搭 README 文档生成完成: $readmePath" -ForegroundColor Green
Write-Host "后续分发说明:" -ForegroundColor Cyan
Write-Host "  1. 将该 face-models.zip 上传至您的魔搭仓库 (ModelScope) 或对象存储/CDN" -ForegroundColor Gray
Write-Host "  2. 将 face-models-README.md 的内容复制到魔搭仓库的 README.md 中" -ForegroundColor Gray
Write-Host "  3. 在根目录 pack-config.json 中填入该直链下载地址并执行打包即可生效！" -ForegroundColor Gray
