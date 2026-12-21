use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedDocument {
    pub title: String,
    pub format: String,
    pub markdown: String,
    pub word_count: usize,
    pub char_count: usize,
    pub preview: String,
    pub tags: Vec<String>,
}

/// 检查是否为文档类文件后缀
pub fn is_document_file(path: &Path) -> bool {
    // 0. 若命中工业级标准 Ignore 规则（如 *.log, *.lock, *.map, *.min.js, *.d.ts 等），直接判定非知识文档
    if crate::ignore_engine::GlobalIgnoreEngine::is_ignored_path(path) {
        return false;
    }

    let ext = match path.extension().and_then(|e| e.to_str()) {
        Some(e) => e.to_lowercase(),
        None => return false,
    };
    // 仅收录真正适合知识库阅读与沉淀的办公文档与自然语言文本，
    // 明确排除项目源码与配置文件（.js/.ts/.json/.xml/.py/.cpp/.rs/.yaml/.bat/.sh 等），避免代码仓库污染知识库
    matches!(
        ext.as_str(),
        "pdf" | "docx" | "doc" | "docm"
            | "xlsx" | "xls" | "xlsm" | "xlsb"
            | "pptx" | "ppt" | "pps" | "ppsx" | "pot"
            | "odt" | "ods" | "odp"
            | "rtf" | "epub" | "csv"
            | "md" | "markdown" | "txt"
    )
}

/// 检查是否受 anydoc 二进制 Office/PDF/EPUB 库直接支持
pub fn is_anydoc_supported(ext: &str) -> bool {
    matches!(
        ext,
        "pdf" | "docx" | "doc" | "docm"
            | "xlsx" | "xls" | "xlsm" | "xlsb"
            | "pptx" | "ppt" | "pps" | "ppsx" | "pot"
            | "odt" | "ods" | "odp"
            | "rtf" | "epub" | "csv"
    )
}

/// 解析任意多格式文档为排版 Markdown 与结构化元数据
pub fn parse_document_to_markdown(path: &Path) -> Result<ParsedDocument> {
    // 0. 若命中工业级标准 Ignore 规则，直接拒绝并跳过
    if crate::ignore_engine::GlobalIgnoreEngine::is_ignored_path(path) {
        anyhow::bail!("文件已命中通用 Ignore 规则，跳过解析: {:?}", path);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();

    // 针对非 Office/PDF 的普通文本或代码文件，使用 content_inspector 瞬间探针检测是否为二进制
    if !is_anydoc_supported(&ext) && crate::ignore_engine::GlobalIgnoreEngine::is_binary_file(path) {
        anyhow::bail!("文件经内容探针检测为二进制/编译混淆数据，非人类可读自然语言文档: {:?}", path);
    }

    let file_stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "未命名文档".to_string());

    let (markdown, doc_type) = if is_anydoc_supported(&ext) {
        match anydoc::to_markdown(path) {
            Ok(md) => {
                let type_name = match ext.as_str() {
                    "pdf" => "PDF文档",
                    "docx" | "doc" | "docm" => "Word文档",
                    "xlsx" | "xls" | "xlsm" | "xlsb" => "Excel表格",
                    "pptx" | "ppt" | "pps" | "ppsx" | "pot" => "PPT幻灯片",
                    "odt" | "ods" | "odp" => "OpenDocument",
                    "epub" => "EPUB电子书",
                    "rtf" => "RTF富文本",
                    "csv" => "CSV数据表",
                    _ => "办公文档",
                };
                (md, type_name.to_string())
            }
            Err(err) => {
                tracing::warn!("anydoc parse failed for {:?}: {}, trying fallbacks", path, err);
                if ext == "pdf" {
                    match extract_text_from_pdf(path) {
                        Ok(text) if !text.trim().is_empty() => {
                            let formatted = format!("# {}\n\n{}\n", file_stem, text);
                            (formatted, "PDF文档".to_string())
                        }
                        _ => {
                            let msg = format!(
                                "# {}\n\n> ⚠️ 该 PDF 为纯图片扫描件或无内嵌文本层，待视觉大模型/OCR 执行深度识别。\n",
                                file_stem
                            );
                            (msg, "PDF扫描件".to_string())
                        }
                    }
                } else if ext == "csv" {
                    let text = read_text_file(path)?;
                    (text, "CSV数据表".to_string())
                } else {
                    let msg = format!(
                        "# {}\n\n> ⚠️ 该文档（.{} 格式）暂未提取到可读文本排版层或文件已加密。\n",
                        file_stem, ext.to_uppercase()
                    );
                    (msg, "办公文档".to_string())
                }
            }
        }
    } else {
        // Plain text / Markdown / 源码配置文件
        let raw_text = read_text_file(path)?;
        let md = format_text_as_markdown(&file_stem, &ext, &raw_text);
        let type_name = match ext.as_str() {
            "md" | "markdown" => "Markdown笔记",
            "txt" | "log" => "文本文档",
            "json" | "yaml" | "yml" | "toml" | "xml" => "数据配置",
            "sql" => "SQL脚本",
            "py" | "rs" | "js" | "ts" | "c" | "cpp" | "h" | "sh" | "bat" | "ps1" => "代码脚本",
            _ => "文本文档",
        };
        (md, type_name.to_string())
    };

    let char_count = markdown.chars().count();
    let word_count = markdown.split_whitespace().count();
    let title = extract_title_or_fallback(&markdown, &file_stem);
    let preview = extract_preview(&markdown, 300);

    let mut tags = Vec::new();
    tags.push(format!("#{}", doc_type));
    if ext.len() <= 6 {
        tags.push(format!("#{}", ext.to_uppercase()));
    }
    if word_count > 5000 {
        tags.push("#长篇文档".to_string());
    } else if word_count < 200 {
        tags.push("#简要备忘".to_string());
    }

    Ok(ParsedDocument {
        title,
        format: ext,
        markdown,
        word_count,
        char_count,
        preview,
        tags,
    })
}

