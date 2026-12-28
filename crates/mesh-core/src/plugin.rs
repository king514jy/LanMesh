use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 插件基本信息元数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub price: f64,
    #[serde(default = "default_license_type")]
    pub license_type: String,
    #[serde(default)]
    pub builtin: bool,
}

fn default_category() -> String {
    "utilities".to_string()
}

fn default_license_type() -> String {
    "free".to_string()
}

fn default_true() -> bool {
    true
}

fn default_file_action_surfaces() -> Vec<String> {
    vec!["context_menu".to_string()]
}

/// 插件声明的文件类型关联与右键/预览动作配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginFileActionItem {
    pub id: String,                            // 动作标识，如 "edit_image"
    pub label: String,                         // 菜单或预览按钮文案，如 "编辑"
    #[serde(default)]
    pub icon: Option<String>,                  // 语义图标名: pencil / image / sliders / wand / scissors / file / puzzle
    #[serde(default)]
    pub extensions: Vec<String>,               // 关联扩展名，如 [".png", ".jpg"]，支持 "*" 匹配全部
    #[serde(default)]
    pub mime_prefixes: Vec<String>,            // 可选 MIME 前缀，如 ["image/"]
    #[serde(default = "default_file_action_surfaces")]
    pub surfaces: Vec<String>,                 // 挂载入口: "context_menu", "preview_toolbar"
    #[serde(default)]
    pub supports_multiple: bool,               // 是否支持多选文件批量传入
    #[serde(default = "default_true")]
    pub local_only: bool,                      // 兼容旧字段：默认 true（仅本机物理文件显示）
    #[serde(default)]
    pub remote_support: Option<String>,        // 远端协同策略: "none" | "writable_only" | "readonly_fallback"
    #[serde(default)]
    pub args_template: Vec<String>,            // 启动插件时附加的自定义命令行参数
}

impl PluginFileActionItem {
    /// 获取生效的远端文件协同策略
    pub fn effective_remote_support(&self) -> &str {
        if let Some(ref mode) = self.remote_support {
            match mode.trim().to_ascii_lowercase().as_str() {
                "writable_only" => return "writable_only",
                "readonly_fallback" => return "readonly_fallback",
                "none" => return "none",
                _ => {}
            }
        }
        if self.local_only {
            "none"
        } else {
            "readonly_fallback"
        }
    }

    /// 判断该动作是否匹配指定文件、挂载入口与设备属性
    pub fn matches_file(
        &self,
        file_name: &str,
        mime_type: Option<&str>,
        surface: Option<&str>,
        is_local: bool,
    ) -> bool {
        if !is_local && self.effective_remote_support() == "none" {
            return false;
        }

        if let Some(target_surface) = surface {
            let target_clean = target_surface.trim();
            if !target_clean.is_empty() {
                let effective_surfaces: Vec<&str> = if self.surfaces.is_empty() {
                    vec!["context_menu"]
                } else {
                    self.surfaces.iter().map(String::as_str).collect()
                };
                if !effective_surfaces
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(target_clean))
                {
                    return false;
                }
            }
        }

        if self.extensions.is_empty() && self.mime_prefixes.is_empty() {
            return false;
        }

        let file_ext = Path::new(file_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());

        for ext in &self.extensions {
            let clean = ext.trim().to_ascii_lowercase();
            if clean == "*" || clean == ".*" {
                return true;
            }
            let normalized = clean.trim_start_matches('.');
            if !normalized.is_empty() && file_ext.as_deref() == Some(normalized) {
                return true;
            }
        }

        if let Some(mime) = mime_type {
            let mime_lower = mime.trim().to_ascii_lowercase();
            if !mime_lower.is_empty() {
                for prefix in &self.mime_prefixes {
                    let p = prefix.trim().to_ascii_lowercase();
                    if p == "*" || (!p.is_empty() && mime_lower.starts_with(&p)) {
                        return true;
                    }
                }
            }
        }

        false
    }
}

/// 文件匹配后的插件动作视图（用于向前端右键菜单与预览栏返回）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchedPluginFileAction {
    pub plugin_id: String,
    pub plugin_name: String,
    pub action: PluginFileActionItem,
}

