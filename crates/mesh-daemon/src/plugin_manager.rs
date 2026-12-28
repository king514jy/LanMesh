use anyhow::{anyhow, Result};
use base64::Engine;
use mesh_core::{
    get_builtin_screenshot_manifest, scan_plugins_dir_with_paths, MatchedPluginFileAction,
    PluginItem,
};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::net::TcpListener;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command};
use std::sync::RwLock;
use std::time::{Duration, Instant};
use tracing::{info, warn};
use uuid::Uuid;

/// 宿主托管窗口启动结果（用于通过 WS 通知 Tauri 主应用创建/聚焦独立 WebView 窗口）
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HostedWindowLaunchInfo {
    pub window_label: String,
    pub plugin_id: String,
    pub session_id: String,
    pub title: String,
    pub url: String,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    pub decorations: bool,
    pub singleton: bool,
    pub maximized: bool,
}

impl HostedWindowLaunchInfo {
    pub fn to_ws_message(&self) -> mesh_protocol::ws::WsServerMessage {
        mesh_protocol::ws::WsServerMessage::OpenPluginWindow {
            window_label: self.window_label.clone(),
            plugin_id: self.plugin_id.clone(),
            session_id: self.session_id.clone(),
            title: self.title.clone(),
            url: self.url.clone(),
            width: self.width,
            height: self.height,
            min_width: self.min_width,
            min_height: self.min_height,
            decorations: self.decorations,
            singleton: self.singleton,
            maximized: self.maximized,
        }
    }
}

struct HostedPluginSession {
    session_id: String,
    window_label: String,
    plugin_id: String,
    port: u16,
    token: String,
    child: Option<Child>,
    remote_temp_dir: Option<PathBuf>,
    _created_at: Instant,
}

impl HostedPluginSession {
    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(ref dir) = self.remote_temp_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// 插件触发上下文（支持文件传参、远端临时副本协同、只读标志与宿主强调色/明暗模式全局透传）
#[derive(Debug, Clone, Default)]
pub struct PluginTriggerContext {
    pub action_id: Option<String>,
    pub file_paths: Vec<String>,
    pub file_url: Option<String>,
    pub source_endpoint: Option<String>,
    pub surface: Option<String>,
    pub accent_color: Option<String>,
    pub theme_mode: Option<String>,
    pub is_remote: bool,
    pub is_readonly: bool,
    pub remote_file_path: Option<String>,
    pub local_mac: Option<String>,
    pub local_node_name: Option<String>,
    /// 需要让插件浏览的目录（如图片编辑器左侧缩略图条）；插件自身仍通过本机 Daemon 接口读取目录内容
    pub dir_path: Option<String>,
    /// 若来自外部存储挂载点（WebDAV/网盘），传入挂载点 ID
    pub mount_id: Option<String>,
    /// 宿主当前界面语言（如 "zh-CN" | "en-US"）
    pub locale: Option<String>,
}

pub struct PluginManager {
    plugins_dir: Option<PathBuf>,
    plugins: RwLock<HashMap<String, PluginItem>>,
    hosted_sessions: RwLock<HashMap<String, HostedPluginSession>>,
}

impl Drop for PluginManager {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.hosted_sessions.write() {
            for (_, mut s) in sessions.drain() {
                s.terminate();
            }
        }
    }
}

impl PluginManager {
    pub fn new(plugins_dir: Option<PathBuf>) -> Self {
        let manager = Self {
            plugins_dir,
            plugins: RwLock::new(HashMap::new()),
            hosted_sessions: RwLock::new(HashMap::new()),
        };
        manager.init();
        manager
    }

    /// 初始化并加载所有内置插件与外部插件
    pub fn init(&self) {
        let mut map = self.plugins.write().unwrap();

        // 1. 注册 001 号官方内置自带插件：屏幕截图标注 (mesh-screenshot)
        let builtin_screenshot = get_builtin_screenshot_manifest();
        let mut item = PluginItem::from(&builtin_screenshot);
        item.is_builtin = true;
        item.status = "active".to_string();
        map.insert(item.id.clone(), item);
        info!("Built-in plugin [{}] registered successfully.", builtin_screenshot.plugin.id);

        // 2. 扫描随应用一起打包的内置插件目录 (如 Resources/plugins 或 同级 plugins/)
        for bundled_dir in mesh_core::config::resolve_bundled_plugins_dirs() {
            if bundled_dir.exists() {
                let bundled_manifests = scan_plugins_dir_with_paths(&bundled_dir);
                for (plugin_dir, manifest) in bundled_manifests {
                    if map.contains_key(&manifest.plugin.id) {
                        continue;
                    }
                    let mut bundled_item = PluginItem::from(&manifest);
                    bundled_item.base_dir = Some(plugin_dir.to_string_lossy().to_string());
                    bundled_item.is_builtin = true;
                    bundled_item.status = "active".to_string();
                    info!(
                        "Bundled built-in plugin [{}] registered from {:?}.",
                        bundled_item.id, plugin_dir
                    );
                    map.insert(bundled_item.id.clone(), bundled_item);
                }
            }
        }

        // 3. 扫描外部插件目录 (如果存在)，并精确记录每个插件的独立子目录
        if let Some(ref dir) = self.plugins_dir {
            if dir.exists() {
                let external_manifests = scan_plugins_dir_with_paths(dir);
                for (plugin_dir, manifest) in external_manifests {
                    let mut ext_item = PluginItem::from(&manifest);
                    ext_item.base_dir = Some(plugin_dir.to_string_lossy().to_string());
                    let already_builtin = map
                        .get(&ext_item.id)
                        .map(|existing| existing.is_builtin)
                        .unwrap_or(false);
                    if already_builtin || ext_item.id == "com.lanmesh.image-editor" {
                        ext_item.is_builtin = true;
                        ext_item.status = "active".to_string();
                    }
                    info!(
                        "External plugin [{}] discovered at {:?}.",
                        ext_item.id, plugin_dir
                    );
                    map.insert(ext_item.id.clone(), ext_item);
                }
            }
        }
    }

    /// 获取所有已加载的插件列表 (自动执行快捷键冲突检测与置空)
    pub fn list_plugins(&self) -> Vec<PluginItem> {
        let map = self.plugins.read().unwrap();
        let mut items: Vec<PluginItem> = map.values().cloned().collect();
        // 保证排序稳定（内置插件排在前面，其余按 ID 字母序）
        items.sort_by(|a, b| {
            b.is_builtin
                .cmp(&a.is_builtin)
                .then_with(|| a.id.cmp(&b.id))
        });
        Self::resolve_hotkey_conflicts(&mut items);
        items
    }

    /// 快捷键冲突排查算法：按安装与插件顺序依次占用，后序发生冲突时置空并记录冲突说明
    pub fn resolve_hotkey_conflicts(items: &mut [PluginItem]) {
        let mut occupied: HashMap<String, (String, String)> = HashMap::new();

        for plugin in items.iter_mut() {
            for hotkey in plugin.hotkeys.iter_mut() {
                if !hotkey.enabled {
                    hotkey.conflict_with = None;
                    continue;
                }

                if let Some(ref key) = hotkey.current_key {
                    let normalized = key.trim().to_uppercase();
                    if normalized.is_empty() || normalized == "禁用" || normalized == "NONE" {
                        hotkey.conflict_with = None;
                        continue;
                    }

                    if let Some((other_plugin, other_action)) = occupied.get(&normalized) {
                        // 发生冲突！置空当前快捷键，并记录冲突源信息
                        hotkey.conflict_with = Some(format!("【{}】的“{}”", other_plugin, other_action));
                        hotkey.current_key = None;
                    } else {
                        occupied.insert(normalized, (plugin.name.clone(), hotkey.name.clone()));
                        hotkey.conflict_with = None;
                    }
                }
            }
        }
    }

