use axum::{
    extract::{Path, Query, State},
    response::Json,
};
use mesh_core::MeshDatabase;
use mesh_protocol::rest::{
    AiConcurrencyConfig, AiExecuteRequest, AiExecuteResponse, AiModelDeployRequest,
    AiModelDeployResponse, AiModelItem, AiProviderConfig, AiProviderModelsResponse,
    AiProviderTestRequest, AiProviderTestResponse, AiQueueStatus, AiSlotBinding, ApiResponse,
    SystemHardwareInfo, UpdateAiConcurrencyRequest,
};
use serde_json::Value;
use std::sync::Arc;
use std::time::Instant;
use tracing::{info, warn};

use crate::state::DaemonState;

/// GET /api/v1/ai/providers
pub async fn list_ai_providers_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<AiProviderConfig>>> {
    let conn = state.core_read_conn.lock().unwrap();
    match MeshDatabase::list_ai_providers(&conn) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(500, format!("Failed to list AI providers: {}", e))),
    }
}

/// POST /api/v1/ai/providers
pub async fn save_ai_provider_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<AiProviderConfig>,
) -> Json<ApiResponse<AiProviderConfig>> {
    let conn = state.conn.lock().unwrap();
    if payload.id.trim().is_empty() || payload.name.trim().is_empty() {
        return Json(ApiResponse::err(400, "Provider id and name cannot be empty"));
    }

    match MeshDatabase::save_ai_provider(&conn, &payload) {
        Ok(_) => {
            info!("Saved AI provider: {} ({})", payload.name, payload.id);
            Json(ApiResponse::ok(payload))
        }
        Err(e) => Json(ApiResponse::err(500, format!("Failed to save AI provider: {}", e))),
    }
}

/// DELETE /api/v1/ai/providers/:id
pub async fn delete_ai_provider_handler(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> Json<ApiResponse<bool>> {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::delete_ai_provider(&conn, &id) {
        Ok(deleted) => Json(ApiResponse::ok(deleted)),
        Err(e) => Json(ApiResponse::err(400, format!("Failed to delete AI provider: {}", e))),
    }
}

/// POST /api/v1/ai/providers/test
pub async fn test_ai_provider_handler(
    Json(req): Json<AiProviderTestRequest>,
) -> Json<ApiResponse<AiProviderTestResponse>> {
    let timeout_ms = req.timeout_ms.unwrap_or(8000).clamp(1000, 30000);
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return Json(ApiResponse::ok(AiProviderTestResponse {
                success: false,
                latency_ms: 0,
                message: format!("创建网络请求客户端失败: {}", e),
                models_found: 0,
            }))
        }
    };

    match req.driver_type.as_str() {
        "embedded_onnx" => Json(ApiResponse::ok(AiProviderTestResponse {
            success: true,
            latency_ms: 0,
            message: "内置离线 ONNX 引擎就绪 (纯本地 CPU 推理)".to_string(),
            models_found: 1,
        })),

        "ollama" => {
            let base = req
                .base_url
                .unwrap_or_else(|| "http://127.0.0.1:11434".to_string())
                .trim_end_matches('/')
                .to_string();
            let url = format!("{}/api/tags", base);
            let start = Instant::now();

            match client.get(&url).send().await {
                Ok(resp) => {
                    let elapsed = start.elapsed().as_millis() as u64;
                    if resp.status().is_success() {
                        let json = resp.json::<Value>().await.unwrap_or(Value::Null);
                        let models_count = json
                            .get("models")
                            .and_then(|m| m.as_array())
                            .map(|arr| arr.len())
                            .unwrap_or(0);

                        Json(ApiResponse::ok(AiProviderTestResponse {
                            success: true,
                            latency_ms: elapsed,
                            message: format!("连接成功，发现 {} 个本地模型", models_count),
                            models_found: models_count,
                        }))
                    } else {
                        Json(ApiResponse::ok(AiProviderTestResponse {
                            success: false,
                            latency_ms: elapsed,
                            message: format!("Ollama 返回异常状态码: {}", resp.status()),
                            models_found: 0,
                        }))
                    }
                }
                Err(e) => Json(ApiResponse::ok(AiProviderTestResponse {
                    success: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    message: format!("无法连接至 Ollama ({}): {}", url, e),
                    models_found: 0,
                })),
            }
        }

        "openai_compatible" => {
            let base = req
                .base_url
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string())
                .trim_end_matches('/')
                .to_string();
            let url = format!("{}/models", base);
            let start = Instant::now();

            let mut req_builder = client.get(&url);
            if let Some(ref key) = req.api_key {
                let trimmed = key.trim();
                if !trimmed.is_empty() {
                    req_builder = req_builder.bearer_auth(trimmed);
                }
            }

            match req_builder.send().await {
                Ok(resp) => {
                    let elapsed = start.elapsed().as_millis() as u64;
                    if resp.status().is_success() {
                        let json = resp.json::<Value>().await.unwrap_or(Value::Null);
                        let count = json
                            .get("data")
                            .and_then(|d| d.as_array())
                            .map(|arr| arr.len())
                            .unwrap_or(0);

                        Json(ApiResponse::ok(AiProviderTestResponse {
                            success: true,
                            latency_ms: elapsed,
                            message: format!("API 校验通过，响应正常 (发现 {} 个模型)", count),
                            models_found: count,
                        }))
                    } else {
                        let err_text = resp.text().await.unwrap_or_default();
                        Json(ApiResponse::ok(AiProviderTestResponse {
                            success: false,
                            latency_ms: elapsed,
                            message: format!("服务商响应错误: {}", err_text),
                            models_found: 0,
                        }))
                    }
                }
                Err(e) => Json(ApiResponse::ok(AiProviderTestResponse {
                    success: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    message: format!("请求 API 失败: {}", e),
                    models_found: 0,
                })),
            }
        }

        other => Json(ApiResponse::ok(AiProviderTestResponse {
            success: false,
            latency_ms: 0,
            message: format!("未知的驱动类型: {}", other),
            models_found: 0,
        })),
    }
}