/// 插件快捷键定义结构体 (支持数组声明多组快捷键)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginHotkeyItem {
    pub id: String,                  // 快捷键唯一标识，如 "screen_capture"
    pub name: String,                // 快捷键中文名称，如 "屏幕截图标注"
    #[serde(default = "default_true")]
    pub enabled: bool,               // 1. 是否支持/启用快捷键
    pub default_key: String,         // 2. 默认快捷键值，如 "Ctrl+Alt+A"
    #[serde(default)]
    pub current_key: Option<String>, // 当前实际生效的快捷键值（若冲突被置空或用户自定义修改）
    #[serde(default)]
    pub description: Option<String>, // 功能说明描述
    #[serde(default)]
    pub conflict_with: Option<String>, // 若冲突，记录与谁冲突（插件名及功能项名）
}

/// 平台原生入口文件定义
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginEntry {
    pub windows: Option<String>,
    pub macos: Option<String>,
    pub linux: Option<String>,
}

/// 快捷触发与匹配规则定义
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginTriggers {
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub hotkeys: Vec<PluginHotkeyItem>, // 快捷键数组
    pub global_hotkey: Option<String>,  // 向后兼容保留
    pub action: Option<PluginActionTrigger>,
    #[serde(default)]
    pub file_actions: Vec<PluginFileActionItem>, // 文件关联与右键/预览动作数组
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginActionTrigger {
    #[serde(default)]
    pub support_selection: bool,
    #[serde(default)]
    pub support_clipboard: Vec<String>,
    #[serde(default)]
    pub accept_extensions: Vec<String>,
}

/// 权限声明
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginPermissions {
    #[serde(default)]
    pub screen_capture: bool,
    #[serde(default)]
    pub clipboard_write: bool,
    #[serde(default)]
    pub lan_mesh: bool,
    #[serde(default)]
    pub ai_service: bool,
    #[serde(default)]
    pub filesystem: Vec<String>,
}

fn default_agent_protocol() -> String {
    "stdio_json_v1".to_string()
}

fn default_agent_mode() -> String {
    "headless".to_string()
}

fn default_agent_safety() -> String {
    "create_copy".to_string()
}

fn default_agent_timeout_ms() -> u64 {
    30_000
}

/// 面向普通用户的 WorkBuddy 玩法引导配置（人类轨：由主软件教程页与插件管理页统一渲染）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginAgentUserGuide {
    /// 一句话大白话说明该插件在 AI 助手中能帮用户做什么
    #[serde(default)]
    pub summary: String,
    /// 可一键复制发给 WorkBuddy 的自然语言口令示例列表
    #[serde(default)]
    pub examples: Vec<String>,
    /// 可选温馨提示（如默认生成副本不覆盖原图）
    #[serde(default)]
    pub note: Option<String>,
}

/// 插件对外声明的单个自动化动作（供宿主 MCP 网关发现与安全调度）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginAgentAction {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// "headless" | "gui" | "live_window"
    #[serde(default = "default_agent_mode")]
    pub mode: String,
    /// "read_only" | "create_copy" | "open_gui"
    #[serde(default = "default_agent_safety")]
    pub safety: String,
    #[serde(default = "default_agent_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub live_endpoint: Option<String>,
    #[serde(default)]
    pub live_method: Option<String>,
}

/// 插件 MCP 联邦调度能力声明（[agent] 节）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginAgentConfig {
    #[serde(default)]
    pub enabled: bool,
    /// 插件包内面向 AI 大模型阅读的说明书相对路径（如 "AGENT_MANUAL.md"）
    #[serde(default)]
    pub manual: Option<String>,
    #[serde(default = "default_agent_protocol")]
    pub protocol: String,
    /// 面向普通用户的 WorkBuddy 玩法配置（[agent.user_guide]）
    #[serde(default)]
    pub user_guide: Option<PluginAgentUserGuide>,
    /// 插件暴露给宿主 MCP 网关的自动化动作清单（[[agent.actions]]）
    #[serde(default)]
    pub actions: Vec<PluginAgentAction>,
}

fn default_ui_mode() -> String {
    "native".to_string()
}