    /// 根据 ID 获取特定插件详情
    pub fn get_plugin(&self, id: &str) -> Option<PluginItem> {
        let map = self.plugins.read().unwrap();
        map.get(id).cloned()
    }

    /// 更新插件快捷键配置
    pub fn update_hotkey(
        &self,
        plugin_id: &str,
        hotkey_id: &str,
        enabled: bool,
        new_key: Option<String>,
    ) -> Result<()> {
        let mut map = self.plugins.write().unwrap();
        let plugin = map
            .get_mut(plugin_id)
            .ok_or_else(|| anyhow!("Plugin '{}' not found", plugin_id))?;

        let hotkey = plugin
            .hotkeys
            .iter_mut()
            .find(|h| h.id == hotkey_id)
            .ok_or_else(|| anyhow!("Hotkey '{}' not found in plugin '{}'", hotkey_id, plugin_id))?;

        hotkey.enabled = enabled;
        hotkey.current_key = new_key;
        hotkey.conflict_with = None;

        info!(
            "Plugin [{}] hotkey [{}] updated: enabled={}, key={:?}",
            plugin_id, hotkey_id, enabled, hotkey.current_key
        );

        Ok(())
    }

    /// 根据搜索词进行模糊和拼音匹配 (匹配名称、关键词或描述)
    pub fn match_plugins(&self, query: &str) -> Vec<PluginItem> {
        let query_clean = query.trim().to_lowercase();
        if query_clean.is_empty() {
            return self.list_plugins();
        }

        let map = self.plugins.read().unwrap();
        let mut results = Vec::new();

        for item in map.values() {
            let mut matched = false;

            // 匹配 ID、名称、描述
            if item.id.to_lowercase().contains(&query_clean)
                || item.name.to_lowercase().contains(&query_clean)
                || item.description.to_lowercase().contains(&query_clean)
            {
                matched = true;
            }

            // 匹配关键词列表 (例如 "screenshot", "jietu", "ocr")
            if !matched {
                for kw in &item.keywords {
                    if kw.to_lowercase().contains(&query_clean) || query_clean.contains(&kw.to_lowercase()) {
                        matched = true;
                        break;
                    }
                }
            }

            if matched {
                results.push(item.clone());
            }
        }

        results
    }

    /// 根据文件元数据与触发入口（context_menu / preview_toolbar）筛选所有匹配的插件动作
    pub fn match_file_actions(
        &self,
        file_name: &str,
        mime_type: Option<&str>,
        surface: Option<&str>,
        is_local: bool,
    ) -> Vec<MatchedPluginFileAction> {
        let items = self.list_plugins();
        let mut matched = Vec::new();

        for plugin in items {
            if plugin.status != "active" {
                continue;
            }
            for action in &plugin.file_actions {
                if action.matches_file(file_name, mime_type, surface, is_local) {
                    matched.push(MatchedPluginFileAction {
                        plugin_id: plugin.id.clone(),
                        plugin_name: plugin.name.clone(),
                        action: action.clone(),
                    });
                }
            }
        }

        matched
    }

    /// 触发/唤醒指定插件（无附加文件上下文的兼容快捷入口）
    pub fn trigger_plugin(&self, id_or_keyword: &str) -> Result<String> {
        self.trigger_plugin_with_context(id_or_keyword, &PluginTriggerContext::default(), 4545)
    }

    /// 清理上次异常退出残留的远端插件临时会话目录
    pub fn cleanup_stale_sessions(data_dir: &Path) {
        let root = data_dir.join("temp").join("plugin_sessions");
        if root.exists() {
            if let Err(e) = std::fs::remove_dir_all(&root) {
                warn!("Failed to cleanup stale plugin temp sessions {:?}: {}", root, e);
            } else {
                info!("Cleaned up stale plugin temp sessions at {:?}", root);
            }
        }
    }

    /// 触发/唤醒指定插件，并透传文件列表、动作标识、只读状态与本机 Daemon 端口上下文
    pub fn trigger_plugin_with_context(
        &self,
        id_or_keyword: &str,
        ctx: &PluginTriggerContext,
        daemon_port: u16,
    ) -> Result<String> {
        let (msg, _child) = self.spawn_plugin_with_context(id_or_keyword, ctx, daemon_port)?;
        Ok(msg)
    }

    /// 远端文件托管启动（策略 B）：宿主先下载临时副本 -> 传本地临时路径给插件 -> 可写时保存自动回写对端 -> 退出自动删除临时副本
    pub async fn trigger_remote_plugin_session(
        &self,
        id_or_keyword: &str,
        ctx: &PluginTriggerContext,
        daemon_port: u16,
        data_dir: PathBuf,
    ) -> Result<String> {
        let file_url = ctx
            .file_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("Missing remote file_url for remote plugin launch"))?;

        let remote_raw_path = ctx
            .remote_file_path
            .clone()
            .or_else(|| ctx.file_paths.first().cloned())
            .unwrap_or_else(|| "remote_file.bin".to_string());

        let safe_name = extract_safe_remote_filename(&remote_raw_path);
        let session_id = Uuid::new_v4().to_string();
        let session_dir = data_dir
            .join("temp")
            .join("plugin_sessions")
            .join(&session_id);
        tokio::fs::create_dir_all(&session_dir)
            .await
            .map_err(|e| anyhow!("创建插件临时目录失败: {}", e))?;

        let temp_file_path = session_dir.join(&safe_name);