/// GET /api/v1/ai/providers/:id/models
pub async fn get_provider_models_handler(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> Json<ApiResponse<AiProviderModelsResponse>> {
    let provider = {
        let conn = state.core_read_conn.lock().unwrap();
        match MeshDatabase::get_ai_provider(&conn, &id) {
            Ok(Some(p)) => p,
            Ok(None) => return Json(ApiResponse::err(404, "Provider not found")),
            Err(e) => return Json(ApiResponse::err(500, format!("DB error: {}", e))),
        }
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(provider.timeout_ms.clamp(2000, 30000)))
        .build()
        .unwrap_or_default();

    match provider.driver_type.as_str() {
        "embedded_onnx" => {
            let models = vec![
                AiModelItem {
                    name: "builtin-marian-mt-zh-en".to_string(),
                    size: Some(120 * 1024 * 1024),
                    modified_at: None,
                    description: Some("内置纯离线中英双向翻译模型".to_string()),
                },
                AiModelItem {
                    name: "builtin-pp-ocr-rec".to_string(),
                    size: Some(110 * 1024 * 1024),
                    modified_at: None,
                    description: Some("PP-OCR v4 Server 级文本识别模型".to_string()),
                },
            ];
            Json(ApiResponse::ok(AiProviderModelsResponse {
                provider_id: id,
                models,
            }))
        }

        "ollama" => {
            let base = provider
                .base_url
                .unwrap_or_else(|| "http://127.0.0.1:11434".to_string())
                .trim_end_matches('/')
                .to_string();
            let url = format!("{}/api/tags", base);

            match client.get(&url).send().await {
                Ok(resp) => {
                    if resp.status().is_success() {
                        let json = resp.json::<Value>().await.unwrap_or(Value::Null);
                        let mut models = Vec::new();
                        if let Some(arr) = json.get("models").and_then(|m| m.as_array()) {
                            for item in arr {
                                if let Some(name) = item.get("name").and_then(|n| n.as_str()) {
                                    let size = item.get("size").and_then(|s| s.as_u64());
                                    let modified = item
                                        .get("modified_at")
                                        .and_then(|m| m.as_str())
                                        .map(|s| s.to_string());
                                    models.push(AiModelItem {
                                        name: name.to_string(),
                                        size,
                                        modified_at: modified,
                                        description: None,
                                    });
                                }
                            }
                        }
                        Json(ApiResponse::ok(AiProviderModelsResponse {
                            provider_id: id,
                            models,
                        }))
                    } else {
                        Json(ApiResponse::err(resp.status().as_u16() as i32, "Ollama returned error"))
                    }
                }
                Err(e) => Json(ApiResponse::err(502, format!("Failed to connect to Ollama: {}", e))),
            }
        }

        "openai_compatible" => {
            let base = provider
                .base_url
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string())
                .trim_end_matches('/')
                .to_string();
            let url = format!("{}/models", base);

            let mut req_builder = client.get(&url);
            if let Some(ref key) = provider.api_key {
                let trimmed = key.trim();
                if !trimmed.is_empty() {
                    req_builder = req_builder.bearer_auth(trimmed);
                }
            }

            match req_builder.send().await {
                Ok(resp) => {
                    if resp.status().is_success() {
                        let json = resp.json::<Value>().await.unwrap_or(Value::Null);
                        let mut models = Vec::new();
                        if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
                            for item in arr {
                                if let Some(name) = item.get("id").and_then(|n| n.as_str()) {
                                    models.push(AiModelItem {
                                        name: name.to_string(),
                                        size: None,
                                        modified_at: None,
                                        description: None,
                                    });
                                }
                            }
                        }
                        // If no models array returned or empty, provide standard fallback presets for common providers
                        if models.is_empty() {
                            if provider.name.to_lowercase().contains("deepseek") {
                                models.push(AiModelItem {
                                    name: "deepseek-chat".to_string(),
                                    size: None,
                                    modified_at: None,
                                    description: Some("通用大模型 (DeepSeek-V3)".to_string()),
                                });
                                models.push(AiModelItem {
                                    name: "deepseek-reasoner".to_string(),
                                    size: None,
                                    modified_at: None,
                                    description: Some("深度思考推理大模型 (DeepSeek-R1)".to_string()),
                                });
                            }
                        }
                        Json(ApiResponse::ok(AiProviderModelsResponse {
                            provider_id: id,
                            models,
                        }))
                    } else {
                        // For providers that don't allow /v1/models without permissions, return default models if known
                        let mut fallback_models = Vec::new();
                        if provider.name.to_lowercase().contains("deepseek") {
                            fallback_models.push(AiModelItem {
                                name: "deepseek-chat".to_string(),
                                size: None,
                                modified_at: None,
                                description: Some("通用模型 (DeepSeek-V3)".to_string()),
                            });
                            fallback_models.push(AiModelItem {
                                name: "deepseek-reasoner".to_string(),
                                size: None,
                                modified_at: None,
                                description: Some("深度思考模型 (DeepSeek-R1)".to_string()),
                            });
                        }
                        Json(ApiResponse::ok(AiProviderModelsResponse {
                            provider_id: id,
                            models: fallback_models,
                        }))
                    }
                }
                Err(e) => {
                    warn!("Failed to query remote models: {}", e);
                    // Provide fallback suggestions
                    let mut fallback = Vec::new();
                    if provider.name.to_lowercase().contains("deepseek") {
                        fallback.push(AiModelItem {
                            name: "deepseek-chat".to_string(),
                            size: None,
                            modified_at: None,
                            description: Some("DeepSeek 通用对话模型".to_string()),
                        });
                    }
                    Json(ApiResponse::ok(AiProviderModelsResponse {
                        provider_id: id,
                        models: fallback,
                    }))
                }
            }
        }

        _ => Json(ApiResponse::err(400, "Unsupported driver type")),
    }
}