fn default_ui_dir() -> String {
    "ui".to_string()
}

fn default_ui_entry() -> String {
    "index.html".to_string()
}

fn default_ui_width() -> f64 {
    1240.0
}

fn default_ui_height() -> f64 {
    800.0
}

fn default_ui_min_width() -> f64 {
    920.0
}

fn default_ui_min_height() -> f64 {
    580.0
}

/// 插件界面托管声明（[ui] 节：支持 "native" 原生独立窗 与 "hosted_window" 主应用托管 WebView 窗口）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginUiConfig {
    /// "native" | "hosted_window"
    #[serde(default = "default_ui_mode")]
    pub mode: String,
    /// 静态前端资源目录（相对插件根目录，默认 "ui"）
    #[serde(default = "default_ui_dir")]
    pub dir: String,
    /// 入口 HTML 文件名（默认 "index.html"）
    #[serde(default = "default_ui_entry")]
    pub entry: String,
    /// 窗口标题前缀（未填时回退至 plugin.name）
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default = "default_ui_width")]
    pub width: f64,
    #[serde(default = "default_ui_height")]
    pub height: f64,
    #[serde(default = "default_ui_min_width")]
    pub min_width: f64,
    #[serde(default = "default_ui_min_height")]
    pub min_height: f64,
    #[serde(default = "default_true")]
    pub decorations: bool,
    #[serde(default)]
    pub singleton: bool,
    #[serde(default)]
    pub maximized: bool,
}

impl Default for PluginUiConfig {
    fn default() -> Self {
        Self {
            mode: default_ui_mode(),
            dir: default_ui_dir(),
            entry: default_ui_entry(),
            title: None,
            width: default_ui_width(),
            height: default_ui_height(),
            min_width: default_ui_min_width(),
            min_height: default_ui_min_height(),
            decorations: true,
            singleton: false,
            maximized: false,
        }
    }
}

impl PluginUiConfig {
    pub fn is_hosted_window(&self) -> bool {
        self.mode.trim().eq_ignore_ascii_case("hosted_window")
    }
}

/// 插件本地化文本条目（用于快捷键、Agent 动作等）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginLocalizedText {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// 单个语言包下的插件本地化元数据（对应 manifest.toml 中的 `[i18n."en-US"]`）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginLocaleBundle {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub ui_title: Option<String>,
    #[serde(default)]
    pub hotkeys: HashMap<String, PluginLocalizedText>,
    #[serde(default)]
    pub file_actions: HashMap<String, String>,
    #[serde(default)]
    pub agent_user_guide: Option<PluginAgentUserGuide>,
    #[serde(default)]
    pub agent_actions: HashMap<String, PluginLocalizedText>,
}

/// 完整 manifest.toml 映射结构
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub plugin: PluginMeta,
    #[serde(default)]
    pub entry: PluginEntry,
    #[serde(default)]
    pub ui: Option<PluginUiConfig>,
    #[serde(default)]
    pub triggers: PluginTriggers,
    #[serde(default)]
    pub permissions: PluginPermissions,
    #[serde(default)]
    pub agent: Option<PluginAgentConfig>,
    #[serde(default)]
    pub i18n: HashMap<String, PluginLocaleBundle>,
}

/// 运行时插件信息展示对象 (用于向前端 API 与调度层暴露)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub category: String,
    pub price: f64,
    pub license_type: String,
    pub is_builtin: bool,
    pub status: String, // "active", "disabled", "error"
    pub keywords: Vec<String>,
    pub hotkeys: Vec<PluginHotkeyItem>, // 插件支持的快捷键数组
    pub global_hotkey: Option<String>,
    pub support_clipboard: Vec<String>,
    #[serde(default)]
    pub accept_extensions: Vec<String>,
    #[serde(default)]
    pub file_actions: Vec<PluginFileActionItem>, // 插件声明的文件右键/预览动作
    #[serde(default)]
    pub ui: Option<PluginUiConfig>, // 插件宿主托管窗口配置
    #[serde(default)]
    pub agent: Option<PluginAgentConfig>, // 插件 AI/MCP 调度能力与面向用户的 WorkBuddy 玩法声明
    #[serde(default)]
    pub i18n: HashMap<String, PluginLocaleBundle>, // 多语言元数据覆盖表
    pub base_dir: Option<String>,
    pub entry_path: Option<String>,
}

