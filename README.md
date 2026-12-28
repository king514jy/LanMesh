# LanMesh

**English** | [简体中文](README.zh-CN.md)

**Connect your Windows and Mac computers on the same Wi-Fi or LAN into one seamless workspace — with deep integration for Tencent WorkBuddy.**  
No NAS required, and no uploading personal files to the cloud — transfer files at full LAN speed, sync your clipboard, browse folders on another computer, organize photos/movies/music, and take screenshots or screen recordings, or connect **Tencent WorkBuddy** in one click so AI can search, read, and organize files across all your devices locally.

---

## 🎯 Core LAN Features

- **⚡ Fast Cross-Device File Transfer & Clipboard Sync**
  - Ditch USB drives and messaging apps for sending files to yourself. Devices on the same network find each other automatically — just drag and drop to transfer at full LAN speed.
  - Press the global shortcut (default ``Ctrl+` ``) anytime to pop up the **Quick-Transfer Mini Window**. Incoming text snippets appear directly in system notifications with a one-click **Copy** action.
- **📂 Browse Another Computer's Files Without a NAS**
  - Working on a laptop while your files live on a desktop? Browse folders on your other machine directly over the LAN and preview images, documents, and videos online without copying everything over first.
- **🖼️ Personal Photo, Movie & Music Hub**
  - View your photos in masonry or map layouts, browse movies on a poster wall, and play lossless music.
  - Includes offline text-in-image search (find screenshots or photos by the words inside them) and optional offline face grouping.
- **🧠 Local Full-Text Document Search & Knowledge Base**
  - Index and search across your documents on all connected devices; pair with **WorkBuddy** below for deep AI summarization and automated organization.
- **🔍 Opt-In Fast Local File Search**
  - Manually pick which drives to index in Settings to search local filenames in an instant — disabled by default so it won't scan your disks unless you want it to.
- **✂️ Handy Built-In Tools & Idle Compute Sharing**
  - Comes with a built-in screenshot & screen recorder and switchable UI themes.
  - Laptops can optionally offload heavy tasks to an idle desktop on the same network — as soon as someone starts using that desktop, LanMesh automatically pauses and yields.

---

## 🤖 Deep Integration with Tencent WorkBuddy (AI Hub for All Your Devices & Local Tools)

Alongside LAN collaboration, LanMesh provides built-in deep integration for **Tencent WorkBuddy**. Just go to **Settings → AI & Assistant Settings → Connect WorkBuddy** (or enable the official **"LanMesh Whole-Home File Assistant"** in the WorkBuddy marketplace) to give your AI assistant direct access to:

- **🔍 Whole-Home File Search & Deep Reading for Large Docs**
  - No more manually uploading files one by one into chat. Simply ask WorkBuddy in plain language to find documents, PDFs, Excel sheets, photos, or videos across any of your computers — even huge multi-page files can be navigated by outline and summarized cleanly.
- **🗂️ Automated Media & Document Organization**
  - Let WorkBuddy batch-review documents, photos, and videos to organize scattered folders into a clean, structured knowledge library.
- **🧩 Natural-Language Control of LanMesh Native Plugins**
  - Connect LanMesh once and any official plugins you install (such as **LanMesh Image Editor** or screenshot tools) become available to WorkBuddy automatically. Ask AI to process files using your local tools — it always saves safe copies without overwriting your originals.
- **🖥️ Auto-Discovery of Local Ollama Models on Your LAN**
  - Have a local Ollama setup running on a desktop at home or in the office? WorkBuddy can automatically discover and use it through LanMesh for free, keeping confidential files 100% inside your local network.
- **🛡️ Full Permission & Privacy Control**
  - Choose exactly which folders AI is allowed to read with per-folder toggles, and approve any first-time local tool or plugin access via an explicit desktop confirmation prompt.

---

## 💡 Why LanMesh?

- **100% Local & Private**: No third-party cloud servers, no speed caps, and no subscriptions.
- **Zero-Config Discovery**: Install it on Windows or macOS on the same Wi-Fi/LAN and your devices find each other automatically.
- **Slim Installer, On-Demand Extras**: Keep the initial download lightweight and grab extras like the `mpv` media player, full video codecs, or offline face recognition anytime inside **Settings → Auxiliary Tools**.

---

## 📥 Download & Installation

Grab the installer for your platform from the **[Releases](../../releases)** page:

| Edition | Best For | What's Included |
| :--- | :--- | :--- |
| **Lite** (Recommended) | Everyday use | Desktop app + offline text-in-image search + standard video codecs + built-in screenshot & recorder (extras downloadable in-app) |
| **Full** (All-in-One) | Air-gapped / offline setups | Everything in Lite + bundled `mpv` media player + offline face recognition models |

---

<details>
<summary>👨‍💻 For Developers: Build from Source</summary>

### Prerequisites
- **Rust** (stable, `1.80+` recommended)
- **Node.js** (`20+`) and **pnpm**
- **Windows**: Inno Setup 7 (for `.exe` installer generation)
- **macOS**: Xcode Command Line Tools

### Local Development
```bash
# 1. Download lightweight OCR models (~15.5 MB)
python download_ocr_models.py

# 2. Start the core daemon
cargo run -p mesh-daemon

# 3. Start the desktop client (in another terminal)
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

</details>

---

## 📜 License

Licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for details.