/// GET /api/v1/ai/slots
pub async fn list_ai_slots_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<AiSlotBinding>>> {
    let conn = state.core_read_conn.lock().unwrap();
    match MeshDatabase::list_ai_slot_bindings(&conn) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(500, format!("Failed to list AI slots: {}", e))),
    }
}

/// POST /api/v1/ai/slots
pub async fn save_ai_slot_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<AiSlotBinding>,
) -> Json<ApiResponse<AiSlotBinding>> {
    let conn = state.conn.lock().unwrap();
    if payload.slot_id.trim().is_empty() {
        return Json(ApiResponse::err(400, "slot_id cannot be empty"));
    }

    match MeshDatabase::save_ai_slot_binding(&conn, &payload) {
        Ok(_) => {
            info!(
                "Saved AI slot binding for {}: Provider={}, Model={}",
                payload.slot_id, payload.provider_id, payload.model_name
            );
            Json(ApiResponse::ok(payload))
        }
        Err(e) => Json(ApiResponse::err(500, format!("Failed to save AI slot binding: {}", e))),
    }
}

fn do_detect_hardware() -> SystemHardwareInfo {
    let spec = mesh_core::hardware_probe::HardwareProbe::probe_hardware();
    let gpu_name = spec.gpu_name.unwrap_or_else(|| "通用图形加速 / CPU".to_string());
    let mut vram_mb = spec.vram_mb.unwrap_or(2048);
    let total_ram_mb = spec.total_memory_mb;
    let mut is_dedicated = spec.has_gpu;

    // Apple Silicon (M系列统一内存架构)
    if gpu_name.to_lowercase().contains("apple") {
        is_dedicated = true;
        vram_mb = (total_ram_mb * 3) / 4;
    }

    let (recommendation_tag, recommended_concurrency) = if vram_mb >= 40000 {
        ("48G_PLUS".to_string(), 4)
    } else if vram_mb >= 20000 {
        ("24G_VRAM".to_string(), 4)
    } else if vram_mb >= 10000 {
        ("12G_VRAM".to_string(), 3)
    } else if vram_mb >= 5000 {
        ("8G_VRAM".to_string(), 2)
    } else if vram_mb >= 3000 {
        ("4G_VRAM".to_string(), 1)
    } else {
        ("LOW_OR_CPU".to_string(), 1)
    };

    SystemHardwareInfo {
        gpu_name,
        vram_mb,
        total_ram_mb,
        is_dedicated_gpu: is_dedicated,
        recommendation_tag,
        recommended_concurrency,
    }
}