impl From<&PluginManifest> for PluginItem {
    fn from(m: &PluginManifest) -> Self {
        let entry_path = if cfg!(windows) {
            m.entry.windows.clone()
        } else if cfg!(target_os = "macos") {
            m.entry.macos.clone()
        } else {
            m.entry.linux.clone()
        };

        let clipboards = m
            .triggers
            .action
            .as_ref()
            .map(|a| a.support_clipboard.clone())
            .unwrap_or_default();

        let accept_extensions = m
            .triggers
            .action
            .as_ref()
            .map(|a| a.accept_extensions.clone())
            .unwrap_or_default();

        let mut hotkeys = m.triggers.hotkeys.clone();
        // 若清单中没有定义 hotkeys 数组但存在兼容字段 global_hotkey，自动合成一个标准项目
        if hotkeys.is_empty() {
            if let Some(ref k) = m.triggers.global_hotkey {
                hotkeys.push(PluginHotkeyItem {
                    id: "default".to_string(),
                    name: m.plugin.name.clone(),
                    enabled: true,
                    default_key: k.clone(),
                    current_key: Some(k.clone()),
                    description: Some(m.plugin.description.clone()),
                    conflict_with: None,
                });
            }
        } else {
            for h in &mut hotkeys {
                if h.current_key.is_none() {
                    h.current_key = Some(h.default_key.clone());
                }
            }
        }

        PluginItem {
            id: m.plugin.id.clone(),
            name: m.plugin.name.clone(),
            version: m.plugin.version.clone(),
            author: m.plugin.author.clone(),
            description: m.plugin.description.clone(),
            category: m.plugin.category.clone(),
            price: m.plugin.price,
            license_type: m.plugin.license_type.clone(),
            is_builtin: m.plugin.builtin,
            status: "active".to_string(),
            keywords: m.triggers.keywords.clone(),
            hotkeys,
            global_hotkey: m.triggers.global_hotkey.clone(),
            support_clipboard: clipboards,
            accept_extensions,
            file_actions: m.triggers.file_actions.clone(),
            ui: m.ui.clone(),
            agent: m.agent.clone(),
            i18n: m.i18n.clone(),
            base_dir: None,
            entry_path,
        }
    }
}

/// 解析 manifest.toml 字符串
pub fn parse_manifest(content: &str) -> Result<PluginManifest> {
    toml::from_str::<PluginManifest>(content).context("Failed to parse plugin manifest.toml")
}

/// 从文件路径加载并解析 manifest.toml
pub fn load_manifest<P: AsRef<Path>>(path: P) -> Result<PluginManifest> {
    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("Failed to read manifest file: {:?}", path.as_ref()))?;
    parse_manifest(&content)
}

/// 扫描目录中所有插件（返回子目录路径与 manifest.toml，确保启动时能精准定位入口二进制）
pub fn scan_plugins_dir_with_paths<P: AsRef<Path>>(dir: P) -> Vec<(PathBuf, PluginManifest)> {
    let mut results = Vec::new();
    let dir = dir.as_ref();
    if !dir.exists() || !dir.is_dir() {
        return results;
    }

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let manifest_path = path.join("manifest.toml");
                if manifest_path.is_file() {
                    match load_manifest(&manifest_path) {
                        Ok(manifest) => results.push((path, manifest)),
                        Err(e) => {
                            tracing::warn!("Failed to load plugin manifest at {:?}: {}", manifest_path, e);
                        }
                    }
                }
            }
        }
    }

    results
}

/// 扫描目录中所有插件（寻找子目录中的 manifest.toml）
pub fn scan_plugins_dir<P: AsRef<Path>>(dir: P) -> Vec<PluginManifest> {
    scan_plugins_dir_with_paths(dir)
        .into_iter()
        .map(|(_, m)| m)
        .collect()
}

