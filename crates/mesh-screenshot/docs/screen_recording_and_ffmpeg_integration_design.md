# 屏幕录制集成与精简 FFmpeg 多媒体管线设计规范 (Screen Recording & Stripped FFmpeg Design)

> **所属插件**：`com.lanmesh.screenshot` (crates/mesh-screenshot)  
> **文档位置**：`crates/mesh-screenshot/docs/screen_recording_and_ffmpeg_integration_design.md`  
> **更新时间**：2026-11-16  
> **状态**：Design & Architecture Approved (设计定稿)

---

## 1. 核心定位与设计哲学

在 LanMesh 体系中，`com.lanmesh.screenshot`（`crates/mesh-screenshot`）作为原生级桌面捕获插件，定位从单一的“静态截图标注与 OCR”扩展为**“截屏标注、离线识别与高清屏幕录制三合一的原生视觉工作台”**。

### 1.1 核心决策与职责边界
1. **统一入口，拒绝割裂**：
   * 录屏**不作为独立隔离插件**开发，而是与截图共享全屏置顶蒙版、DPI 坐标换算、窗口智能吸附、八方向手柄等底层基础设施。
   * 用户在截图选区框选完成后，可直接一键切换至录屏准备态；同时支持独立专属录屏快捷键直达。
2. **多媒体引擎明确分工（mpv 播，ffmpeg 录）**：
   * **`mpv.exe`**：LanMesh 已内置的高性能播放器内核，纯负责“**解码与流畅回放**”（硬件加速、精准寻道、8K/4K 播放、免去重复造轮子）。
   * **精简版 `ffmpeg.exe`**：轻量打包（~10MB - 15MB），纯负责“**桌面与音频采集、实时硬件编码、滤镜管线与容器封装**”。
3. **图像与视频滤镜矩阵（赋能后续媒体插件）**：
   * 精简版 FFmpeg 砍去 95% 的陈旧视频解码器，但保留齐全的视频/图像滤镜（`crop`, `scale`, `palettegen`, `lut3d`, `blend`, `curves`, `amix` 等），未来可直接充当 LanMesh 各类图像处理插件的高性能底层运算库。

---

## 2. 交互状态机与用户体验设计（对标 QQ 录屏 + CleanShot X）

### 2.1 状态流转图 (State Transition)

```mermaid
stateDiagram-v2
    [*] --> Idle: 等待热键触发
    Idle --> Selecting: 按下快捷键 (Ctrl+Alt+A 截图 或 Ctrl+Alt+R 录屏)
    Selecting --> ScreenCaptureReady: 框选完成 (默认截图态)
    Selecting --> ScreenRecordReady: 若由专属录屏热键触发
    
    ScreenCaptureReady --> ScreenRecordReady: 点击工具栏 🎥 录屏按钮
    ScreenRecordReady --> ScreenCaptureReady: 点击返回按钮
    
    ScreenRecordReady --> Countdown: 点击 🔴 开始录制 / 按空格
    Countdown --> Recording: 3-2-1 倒计时结束
    
    Recording --> RecordingPaused: 点击暂停
    RecordingPaused --> Recording: 点击继续
    
    Recording --> PostPreviewModal: 点击 ⏹ 完成录制
    Recording --> Idle: 点击 ❌ 放弃录制
    
    state PostPreviewModal {
        [*] --> LoopPlayback: 循环静音回放
        LoopPlayback --> Trimming: 拖拽头尾双剪刀游标
        Trimming --> LoopPlayback: 实时预览剪辑后区间
        LoopPlayback --> FormatToggle: 切换 MP4 / GIF 动图
    }
    
    PostPreviewModal --> Idle: 复制到剪贴板 / 保存本地 / 推送局域网设备
```

---

## 3. 详细交互阶段规范

### 3.1 阶段一：选区与就地形态转换（Selection $\rightarrow$ Standby）
1. **主工具条入口**：
   * 在现有 `crates/mesh-screenshot/src/core/toolbar.rs` 中，工具条右侧加入 **`ToolbarAction::Record`（🎥 图标，Tooltip: "屏幕录制"）**。
2. **就地展开录制准备条**：
   * 用户点击 🎥 后，静态绘图工具（画笔、矩形、马赛克等）暂时收起；
   * 选区底部平滑淡入**录屏控制浮条**：
     * **麦克风开关**：开启/静音麦克风输入（默认沿用上次记忆）；
     * **系统扬声器开关**：开启/静音扬声器内录声音（WASAPI Loopback）；
     * **输出模式**：【MP4 视频】/ 【GIF 动图】切换开关；
     * **红色录制大圆点**：【开始录制】（支持回车/空格快捷触发）。

### 3.2 阶段二：录制中精简微型 HUD（Recording HUD）
1. **3-2-1 倒计时**：
   * 选区中心以半透明大字体呈现 `3 -> 2 -> 1`，给用户准备操作时间。
2. **录制边框呼吸灯**：
   * 选区矩形边框切换为 2px 经典红绿或暗金色边框，附带微弱呼吸闪烁提示正在录制。
3. **悬浮微型控制栏**：
   * 悬浮于选区下方（若贴底则自动移至选区内部下方或上方），仅包含：
     * **计时器**：`00:03:15`；
     * **暂停 / 继续**；
     * **画笔标注**：点击可唤起实时涂鸦标注图层；
     * **完成按钮（绿色打勾或方形停止）**：终止录制并进入导出；
     * **取消按钮（叉号）**：弹窗二次确认后放弃。

---

### 3.3 阶段三：录制完成处理窗（参考 QQ 录屏标杆体验）