pub fn detect_hardware(force: bool) -> SystemHardwareInfo {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    static CACHE: Mutex<Option<(Instant, SystemHardwareInfo)>> = Mutex::new(None);

    if !force {
        if let Ok(guard) = CACHE.lock() {
            if let Some((ts, ref info)) = *guard {
                if ts.elapsed() < Duration::from_secs(300) {
                    return info.clone();
                }
            }
        }
    }

    let info = do_detect_hardware();
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((Instant::now(), info.clone()));
    }
    info
}

/// GET /api/v1/ai/concurrency
pub async fn get_ai_concurrency_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<AiConcurrencyConfig>> {
    let hw = detect_hardware(false);
    let current = state.ai_dispatcher.get_max_concurrency();
    Json(ApiResponse::ok(AiConcurrencyConfig {
        max_concurrency: current,
        recommended_concurrency: hw.recommended_concurrency,
    }))
}

/// POST /api/v1/ai/concurrency
pub async fn update_ai_concurrency_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<UpdateAiConcurrencyRequest>,
) -> Json<ApiResponse<AiConcurrencyConfig>> {
    let clamped = payload.max_concurrency.clamp(1, 8);
    if let Ok(guard) = state.conn.lock() {
        let _ = MeshDatabase::set_setting(&guard, "ai_max_concurrency", &clamped.to_string());
    }
    state.ai_dispatcher.set_max_concurrency(clamped);

    let hw = detect_hardware(false);
    Json(ApiResponse::ok(AiConcurrencyConfig {
        max_concurrency: clamped,
        recommended_concurrency: hw.recommended_concurrency,
    }))
}

#[derive(serde::Deserialize, Default)]
pub struct HardwareQuery {
    pub refresh: Option<bool>,
}

/// GET /api/v1/ai/hardware
pub async fn get_system_hardware_handler(
    Query(query): Query<HardwareQuery>,
) -> Json<ApiResponse<SystemHardwareInfo>> {
    let force = query.refresh.unwrap_or(false);
    let info = detect_hardware(force);
    Json(ApiResponse::ok(info))
}

