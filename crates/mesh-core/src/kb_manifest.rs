use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestItem {
    pub file_hash: String,
    pub file_name: String,
    pub relative_path: String,
    pub size_bytes: u64,
    pub format: String,
    pub head_snippet: String,
    pub word_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageDecision {
    /// 极简短序号（1-based），避免小模型复写 64 位 SHA-256 哈希产生幻觉并大幅缩短生成耗时
    #[serde(default, deserialize_with = "deserialize_opt_usize")]
    pub id: Option<usize>,
    /// 兼容旧版直接返回 file_hash 的格式
    #[serde(default)]
    pub file_hash: String,
    #[serde(default = "default_decision")]
    pub decision: String, // "deep_read" | "skip_content" | "outline_only"
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default = "default_intent")]
    pub intent: String,
}

fn deserialize_opt_usize<'de, D>(deserializer: D) -> Result<Option<usize>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => Ok(n.as_u64().map(|v| v as usize)),
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim().trim_start_matches('#');
            Ok(trimmed.parse::<usize>().ok())
        }
        _ => Ok(None),
    }
}

fn default_decision() -> String {
    "skip_content".to_string()
}

fn default_intent() -> String {
    "知识资产".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchTriageResult {
    pub decisions: Vec<TriageDecision>,
}

/// 将模型返回的初判项精准映射回原始 ManifestItem（优先按短序号 id，其次按 file_hash 精确/前缀匹配）
pub fn resolve_triage_item<'a>(
    dec: &TriageDecision,
    items: &'a [ManifestItem],
) -> Option<&'a ManifestItem> {
    if let Some(id) = dec.id {
        if id >= 1 && id <= items.len() {
            return Some(&items[id - 1]);
        }
    }
    let raw_hash = dec.file_hash.trim();
    if !raw_hash.is_empty() {
        // 兼容模型把数字序号误填在 file_hash 字段里的情况
        if let Ok(id) = raw_hash.trim_start_matches('#').parse::<usize>() {
            if id >= 1 && id <= items.len() {
                return Some(&items[id - 1]);
            }
        }
        if let Some(found) = items.iter().find(|it| it.file_hash == raw_hash) {
            return Some(found);
        }
        if raw_hash.len() >= 8 {
            if let Some(found) = items
                .iter()
                .find(|it| it.file_hash.starts_with(raw_hash))
            {
                return Some(found);
            }
        }
    }
    None
}

/// 组装向大模型下发极简初判清单的 Prompt（使用短整数 id 替代长哈希，杜绝幻觉并实现 1~2 秒极速判定）
pub fn build_triage_prompt(items: &[ManifestItem]) -> String {
    let mut manifest_json_arr = Vec::new();
    for (idx, it) in items.iter().enumerate() {
        let snippet_clean: String = it.head_snippet.chars().take(60).collect();
        let mut obj = serde_json::json!({
            "id": idx + 1,
            "name": it.file_name,
            "fmt": it.format,
            "size": format!("{} KB", (it.size_bytes / 1024).max(1)),
            "snippet": snippet_clean,
        });
        if it.relative_path != it.file_name && !it.relative_path.is_empty() {
            if let Some(map) = obj.as_object_mut() {
                map.insert("path".to_string(), serde_json::json!(it.relative_path));
            }
        }
        manifest_json_arr.push(obj);
    }

    let manifest_str = serde_json::to_string(&manifest_json_arr).unwrap_or_default();

    format!(
r#"你是一个敏锐的企业知识工程初筛助手。请根据文件名及简短开头，判定每篇文件是否值得进行深度全文精读。

【判定标准】
- deep_read (值得深度精读)：核心业务方案、技术设计、商业合同、规范说明、复盘总结、核心文章。
- skip_content (跳过深度阅读)：构建配置文件、通用模板、依赖脚本、临时清单、无知识沉淀价值的文件。

待初审清单：
{}

请必须且仅输出合规的 JSON 对象，包含 decisions 数组，按清单中的数字 id 逐一回复，严禁包含任何多余文本或废话：
{{"decisions": [{{"id": 1, "decision": "deep_read"|"skip_content", "intent": "简要分类"}}]}}"#,
        manifest_str
    )
}

