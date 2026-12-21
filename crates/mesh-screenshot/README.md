# com.lanmesh.screenshot (极速桌面截图标注与屏幕录制插件)

`com.lanmesh.screenshot` 是 LanMesh 官方内置的原生视觉工作台插件。它摆脱了 Web/Flutter 在系统全局交互上的重型开销，采用 Rust + Win32/DWM 纯原生架构，提供零延迟的桌面捕获、绘图涂鸦、离线 OCR 识别与高清屏幕录制能力。

---

## 🌟 核心特性

1. **毫秒级截图标注**：
   * 自动探测窗口元素与高亮边界吸附；
   * 矩形、椭圆、画笔、箭头、文字、马赛克全套标注工具；
   * 多颜色与粗细实时调节；
   * 高分屏（HiDPI）与多显示器无缝跨屏漫游。
2. **极速离线 OCR & 划词翻译**：
   * 集成移动端 PaddleOCR ONNX 轻量模型，毫秒级就地识别文字；
   * 一键框选复制识别内容，支持划词翻译。
3. **高清屏幕录制（Screen Recording）**：
   * 截图选区就地一键转录屏；
   * 支持麦克风与系统声音（WASAPI 内录）双轨混流；
   * 倒计时与呼吸灯录制状态栏；
   * 对标 QQ 录屏的即时循环回放与头尾双剪刀游标快速裁剪；
   * 一键导出超高清电影级 GIF 动图与 MP4 视频；
   * 深度融合 LanMesh：一键推送到局域网设备。

---

## 📂 插件文档索引 (Documentation)

* 📘 [屏幕录制与精简 FFmpeg 多媒体管线设计规范](docs/screen_recording_and_ffmpeg_integration_design.md)
* 📘 [截图与 OCR 基础原生架构设计](docs/native_screenshot_and_ocr_architecture.md) (全局软链接)

---

## ⚙️ 快捷键与配置文件

本插件的配置由 `manifest.toml` 定义，由 LanMesh 守护进程和前端设置中心统一接管：

* **默认截图热键**：`Ctrl + Alt + A`
* **默认录屏热键**：`Ctrl + Alt + R`