/// POST /api/v1/ai/models/deploy
pub async fn deploy_ai_model_handler(
    Json(req): Json<AiModelDeployRequest>,
) -> Json<ApiResponse<AiModelDeployResponse>> {
    let name = req.model_name.trim();
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '.' || c == '-' || c == '_') {
        return Json(ApiResponse::err(400, "非法或不安全的模型名称"));
    }

    let command_str = format!("ollama run {}", name);
    info!("Triggering native terminal deployment for model: {}", name);

    #[cfg(target_os = "windows")]
    {
        use std::process::Command;
        use std::os::windows::process::CommandExt;

        let safe_filename: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let bat_path = std::env::temp_dir().join(format!("lanmesh_deploy_{}.bat", safe_filename));

        let bat_content = format!(
            "@echo off\r\n\
            chcp 65001 > nul\r\n\
            title LanMesh AI - 正在部署模型: {name}\r\n\
            cls\r\n\
            echo ========================================================\r\n\
            echo [LanMesh AI] 正在拉取并部署大模型: {name}\r\n\
            echo 首次运行将自动从 Ollama 下载模型权重，请保持网络畅通...\r\n\
            echo --------------------------------------------------------\r\n\
            echo.\r\n\
            set \"OLLAMA_BIN=ollama\"\r\n\
            where ollama >nul 2>nul\r\n\
            if %errorlevel% neq 0 (\r\n\
                echo [提示] 系统环境变量 PATH 中未找到 ollama 命令，正在自动检索常见安装路径...\r\n\
                if exist \"%LOCALAPPDATA%\\Programs\\Ollama\\ollama.exe\" (\r\n\
                    set \"OLLAMA_BIN=%LOCALAPPDATA%\\Programs\\Ollama\\ollama.exe\"\r\n\
                    echo [OK] 已自动定位到: %LOCALAPPDATA%\\Programs\\Ollama\\ollama.exe\r\n\
                ) else if exist \"C:\\Program Files\\Ollama\\ollama.exe\" (\r\n\
                    set \"OLLAMA_BIN=C:\\Program Files\\Ollama\\ollama.exe\"\r\n\
                    echo [OK] 已自动定位到: C:\\Program Files\\Ollama\\ollama.exe\r\n\
                ) else (\r\n\
                    echo.\r\n\
                    echo [错误] 未能在本机找到 Ollama，请确认您已安装 Ollama 客户端。\r\n\
                    echo 官方下载地址: https://ollama.com/download\r\n\
                    echo.\r\n\
                    echo 若已安装，请尝试重启应用或在系统终端中手动执行: ollama run {name}\r\n\
                    echo.\r\n\
                    pause\r\n\
                    exit /b 1\r\n\
                )\r\n\
            )\r\n\
            echo 执行命令: \"%OLLAMA_BIN%\" run {name}\r\n\
            echo --------------------------------------------------------\r\n\
            echo.\r\n\
            \"%OLLAMA_BIN%\" run {name}\r\n\
            set \"RUN_CODE=%errorlevel%\"\r\n\
            echo.\r\n\
            echo --------------------------------------------------------\r\n\
            if %RUN_CODE% equ 0 (\r\n\
                echo [完成] 模型 {name} 部署运行已结束。\r\n\
            ) else (\r\n\
                echo [提示] 部署进程已退出，返回值: %RUN_CODE%\r\n\
            )\r\n\
            echo.\r\n\
            echo 请按任意键关闭此控制台窗口...\r\n\
            pause > nul\r\n",
            name = name
        );

        if let Err(e) = std::fs::write(&bat_path, bat_content) {
            warn!("Failed to write deployment bat file: {}", e);
            return Json(ApiResponse::err(500, format!("生成部署脚本失败: {}", e)));
        }

        // 0x00000010: CREATE_NEW_CONSOLE，直接由 Windows 内核创建全新独立终端，杜绝 /c 退出或嵌套引号解析崩溃
        const CREATE_NEW_CONSOLE: u32 = 0x00000010;
        let mut cmd = Command::new("cmd.exe");
        cmd.creation_flags(CREATE_NEW_CONSOLE);
        // 使用 /c 执行带 pause 兜底的脚本，或者使用 /k 保持窗口常驻
        cmd.args(&["/k", bat_path.to_str().unwrap_or("deploy.bat")]);

        match cmd.spawn() {
            Ok(_) => Json(ApiResponse::ok(AiModelDeployResponse {
                success: true,
                message: format!("已成功唤起系统控制台执行: {}", command_str),
                command_executed: command_str,
            })),
            Err(e) => {
                warn!("Failed to spawn cmd process: {}", e);
                Json(ApiResponse::err(500, format!("调起系统命令行失败: {}", e)))
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        let safe_filename: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        // 在 macOS 上使用 .command 扩展名，open 指令会自动在 Terminal.app 中执行并弹出控制台
        let script_path = std::env::temp_dir().join(format!("lanmesh_deploy_{}.command", safe_filename));

        let script_content = format!(
            "#!/bin/bash\n\
            clear\n\
            echo \"========================================================\"\n\
            echo \"[LanMesh AI] 正在拉取并部署大模型: {name}\"\n\
            echo \"首次运行将自动从 Ollama 下载模型权重，请保持网络畅通...\"\n\
            echo \"--------------------------------------------------------\"\n\
            echo \"\"\n\
            OLLAMA_BIN=\"ollama\"\n\
            if ! command -v ollama >/dev/null 2>&1; then\n\
                echo \"[提示] 系统环境变量 PATH 中未找到 ollama 命令，正在自动检索常见安装路径...\"\n\
                if [ -x \"/opt/homebrew/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"/opt/homebrew/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: /opt/homebrew/bin/ollama\"\n\
                elif [ -x \"/usr/local/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"/usr/local/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: /usr/local/bin/ollama\"\n\
                elif [ -x \"/usr/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"/usr/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: /usr/bin/ollama\"\n\
                elif [ -x \"$HOME/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"$HOME/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: $HOME/bin/ollama\"\n\
                elif [ -d \"/Applications/Ollama.app\" ]; then\n\
                    OLLAMA_BIN=\"/Applications/Ollama.app/Contents/Resources/ollama\"\n\
                    echo \"[OK] 已自动定位到: $OLLAMA_BIN\"\n\
                else\n\
                    echo \"\"\n\
                    echo \"[错误] 未能在本机找到 Ollama，请确认您已安装 Ollama 客户端。\"\n\
                    echo \"官方下载地址: https://ollama.com/download\"\n\
                    echo \"\"\n\
                    echo \"若已安装，请尝试重启应用或在系统终端中手动执行: ollama run {name}\"\n\
                    echo \"\"\n\
                    read -n 1 -s -r -p \"按任意键关闭此窗口...\"\n\
                    exit 1\n\
                fi\n\
            fi\n\
            echo \"执行命令: \\\"$OLLAMA_BIN\\\" run {name}\"\n\
            echo \"--------------------------------------------------------\"\n\
            echo \"\"\n\
            \"$OLLAMA_BIN\" run {name}\n\
            RUN_CODE=$?\n\
            echo \"\"\n\
            echo \"--------------------------------------------------------\"\n\
            if [ $RUN_CODE -eq 0 ]; then\n\
                echo \"[完成] 模型 {name} 部署运行已结束。\"\n\
            else\n\
                echo \"[提示] 部署进程已退出，返回值: $RUN_CODE\"\n\
            fi\n\
            echo \"\"\n\
            read -n 1 -s -r -p \"按任意键关闭此窗口...\"\n",
            name = name
        );

        if let Err(e) = std::fs::write(&script_path, script_content) {
            warn!("Failed to write deployment command file: {}", e);
            return Json(ApiResponse::err(500, format!("生成部署脚本失败: {}", e)));
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755));
        }

        // 调用 macOS open 指令拉起 Terminal.app
        let res = Command::new("open").arg(&script_path).spawn();
        match res {
            Ok(_) => Json(ApiResponse::ok(AiModelDeployResponse {
                success: true,
                message: format!("已成功唤起 macOS 终端执行: {}", command_str),
                command_executed: command_str,
            })),
            Err(e) => {
                warn!("Failed to open terminal script: {}", e);
                Json(ApiResponse::err(500, format!("唤起 macOS 终端失败: {}", e)))
            }
        }
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        use std::process::Command;

        let safe_filename: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let script_path = std::env::temp_dir().join(format!("lanmesh_deploy_{}.sh", safe_filename));

        let script_content = format!(
            "#!/bin/bash\n\
            clear\n\
            echo \"========================================================\"\n\
            echo \"[LanMesh AI] 正在拉取并部署大模型: {name}\"\n\
            echo \"首次运行将自动从 Ollama 下载模型权重，请保持网络畅通...\"\n\
            echo \"--------------------------------------------------------\"\n\
            echo \"\"\n\
            OLLAMA_BIN=\"ollama\"\n\
            if ! command -v ollama >/dev/null 2>&1; then\n\
                echo \"[提示] 系统环境变量 PATH 中未找到 ollama 命令，正在自动检索常见安装路径...\"\n\
                if [ -x \"/usr/local/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"/usr/local/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: /usr/local/bin/ollama\"\n\
                elif [ -x \"/usr/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"/usr/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: /usr/bin/ollama\"\n\
                elif [ -x \"$HOME/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"$HOME/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: $HOME/bin/ollama\"\n\
                elif [ -x \"$HOME/.local/bin/ollama\" ]; then\n\
                    OLLAMA_BIN=\"$HOME/.local/bin/ollama\"\n\
                    echo \"[OK] 已自动定位到: $HOME/.local/bin/ollama\"\n\
                else\n\
                    echo \"\"\n\
                    echo \"[错误] 未能在本机找到 Ollama，请确认您已安装 Ollama 客户端。\"\n\
                    echo \"官方下载地址: https://ollama.com/download\"\n\
                    echo \"\"\n\
                    echo \"若已安装，请尝试在终端手动执行: ollama run {name}\"\n\
                    echo \"\"\n\
                    read -n 1 -s -r -p \"按任意键关闭此窗口...\"\n\
                    exit 1\n\
                fi\n\
            fi\n\
            echo \"执行命令: \\\"$OLLAMA_BIN\\\" run {name}\"\n\
            echo \"--------------------------------------------------------\"\n\
            echo \"\"\n\
            \"$OLLAMA_BIN\" run {name}\n\
            RUN_CODE=$?\n\
            echo \"\"\n\
            echo \"--------------------------------------------------------\"\n\
            if [ $RUN_CODE -eq 0 ]; then\n\
                echo \"[完成] 模型 {name} 部署运行已结束。\"\n\
            else\n\
                echo \"[提示] 部署进程已退出，返回值: $RUN_CODE\"\n\
            fi\n\
            echo \"\"\n\
            read -n 1 -s -r -p \"按任意键关闭此窗口...\"\n",
            name = name
        );

        if let Err(e) = std::fs::write(&script_path, script_content) {
            warn!("Failed to write deployment script: {}", e);
            return Json(ApiResponse::err(500, format!("生成部署脚本失败: {}", e)));
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755));
        }

        let script_str = script_path.to_string_lossy().to_string();

        let terminal_candidates: &[(&str, &[&str])] = &[
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("konsole", &["-e"]),
            ("xfce4-terminal", &["-e"]),
            ("alacritty", &["-e"]),
            ("kitty", &[]),
            ("xterm", &["-e"]),
        ];

        let mut spawned = false;
        for (term, args) in terminal_candidates {
            let mut cmd = Command::new(term);
            for arg in *args {
                cmd.arg(arg);
            }
            cmd.arg(&script_str);
            if cmd.spawn().is_ok() {
                spawned = true;
                break;
            }
        }

        if spawned {
            Json(ApiResponse::ok(AiModelDeployResponse {
                success: true,
                message: format!("已成功唤起 Linux 终端执行: {}", command_str),
                command_executed: command_str,
            }))
        } else {
            Json(ApiResponse::ok(AiModelDeployResponse {
                success: true,
                message: format!("已生成部署脚本 {}，请在终端执行: {}", script_str, command_str),
                command_executed: command_str,
            }))
        }
    }
}