/// 获取系统自带的内置截图插件 Manifest
pub fn get_builtin_screenshot_manifest() -> PluginManifest {
    let mut en_hotkeys = HashMap::new();
    en_hotkeys.insert(
        "screen_capture".to_string(),
        PluginLocalizedText {
            name: Some("Screenshot & Annotation".to_string()),
            label: None,
            description: Some(
                "Capture screen with color picker, drawing, and offline OCR".to_string(),
            ),
        },
    );
    let mut i18n = HashMap::new();
    i18n.insert(
        "en-US".to_string(),
        PluginLocaleBundle {
            name: Some("Instant Screenshot & Annotation".to_string()),
            description: Some(
                "Native Win32 millisecond desktop screenshot, annotation, and offline OCR"
                    .to_string(),
            ),
            category: Some("Utilities".to_string()),
            ui_title: None,
            hotkeys: en_hotkeys,
            file_actions: HashMap::new(),
            agent_user_guide: None,
            agent_actions: HashMap::new(),
        },
    );

    PluginManifest {
        plugin: PluginMeta {
            id: "com.lanmesh.screenshot".to_string(),
            name: "极速屏幕截图标注".to_string(),
            version: "1.0.0".to_string(),
            author: "LanMesh Official".to_string(),
            description: "原生 Win32 毫秒级桌面屏幕截图标注与离线 OCR 识别".to_string(),
            category: "utilities".to_string(),
            price: 0.0,
            license_type: "free".to_string(),
            builtin: true,
        },
        entry: PluginEntry {
            windows: Some("lan-mesh-capture.exe".to_string()),
            macos: None,
            linux: None,
        },
        ui: None,
        triggers: PluginTriggers {
            keywords: vec![
                "screenshot".to_string(),
                "jietu".to_string(),
                "jt".to_string(),
                "snap".to_string(),
                "capture".to_string(),
                "ocr".to_string(),
                "截图".to_string(),
                "截屏".to_string(),
            ],
            hotkeys: vec![PluginHotkeyItem {
                id: "screen_capture".to_string(),
                name: "屏幕截图标注".to_string(),
                enabled: true,
                default_key: "Ctrl+Alt+A".to_string(),
                current_key: Some("Ctrl+Alt+A".to_string()),
                description: Some("按下快捷键即刻截取屏幕，支持取色、涂鸦与识别".to_string()),
                conflict_with: None,
            }],
            global_hotkey: Some("Ctrl+Alt+A".to_string()),
            action: Some(PluginActionTrigger {
                support_selection: true,
                support_clipboard: vec!["image".to_string()],
                accept_extensions: vec![
                    ".png".to_string(),
                    ".jpg".to_string(),
                    ".jpeg".to_string(),
                    ".bmp".to_string(),
                ],
            }),
            file_actions: vec![],
        },
        permissions: PluginPermissions {
            screen_capture: true,
            clipboard_write: true,
            lan_mesh: true,
            ai_service: true,
            filesystem: vec!["temp".to_string(), "inbox".to_string()],
        },
        agent: None,
        i18n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_manifest_toml() {
        let toml_str = r#"
            [plugin]
            id = "com.test.tool"
            name = "测试工具"
            version = "1.0.0"
            price = 9.9
            license_type = "perpetual"

            [entry]
            windows = "bin/tool.exe"

            [triggers]
            keywords = ["test", "cs"]
            global_hotkey = "Ctrl+Shift+T"

            [permissions]
            clipboard_write = true
        "#;

        let manifest = parse_manifest(toml_str).expect("Should parse manifest successfully");
        assert_eq!(manifest.plugin.id, "com.test.tool");
        assert_eq!(manifest.plugin.name, "测试工具");
        assert_eq!(manifest.plugin.price, 9.9);
        assert_eq!(manifest.entry.windows, Some("bin/tool.exe".to_string()));
        assert_eq!(manifest.triggers.keywords, vec!["test", "cs"]);
        assert!(manifest.permissions.clipboard_write);

        let item = PluginItem::from(&manifest);
        assert_eq!(item.id, "com.test.tool");
        assert_eq!(item.entry_path, Some("bin/tool.exe".to_string()));
    }

    #[test]
    fn test_builtin_screenshot_manifest() {
        let manifest = get_builtin_screenshot_manifest();
        assert_eq!(manifest.plugin.id, "com.lanmesh.screenshot");
        assert!(manifest.plugin.builtin);
        assert_eq!(manifest.triggers.global_hotkey, Some("Ctrl+Alt+A".to_string()));
        assert!(manifest.triggers.keywords.contains(&"ocr".to_string()));
    }

    #[test]
    fn test_file_actions_manifest_and_matching() {
        let toml_str = r#"
            [plugin]
            id = "com.lanmesh.image-editor"
            name = "图片编辑工具"
            version = "1.0.0"

            [entry]
            windows = "bin/image-editor.exe"

            [triggers]
            keywords = ["image", "edit", "修图"]

            [[triggers.file_actions]]
            id = "edit_image"
            label = "编辑"
            icon = "pencil"
            extensions = [".png", "jpg", ".WEBP"]
            mime_prefixes = ["image/"]
            surfaces = ["context_menu", "preview_toolbar"]
            local_only = true
        "#;

        let manifest = parse_manifest(toml_str).expect("Should parse file_actions manifest");
        assert_eq!(manifest.triggers.file_actions.len(), 1);
        let action = &manifest.triggers.file_actions[0];
        assert_eq!(action.id, "edit_image");
        assert_eq!(action.label, "编辑");
        assert!(action.matches_file("photo.PNG", None, Some("context_menu"), true));
        assert!(action.matches_file("photo.jpg", None, Some("preview_toolbar"), true));
        assert!(action.matches_file("raw_file", Some("image/heic"), Some("context_menu"), true));
        assert!(!action.matches_file("photo.png", None, Some("context_menu"), false));
        assert!(!action.matches_file("report.pdf", Some("application/pdf"), Some("context_menu"), true));
    }

    #[test]
    fn test_agent_dual_track_manifest_parsing() {
        let toml_str = r#"
            [plugin]
            id = "com.lanmesh.image-editor"
            name = "极速图片编辑与压缩"
            version = "0.2.0"

            [entry]
            windows = "bin/lanmesh-image-editor.exe"

            [agent]
            enabled = true
            manual = "AGENT_MANUAL.md"
            protocol = "stdio_json_v1"

            [agent.user_guide]
            summary = "在 WorkBuddy 中直接对话完成专业调色、裁剪与压缩。"
            examples = ["帮我把海边照用图片编辑插件调成富士日系通透风"]
            note = "默认另存新副本，绝不覆盖原图。"

            [[agent.actions]]
            id = "inspect_color"
            label = "照片色彩体检"
            description = "读取直方图与色彩分布"
            mode = "headless"
            safety = "read_only"
        "#;
        let manifest = parse_manifest(toml_str).expect("should parse agent config");
        let agent = manifest.agent.as_ref().expect("agent section exists");
        assert!(agent.enabled);
        assert_eq!(agent.manual.as_deref(), Some("AGENT_MANUAL.md"));
        assert_eq!(agent.actions.len(), 1);
        assert_eq!(agent.actions[0].safety, "read_only");
        let ug = agent.user_guide.as_ref().expect("user_guide exists");
        assert_eq!(ug.examples.len(), 1);
    }

    #[test]
    fn test_hosted_window_ui_manifest_parsing() {
        let toml_str = r#"
            [plugin]
            id = "com.lanmesh.image-editor"
            name = "极速图片编辑与压缩"
            version = "0.3.0"

            [entry]
            windows = "bin/lanmesh-image-editor.exe"

            [ui]
            mode = "hosted_window"
            dir = "ui"
            entry = "index.html"
            title = "LanMesh 专业修图"
            width = 1320
            height = 840
            min_width = 960
            min_height = 600
            decorations = true
            singleton = false
        "#;
        let manifest = parse_manifest(toml_str).expect("should parse hosted_window ui config");
        let ui = manifest.ui.as_ref().expect("ui config exists");
        assert!(ui.is_hosted_window());
        assert_eq!(ui.dir, "ui");
        assert_eq!(ui.entry, "index.html");
        assert_eq!(ui.width, 1320.0);
        let item = PluginItem::from(&manifest);
        assert!(item.ui.as_ref().map(|u| u.is_hosted_window()).unwrap_or(false));
    }
}