/// 稳健从大模型输出中解析初筛决策清单（支持对象包装、数组直出、代码块剥离等任意容错）
pub fn parse_triage_result(text: &str) -> Option<Vec<TriageDecision>> {
    let trimmed = text.trim();

    // 1. 尝试直接作为 BatchTriageResult ({"decisions": [...]})
    if let Ok(res) = serde_json::from_str::<BatchTriageResult>(trimmed) {
        return Some(res.decisions);
    }
    // 2. 尝试作为 Vec<TriageDecision> ([{"file_hash": ...}])
    if let Ok(vec) = serde_json::from_str::<Vec<TriageDecision>>(trimmed) {
        return Some(vec);
    }
    // 3. 尝试作为 Vec<BatchTriageResult> ([{"decisions": [...]}])
    if let Ok(vec) = serde_json::from_str::<Vec<BatchTriageResult>>(trimmed) {
        let all: Vec<TriageDecision> = vec.into_iter().flat_map(|b| b.decisions).collect();
        if !all.is_empty() {
            return Some(all);
        }
    }

    // 4. 尝试从 markdown 代码块提取
    if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let content_after = if after.starts_with("json") {
            &after[4..]
        } else {
            after
        };
        if let Some(end) = content_after.find("```") {
            let inner = content_after[..end].trim();
            if let Some(res) = parse_triage_result(inner) {
                return Some(res);
            }
        }
    }

    // 5. 尝试从首个 '{' 截取到末尾 '}'
    if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if s < e {
            let slice = &trimmed[s..=e];
            if let Ok(res) = serde_json::from_str::<BatchTriageResult>(slice) {
                return Some(res.decisions);
            }
        }
    }

    // 6. 尝试从首个 '[' 截取到末尾 ']'
    if let (Some(s), Some(e)) = (trimmed.find('['), trimmed.rfind(']')) {
        if s < e {
            let slice = &trimmed[s..=e];
            if let Ok(vec) = serde_json::from_str::<Vec<TriageDecision>>(slice) {
                return Some(vec);
            }
            if let Ok(vec) = serde_json::from_str::<Vec<BatchTriageResult>>(slice) {
                let all: Vec<TriageDecision> = vec.into_iter().flat_map(|b| b.decisions).collect();
                if !all.is_empty() {
                    return Some(all);
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_items() -> Vec<ManifestItem> {
        vec![
            ManifestItem {
                file_hash: "60421528347c5a4184c0217546876d8c3396a49b3a592b5dfb92b5a000d9f7f2".to_string(),
                file_name: "architecture.md".to_string(),
                relative_path: "architecture.md".to_string(),
                size_bytes: 4096,
                format: "md".to_string(),
                head_snippet: "# Architecture Design".to_string(),
                word_count: 1000,
            },
            ManifestItem {
                file_hash: "01135fe1acc9c768aab4d154bebd0dd1a3d705c3e187e4a2044a4895b0f519bb".to_string(),
                file_name: "package.json".to_string(),
                relative_path: "package.json".to_string(),
                size_bytes: 512,
                format: "json".to_string(),
                head_snippet: "{\"name\": \"demo\"}".to_string(),
                word_count: 20,
            },
        ]
    }

    #[test]
    fn test_build_triage_prompt_uses_short_ids() {
        let items = sample_items();
        let prompt = build_triage_prompt(&items);
        assert!(prompt.contains("\"id\":1"));
        assert!(prompt.contains("\"id\":2"));
        assert!(!prompt.contains(&items[0].file_hash));
    }

    #[test]
    fn test_parse_and_resolve_short_id_decisions() {
        let items = sample_items();
        let raw = r#"```json
{"decisions": [{"id": 1, "decision": "deep_read", "intent": "架构设计"}, {"id": "2", "decision": "skip_content", "intent": "构建配置"}]}
```"#;
        let decisions = parse_triage_result(raw).expect("should parse");
        assert_eq!(decisions.len(), 2);
        let item1 = resolve_triage_item(&decisions[0], &items).expect("id 1 resolves");
        assert_eq!(item1.file_hash, items[0].file_hash);
        let item2 = resolve_triage_item(&decisions[1], &items).expect("id 2 resolves");
        assert_eq!(item2.file_hash, items[1].file_hash);
    }
}