/// POST /api/v1/ai/execute - 全局统一 AI 任务执行接口 (受控队列调度，防卡死)
pub async fn execute_ai_handler(
    State(state): State<Arc<DaemonState>>,
    Json(mut req): Json<AiExecuteRequest>,
) -> Json<ApiResponse<AiExecuteResponse>> {
    // 标记为 compute_worker，这样本机悬浮进度条和状态会立刻提示：正在为局域网电脑协同计算
    if req.slot_id.is_none() || req.slot_id.as_deref() == Some("doc_reading") {
        req.slot_id = Some("compute_worker".to_string());
    }
    match state.ai_dispatcher.execute(req).await {
        Ok(resp) => Json(ApiResponse::ok(resp)),
        Err(e) => Json(ApiResponse::err(500, e)),
    }
}

/// GET /api/v1/ai/queue/status - 查询全局 AI 队列忙碌与排队状态
pub async fn get_ai_queue_status_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<AiQueueStatus>> {
    let status = state.ai_dispatcher.get_queue_status();
    Json(ApiResponse::ok(status))
}

/// GET /api/v1/compute/capability - 查询本机算力自评标牌与硬件环境
pub async fn get_compute_capability_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<mesh_protocol::capability::ComputeCapability>> {
    let cfg = state.config.lock().unwrap();
    let ni = cfg.to_node_info();
    if let Some(cap) = ni.capabilities.compute_worker {
        Json(ApiResponse::ok(cap))
    } else {
        let fallback = mesh_core::hardware_probe::HardwareProbe::probe();
        Json(ApiResponse::ok(fallback))
    }
}

