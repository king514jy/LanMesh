# LanMesh

**English** | [简体中文](README.zh-CN.md)

**A Local-First LAN file collaboration, smart media library, and multi-device desktop workspace.**  
Built with **Rust + Tauri 2.0 + Vue 3**, keeping 100% of your data and inference on your own hardware — no NAS purchase or public cloud upload required.

---

## ✨ Key Features

- **⚡ Zero-Config LAN Discovery & High-Speed Transfer**
  - Automatic mDNS peer discovery across Windows & macOS, fast drag-and-drop file transfer, real-time clipboard sync, direct directory browsing, and instant preview.
- **🧠 Private Local AI Knowledge Base**
  - Built-in SQLite FTS5 full-text indexing and federated cross-device search, with support for local or cloud LLMs to summarize documents while keeping sensitive data inside your LAN.
- **🔍 Local-First Three-Tier Space & Quick Filename Search**
  - Live-browse local drives without forced indexing, selectively enable private deep analysis, and search local filenames in milliseconds via an isolated SQLite FTS5 (`trigram`) index (reconciled when idle, near-zero idle RAM, zero background watchers).
- **🖼️ Smart Photo, Video & Music Hub**
  - Masonry & map photo galleries, movie poster wall, and lossless audio playback; includes lightweight local OCR search and optional on-demand offline face recognition.
- **🚀 Idle LAN Compute Mesh**
  - Offload heavy tasks from laptops to an idle desktop workstation on the same LAN, with automatic foreground-activity yield so daily work is never interrupted.
- **🧩 Decoupled Themes & Native Plugin Architecture**
  - Clean separation between Pinia state stores and pure-UI theme skins with hot-swapping;
  - Includes the open-source native screenshot & screen recorder plugin (`mesh-screenshot`) and default theme (`default_nature_green`), plus support for external `.lmp` plugins and custom theme packages.
- **🪶 Lightweight On-Demand Auxiliary Tools**
  - Keep the base installer slim and download the `mpv` high-spec player, full `ffmpeg` codecs, or offline face recognition models anytime via **Settings → Auxiliary Tools**.

---

## 📥 Download & Installation

Download the installer for your platform from this repository's **Releases** page (**Lite** is recommended for most users; **Full** is ideal for offline environments):

| Edition | Best For | Included Components |
| :--- | :--- | :--- |
| **Lite** (Recommended) | Daily use with on-demand downloads | Desktop app + Rust daemon + built-in OCR + standard video codecs + open-source screenshot plugin |
| **Full** (All-in-One) | Air-gapped / offline setups | Everything in Lite + bundled `mpv` media player + offline face recognition models |

---

## 🏗️ Architecture

LanMesh strictly separates data/logic (Rust core) from presentation (thin Tauri + Vue 3 UI), communicating over symmetric HTTP REST and WebSocket contracts:

```mermaid
flowchart TB
    subgraph UI["Tauri 2.0 Desktop Shell (Vue 3 + Tailwind + Pinia)"]
        Theme["Pluggable UI Theme Layer (Pure Presentation)"]
        Store["Pinia Stores (Unified Frontend State & API)"]
        Theme <--> Store
    end

    subgraph Daemon["Rust Core Daemon (mesh-daemon)"]
        API["Axum HTTP REST + WebSocket Gateway (16850)"]
        Core["mesh-core (Files / Index / Sync / Media / Tools)"]
        Compute["mesh-compute (Resident Multi-Worker Single-Queue Pool)"]
        API --> Core
        API --> Compute
    end

    subgraph Ext["Process-Isolated Extensions"]
        OpenExt["Built-in Open-Source Plugin: Screenshot & Recorder (mesh-screenshot)"]
        ExtPlugin["External Native Plugins (.lmp) & Custom Theme Packages"]
    end

    Store <-->|"127.0.0.1 / LAN IP (HTTP & WS)"| API
    Daemon <-->|"Process / HTTP / WS Contract"| OpenExt
    Daemon <-.->|"Process / HTTP / WS Contract"| ExtPlugin
```

