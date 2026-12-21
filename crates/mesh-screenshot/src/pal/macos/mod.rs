//! macOS 平台抽象驱动实现预留桩 (用于第三阶段接入 ScreenCaptureKit 与 NSWindow)
//!
//! 在第三阶段，在此处实现：
//! - `MacCapturer` (基于 ScreenCaptureKit / CGDisplayCreateImage)
//! - `MacOverlay` (基于 Cocoa NSWindow 极速透明无边框窗口)
//! - `MacHotkey` (基于 CGEventTap / Carbon HotKey)
