# LanMesh（蓝脉）

[English](README.md) | **简体中文**

**本地优先（Local-First）的局域网极速文件协同、智能媒体库与个人多机工作台。**  
基于 **Rust + Tauri 2.0 + Vue 3** 构建，数据与推理 100% 留在本机，无需购买 NAS 或上传公有云，让你的多台 Windows / macOS 电脑与局域网设备无缝融为一体。

---

## ✨ 核心特性

- **⚡ 局域网零配置发现与满速互传**
  - 同一局域网自动发现（mDNS），Windows / macOS 对等直连，文件拖拽极速传输、剪贴板实时同步、目录直读与在线预览。
- **🧠 本地隐私 AI 知识库与全屋文档秒搜**
  - 本地全文索引（SQLite FTS5）与跨设备协同检索；支持接入本地/云端大模型进行文档智能总结，敏感资料全程不出内网。
- **🔍 本机三层空间与独立轻量文件名快搜**
  - 支持全盘免索引实时直读、仅本机私密深度解析与局域网共享按需分层；针对非共享/非深度解析目录提供独立 SQLite（FTS5 `trigram`）本地文件名快搜，零常驻监听、启动闲时对账、平时几乎零内存占用。
- **🖼️ 照片 / 影音 / 音乐媒体中心**
  - 相册瀑布流与地图视图、电影海报墙、无损音乐播放；内置轻量本地 OCR 搜图/搜文档，并支持按需下载本地离线人脸识别组件。
- **🚀 闲时局域网算力协同**
  - 轻薄本可借用同局域网台式机的充沛算力协助处理任务；自带智能空闲保护，只要主机正在使用电脑就自动让路，不影响日常办公。
- **🧩 主题皮肤与原生插件架构**
  - 前端主题与业务逻辑彻底解耦（Pinia Store 注入，纯 UI 外壳），支持热切换皮肤；
  - 开源仓库内置**桌面截图/录屏插件**（`mesh-screenshot`）与默认清新绿主题（`default_nature_green`），并支持加载独立原生插件（`.lmp`）与扩展皮肤包。
- **🪶 轻量化按需扩展（设置 → 辅助工具）**
  - 主安装包保持轻巧，可在「设置 → 辅助工具」中按需一键下载高清专业播放器（`mpv`）、全能视频解码扩展（完整版 `ffmpeg`）与离线人脸识别组件。

---

## 📥 下载与安装

请前往本仓库的 **Releases** 页面下载对应系统的安装包（推荐使用 **Lite 精简版**，需要高级组件时在软件内按需下载；离线环境可选 **Full 全量版**）：

| 版本形态 | 适用场景 | 包含内容 |
| :--- | :--- | :--- |
| **Lite 精简版**（推荐） | 日常使用、在线按需扩展 | 客户端主程序 + 核心守护进程 + 内置 OCR + 基础视频解码 + 开源截图插件 |
| **Full 全量离线版** | 内网/离线环境一步到位 | Lite 全部内容 + 内置 `mpv` 高清专业播放器 + 离线人脸识别模型 |

### 🛡️ Windows 安全软件（360 等）误报说明

由于开源个人项目默认未购买商业代码签名证书，且后台守护进程 `lan-mesh-daemon.exe` 会在本地执行文件索引与局域网传输，部分安全软件（如 360 安全卫士极智守护）可能会将其误报为“可疑文件同步/勒索行为”：

- **用户放行方式**：在拦截弹窗中选择**“信任此程序 / 允许”**，或在安全软件的信任区中添加安装目录 `C:\Program Files\LanMesh\`。
- **版本发布自查（维护者）**：正式对外发布新版本后，建议将安装包与 `lan-mesh-daemon.exe` 提交至 **360 软件开放平台**（免费白名单认证 / 误报申诉）；若通过 GitHub 公开 CI 构建，也可申请 **SignPath Foundation** 免费开源代码签名。

---

## 🏗️ 整体架构

LanMesh 严格遵循 **“Rust 底座统管数据与核心逻辑，前端仅作轻量 UI 外壳”** 的分离原则，本机与远端设备通过完全对等的 HTTP RESTful + WebSocket 协议通信：

```mermaid
flowchart TB
    subgraph UI["Tauri 2.0 前端外壳 (Vue 3 + Tailwind + Pinia)"]
        Theme["可插拔主题皮肤层（纯 UI 渲染外壳）"]
        Store["Pinia Stores（唯一前端状态与 API 收口）"]
        Theme <--> Store
    end

    subgraph Daemon["Rust 核心守护进程 (mesh-daemon)"]
        API["Axum HTTP REST + WebSocket 网关 (16850)"]
        Core["mesh-core（文件浏览 / 索引 / 同步 / 媒体 / 辅助工具）"]
        Compute["mesh-compute（常驻多 Worker 单队列算力池）"]
        API --> Core
        API --> Compute
    end

    subgraph Ext["独立进程边界扩展"]
        OpenExt["开源内置插件：桌面截图与录屏 (mesh-screenshot)"]
        ExtPlugin["外部原生插件 (.lmp) 与自定义皮肤包"]
    end

    Store <-->|"127.0.0.1 / LAN IP (HTTP & WS)"| API
    Daemon <-->|"独立进程 / HTTP / WS 契约"| OpenExt
    Daemon <-.->|"独立进程 / HTTP / WS 契约"| ExtPlugin
