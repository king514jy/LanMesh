# LanMesh 便携式媒体引擎目录 (Portable Media Engines)

此目录为 LanMesh 及其插件提供开箱即用的轻量级流媒体播放与多媒体音视频处理支持。

## 1. MPV 播放器组件 (`bin/mpv/`)
- 路径: `bin/mpv/mpv.exe`
- 职责: 负责超大文件流播、局域网视频极速预览、录屏完成后的无缝画质循环回放。
- 说明:
  1. LanMesh 会优先检索 `bin/mpv/mpv.exe` 或 `bin/mpv.exe`。
  2. 启动时自动配置 `--hwdec=auto-safe` (D3D11VA 硬解)，支持 8K 60fps、HEVC 10-bit、MKV、HDR 等全格式满血直出。

## 2. FFmpeg 录屏与音视频转码引擎 (`bin/ffmpeg/`)
- 路径: `bin/ffmpeg/ffmpeg.exe` (已移除冗余的 ffprobe.exe，统一通过 ffmpeg -i 解析元数据，立减 105MB)
- 职责:
  1. `mesh-screenshot` 插件的高性能低占用区域录屏 (GDI/D3D Desktop Capture + x264/NVENC 极速编码)；
  2. 录屏完成后的秒级首尾修剪 (Stream Copy 无损截取)；
  3. 双通道高质量动态调色板调优的 GIF 导出 (`palettegen` + `paletteuse`)；
  4. 后续图像处理、格式转换扩展插件的基础底层服务。
- 打包说明:
  磁盘未压缩态约 100MB，但在生成安装包（Inno Setup / 7z LZMA2 压缩）时，由于高压缩率，最终安装包增量仅约 34MB。