        // 1. 宿主异步拉取局域网远端文件到临时会话目录
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| anyhow!("创建 HTTP 客户端失败: {}", e))?;

        let download_res = client
            .get(file_url)
            .send()
            .await
            .map_err(|e| {
                let _ = std::fs::remove_dir_all(&session_dir);
                anyhow!("拉取远端文件失败: {}", e)
            })?;

        if !download_res.status().is_success() {
            let status = download_res.status();
            let _ = std::fs::remove_dir_all(&session_dir);
            return Err(anyhow!("对端返回异常状态码: {}", status));
        }

        let initial_bytes = download_res.bytes().await.map_err(|e| {
            let _ = std::fs::remove_dir_all(&session_dir);
            anyhow!("读取远端文件内容失败: {}", e)
        })?;

        tokio::fs::write(&temp_file_path, &initial_bytes)
            .await
            .map_err(|e| {
                let _ = std::fs::remove_dir_all(&session_dir);
                anyhow!("写入本地临时副本失败: {}", e)
            })?;

        let initial_hash = sha256_hex(&initial_bytes);

        // 2. 用本地临时文件路径拉起外部插件，并透传 --remote 与 --readonly（若只读）
        let mut launch_ctx = ctx.clone();
        launch_ctx.is_remote = true;
        launch_ctx.file_paths = vec![temp_file_path.to_string_lossy().to_string()];
        if launch_ctx.mount_id.is_some() && launch_ctx.dir_path.is_none() {
            launch_ctx.dir_path = extract_remote_parent_dir(&remote_raw_path).or_else(|| Some("/".to_string()));
        }

        let (msg, child_opt) = match self.spawn_plugin_with_context(id_or_keyword, &launch_ctx, daemon_port) {
            Ok(ok) => ok,
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&session_dir).await;
                return Err(e);
            }
        };

        // 3. 后台常驻守护该会话：可写时监听落盘实时回写对端，插件退出后立即删除临时目录
        if let Some(mut child) = child_opt {
            let is_readonly = ctx.is_readonly;
            let source_endpoint = ctx.source_endpoint.clone();
            let local_mac = ctx.local_mac.clone();
            let local_node_name = ctx.local_node_name.clone();
            let remote_parent_dir = extract_remote_parent_dir(&remote_raw_path);
            let remote_file_name = safe_name.clone();
            let watch_file = temp_file_path.clone();
            let cleanup_dir = session_dir.clone();

            tokio::spawn(async move {
                let mut last_hash = initial_hash;
                let mut last_mtime = std::fs::metadata(&watch_file)
                    .and_then(|m| m.modified())
                    .ok();

                loop {
                    tokio::time::sleep(Duration::from_millis(600)).await;

                    // 可写模式：实时检测临时副本是否被插件覆盖保存，若有变化立刻回写对端
                    if !is_readonly {
                        if let (Some(ref ep), Some(ref parent_dir)) = (&source_endpoint, &remote_parent_dir) {
                            let cur_mtime = std::fs::metadata(&watch_file)
                                .and_then(|m| m.modified())
                                .ok();
                            if cur_mtime != last_mtime {
                                // 短暂防抖，等待插件完成写入刷盘
                                tokio::time::sleep(Duration::from_millis(180)).await;
                                last_mtime = std::fs::metadata(&watch_file)
                                    .and_then(|m| m.modified())
                                    .ok();
                                if let Ok(bytes) = tokio::fs::read(&watch_file).await {
                                    let cur_hash = sha256_hex(&bytes);
                                    if cur_hash != last_hash {
                                        match sync_file_back_to_remote(
                                            &client,
                                            ep,
                                            parent_dir,
                                            &remote_file_name,
                                            &bytes,
                                            local_mac.as_deref(),
                                            local_node_name.as_deref(),
                                        )
                                        .await
                                        {
                                            Ok(_) => {
                                                info!(
                                                    "[PluginRemoteSession] 已自动回写修改到对端: {}/{}",
                                                    parent_dir, remote_file_name
                                                );
                                                last_hash = cur_hash;
                                            }
                                            Err(e) => {
                                                warn!(
                                                    "[PluginRemoteSession] 回写修改到对端失败: {}",
                                                    e
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // 检查插件进程是否已退出
                    match child.try_wait() {
                        Ok(Some(_status)) => break,
                        Ok(None) => continue,
                        Err(_) => break,
                    }
                }

                // 插件退出前做最后一次兜底检查回写（若可写且刚保存即关闭）
                if !is_readonly {
                    if let (Some(ref ep), Some(ref parent_dir)) = (&source_endpoint, &remote_parent_dir) {
                        if let Ok(bytes) = tokio::fs::read(&watch_file).await {
                            let cur_hash = sha256_hex(&bytes);
                            if cur_hash != last_hash {
                                if let Err(e) = sync_file_back_to_remote(
                                    &client,
                                    ep,
                                    parent_dir,
                                    &remote_file_name,
                                    &bytes,
                                    local_mac.as_deref(),
                                    local_node_name.as_deref(),
                                )
                                .await
                                {
                                    warn!("[PluginRemoteSession] 退出前最终回写失败: {}", e);
                                } else {
                                    info!(
                                        "[PluginRemoteSession] 退出前已完成最终回写: {}/{}",
                                        parent_dir, remote_file_name
                                    );
                                }
                            }
                        }
                    }
                }

                // 彻底删除本次会话的临时文件与目录
                if let Err(e) = tokio::fs::remove_dir_all(&cleanup_dir).await {
                    warn!(
                        "[PluginRemoteSession] 清理临时目录失败 {:?}: {}",
                        cleanup_dir, e
                    );
                } else {
                    info!("[PluginRemoteSession] 插件已关闭，已自动清理临时文件 {:?}", cleanup_dir);
                }
            });
        } else {
            let _ = tokio::fs::remove_dir_all(&session_dir).await;
        }

        Ok(msg)
    }

    fn spawn_plugin_with_context(
        &self,
        id_or_keyword: &str,
        ctx: &PluginTriggerContext,
        daemon_port: u16,
    ) -> Result<(String, Option<Child>)> {
        let target = id_or_keyword.trim();
        let plugin = {
            let map = self.plugins.read().unwrap();
            if let Some(p) = map.get(target) {
                Some(p.clone())
            } else {
                map.values()
                    .find(|item| item.keywords.iter().any(|k| k.eq_ignore_ascii_case(target)))
                    .cloned()
            }
        }
        .ok_or_else(|| anyhow!("Plugin not found for identifier or keyword: '{}'", target))?;

        let plugin_id = plugin.id.clone();

        // 针对 001 号内置截图插件的调度
        if plugin_id == "com.lanmesh.screenshot" {
            #[cfg(windows)]
            {
                mesh_screenshot::trigger_screenshot()?;
                return Ok(("Screenshot session triggered successfully".to_string(), None));
            }
            #[cfg(not(windows))]
            {
                return Err(anyhow!("Desktop screenshot is currently supported on Windows"));
            }
        }

        // 针对外部 Worker 原生可执行插件的真实进程拉起
        let entry = plugin
            .entry_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                warn!("No executable entry defined for plugin: {}", plugin_id);
                anyhow!("No executable entry found for plugin: {}", plugin_id)
            })?;

        let base_dir_str = plugin
            .base_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("Plugin '{}' missing base_dir", plugin_id))?;

        let base_dir = PathBuf::from(base_dir_str);
        let entry_rel = Path::new(entry);
        if entry_rel.is_absolute()
            || entry_rel
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(anyhow!(
                "Invalid plugin entry path '{}' (must be relative inside plugin directory)",
                entry
            ));
        }

        let candidate_exe = base_dir.join(entry_rel);
        if !candidate_exe.is_file() {
            return Err(anyhow!(
                "Plugin executable not found: {}",
                candidate_exe.display()
            ));
        }

        let canonical_base = base_dir
            .canonicalize()
            .unwrap_or_else(|_| base_dir.clone());
        let canonical_exe = candidate_exe
            .canonicalize()
            .unwrap_or_else(|_| candidate_exe.clone());
        if !canonical_exe.starts_with(&canonical_base) {
            return Err(anyhow!(
                "Security check failed: plugin entry '{}' escapes base directory",
                entry
            ));
        }

        let mut cmd = Command::new(&canonical_exe);
        cmd.current_dir(&canonical_base);

        // 1. 注入标准 CLI 参数（所有外部插件统一透传宿主端口、强调色与明暗模式）
        let effective_accent = ctx
            .accent_color
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("#5E9142");
        let effective_theme_mode = ctx
            .theme_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| matches!(*s, "dark" | "light"))
            .unwrap_or("dark");
        let effective_locale = ctx
            .locale
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("zh-CN");

        cmd.arg("--daemon-port").arg(daemon_port.to_string());
        cmd.arg("--accent-color").arg(effective_accent);
        cmd.arg("--theme-mode").arg(effective_theme_mode);
        cmd.arg("--locale").arg(effective_locale);
        if ctx.is_remote {
            cmd.arg("--remote");
        }
        if ctx.is_readonly {
            cmd.arg("--readonly");
        }
        if let Some(ref action_id) = ctx.action_id {
            if !action_id.trim().is_empty() {
                cmd.arg("--action").arg(action_id.trim());
            }
        }
        if let Some(ref surface) = ctx.surface {
            if !surface.trim().is_empty() {
                cmd.arg("--surface").arg(surface.trim());
            }
        }
        if let Some(ref file_url) = ctx.file_url {
            if !file_url.trim().is_empty() {
                cmd.arg("--file-url").arg(file_url.trim());
            }
        }
        if let Some(ref source_endpoint) = ctx.source_endpoint {
            if !source_endpoint.trim().is_empty() {
                cmd.arg("--source-endpoint").arg(source_endpoint.trim());
            }
        }

        // 若匹配到声明的 file_action，附加其自定义 args_template
        if let Some(ref action_id) = ctx.action_id {
            if let Some(matched_action) = plugin.file_actions.iter().find(|a| a.id == *action_id) {
                for extra_arg in &matched_action.args_template {
                    if !extra_arg.trim().is_empty() {
                        cmd.arg(extra_arg);
                    }
                }
            }
        }

        for fp in &ctx.file_paths {
            let trimmed = fp.trim();
            if !trimmed.is_empty() {
                cmd.arg("--file").arg(trimmed);
            }
        }

        // 2. 注入标准环境变量（双通道保障，彻底避免路径空格与转义歧义）
        cmd.env("LANMESH_DAEMON_PORT", daemon_port.to_string());
        cmd.env("LANMESH_DAEMON_URL", format!("http://127.0.0.1:{}", daemon_port));
        cmd.env("LANMESH_ACCENT_COLOR", effective_accent);
        cmd.env("LANMESH_THEME_MODE", effective_theme_mode);
        cmd.env("LANMESH_LOCALE", effective_locale);
        cmd.env("LANMESH_PLUGIN_ID", &plugin_id);
        if ctx.is_remote {
            cmd.env("LANMESH_FILE_REMOTE", "1");
        }
        if ctx.is_readonly {
            cmd.env("LANMESH_FILE_READONLY", "1");
        }
        if let Some(ref action_id) = ctx.action_id {
            cmd.env("LANMESH_PLUGIN_ACTION", action_id);
        }
        if let Some(ref surface) = ctx.surface {
            cmd.env("LANMESH_TRIGGER_SURFACE", surface);
        }
        if let Some(first_file) = ctx.file_paths.first() {
            cmd.env("LANMESH_FILE_PATH", first_file);
        }
        if !ctx.file_paths.is_empty() {
            if let Ok(paths_json) = serde_json::to_string(&ctx.file_paths) {
                cmd.env("LANMESH_FILE_PATHS", paths_json);
            }
        }
        if let Some(ref file_url) = ctx.file_url {
            cmd.env("LANMESH_FILE_URL", file_url);
        }
        if let Some(ref source_endpoint) = ctx.source_endpoint {
            cmd.env("LANMESH_SOURCE_ENDPOINT", source_endpoint);
        }

        let child = cmd
            .spawn()
            .map_err(|e| anyhow!("Failed to launch plugin '{}': {}", plugin_id, e))?;

        let pid = child.id();
        info!(
            "Launched external plugin [{}] (pid={}, action={:?}, remote={}, readonly={}, files={})",
            plugin_id,
            pid,
            ctx.action_id,
            ctx.is_remote,
            ctx.is_readonly,
            ctx.file_paths.len()
        );

        Ok((format!("Plugin [{}] launched (pid={})", plugin_id, pid), Some(child)))
    }

    /// 列出已安装且声明了 AI/MCP 自动化调度能力 (`[agent].enabled = true`) 的插件
    pub fn list_agent_plugins(&self) -> Vec<PluginItem> {
        self.list_plugins()
            .into_iter()
            .filter(|p| {
                p.status == "active"
                    && p.agent
                        .as_ref()
                        .map(|a| a.enabled && !a.actions.is_empty())
                        .unwrap_or(false)
            })
            .collect()
    }

    /// 内部公共辅助：安全解析并校验外部插件的基准目录与可执行文件绝对路径
    fn resolve_plugin_executable(&self, plugin: &PluginItem) -> Result<(PathBuf, PathBuf)> {
        let base_dir = plugin
            .base_dir
            .as_ref()
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("Plugin [{}] has no base_dir", plugin.id))?;
        let entry = plugin
            .entry_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("Plugin [{}] has no entry executable", plugin.id))?;

        let entry_rel = Path::new(entry);
        if entry_rel.is_absolute()
            || entry_rel
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(anyhow!("Invalid plugin entry path '{}'", entry));
        }

        let candidate_exe = base_dir.join(entry_rel);
        if !candidate_exe.is_file() {
            return Err(anyhow!("Plugin executable not found: {}", candidate_exe.display()));
        }

        let canonical_base = base_dir.canonicalize().unwrap_or_else(|_| base_dir.clone());
        let canonical_exe = candidate_exe
            .canonicalize()
            .unwrap_or_else(|_| candidate_exe.clone());
        if !canonical_exe.starts_with(&canonical_base) {
            return Err(anyhow!("Security check failed: plugin entry escapes base_dir"));
        }

        Ok((canonical_base, canonical_exe))
    }

    /// 读取指定插件的 AI 能力说明书 (`AGENT_MANUAL.md`)，带路径防穿越与长度上限保护
    pub fn read_plugin_agent_manual(&self, plugin_id: &str) -> Result<(PluginItem, String)> {
        let plugin = {
            let map = self.plugins.read().unwrap();
            map.get(plugin_id)
                .cloned()
                .ok_or_else(|| anyhow!("未找到插件 '{}'", plugin_id))?
        };
        let agent = plugin
            .agent
            .as_ref()
            .filter(|a| a.enabled)
            .ok_or_else(|| anyhow!("插件 '{}' 未声明支持 AI 自动化调度能力", plugin_id))?;

        let manual_rel_str = agent
            .manual
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("AGENT_MANUAL.md");
        let manual_rel = Path::new(manual_rel_str);
        if manual_rel.is_absolute()
            || manual_rel
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(anyhow!("非法的手册相对路径 '{}'", manual_rel_str));
        }

        let base_dir = plugin
            .base_dir
            .as_ref()
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("插件 '{}' 缺少安装目录信息", plugin_id))?;
        let manual_path = base_dir.join(manual_rel);
        if !manual_path.is_file() {
            return Err(anyhow!(
                "插件 '{}' 缺少说明文档 ({})",
                plugin_id,
                manual_path.display()
            ));
        }

        let canonical_base = base_dir.canonicalize().unwrap_or(base_dir);
        let canonical_manual = manual_path.canonicalize().unwrap_or(manual_path);
        if !canonical_manual.starts_with(&canonical_base) {
            return Err(anyhow!("安全校验失败：手册路径越界"));
        }

        let mut text = std::fs::read_to_string(&canonical_manual)
            .map_err(|e| anyhow!("读取插件手册失败: {}", e))?;
        // Token 预算保护：截断超过 16KB 的异常手册
        if text.len() > 16_384 {
            let mut end = 16_384;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            text.push_str("\n\n...(手册内容过长已截断)");
        }
        Ok((plugin, text))
    }

    /// 经由内部 Harness 调度插件执行无头动作 (`headless`) 或带配方唤起可视化窗口 (`gui`)
    pub async fn invoke_plugin_agent_action(
        &self,
        plugin_id: &str,
        action_id: &str,
        daemon_port: u16,
        resolved_input: &Path,
        resolved_output: Option<&Path>,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let plugin = {
            let map = self.plugins.read().unwrap();
            map.get(plugin_id)
                .cloned()
                .ok_or_else(|| anyhow!("未找到插件 '{}'", plugin_id))?
        };
        let agent = plugin
            .agent
            .as_ref()
            .filter(|a| a.enabled)
            .ok_or_else(|| anyhow!("插件 '{}' 未启用 AI 自动化能力", plugin_id))?;
        let action_meta = agent
            .actions
            .iter()
            .find(|a| a.id == action_id)
            .ok_or_else(|| anyhow!("插件 '{}' 不存在动作 '{}'", plugin_id, action_id))?;

        let (canonical_base, canonical_exe) = self.resolve_plugin_executable(&plugin)?;

        if action_meta.mode.eq_ignore_ascii_case("gui") {
            let recipe_path = std::env::temp_dir()
                .join("lanmesh_agent_recipes")
                .join(format!("recipe_{}.json", Uuid::new_v4()));
            if let Some(parent) = recipe_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let recipe_text = serde_json::to_string_pretty(params)?;
            std::fs::write(&recipe_path, recipe_text)?;

            if plugin
                .ui
                .as_ref()
                .map(|u| u.is_hosted_window())
                .unwrap_or(false)
            {
                let mut ctx = PluginTriggerContext::default();
                ctx.action_id = Some(action_id.to_string());
                ctx.file_paths = vec![resolved_input.to_string_lossy().to_string()];
                let info = self
                    .launch_hosted_window_session(
                        plugin_id,
                        &ctx,
                        daemon_port,
                        Some(&recipe_path),
                        None,
                    )
                    .await?;
                return Ok(serde_json::json!({
                    "ok": true,
                    "mode": "hosted_window",
                    "hosted_window": info,
                    "summary": format!("已带着 AI 调色配方在主软件托管窗口中打开「{}」，你可以继续手动微调。", plugin.name),
                    "file_path": resolved_input.to_string_lossy(),
                }));
            }

            let mut cmd = Command::new(&canonical_exe);
            cmd.current_dir(&canonical_base)
                .arg("--daemon-port")
                .arg(daemon_port.to_string())
                .arg("--action")
                .arg(action_id)
                .arg("--file")
                .arg(resolved_input)
                .arg("--recipe-file")
                .arg(&recipe_path)
                .env("LANMESH_DAEMON_PORT", daemon_port.to_string());

            let child = cmd
                .spawn()
                .map_err(|e| anyhow!("启动插件 GUI 失败: {}", e))?;
            return Ok(serde_json::json!({
                "ok": true,
                "mode": "gui",
                "pid": child.id(),
                "summary": format!("已带着 AI 调色配方打开「{}」可视化编辑窗口，你可以继续手动微调。", plugin.name),
                "file_path": resolved_input.to_string_lossy(),
            }));
        }

        // 无头执行模式：通过 stdio_json_v1 与子进程交换 JSON，带严格超时围堵
        use tokio::io::AsyncWriteExt;
        use tokio::process::Command as AsyncCommand;

        let payload = serde_json::json!({
            "protocol": "stdio_json_v1",
            "action": action_id,
            "resolved_inputs": [resolved_input.to_string_lossy()],
            "resolved_output": resolved_output.map(|p| p.to_string_lossy().to_string()),
            "params": params,
        });
        let payload_bytes = serde_json::to_vec(&payload)?;

        let mut cmd = AsyncCommand::new(&canonical_exe);
        cmd.current_dir(&canonical_base)
            .arg("--headless-invoke")
            .arg(action_id)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("拉起插件无头进程失败: {}", e))?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&payload_bytes).await;
            let _ = stdin.shutdown().await;
        }

        let timeout = Duration::from_millis(action_meta.timeout_ms.clamp(3_000, 180_000));
        let output = tokio::time::timeout(timeout, child.wait_with_output())
            .await
            .map_err(|_| anyhow!("插件无头执行超时（超过 {}ms 已自动终止）", timeout.as_millis()))?
            .map_err(|e| anyhow!("等待插件执行结果失败: {}", e))?;

        let stdout_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr_str = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&stdout_str) {
            if parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                return Ok(parsed);
            }
            let err_msg = parsed
                .get("error")
                .or_else(|| parsed.get("summary"))
                .and_then(|v| v.as_str())
                .unwrap_or("插件返回失败状态");
            return Err(anyhow!("{}", err_msg));
        }

        if !output.status.success() {
            return Err(anyhow!(
                "插件无头进程异常退出 ({}): {}",
                output.status,
                if !stderr_str.is_empty() { stderr_str } else { stdout_str }
            ));
        }

        Ok(serde_json::json!({
            "ok": true,
            "summary": stdout_str,
        }))
    }

    /// 按插件 ID 或关键词查找插件
    pub fn resolve_plugin_by_id_or_keyword(&self, id_or_keyword: &str) -> Option<PluginItem> {
        let target = id_or_keyword.trim();
        let map = self.plugins.read().unwrap();
        if let Some(p) = map.get(target) {
            Some(p.clone())
        } else {
            map.values()
                .find(|item| item.keywords.iter().any(|k| k.eq_ignore_ascii_case(target)))
                .cloned()
        }
    }

    /// 判断目标插件是否声明为宿主托管 WebView 窗口模式 (`[ui].mode = "hosted_window"`)
    pub fn is_hosted_window_plugin(&self, id_or_keyword: &str) -> bool {
        self.resolve_plugin_by_id_or_keyword(id_or_keyword)
            .and_then(|p| p.ui)
            .map(|u| u.is_hosted_window())
            .unwrap_or(false)
    }

    /// 安全解析托管插件的静态前端文件路径（严禁目录穿越）
    pub fn resolve_plugin_ui_file(&self, plugin_id: &str, rel_path: &str) -> Result<PathBuf> {
        let plugin = self
            .get_plugin(plugin_id)
            .ok_or_else(|| anyhow!("Plugin '{}' not found", plugin_id))?;
        let ui_cfg = plugin
            .ui
            .as_ref()
            .filter(|u| u.is_hosted_window())
            .ok_or_else(|| anyhow!("Plugin '{}' does not declare hosted_window UI", plugin_id))?;
        let base_dir = plugin
            .base_dir
            .as_ref()
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("Plugin '{}' missing base_dir", plugin_id))?;

        let ui_dir_rel = Path::new(ui_cfg.dir.trim());
        if ui_dir_rel.is_absolute()
            || ui_dir_rel
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(anyhow!("Invalid plugin ui.dir '{}'", ui_cfg.dir));
        }

        let ui_root = base_dir.join(ui_dir_rel);
        if !ui_root.is_dir() {
            return Err(anyhow!("Plugin UI directory not found: {}", ui_root.display()));
        }

        let clean_rel = rel_path.trim().trim_start_matches('/');
        let target_rel = if clean_rel.is_empty() {
            ui_cfg.entry.trim()
        } else {
            clean_rel
        };
        let target_rel_path = Path::new(target_rel);
        if target_rel_path.is_absolute()
            || target_rel_path
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(anyhow!("Security check failed: invalid UI asset path '{}'", target_rel));
        }

        let candidate = ui_root.join(target_rel_path);
        let canonical_root = ui_root.canonicalize().unwrap_or(ui_root);
        let canonical_file = candidate
            .canonicalize()
            .map_err(|_| anyhow!("Plugin UI asset not found: {}", target_rel))?;
        if !canonical_file.starts_with(&canonical_root) || !canonical_file.is_file() {
            return Err(anyhow!("Security check failed: UI asset escapes ui root"));
        }
        Ok(canonical_file)
    }

    /// 查找指定托管会话的本地后端目标端口与鉴权 Token（供反向代理使用）
    pub fn resolve_hosted_session_target(
        &self,
        plugin_id: &str,
        session_id: &str,
    ) -> Option<(u16, String)> {
        let map = self.hosted_sessions.read().ok()?;
        let sess = map.get(session_id)?;
        if sess.plugin_id == plugin_id {
            Some((sess.port, sess.token.clone()))
        } else {
            None
        }
    }

    /// 检查托管会话是否仍然存活
    pub fn is_hosted_session_alive(&self, session_id: &str) -> bool {
        self.hosted_sessions
            .read()
            .map(|m| m.contains_key(session_id))
            .unwrap_or(false)
    }

    /// 拉起宿主托管窗口插件的 Rust 核心服务（`--serve`）并生成主应用开窗载荷
    pub async fn launch_hosted_window_session(
        &self,
        id_or_keyword: &str,
        ctx: &PluginTriggerContext,
        daemon_port: u16,
        recipe_file: Option<&Path>,
        remote_temp_dir: Option<PathBuf>,
    ) -> Result<HostedWindowLaunchInfo> {
        let plugin = self
            .resolve_plugin_by_id_or_keyword(id_or_keyword)
            .ok_or_else(|| anyhow!("Plugin not found: '{}'", id_or_keyword))?;
        let ui_cfg = plugin
            .ui
            .clone()
            .filter(|u| u.is_hosted_window())
            .ok_or_else(|| anyhow!("Plugin '{}' is not a hosted_window plugin", plugin.id))?;
        let (canonical_base, canonical_exe) = self.resolve_plugin_executable(&plugin)?;

        // 分配空闲本地端口
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0")
                .map_err(|e| anyhow!("分配插件本地端口失败: {}", e))?;
            listener.local_addr()?.port()
        };

        let session_id = Uuid::new_v4().to_string();
        let token = Uuid::new_v4().to_string();
        let sanitized_id: String = plugin
            .id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
            .collect();
        let window_label = if ui_cfg.singleton {
            format!("plugin__{}", sanitized_id)
        } else {
            format!("plugin__{}__{}", sanitized_id, &session_id[..8])
        };

        // 单例模式：若旧会话存在，先回收旧进程
        if ui_cfg.singleton {
            let _ = self.close_hosted_session(&window_label);
        }

        let effective_accent = ctx
            .accent_color
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("#5E9142");
        let effective_theme_mode = ctx
            .theme_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| matches!(*s, "dark" | "light"))
            .unwrap_or("light");
        let effective_locale = ctx
            .locale
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("zh-CN");

        let mut cmd = Command::new(&canonical_exe);
        cmd.current_dir(&canonical_base)
            .arg("--serve")
            .arg("--port")
            .arg(port.to_string())
            .arg("--token")
            .arg(&token)
            .arg("--daemon-port")
            .arg(daemon_port.to_string())
            .arg("--accent-color")
            .arg(effective_accent)
            .arg("--theme-mode")
            .arg(effective_theme_mode)
            .arg("--locale")
            .arg(effective_locale);

        if ctx.is_remote {
            cmd.arg("--remote");
        }
        if ctx.is_readonly {
            cmd.arg("--readonly");
        }
        if let Some(ref action_id) = ctx.action_id {
            if !action_id.trim().is_empty() {
                cmd.arg("--action").arg(action_id.trim());
            }
        }
        if let Some(ref surface) = ctx.surface {
            if !surface.trim().is_empty() {
                cmd.arg("--surface").arg(surface.trim());
            }
        }
        if let Some(ref file_url) = ctx.file_url {
            if !file_url.trim().is_empty() {
                cmd.arg("--file-url").arg(file_url.trim());
            }
        }
        if let Some(ref source_endpoint) = ctx.source_endpoint {
            if !source_endpoint.trim().is_empty() {
                cmd.arg("--source-endpoint").arg(source_endpoint.trim());
            }
        }
        if let Some(rp) = recipe_file {
            cmd.arg("--recipe-file").arg(rp);
        }
        if let Some(ref dir) = ctx.dir_path {
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                cmd.arg("--dir").arg(trimmed);
                cmd.env("LANMESH_DIR_PATH", trimmed);
            }
        }
        if let Some(ref mid) = ctx.mount_id {
            let trimmed = mid.trim();
            if !trimmed.is_empty() {
                cmd.env("LANMESH_MOUNT_ID", trimmed);
            }
        }
        if let Some(ref rp) = ctx.remote_file_path {
            let trimmed = rp.trim();
            if !trimmed.is_empty() {
                cmd.env("LANMESH_REMOTE_FILE_PATH", trimmed);
            }
        }
        for fp in &ctx.file_paths {
            let trimmed = fp.trim();
            if !trimmed.is_empty() {
                cmd.arg("--file").arg(trimmed);
            }
        }

        cmd.env("LANMESH_DAEMON_PORT", daemon_port.to_string())
            .env("LANMESH_DAEMON_URL", format!("http://127.0.0.1:{}", daemon_port))
            .env("LANMESH_PLUGIN_TOKEN", &token)
            .env("LANMESH_PLUGIN_SESSION_ID", &session_id)
            .env("LANMESH_PLUGIN_ID", &plugin.id)
            .env("LANMESH_ACCENT_COLOR", effective_accent)
            .env("LANMESH_THEME_MODE", effective_theme_mode)
            .env("LANMESH_LOCALE", effective_locale);
        if let Some(first) = ctx.file_paths.first() {
            cmd.env("LANMESH_FILE_PATH", first);
        }

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("拉起插件核心服务失败 '{}': {}", plugin.id, e))?;

        // 等待本地插件服务 /health 就绪（最多 5 秒，进程秒退则立即报错）
        let health_url = format!("http://127.0.0.1:{}/health", port);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(400))
            .build()?;

        let mut ready = false;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(anyhow!(
                    "插件核心服务启动后异常退出 (status={})",
                    status
                ));
            }
            if let Ok(resp) = client.get(&health_url).send().await {
                if resp.status().is_success() {
                    ready = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(45)).await;
        }

        if !ready {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!(
                "插件核心服务 '{}' 在 5 秒内未就绪 ({})",
                plugin.id,
                health_url
            ));
        }

        let localized_bundle = plugin.i18n.get(effective_locale).or_else(|| {
            let base = effective_locale.split(['-', '_']).next().unwrap_or("");
            if base.is_empty() {
                None
            } else {
                plugin
                    .i18n
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(base) || k.to_ascii_lowercase().starts_with(&format!("{}-", base.to_ascii_lowercase())))
                    .map(|(_, v)| v)
            }
        });
        let title = localized_bundle
            .and_then(|b| b.ui_title.clone().or_else(|| b.name.clone()))
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                ui_cfg
                    .title
                    .clone()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| plugin.name.clone());

        let entry_clean = ui_cfg.entry.trim().trim_start_matches('/');
        let encoded_accent: String = url::form_urlencoded::byte_serialize(effective_accent.as_bytes()).collect();
        let encoded_locale: String = url::form_urlencoded::byte_serialize(effective_locale.as_bytes()).collect();
        let url = format!(
            "http://127.0.0.1:{}/api/v1/plugins/{}/ui/{}?session={}&daemon_port={}&theme={}&accent={}&locale={}",
            daemon_port, plugin.id, entry_clean, session_id, daemon_port, effective_theme_mode, encoded_accent, encoded_locale
        );

        let info = HostedWindowLaunchInfo {
            window_label: window_label.clone(),
            plugin_id: plugin.id.clone(),
            session_id: session_id.clone(),
            title,
            url,
            width: ui_cfg.width.clamp(480.0, 2560.0),
            height: ui_cfg.height.clamp(360.0, 1600.0),
            min_width: ui_cfg.min_width.clamp(320.0, 1920.0),
            min_height: ui_cfg.min_height.clamp(240.0, 1200.0),
            decorations: ui_cfg.decorations,
            singleton: ui_cfg.singleton,
            maximized: ui_cfg.maximized,
        };

        let pid = child.id();
        {
            let mut map = self.hosted_sessions.write().unwrap();
            map.insert(
                session_id.clone(),
                HostedPluginSession {
                    session_id: session_id.clone(),
                    window_label: window_label.clone(),
                    plugin_id: plugin.id.clone(),
                    port,
                    token,
                    child: Some(child),
                    remote_temp_dir,
                    _created_at: Instant::now(),
                },
            );
        }

        info!(
            "[HostedPlugin] Launched [{}] sidecar pid={} on 127.0.0.1:{} (session={}, window={})",
            plugin.id, pid, port, session_id, window_label
        );

        Ok(info)
    }

    /// 远端文件托管窗口模式启动：下载远端临时副本 -> 拉起托管会话 -> 后台监听写回直到窗口关闭
    pub async fn launch_remote_hosted_session(
        self: &std::sync::Arc<Self>,
        id_or_keyword: &str,
        ctx: &PluginTriggerContext,
        daemon_port: u16,
        data_dir: PathBuf,
    ) -> Result<HostedWindowLaunchInfo> {
        let file_url = ctx
            .file_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("Missing remote file_url for remote hosted plugin launch"))?;

        let remote_raw_path = ctx
            .remote_file_path
            .clone()
            .or_else(|| ctx.file_paths.first().cloned())
            .unwrap_or_else(|| "remote_file.bin".to_string());

        let safe_name = extract_safe_remote_filename(&remote_raw_path);
        let temp_id = Uuid::new_v4().to_string();
        let session_dir = data_dir.join("temp").join("plugin_sessions").join(&temp_id);
        tokio::fs::create_dir_all(&session_dir)
            .await
            .map_err(|e| anyhow!("创建插件临时目录失败: {}", e))?;

        let temp_file_path = session_dir.join(&safe_name);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| anyhow!("创建 HTTP 客户端失败: {}", e))?;

        let download_res = client.get(file_url).send().await.map_err(|e| {
            let _ = std::fs::remove_dir_all(&session_dir);
            anyhow!("拉取远端文件失败: {}", e)
        })?;
        if !download_res.status().is_success() {
            let status = download_res.status();
            let _ = std::fs::remove_dir_all(&session_dir);
            return Err(anyhow!("对端返回异常状态码: {}", status));
        }

        let initial_bytes = download_res.bytes().await.map_err(|e| {
            let _ = std::fs::remove_dir_all(&session_dir);
            anyhow!("读取远端文件内容失败: {}", e)
        })?;
        tokio::fs::write(&temp_file_path, &initial_bytes)
            .await
            .map_err(|e| {
                let _ = std::fs::remove_dir_all(&session_dir);
                anyhow!("写入本地临时副本失败: {}", e)
            })?;
        let initial_hash = sha256_hex(&initial_bytes);

        let mut launch_ctx = ctx.clone();
        launch_ctx.is_remote = true;
        launch_ctx.file_paths = vec![temp_file_path.to_string_lossy().to_string()];
        if launch_ctx.mount_id.is_some() && launch_ctx.dir_path.is_none() {
            launch_ctx.dir_path = extract_remote_parent_dir(&remote_raw_path).or_else(|| Some("/".to_string()));
        }

        let info = match self
            .launch_hosted_window_session(
                id_or_keyword,
                &launch_ctx,
                daemon_port,
                None,
                Some(session_dir.clone()),
            )
            .await
        {
            Ok(i) => i,
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&session_dir).await;
                return Err(e);
            }
        };

        if !ctx.is_readonly && ctx.mount_id.is_none() {
            let mgr = std::sync::Arc::clone(self);
            let session_id = info.session_id.clone();
            let source_endpoint = ctx.source_endpoint.clone();
            let local_mac = ctx.local_mac.clone();
            let local_node_name = ctx.local_node_name.clone();
            let remote_parent_dir = extract_remote_parent_dir(&remote_raw_path);
            let remote_file_name = safe_name.clone();
            let watch_file = temp_file_path.clone();

            tokio::spawn(async move {
                let mut last_hash = initial_hash;
                let mut last_mtime = std::fs::metadata(&watch_file)
                    .and_then(|m| m.modified())
                    .ok();

                loop {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    if !mgr.is_hosted_session_alive(&session_id) {
                        break;
                    }
                    if let (Some(ref ep), Some(ref parent_dir)) = (&source_endpoint, &remote_parent_dir) {
                        let cur_mtime = std::fs::metadata(&watch_file)
                            .and_then(|m| m.modified())
                            .ok();
                        if cur_mtime != last_mtime {
                            tokio::time::sleep(Duration::from_millis(180)).await;
                            last_mtime = std::fs::metadata(&watch_file)
                                .and_then(|m| m.modified())
                                .ok();
                            if let Ok(bytes) = tokio::fs::read(&watch_file).await {
                                let cur_hash = sha256_hex(&bytes);
                                if cur_hash != last_hash {
                                    if let Ok(_) = sync_file_back_to_remote(
                                        &client,
                                        ep,
                                        parent_dir,
                                        &remote_file_name,
                                        &bytes,
                                        local_mac.as_deref(),
                                        local_node_name.as_deref(),
                                    )
                                    .await
                                    {
                                        last_hash = cur_hash;
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }

        Ok(info)
    }

    /// 关闭并清理指定托管窗口对应的后端插件进程（可按 session_id 或 window_label 匹配）
    pub fn close_hosted_session(&self, session_id_or_label: &str) -> bool {
        let key = session_id_or_label.trim();
        if key.is_empty() {
            return false;
        }
        let removed = {
            let mut map = self.hosted_sessions.write().unwrap();
            if let Some(sess) = map.remove(key) {
                Some(sess)
            } else {
                let target_sid = map
                    .values()
                    .find(|s| s.window_label == key)
                    .map(|s| s.session_id.clone());
                target_sid.and_then(|sid| map.remove(&sid))
            }
        };

        if let Some(mut sess) = removed {
            info!(
                "[HostedPlugin] Closing session [{}] window [{}] plugin [{}]",
                sess.session_id, sess.window_label, sess.plugin_id
            );
            sess.terminate();
            true
        } else {
            false
        }
    }

    /// 探测当前打开的宿主托管插件窗口会话及其正在编辑的文件信息（按最新打开时间倒序）
    pub async fn get_active_hosted_sessions(
        &self,
        plugin_id: Option<&str>,
    ) -> Vec<serde_json::Value> {
        let mut snapshots: Vec<(String, String, String, u16, String, Instant)> = {
            let map = self.hosted_sessions.read().unwrap();
            map.values()
                .filter(|s| plugin_id.map(|pid| s.plugin_id == pid).unwrap_or(true))
                .map(|s| {
                    (
                        s.session_id.clone(),
                        s.window_label.clone(),
                        s.plugin_id.clone(),
                        s.port,
                        s.token.clone(),
                        s._created_at,
                    )
                })
                .collect()
        };
        snapshots.sort_by(|a, b| b.5.cmp(&a.5));

        if snapshots.is_empty() {
            return Vec::new();
        }

        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(1500))
            .build()
            .unwrap_or_default();

        let mut results = Vec::with_capacity(snapshots.len());
        for (session_id, window_label, pid, port, token, _) in snapshots {
            let url = format!("http://127.0.0.1:{}/api/session", port);
            let mut req = client.get(&url);
            if !token.is_empty() {
                req = req.header("x-plugin-token", &token);
            }
            if let Ok(resp) = req.send().await {
                if resp.status().is_success() {
                    if let Ok(body) = resp.json::<serde_json::Value>().await {
                        results.push(serde_json::json!({
                            "session_id": session_id,
                            "window_label": window_label,
                            "plugin_id": pid,
                            "has_image": body.get("has_image").and_then(|v| v.as_bool()).unwrap_or(false),
                            "file_path": body.get("file_path").cloned().unwrap_or(serde_json::Value::Null),
                            "file_name": body.get("file_name").cloned().unwrap_or(serde_json::Value::Null),
                            "orig_width": body.get("orig_width").cloned().unwrap_or(serde_json::Value::Null),
                            "orig_height": body.get("orig_height").cloned().unwrap_or(serde_json::Value::Null),
                        }));
                    }
                }
            }
        }
        results
    }

    /// 向已打开的宿主托管插件窗口实时推送调色/处理配方（画布与滑块即时联动）
    pub async fn push_recipe_to_active_session(
        &self,
        plugin_id: &str,
        session_id: Option<&str>,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let mut candidates: Vec<(String, String, u16, String, Instant)> = {
            let map = self.hosted_sessions.read().unwrap();
            map.values()
                .filter(|s| s.plugin_id == plugin_id)
                .map(|s| {
                    (
                        s.session_id.clone(),
                        s.window_label.clone(),
                        s.port,
                        s.token.clone(),
                        s._created_at,
                    )
                })
                .collect()
        };
        candidates.sort_by(|a, b| b.4.cmp(&a.4));

        let target = if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
            candidates.into_iter().find(|c| c.0 == sid)
        } else {
            candidates.into_iter().next()
        };

        let Some((sid, window_label, port, token, _)) = target else {
            return Err(anyhow!(
                "当前没有已打开的 '{}' 窗口；请先在蓝脉打开图片，或改用 apply_edit / open_with_recipe",
                plugin_id
            ));
        };

        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()?;

        let url = format!("http://127.0.0.1:{}/api/external-recipe", port);
        let mut req = client.post(&url).json(params);
        if !token.is_empty() {
            req = req.header("x-plugin-token", &token);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| anyhow!("连接已打开插件窗口失败: {}", e))?;
        let status = resp.status();
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| anyhow!("解析插件窗口响应失败: {}", e))?;

        if !status.is_success() || !body.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            let err_msg = body
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("插件窗口拒绝了实时配方");
            return Err(anyhow!("{}", err_msg));
        }

        Ok(serde_json::json!({
            "ok": true,
            "mode": "live_window",
            "plugin_id": plugin_id,
            "session_id": sid,
            "window_label": window_label,
            "seq": body.get("seq").cloned().unwrap_or(serde_json::Value::Null),
            "file_path": body.get("file_path").cloned().unwrap_or(serde_json::Value::Null),
            "file_name": body.get("file_name").cloned().unwrap_or(serde_json::Value::Null),
            "reason": body.get("reason").cloned().unwrap_or(serde_json::Value::Null),
            "message": "已将调色配方实时同步到当前打开的编辑窗口画布（支持 Ctrl+Z 撤销）",
        }))
    }

    pub async fn invoke_active_session_endpoint(
        &self,
        plugin_id: &str,
        session_id: Option<&str>,
        method: &str,
        endpoint_path: &str,
        params: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value> {
        let mut candidates: Vec<(String, String, u16, String, Instant)> = {
            let map = self.hosted_sessions.read().unwrap();
            map.values()
                .filter(|s| s.plugin_id == plugin_id)
                .map(|s| {
                    (
                        s.session_id.clone(),
                        s.window_label.clone(),
                        s.port,
                        s.token.clone(),
                        s._created_at,
                    )
                })
                .collect()
        };
        candidates.sort_by(|a, b| b.4.cmp(&a.4));

        let target = if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
            candidates.into_iter().find(|c| c.0 == sid)
        } else {
            candidates.into_iter().next()
        };

        let Some((sid, window_label, port, token, _)) = target else {
            return Err(anyhow!(
                "当前没有已打开的 '{}' 窗口；请先在蓝脉打开图片编辑插件窗口",
                plugin_id
            ));
        };

        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(8))
            .build()?;

        let url = format!("http://127.0.0.1:{}{}", port, endpoint_path);
        let mut req = if method.eq_ignore_ascii_case("GET") {
            client.get(&url)
        } else {
            let r = client.post(&url);
            if let Some(p) = params {
                r.json(p)
            } else {
                r
            }
        };
        if !token.is_empty() {
            req = req.header("x-plugin-token", &token);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| anyhow!("连接已打开插件窗口失败: {}", e))?;
        let status = resp.status();
        let mut body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| anyhow!("解析插件窗口响应失败: {}", e))?;

        if !status.is_success() || !body.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            let err_msg = body
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("插件窗口拒绝了实时请求");
            return Err(anyhow!("{}", err_msg));
        }

        if let Some(obj) = body.as_object_mut() {
            obj.insert("mode".to_string(), serde_json::json!("live_window"));
            obj.insert("plugin_id".to_string(), serde_json::json!(plugin_id));
            obj.insert("session_id".to_string(), serde_json::json!(sid));
            obj.insert("window_label".to_string(), serde_json::json!(window_label));
        }

        Ok(body)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let sip = hasher.finish();

    let mut fnv: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        fnv ^= b as u64;
        fnv = fnv.wrapping_mul(0x100000001b3);
    }

    format!("{:016x}:{:016x}:{:016x}", bytes.len(), sip, fnv)
}