/// 支持 UTF-8 优先，GB18030 / GBK 自动回退的健壮文本读取（带超大文件截断保护）
pub fn read_text_file(path: &Path) -> Result<String> {
    const MAX_TEXT_FILE_BYTES: u64 = 2 * 1024 * 1024;
    let metadata = fs::metadata(path)?;
    let bytes = if metadata.len() > MAX_TEXT_FILE_BYTES {
        use std::io::Read;
        let mut f = fs::File::open(path)?;
        let mut buffer = vec![0u8; MAX_TEXT_FILE_BYTES as usize];
        let bytes_read = f.read(&mut buffer)?;
        buffer.truncate(bytes_read);
        buffer
    } else {
        fs::read(path)?
    };

    if let Ok(utf8_str) = std::str::from_utf8(&bytes) {
        return Ok(utf8_str.to_string());
    }

    let (decoded, _, had_errors) = encoding_rs::GB18030.decode(&bytes);
    if !had_errors {
        return Ok(decoded.into_owned());
    }

    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// 将纯文本或代码格式化包装为标准 Markdown 结构
pub fn format_text_as_markdown(title: &str, ext: &str, raw_text: &str) -> String {
    let ext_lower = ext.to_lowercase();
    match ext_lower.as_str() {
        "md" | "markdown" => raw_text.to_string(),
        "py" | "rs" | "js" | "ts" | "c" | "cpp" | "h" | "sh" | "bat" | "ps1" | "sql" | "json" | "yaml" | "yml" | "toml" | "xml" => {
            format!("# {}\n\n```{}\n{}\n```\n", title, ext_lower, raw_text)
        }
        _ => {
            format!("# {}\n\n{}\n", title, raw_text)
        }
    }
}

/// 提取首个一级标题或回退到文件名
pub fn extract_title_or_fallback(markdown: &str, fallback_stem: &str) -> String {
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("# ") {
            let title = trimmed.trim_start_matches("# ").trim();
            if !title.is_empty() {
                return title.to_string();
            }
        }
    }
    fallback_stem.to_string()
}

/// 截取前 N 个字符作为预览摘要
pub fn extract_preview(markdown: &str, max_chars: usize) -> String {
    let mut clean_text = String::new();
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.starts_with("```") || trimmed.starts_with("---") {
            continue;
        }
        if !trimmed.is_empty() {
            if !clean_text.is_empty() {
                clean_text.push(' ');
            }
            clean_text.push_str(trimmed);
            if clean_text.chars().count() >= max_chars {
                break;
            }
        }
    }
    let chars: Vec<char> = clean_text.chars().collect();
    if chars.len() > max_chars {
        format!("{}...", chars[..max_chars].iter().collect::<String>())
    } else {
        clean_text
    }
}

/// 基于 lopdf 从 PDF 文件中提取文本层
pub fn extract_text_from_pdf(path: &Path) -> Result<String> {
    let doc = lopdf::Document::load(path)?;
    let mut full_text = String::new();
    for page_id in doc.get_pages().keys() {
        if let Ok(text) = doc.extract_text(&[*page_id]) {
            if !text.trim().is_empty() {
                full_text.push_str(&text);
                full_text.push('\n');
            }
        }
    }
    if full_text.trim().is_empty() {
        return Err(anyhow::anyhow!("No extractable text in PDF"));
    }
    Ok(full_text)
}