录制完成后，立即呼出轻量回放窗（无黑屏跳动、极速加载）：

1. **自动循环回放**：
   * 默认以静音方式循环播放刚刚录制的文件，直观确认画面内容。
2. **头尾简易裁剪滑块（Trim 剪刀游标 —— 灵魂功能）**：
   * 时间轴下方配备 **左游标（起点 In）** 与 **右游标（终点 Out）**；
   * 用户拖动游标可随心砍掉开头准备的 1 秒多余等待与结尾找停止按钮的 1 秒动作；
   * 预览画面实时跟随游标跳动，支持精准对齐。
3. **格式与体积预估**：
   * 明确显示当前文件体积（如 `MP4 · 3.4 MB` / `转为 GIF · 1.2 MB`）。
4. **核心出口与极简沉浸式操作体验（深度契合 LanMesh 特性）**：
   * **顶格无边沉浸视窗**：去除冗余的顶部文本框，视频区域直达窗口顶部与左右边缘，窗口自适应缩放；
   * **原生毫秒级高亮进度条**：常驻深黑微栏，显示当前时间、总时长、播放/暂停状态与草木绿进度槽，支持鼠标任意点击跳转；
   * **🖱 画面直接拖拽即走（Direct Canvas Drag & Drop）**：基于 Windows 原生 OLE `DoDragDrop` 与 Shell `IShellItem` 数据源，鼠标在视频画面任意位置按住直接拖出到微信、QQ 聊天框、桌面或文件夹；底栏左侧配备纯文本提示；
   * **极简紧凑操作按钮组**：底栏精简收拢为 `[ 发送 ]`（呼出 LanMesh 局域网快传小窗）、`[ 保存 ]`（另存为文件）、`[ 转GIF ▾ ]`（质量分级与动图格式选择）、`[ 复制 ]`（主行动按钮写入剪贴板）、`[ 取消 ]`（关闭退出）；
   * **🎞 动图质量与 WebP 多格式支持**：点击 `转GIF ▾` 提供菜单：
     - 高清 GIF (15fps · 双通道调色板渲染)
     - 紧凑 GIF (10fps · 表情包极低体积)
     - 超清 WebP 动图 (体积减半 · 画质无损 · 支持透明度)
     - 紧凑 WebP 动图 (极低体积 · 秒传)

---

## 4. 精简版 FFmpeg 定制与集成规范

### 4.1 二进制存放与检索策略
Rust 核心录制管理器按照如下优先级在系统中搜寻并校验 FFmpeg：
1. **环境变量**：`LANMESH_FFMPEG_PATH`；
2. **分离 bin 目录**：
   * `bin/ffmpeg.exe` (或 `bin/ffmpeg/ffmpeg.exe`)；
3. **系统 PATH**：通过 `where.exe ffmpeg` / `which ffmpeg` 检索。

### 4.2 编译裁剪模块白名单配置（Target ~12MB）

| 类别 | 启用项 (Whitelist) | 作用 |
| :--- | :--- | :--- |
| **Indev (采集驱动)** | `gdigrab`, `d3d11grab` (Win), `avfoundation` (Mac), `pipewire`, `x11grab` (Linux) | 桌面与窗口物理画面直接捕获 |
| **Audio Indev** | `dshow`, `wasapi` (Win), `coreaudio` (Mac), `pulse` (Linux) | 系统声音内录与麦克风录入 |
| **Video Encoders** | `libx264` (兜底软编), `h264_nvenc` (N卡硬解), `h264_qsv` (Intel), `h264_amf` (AMD), `gif` | 极致硬件加速与动图生成 |
| **Audio Encoders** | `aac` (内置原生 AAC) | 通用音轨压缩 |
| **Muxers (封装器)** | `mp4`, `mov`, `gif`, `null` | 目标格式封装 |
| **Filters (关键滤镜)** | `crop`, `scale`, `format`, `fps`, `palettegen`, `paletteuse`, `amix`, `aresample` | 选区裁剪、偶数对齐、高质量调色板 GIF、音轨混音 |
| **Image Filters (插件扩展)** | `lut3d`, `curves`, `blend`, `overlay`, `boxblur`, `unsharp`, `tile` | 供后续照片胶片调色、水印与美颜插件直接复用 |

---

## 5. 项目结构与代码演进规划

```
crates/mesh-screenshot/
├── Cargo.toml
├── manifest.toml                   # 更新触发词与录屏快捷键
├── docs/
│   └── screen_recording_and_ffmpeg_integration_design.md # 本设计文档
└── src/
    ├── core/
    │   ├── annotation.rs           # 现有标注对象
    │   ├── editor.rs               # 增加 RecorderState 状态流转
    │   ├── recorder.rs             # 【新增】FFmpeg 录制子进程管线驱动
    │   ├── trimmer.rs              # 【新增】轻量头尾剪辑与 GIF 导出处理
    │   ├── toolbar.rs              # 增加 Record 图标与录制前/录制中按钮布局
    │   └── renderer.rs             # 渲染倒计时、呼吸录制框与计时浮条
    ├── pal/
    │   └── windows/
    │       ├── overlay.rs          # 窗口消息与录屏状态事件响应
    │       └── preview_window.rs   # 【新增】录屏完成后的即时回放裁剪预览窗
    └── lib.rs
```

---

## 6. 权限与协议说明
* 本功能纯本地运行，不依赖任何第三方在线云端服务；
* 录制进程与主应用为独立的子进程管道隔离，发生任何硬件驱动闪烁均不影响守护进程（Daemon）正常运行。