---

## 📁 Repository Structure

```text
lan-mesh/
├── Cargo.toml                  # Rust Workspace configuration (GPL-3.0-only)
├── LICENSE                     # GPL-3.0 License
├── pack-config.json            # Packaging, external component, and updater config
├── installer.iss               # Windows Inno Setup installer script
├── build.bat / build-mac.sh    # Windows / macOS dual-edition build scripts (lite / full)
│
├── crates/                     # Rust core crates
│   ├── mesh-protocol/          # Shared REST / WebSocket DTOs and contracts
│   ├── mesh-core/              # Filesystem, SQLite indexing, mDNS, media & tools manager
│   ├── mesh-compute/           # LAN compute scheduling abstractions
│   ├── mesh-ocr/               # Local offline OCR engine
│   ├── mesh-screenshot/        # [Open-Source Plugin] Native screenshot & recorder
│   └── mesh-daemon/            # Standalone background daemon & API gateway
│
├── apps/tauri/                 # Tauri 2.0 + Vue 3 desktop client
│   └── src/themes/packages/
│       └── default_nature_green/ # [Default Theme] Nature Green theme
│
├── scripts/                    # Windows build & model packaging helpers
├── build_mac/                  # macOS signing & notarization step-by-step scripts
└── docker/                     # NAS / Linux Docker headless node templates
```

---

## 🛠️ Build from Source

### Prerequisites
- **Rust** (stable, `1.80+` recommended)
- **Node.js** (`20+`) and **pnpm**
- **Windows**: Inno Setup 7 (for `.exe` installer generation)
- **macOS**: Xcode Command Line Tools

### External Media Binaries & Models (Not Tracked in Git)
Due to their size, the following binaries and model weights are excluded via `.gitignore` (core compilation and startup do not strictly require them):

| Directory | Purpose | How to Obtain |
| :--- | :--- | :--- |
| **`models/ocr/`** (Recommended) | Local offline OCR models (~`15.5 MB`) | Run `python download_ocr_models.py` from repo root |
| **`bin/ffmpeg/`** (Recommended) | Video thumbnails & screen recording | **Windows**: `winget install Gyan.FFmpeg` or place `ffmpeg.exe` in `bin/ffmpeg/ffmpeg.exe`<br>**macOS**: `brew install ffmpeg` or place `ffmpeg` in `bin/ffmpeg/ffmpeg` |
| **`bin/mpv/`** (Optional) | High-spec media player (or `Full` bundle) | **Windows**: place `mpv.exe` in `bin/mpv/mpv.exe`<br>**macOS**: `brew install mpv` (falls back to system player if absent) |
| **`models/face/`** (Optional) | Offline face recognition (~`184 MB`, for `Full` bundle) | Download [buffalo_l.zip](https://github.com/deepinsight/insightface/releases/download/v0.7/buffalo_l.zip) from InsightFace, extract `det_10g.onnx`, `w600k_r50.onnx`, `genderage.onnx` into `models/face/` (or download in-app via Settings → Auxiliary Tools) |

### Local Development
```bash
# 1. Download lightweight OCR models (~15.5 MB)
python download_ocr_models.py

# 2. Start Rust core daemon
cargo run -p mesh-daemon

# 3. Start Tauri desktop client (in another terminal)
cd apps/tauri
pnpm install
pnpm tauri dev
```

### Release Packaging (`dist/lite/` & `dist/full/`)
- **Windows**:
  ```powershell
  .\build.bat              # Build both Lite and Full editions
  .\build.bat -Edition lite # Build Lite edition only
  ```
- **macOS**:
  ```bash
  chmod +x build-mac.sh
  ./build-mac.sh --edition lite
  ```
  For macOS signing and notarization, see [build_mac/README.md](build_mac/README.md).

---

## 📜 License

Licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for details.
