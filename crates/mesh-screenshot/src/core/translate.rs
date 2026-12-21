use mesh_ocr::OcrTextBlock;
use serde_json::Value;
use std::time::Duration;
use tracing::{info, warn};

/// 剥离 DeepSeek-R1 等深度思考模型输出的 `<think>...</think>` 内容
pub fn clean_think_tags(text: &str) -> String {
    let mut result = text.to_string();
    while let (Some(start), Some(end)) = (result.find("<think>"), result.find("</think>")) {
        if start < end {
            result.replace_range(start..end + 8, "");
        } else {
            break;
        }
    }
    result.trim().to_string()
}

/// 检测本地是否配置并运行了外部 AI 翻译引擎（Ollama 或远程大模型 API）
pub fn is_external_ai_configured_and_alive() -> bool {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(800))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };

    // 1. 检查守护进程中的 slot 是否绑定了外部驱动
    if let Ok(slots_resp) = client.get("http://127.0.0.1:16850/api/v1/ai/slots").send() {
        if slots_resp.status().is_success() {
            if let Ok(json) = slots_resp.json::<Value>() {
                if let Some(slots) = json.get("data").and_then(|d| d.as_array()) {
                    for slot in slots {
                        if slot.get("slot_id").and_then(|s| s.as_str()) == Some("translate") {
                            if let Some(pid) = slot.get("provider_id").and_then(|s| s.as_str()) {
                                if pid != "embedded_onnx" && !pid.is_empty() {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. 检查本地 11434 Ollama 是否活着并安装了可用模型
    if let Ok(tags_resp) = client.get("http://127.0.0.1:11434/api/tags").send() {
        if tags_resp.status().is_success() {
            if let Ok(json) = tags_resp.json::<Value>() {
                if let Some(models) = json.get("models").and_then(|m| m.as_array()) {
                    return !models.is_empty();
                }
            }
        }
    }

    false
}

/// 执行 AI 划词翻译：优先从本地守护进程获取槽位配置，其次直连本地 Ollama (127.0.0.1:11434)
pub fn translate_text(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("待翻译内容为空".to_string());
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| format!("无法构建网络客户端: {}", e))?;

    // 0. 优先向本地守护进程的全局受控 AI 调度网关投递 (受控队列调度，严格限制并发保护电脑，VIP 优先级 10)
    for port in [4545, 16850] {
        let exec_url = format!("http://127.0.0.1:{}/api/v1/ai/execute", port);
        let exec_payload = serde_json::json!({
            "slot_id": "translate",
            "prompt": trimmed,
            "system_prompt": "You are a professional and accurate translator. Translate the user's text accurately. If the source is predominantly Chinese, translate it into natural English. If the source is English or any other language, translate it into Simplified Chinese (简体中文). Output ONLY the direct translated text without any explanation, markdown code blocks, or extra commentary.",
            "priority": 10
        });

        if let Ok(resp) = client.post(&exec_url).timeout(Duration::from_secs(35)).json(&exec_payload).send() {
            if resp.status().is_success() {
                if let Ok(json_val) = resp.json::<Value>() {
                    if json_val.get("success").and_then(|s| s.as_bool()) == Some(true) {
                        if let Some(out) = json_val.get("data").and_then(|d| d.get("output_text")).and_then(|t| t.as_str()) {
                            let clean = clean_think_tags(out);
                            if !clean.is_empty() {
                                return Ok(clean);
                            }
                        }
                    }
                }
            }
        }
    }

    // 1. 尝试从本地 daemon 读取 slot 配置
    let mut chosen_provider_driver = "ollama".to_string();
    let mut chosen_base_url = "http://127.0.0.1:11434".to_string();
    let mut chosen_api_key: Option<String> = None;
    let mut chosen_model = String::new();

    if let Ok(slots_resp) = client
        .get("http://127.0.0.1:16850/api/v1/ai/slots")
        .timeout(Duration::from_millis(800))
        .send()
    {
        if slots_resp.status().is_success() {
            if let Ok(json) = slots_resp.json::<Value>() {
                if let Some(slots) = json.get("data").and_then(|d| d.as_array()) {
                    for slot in slots {
                        if slot.get("slot_id").and_then(|s| s.as_str()) == Some("translate") {
                            if let Some(m) = slot.get("model_name").and_then(|s| s.as_str()) {
                                chosen_model = m.to_string();
                            }
                            if let Some(pid) = slot.get("provider_id").and_then(|s| s.as_str()) {
                                if let Ok(p_resp) = client
                                    .get("http://127.0.0.1:16850/api/v1/ai/providers")
                                    .timeout(Duration::from_millis(800))
                                    .send()
                                {
                                    if let Ok(p_json) = p_resp.json::<Value>() {
                                        if let Some(providers) = p_json.get("data").and_then(|d| d.as_array()) {
                                            for p in providers {
                                                if p.get("id").and_then(|id| id.as_str()) == Some(pid) {
                                                    if let Some(driver) = p.get("driver_type").and_then(|d| d.as_str()) {
                                                        chosen_provider_driver = driver.to_string();
                                                    }
                                                    if let Some(b) = p.get("base_url").and_then(|u| u.as_str()) {
                                                        chosen_base_url = b.to_string();
                                                    }
                                                    if let Some(k) = p.get("api_key").and_then(|k| k.as_str()) {
                                                        chosen_api_key = Some(k.to_string());
                                                    }
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            break;
                        }
                    }
                }
            }
        }
    }

    // 2. 如果驱动是 OpenAI 兼容接口
    if chosen_provider_driver == "openai_compatible" {
        let base = chosen_base_url.trim_end_matches('/');
        let url = format!("{}/chat/completions", base);
        let model = if chosen_model.is_empty() { "deepseek-chat" } else { &chosen_model };

        let payload = serde_json::json!({
            "model": model,
            "messages": [
                {
                    "role": "system",
                    "content": "You are a professional and accurate translator. Translate the user's text accurately. If the source is predominantly Chinese, translate it into natural English. If the source is English or any other language, translate it into Simplified Chinese (简体中文). Output ONLY the direct translated text without any explanation, markdown code blocks, or extra commentary."
                },
                {
                    "role": "user",
                    "content": trimmed
                }
            ],
            "stream": false
        });

        let mut req_builder = client.post(&url).json(&payload);
        if let Some(ref key) = chosen_api_key {
            if !key.trim().is_empty() {
                req_builder = req_builder.bearer_auth(key.trim());
            }
        }

        let resp = req_builder.send().map_err(|e| format!("请求 OpenAI 兼容接口失败: {}", e))?;
        if !resp.status().is_success() {
            let err_body = resp.text().unwrap_or_default();
            return Err(format!("AI 接口返回错误: {}", err_body));
        }

        let json = resp.json::<Value>().map_err(|e| format!("解析 AI 响应失败: {}", e))?;
        let content = json
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("message"))
            .and_then(|msg| msg.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or("");

        return Ok(clean_think_tags(content));
    }

    // 3. 默认走 Ollama 驱动
    let base = chosen_base_url.trim_end_matches('/');
    
    let mut model_to_use = chosen_model.clone();
    if model_to_use.is_empty() {
        let tags_url = format!("{}/api/tags", base);
        if let Ok(tags_resp) = client.get(&tags_url).timeout(Duration::from_millis(1500)).send() {
            if tags_resp.status().is_success() {
                if let Ok(json) = tags_resp.json::<Value>() {
                    if let Some(models) = json.get("models").and_then(|m| m.as_array()) {
                        let names: Vec<String> = models
                            .iter()
                            .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                            .collect();
                        
                        if names.iter().any(|n| n.starts_with("qwen2.5:3b")) {
                            model_to_use = "qwen2.5:3b".to_string();
                        } else if let Some(n) = names.iter().find(|n| n.contains("qwen2.5")) {
                            model_to_use = n.clone();
                        } else if let Some(n) = names.iter().find(|n| n.contains("deepseek")) {
                            model_to_use = n.clone();
                        } else if let Some(first) = names.first() {
                            model_to_use = first.clone();
                        }
                    }
                }
            }
        }
    }

    if model_to_use.is_empty() {
        model_to_use = "qwen2.5:3b".to_string();
    }

    info!("Translating using Ollama at {} with model: {}", base, model_to_use);

    let chat_url = format!("{}/api/chat", base);
    let payload = serde_json::json!({
        "model": model_to_use,
        "messages": [
            {
                "role": "system",
                "content": "You are a professional and accurate translator. Translate the user's text accurately. If the source is predominantly Chinese, translate it into natural English. If the source is English or any other language, translate it into Simplified Chinese (简体中文). Output ONLY the direct translated text without any explanation, markdown code blocks, or extra commentary."
            },
            {
                "role": "user",
                "content": trimmed
            }
        ],
        "stream": false
    });

    let resp = match client.post(&chat_url).json(&payload).send() {
        Ok(r) => r,
        Err(e) => {
            warn!("Failed to request Ollama: {}", e);
            return Err("未检测到本地 Ollama 运行或无法连接。\r\n请在【设置 - 本地/局域网 AI 引擎】中安装或启动 Ollama，并下载 qwen2.5:3b 模型。".to_string());
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let err_body = resp.text().unwrap_or_default();
        return Err(format!("Ollama 翻译失败 (HTTP {}): {}", status, err_body));
    }

    let json = resp.json::<Value>().map_err(|e| format!("解析 Ollama 响应 JSON 失败: {}", e))?;
    let content = json
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("");

    Ok(clean_think_tags(content))
}

/// 针对 OCR 识别出的各个文本块执行批量对应翻译
pub fn translate_blocks(blocks: &[OcrTextBlock]) -> Result<Vec<String>, String> {
    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    if blocks.len() == 1 {
        let single = translate_text(&blocks[0].text)?;
        return Ok(vec![single]);
    }

    // 组织多行序号文本，让大模型按行一一对应翻译
    let mut prompt_content = String::from("Please translate each of the following lines into Simplified Chinese (or English if the source is predominantly Chinese).\nOutput strictly line by line in the exact same order (one translated line per item). Do NOT add line numbers, bullet points, quotes, or markdown backticks.\n\n");
    for (i, b) in blocks.iter().enumerate() {
        let clean_line = b.text.replace('\n', " ").trim().to_string();
        prompt_content.push_str(&format!("{}. {}\n", i + 1, clean_line));
    }

    let translated_raw = translate_text(&prompt_content)?;
    
    // 按行切分解析
    let mut lines: Vec<String> = translated_raw
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    // 清理可能的序号前缀 (如 "1. " 或 "1、")
    for l in lines.iter_mut() {
        if let Some(pos) = l.find(". ") {
            if pos < 4 && l[..pos].chars().all(|c| c.is_ascii_digit()) {
                *l = l[pos + 2..].trim().to_string();
            }
        } else if let Some(pos) = l.find("、") {
            if pos < 5 && l[..pos].chars().all(|c| c.is_ascii_digit()) {
                *l = l[pos + 3..].trim().to_string();
            }
        }
    }

    // 对齐结果长度
    if lines.len() < blocks.len() {
        for i in lines.len()..blocks.len() {
            lines.push(blocks[i].text.clone());
        }
    } else if lines.len() > blocks.len() {
        lines.truncate(blocks.len());
    }

    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_think_tags() {
        let input = "<think>\nThinking about translation...\n</think>\nHello World!";
        assert_eq!(clean_think_tags(input), "Hello World!");

        let input_no_tags = "你好，世界！";
        assert_eq!(clean_think_tags(input_no_tags), "你好，世界！");
    }
}