```

---

## 📁 开源仓库目录结构

```text
lan-mesh/
├── Cargo.toml                  # Rust Workspace 配置 (GPL-3.0-only)
├── LICENSE                     # GPL-3.0 开源协议
├── pack-config.json            # 打包与外置组件/更新源配置
├── installer.iss               # Windows Inno Setup 安装脚本
├── build.bat / build-mac.sh    # Windows / macOS 一键双版本构建脚本 (lite / full)
│
├── crates/                     # Rust 核心源码
│   ├── mesh-protocol/          # 跨端 REST / WebSocket 公共协议契约
│   ├── mesh-core/              # 文件系统、SQLite 索引、mDNS、媒体与辅助工具管理
│   ├── mesh-compute/           # 局域网算力调度抽象
│   ├── mesh-ocr/               # 本地离线 OCR 识别引擎
│   ├── mesh-screenshot/        # 【开源内置插件】原生桌面截图与录屏工具
│   └── mesh-daemon/            # 独立常驻守护进程与 API 网关
│
├── apps/tauri/                 # Tauri 2.0 + Vue 3 桌面客户端
│   └── src/themes/packages/
│       └── default_nature_green/ # 【开源默认皮肤】清新自然绿主题
│
├── scripts/                    # Windows 构建与模型打包辅助脚本
├── build_mac/                  # macOS 签名与苹果公证分步脚本
└── docker/                     # NAS / Linux Docker 无头节点部署模板
```

---

## 🛠️ 从源码构建

### 环境要求
- **Rust**（stable，建议 `1.80+`）
- **Node.js**（`20+`）与 **pnpm**
- **Windows**：Inno Setup 7（用于生成 `.exe` 一键安装包）
- **macOS**：Xcode Command Line Tools

### 外置媒体组件与模型准备（不随 Git 仓库分发）
由于体积较大，下列二进制引擎与模型文件已配置 `.gitignore`，**不会随 Git 仓库分发**（纯源码编译与启动本身不强制依赖它们，按需准备即可）：

| 目录 / 组件 | 作用说明 | 获取与放置方式 |
| :--- | :--- | :--- |
| **`models/ocr/`**（推荐） | 本地离线文字识别模型（约 `15.5 MB`） | 运行根目录脚本自动拉取：`python download_ocr_models.py` |
| **`bin/ffmpeg/`**（推荐） | 视频缩略图生成与录屏转码 | **Windows**：`winget install Gyan.FFmpeg` 或将 `ffmpeg.exe` 放入 `bin/ffmpeg/ffmpeg.exe`<br>**macOS**：`brew install ffmpeg` 或将 `ffmpeg` 放入 `bin/ffmpeg/ffmpeg` |
| **`bin/mpv/`**（可选） | 高清专业播放器（用于播放高规格视频或打 `Full` 包） | **Windows**：将 `mpv.exe` 放入 `bin/mpv/mpv.exe`<br>**macOS**：`brew install mpv`（缺失时自动回退系统播放器） |
| **`models/face/`**（可选） | 离线人脸识别模型（约 `184 MB`，用于打 `Full` 包或本地调试） | 从 InsightFace 官方下载 [buffalo_l.zip](https://github.com/deepinsight/insightface/releases/download/v0.7/buffalo_l.zip)，解压取出 `det_10g.onnx`、`w600k_r50.onnx`、`genderage.onnx` 放入 `models/face/`（日常运行也可在软件「设置 → 辅助工具」按需下载） |

### 本地开发启动
```bash
# 1. 下载轻量 OCR 模型（约 15.5MB）
python download_ocr_models.py

# 2. 启动 Rust 核心守护进程
cargo run -p mesh-daemon

# 3. 启动 Tauri 桌面客户端（新终端）
cd apps/tauri
pnpm install
pnpm tauri dev
```

### 一键发布打包（同时产出 `dist/lite/` 与 `dist/full/`）
- **Windows**：
  ```powershell
  .\build.bat              # 同时打包 Lite 与 Full 版
  .\build.bat -Edition lite # 仅打包 Lite 精简版
  ```
- **macOS**：
  ```bash
  chmod +x build-mac.sh
  ./build-mac.sh --edition lite
  ```
  如需完整签名与苹果公证，请参阅 [build_mac/README.md](build_mac/README.md)。

---

## 📜 开源协议

本项目基于 **GNU General Public License v3.0 (`GPL-3.0-only`)** 协议开源，详见 [LICENSE](LICENSE)。