fn extract_safe_remote_filename(raw_path: &str) -> String {
    let normalized = raw_path.replace('\\', "/");
    let raw_name = normalized
        .rsplit('/')
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or("remote_file.bin");
    let cleaned: String = raw_name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();
    if cleaned.trim().is_empty() {
        "remote_file.bin".to_string()
    } else {
        cleaned
    }
}

/// 从远端路径中保留原始分隔符并提取其父目录（兼容 Windows `E:\a\b.jpg` 与 Unix `/a/b.jpg`）
fn extract_remote_parent_dir(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim().trim_end_matches(&['/', '\\'][..]);
    let idx = trimmed.rfind(&['/', '\\'][..])?;
    let parent = &trimmed[..idx];
    if parent.is_empty() {
        return None;
    }
    // Windows 盘符根目录如 "E:" -> "E:\\"
    if parent.len() == 2 && parent.ends_with(':') {
        Some(format!("{}\\", parent))
    } else {
        Some(parent.to_string())
    }
}

async fn sync_file_back_to_remote(
    client: &reqwest::Client,
    source_endpoint: &str,
    target_dir: &str,
    file_name: &str,
    bytes: &[u8],
    client_mac: Option<&str>,
    client_name: Option<&str>,
) -> Result<()> {
    let url = format!("{}/api/v1/files/write", source_endpoint.trim_end_matches('/'));
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    let body = serde_json::json!({
        "file_name": file_name,
        "content_base64": b64,
        "target_dir": target_dir,
        "client_mac": client_mac,
        "client_name": client_name,
        "overwrite": true,
    });

    let mut req = client.post(&url).json(&body);
    if let Some(mac) = client_mac {
        req = req.header("X-Client-MAC", mac);
    }

    let resp = req.send().await.map_err(|e| anyhow!("连接对端写回失败: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(anyhow!("对端拒绝写回 ({}): {}", status, text));
    }
    Ok(())
}