/// POST /api/v1/compute/probe - 重新探测本机硬件、GPU与已安装模型并更新状态
pub async fn trigger_compute_probe_handler(
    State(_state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<mesh_protocol::capability::ComputeCapability>> {
    let probed = mesh_core::hardware_probe::HardwareProbe::probe();
    Json(ApiResponse::ok(probed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use mesh_core::MeshDatabase;
    use std::sync::Mutex;
    use tower::ServiceExt;

    #[tokio::test]
    async fn test_ai_routes_flow() {
        let conn = Arc::new(Mutex::new(MeshDatabase::open_in_memory().unwrap()));
        let config = mesh_core::MeshConfig::default();
        let peers = mesh_core::PeerRegistry::new();
        let (clipboard, _) = mesh_core::MeshClipboard::new();
        let clipboard = Arc::new(clipboard);
        let thumbnails = Arc::new(mesh_core::ThumbnailGenerator::new(std::path::PathBuf::from("./temp_thumbs")));
        let (daemon_state, _) = DaemonState::new(config, conn.clone(), peers, clipboard, thumbnails);
        let daemon_state = Arc::new(daemon_state);

        let app = crate::routes::create_api_router(daemon_state);

        // 1. GET /api/v1/ai/providers
        let req = Request::builder()
            .uri("/api/v1/ai/providers")
            .method("GET")
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["success"], true);
        assert_eq!(json["data"].as_array().unwrap().len(), 2);

        // 2. POST /api/v1/ai/providers/test (embedded_onnx)
        let test_req = serde_json::json!({
            "driver_type": "embedded_onnx"
        });
        let req = Request::builder()
            .uri("/api/v1/ai/providers/test")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_vec(&test_req).unwrap()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["data"]["success"], true);

        // 3. GET /api/v1/ai/slots (默认不预置废数据，初始为空)
        let req = Request::builder()
            .uri("/api/v1/ai/slots")
            .method("GET")
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["data"].as_array().unwrap().len(), 0);

        // 4. GET /api/v1/ai/hardware
        let req = Request::builder()
            .uri("/api/v1/ai/hardware")
            .method("GET")
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["success"], true);
        assert!(json["data"]["vram_mb"].as_u64().unwrap() > 0);
        
        let _ = std::fs::remove_dir_all("./temp_thumbs");
    }
}
