use serde::{Deserialize, Serialize};

/// 文档大纲节点（含与分块、行号的精确映射，解决 AI 看了目录却不知读第几块的断点）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocOutlineItem {
    pub section_id: String,
    pub level: usize,
    pub title: String,
    pub line_number: usize,
    pub line_end: usize,
    pub chunk_start: usize,
    pub chunk_end: usize,
    pub char_count: usize,
}

/// 表格类大文件（Excel / CSV / Markdown 表格）的 Sheet 概览
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetOverview {
    pub sheet_name: String,
    pub headers: Vec<String>,
    pub row_count: usize,
    pub sample_rows: Vec<String>,
    pub chunk_start: usize,
    pub chunk_end: usize,
}

/// 文档结构透视结果（内部 Harness 提供给外部 AI 的“地图”）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocInspection {
    pub title: String,
    pub format: String,
    pub total_chars: usize,
    pub total_words: usize,
    pub total_lines: usize,
    pub outline: Vec<DocOutlineItem>,
    pub estimated_chunks: usize,
    pub is_large: bool,
    #[serde(default)]
    pub truncated_outline: bool,
    #[serde(default)]
    pub has_pseudo_outline: bool,
    #[serde(default)]
    pub needs_ocr: bool,
    #[serde(default)]
    pub sheets: Vec<SheetOverview>,
    #[serde(default)]
    pub reading_hint: String,
}

/// 单个自然边界切片（含面包屑路径与物理行号溯源）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocChunk {
    pub chunk_index: usize,
    pub total_chunks: usize,
    pub heading: String,
    #[serde(default)]
    pub heading_path: String,
    pub content: String,
    pub char_count: usize,
    #[serde(default)]
    pub line_start: usize,
    #[serde(default)]
    pub line_end: usize,
}

/// 单篇大文档内的关键词精准定位结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InDocSearchHit {
    pub chunk_index: usize,
    pub line_number: usize,
    pub heading_path: String,
    pub snippet: String,
}

/// 连续读取切片的返回结果（含硬预算截断与导航提示）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkReadResult {
    pub chunk_start: usize,
    pub chunk_end: usize,
    pub total_chunks: usize,
    pub prev_chunk: Option<usize>,
    pub next_chunk: Option<usize>,
    pub total_chars_returned: usize,
    pub truncated_by_budget: bool,
    pub chunks: Vec<DocChunk>,
}

/// 内部行结构：记录每行文本及其 1-based 原始行号与所属标题面包屑
struct AnnotatedLine<'a> {
    line_no: usize,
    text: &'a str,
    heading: String,
    heading_path: String,
}

/// 预处理文档行：追踪 H1/H2/H3 标题栈，生成面包屑路径
fn annotate_lines(markdown: &str) -> Vec<AnnotatedLine<'_>> {
    let mut result = Vec::new();
    let mut h1 = String::new();
    let mut h2 = String::new();
    let mut h3 = String::new();
    let mut in_code_fence = false;

    for (idx, line) in markdown.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
        }

        if !in_code_fence {
            if let Some(t) = trimmed.strip_prefix("# ") {
                h1 = t.trim().to_string();
                h2.clear();
                h3.clear();
            } else if let Some(t) = trimmed.strip_prefix("## ") {
                h2 = t.trim().to_string();
                h3.clear();
            } else if let Some(t) = trimmed.strip_prefix("### ") {
                h3 = t.trim().to_string();
            }
        }

        let mut parts = Vec::new();
        if !h1.is_empty() {
            parts.push(h1.as_str());
        }
        if !h2.is_empty() {
            parts.push(h2.as_str());
        }
        if !h3.is_empty() {
            parts.push(h3.as_str());
        }
        let heading = parts.last().copied().unwrap_or("正文概述").to_string();
        let heading_path = if parts.is_empty() {
            "正文概述".to_string()
        } else {
            parts.join(" > ")
        };

        result.push(AnnotatedLine {
            line_no: idx + 1,
            text: line,
            heading,
            heading_path,
        });
    }
    result
}

/// 对超长单行/单段落执行句子/换行级二次硬切分，防止单块撑爆上下文
fn split_oversized_text(text: &str, max_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return vec![text.to_string()];
    }

    let mut pieces = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = (start + max_chars).min(chars.len());
        if end < chars.len() {
            // 尽量向前回溯到自然断句符号（句号/问号/叹号/分号/换行）
            let search_floor = start + (max_chars * 2 / 3);
            let mut split_pos = end;
            for i in (search_floor..end).rev() {
                if matches!(chars[i], '。' | '！' | '？' | '.' | '!' | '?' | ';' | '；' | '\n') {
                    split_pos = i + 1;
                    break;
                }
            }
            end = split_pos;
        }
        let piece: String = chars[start..end].iter().collect();
        if !piece.trim().is_empty() {
            pieces.push(piece);
        }
        start = end;
    }
    pieces
}

/// 检测是否为 Markdown 表格行（含表头和分隔行）
fn is_md_table_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.ends_with('|') && t.len() >= 3
}

/// 语义与结构感知的智能切片算法 (Structure-Aware Chunking v2)
/// - 严格保留自然段落、标题边界、代码块与表格边界
/// - 超大 Markdown 表格跨块切分时，自动在下一块补齐表头行
/// - 无空行的超长单段落自动按句号二次切分，杜绝撑爆上下文
/// - 记录精确的 line_start / line_end 与 heading_path 面包屑
pub fn chunk_document_markdown(
    markdown: &str,
    target_chars: usize,
    overlap_chars: usize,
) -> Vec<DocChunk> {
    let target_chars = target_chars.clamp(600, 3000);
    let overlap_chars = overlap_chars.min(target_chars / 3);
    let annotated = annotate_lines(markdown);
    if annotated.is_empty() {
        return Vec::new();
    }

    struct RawChunk {
        heading: String,
        heading_path: String,
        content: String,
        line_start: usize,
        line_end: usize,
    }

    let mut raw_chunks: Vec<RawChunk> = Vec::new();
    let mut buf = String::new();
    let mut buf_chars: usize = 0;
    let mut buf_line_start: usize = 1;
    let mut buf_line_end: usize = 1;
    let mut buf_heading = "正文概述".to_string();
    let mut buf_heading_path = "正文概述".to_string();

    // 表格表头记忆：遇到巨型表格跨块时自动续补表头
    let mut active_table_header: Option<(String, String)> = None;
    let mut i = 0;

    while i < annotated.len() {
        let cur = &annotated[i];
        let line_text = cur.text;
        let trimmed = line_text.trim();

        // 识别 Markdown 表格头（当前行是表格行，下一行是 |---|---| 分隔行）
        if is_md_table_line(trimmed) {
            if i + 1 < annotated.len() {
                let next_t = annotated[i + 1].text.trim();
                if is_md_table_line(next_t) && next_t.contains("---") {
                    active_table_header = Some((line_text.to_string(), annotated[i + 1].text.to_string()));
                }
            }
        } else if !trimmed.is_empty() {
            active_table_header = None;
        }

        // 若单行本身超过 target_chars（如无换行的万字日志或压缩文本），先二次切分
        let line_len = line_text.chars().count();
        if line_len > target_chars {
            if buf_chars > 0 {
                raw_chunks.push(RawChunk {
                    heading: buf_heading.clone(),
                    heading_path: buf_heading_path.clone(),
                    content: buf.trim().to_string(),
                    line_start: buf_line_start,
                    line_end: buf_line_end,
                });
                buf.clear();
                buf_chars = 0;
            }
            let pieces = split_oversized_text(line_text, target_chars);
            for p in pieces {
                raw_chunks.push(RawChunk {
                    heading: cur.heading.clone(),
                    heading_path: cur.heading_path.clone(),
                    content: p.trim().to_string(),
                    line_start: cur.line_no,
                    line_end: cur.line_no,
                });
            }
            i += 1;
            continue;
        }

        // 遇到新一级/二级标题且当前块已有足够内容（>= 40% 容量），主动在标题处断块保持章节完整
        let is_major_heading = trimmed.starts_with("# ") || trimmed.starts_with("## ");
        let should_flush = (buf_chars + line_len + 1 > target_chars && buf_chars > 0)
            || (is_major_heading && buf_chars >= target_chars * 2 / 5);

        if should_flush {
            raw_chunks.push(RawChunk {
                heading: buf_heading.clone(),
                heading_path: buf_heading_path.clone(),
                content: buf.trim().to_string(),
                line_start: buf_line_start,
                line_end: buf_line_end,
            });

            // 构造下一块的承接上下文：表格优先续补表头，普通文本保留 overlap
            if is_md_table_line(trimmed) {
                if let Some((ref hdr, ref sep)) = active_table_header {
                    buf = format!("{}\n{}\n", hdr, sep);
                    buf_chars = buf.chars().count();
                } else {
                    buf.clear();
                    buf_chars = 0;
                }
            } else if !is_major_heading && overlap_chars > 0 {
                let prev_chars: Vec<char> = buf.chars().collect();
                let ov_start = prev_chars.len().saturating_sub(overlap_chars);
                let ov_str: String = prev_chars[ov_start..].iter().collect();
                if !ov_str.trim().is_empty() {
                    buf = format!("(承接上文: ...{})\n", ov_str.trim());
                    buf_chars = buf.chars().count();
                } else {
                    buf.clear();
                    buf_chars = 0;
                }
            } else {
                buf.clear();
                buf_chars = 0;
            }

            buf_line_start = cur.line_no;
            buf_heading = cur.heading.clone();
            buf_heading_path = cur.heading_path.clone();
        }

        if buf_chars == 0 {
            buf_line_start = cur.line_no;
            buf_heading = cur.heading.clone();
            buf_heading_path = cur.heading_path.clone();
        }

        if !buf.is_empty() && !buf.ends_with('\n') {
            buf.push('\n');
            buf_chars += 1;
        }
        buf.push_str(line_text);
        buf_chars += line_len;
        buf_line_end = cur.line_no;

        i += 1;
    }

    if !buf.trim().is_empty() {
        raw_chunks.push(RawChunk {
            heading: buf_heading,
            heading_path: buf_heading_path,
            content: buf.trim().to_string(),
            line_start: buf_line_start,
            line_end: buf_line_end,
        });
    }

    let total_chunks = raw_chunks.len();
    raw_chunks
        .into_iter()
        .enumerate()
        .map(|(idx, rc)| {
            let char_count = rc.content.chars().count();
            DocChunk {
                chunk_index: idx + 1,
                total_chunks,
                heading: rc.heading,
                heading_path: rc.heading_path,
                content: rc.content,
                char_count,
                line_start: rc.line_start,
                line_end: rc.line_end,
            }
        })
        .collect()
}

/// 抽取表格类大文档（Excel / CSV）的 Sheet 与表头概览
fn extract_sheet_overviews(markdown: &str, chunks: &[DocChunk]) -> Vec<SheetOverview> {
    let mut sheets = Vec::new();
    let lines: Vec<&str> = markdown.lines().collect();
    let mut current_sheet = "默认工作表".to_string();
    let mut idx = 0;

    while idx < lines.len() {
        let t = lines[idx].trim();
        if let Some(h) = t.strip_prefix("## ").or_else(|| t.strip_prefix("# ")) {
            current_sheet = h.trim().to_string();
        }
        if is_md_table_line(t) && idx + 1 < lines.len() && is_md_table_line(lines[idx + 1].trim()) && lines[idx + 1].contains("---") {
            let start_line = idx + 1;
            let headers: Vec<String> = t
                .trim_matches('|')
                .split('|')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let mut row_idx = idx + 2;
            let mut row_count = 0usize;
            let mut sample_rows = Vec::new();
            while row_idx < lines.len() && is_md_table_line(lines[row_idx].trim()) {
                if sample_rows.len() < 5 {
                    sample_rows.push(lines[row_idx].trim().to_string());
                }
                row_count += 1;
                row_idx += 1;
            }
            let end_line = row_idx;
            let (chunk_start, chunk_end) = map_line_range_to_chunks(chunks, start_line, end_line);
            sheets.push(SheetOverview {
                sheet_name: current_sheet.clone(),
                headers,
                row_count,
                sample_rows,
                chunk_start,
                chunk_end,
            });
            idx = row_idx;
            continue;
        }
        idx += 1;
    }
    sheets
}

/// 将文档的物理行号区间映射为对应的 chunk_start..chunk_end
fn map_line_range_to_chunks(chunks: &[DocChunk], line_start: usize, line_end: usize) -> (usize, usize) {
    if chunks.is_empty() {
        return (1, 1);
    }
    let mut c_start = None;
    let mut c_end = None;
    for c in chunks {
        if c.line_end >= line_start && c.line_start <= line_end {
            if c_start.is_none() {
                c_start = Some(c.chunk_index);
            }
            c_end = Some(c.chunk_index);
        }
    }
    match (c_start, c_end) {
        (Some(s), Some(e)) => (s, e),
        _ => (1, 1),
    }
}

/// 分析文档结构，生成带块号映射、表格概览、扫描件检测和防爆提示的全景地图 (Structure-Aware Inspection v2)
pub fn inspect_document_markdown(title: &str, format: &str, markdown: &str) -> DocInspection {
    inspect_document_with_options(title, format, markdown, None)
}

pub fn inspect_document_with_options(
    title: &str,
    format: &str,
    markdown: &str,
    expand_section_id: Option<&str>,
) -> DocInspection {
    let lines: Vec<&str> = markdown.lines().collect();
    let total_lines = lines.len();
    let total_chars = markdown.chars().count();
    let total_words = markdown.split_whitespace().count();
    let chunks = chunk_document_markdown(markdown, 1800, 150);
    let estimated_chunks = chunks.len().max(1);
    let is_large = total_chars > 3000;

    // 1. 提取原始标题列表
    let mut raw_headings: Vec<(usize, String, usize)> = Vec::new();
    let mut in_code_fence = false;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        if let Some(t) = trimmed.strip_prefix("# ") {
            raw_headings.push((1, t.trim().to_string(), idx + 1));
        } else if let Some(t) = trimmed.strip_prefix("## ") {
            raw_headings.push((2, t.trim().to_string(), idx + 1));
        } else if let Some(t) = trimmed.strip_prefix("### ") {
            raw_headings.push((3, t.trim().to_string(), idx + 1));
        }
    }

    // 2. 构建带精确行号区间与块号映射的大纲
    let mut full_outline: Vec<DocOutlineItem> = Vec::new();
    for (i, (level, h_title, line_start)) in raw_headings.iter().enumerate() {
        let line_end = raw_headings
            .get(i + 1)
            .map(|(_, _, next_l)| next_l.saturating_sub(1).max(*line_start))
            .unwrap_or(total_lines.max(*line_start));
        let (chunk_start, chunk_end) = map_line_range_to_chunks(&chunks, *line_start, line_end);
        let section_chars: usize = lines
            .get(line_start.saturating_sub(1)..line_end.min(total_lines))
            .map(|slice| slice.iter().map(|l| l.chars().count()).sum())
            .unwrap_or(0);
        full_outline.push(DocOutlineItem {
            section_id: format!("sec_{}", i + 1),
            level: *level,
            title: h_title.clone(),
            line_number: *line_start,
            line_end,
            chunk_start,
            chunk_end,
            char_count: section_chars,
        });
    }

    // 3. 大纲异常兜底：超过 80 条时裁剪为 H1/H2 骨架；完全无标题的大文档生成伪目录锚点
    let mut truncated_outline = false;
    let mut has_pseudo_outline = false;
    let outline = if let Some(sec_id) = expand_section_id {
        if let Some(pos) = full_outline.iter().position(|item| item.section_id == sec_id) {
            let parent_level = full_outline[pos].level;
            let mut sub = vec![full_outline[pos].clone()];
            for item in full_outline.iter().skip(pos + 1) {
                if item.level <= parent_level {
                    break;
                }
                sub.push(item.clone());
            }
            sub
        } else {
            full_outline
        }
    } else if full_outline.len() > 80 {
        truncated_outline = true;
        full_outline
            .into_iter()
            .filter(|item| item.level <= 2)
            .take(80)
            .collect()
    } else if full_outline.is_empty() && total_chars > 4000 {
        has_pseudo_outline = true;
        // 每 3 个切片（约 5000 字）生成一个伪目录锚点，让 AI 有地图可循
        let step = 3usize;
        let mut pseudo = Vec::new();
        for (idx, group) in chunks.chunks(step).enumerate() {
            let first = &group[0];
            let last = group.last().unwrap_or(first);
            let preview_head: String = first
                .content
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("分段内容")
                .chars()
                .take(36)
                .collect();
            pseudo.push(DocOutlineItem {
                section_id: format!("pseudo_{}", idx + 1),
                level: 1,
                title: format!("第 {} 区间: {}...", idx + 1, preview_head.trim()),
                line_number: first.line_start,
                line_end: last.line_end,
                chunk_start: first.chunk_index,
                chunk_end: last.chunk_index,
                char_count: group.iter().map(|c| c.char_count).sum(),
            });
        }
        pseudo
    } else {
        full_outline
    };

    // 4. 识别表格类文档的 Sheet 概览
    let fmt_lower = format.to_lowercase();
    let is_table_doc = fmt_lower.contains("excel")
        || fmt_lower.contains("xlsx")
        || fmt_lower.contains("xls")
        || fmt_lower.contains("csv");
    let sheets = if is_table_doc {
        extract_sheet_overviews(markdown, &chunks)
    } else {
        Vec::new()
    };

    // 5. 探测扫描版 PDF / 极低有效文本密度文档
    let needs_ocr = (fmt_lower.contains("pdf") || fmt_lower.contains("ppt"))
        && total_chars < 80;

    // 6. 生成给外部 AI 的防爆导航建议
    let reading_hint = if needs_ocr {
        "该文档提取到的有效文字极少，疑似扫描版 PDF 或纯图片课件，请优先调用 OCR 或提醒用户等待后台识别完成。".to_string()
    } else if estimated_chunks > 20 {
        format!(
            "该文档篇幅极大（共 {} 块 / {} 字）。强烈建议先调用 lanmesh_search_in_doc 定位关键章节或块号，再按需跳读目标切片，避免逐块全量遍历消耗过多上下文。",
            estimated_chunks, total_chars
        )
    } else if !sheets.is_empty() {
        format!(
            "该文件为表格数据（共 {} 个数据表），切片读取时已自动补齐表头行，建议按目标表对应的 chunk_start..chunk_end 范围读取。",
            sheets.len()
        )
    } else if is_large {
        format!(
            "该文档共 {} 块，可根据上方大纲中的 chunk_start..chunk_end 精准按章节读取。",
            estimated_chunks
        )
    } else {
        "该文档篇幅较短，可直接读取第 1 块获取完整正文。".to_string()
    };

    DocInspection {
        title: title.to_string(),
        format: format.to_string(),
        total_chars,
        total_words,
        total_lines,
        outline,
        estimated_chunks,
        is_large,
        truncated_outline,
        has_pseudo_outline,
        needs_ocr,
        sheets,
        reading_hint,
    }
}

/// 单篇大文档内精准定位（In-Doc Search），直接告诉外部 AI 关键词落在第几块、哪一行
pub fn search_in_document(
    markdown: &str,
    query: &str,
    context_lines: usize,
    limit: usize,
) -> Vec<InDocSearchHit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let keywords: Vec<&str> = q.split_whitespace().filter(|k| !k.is_empty()).collect();
    if keywords.is_empty() {
        return Vec::new();
    }

    let chunks = chunk_document_markdown(markdown, 1800, 150);
    let annotated = annotate_lines(markdown);
    let ctx = context_lines.clamp(0, 4);
    let max_hits = limit.clamp(1, 30);
    let mut hits = Vec::new();

    for (idx, line) in annotated.iter().enumerate() {
        let lower = line.text.to_lowercase();
        let matched = keywords.iter().all(|kw| lower.contains(kw))
            || (keywords.len() > 1 && keywords.iter().any(|kw| lower.contains(kw)));
        if !matched {
            continue;
        }

        let start = idx.saturating_sub(ctx);
        let end = (idx + ctx + 1).min(annotated.len());
        let snippet: String = annotated[start..end]
            .iter()
            .map(|l| format!("L{}: {}", l.line_no, l.text))
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .take(360)
            .collect();

        let (chunk_idx, _) = map_line_range_to_chunks(&chunks, line.line_no, line.line_no);
        hits.push(InDocSearchHit {
            chunk_index: chunk_idx,
            line_number: line.line_no,
            heading_path: line.heading_path.clone(),
            snippet,
        });

        if hits.len() >= max_hits {
            break;
        }
    }

    hits
}

/// 按块号区间连读（默认最多 1~3 个相邻块），并强制施加单次字符预算硬上限（默认 ≤ 6000 字符）
pub fn read_chunks_with_budget(
    chunks: &[DocChunk],
    chunk_start: usize,
    chunk_end: Option<usize>,
    max_chars: usize,
) -> ChunkReadResult {
    let total_chunks = chunks.len();
    if total_chunks == 0 {
        return ChunkReadResult {
            chunk_start: 0,
            chunk_end: 0,
            total_chunks: 0,
            prev_chunk: None,
            next_chunk: None,
            total_chars_returned: 0,
            truncated_by_budget: false,
            chunks: Vec::new(),
        };
    }

    let budget = max_chars.clamp(1000, 6000);
    let start_idx = chunk_start.clamp(1, total_chunks);
    // 最多允许单次请求连续 3 块，防止失控拉取
    let req_end = chunk_end.unwrap_or(start_idx).clamp(start_idx, (start_idx + 2).min(total_chunks));

    let mut selected = Vec::new();
    let mut acc_chars = 0usize;
    let mut truncated_by_budget = false;

    for idx in start_idx..=req_end {
        if let Some(chunk) = chunks.get(idx - 1) {
            if !selected.is_empty() && acc_chars + chunk.char_count > budget {
                truncated_by_budget = true;
                break;
            }
            if selected.is_empty() && chunk.char_count > budget {
                let mut trimmed = chunk.clone();
                trimmed.content = chunk.content.chars().take(budget).collect::<String>()
                    + "\n...(已触及单次上下文预算上限，请缩小范围读取)";
                trimmed.char_count = trimmed.content.chars().count();
                acc_chars += trimmed.char_count;
                selected.push(trimmed);
                truncated_by_budget = true;
                break;
            }
            acc_chars += chunk.char_count;
            selected.push(chunk.clone());
        }
    }

    let actual_end = selected.last().map(|c| c.chunk_index).unwrap_or(start_idx);
    ChunkReadResult {
        chunk_start: start_idx,
        chunk_end: actual_end,
        total_chunks,
        prev_chunk: if start_idx > 1 { Some(start_idx - 1) } else { None },
        next_chunk: if actual_end < total_chunks { Some(actual_end + 1) } else { None },
        total_chars_returned: acc_chars,
        truncated_by_budget,
        chunks: selected,
    }
}

/// 按物理行号区间或 tail（日志倒序）精准读取纯文本/代码/日志大文件
pub fn read_lines_with_budget(
    markdown: &str,
    line_start: Option<usize>,
    line_end: Option<usize>,
    tail_lines: Option<usize>,
    max_chars: usize,
) -> (usize, usize, usize, String, bool) {
    let lines: Vec<&str> = markdown.lines().collect();
    let total_lines = lines.len();
    if total_lines == 0 {
        return (0, 0, 0, String::new(), false);
    }

    let budget = max_chars.clamp(1000, 6000);
    let (s, e) = if let Some(tail) = tail_lines {
        let count = tail.clamp(1, 500);
        let start = total_lines.saturating_sub(count) + 1;
        (start, total_lines)
    } else {
        let start = line_start.unwrap_or(1).clamp(1, total_lines);
        let end = line_end.unwrap_or(start + 120).clamp(start, total_lines);
        (start, end)
    };

    let mut out = String::new();
    let mut acc = 0usize;
    let mut actual_end = s;
    let mut truncated = false;

    for lno in s..=e {
        let line_str = format!("L{}: {}\n", lno, lines[lno - 1]);
        let len = line_str.chars().count();
        if acc + len > budget && acc > 0 {
            truncated = true;
            break;
        }
        out.push_str(&line_str);
        acc += len;
        actual_end = lno;
    }

    (s, actual_end, total_lines, out, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_outline_maps_to_chunks_and_in_doc_search() {
        let mut doc = String::from("# 第一章 项目概述\n\n");
        doc.push_str(&"这是一段普通的背景介绍文字。".repeat(200));
        doc.push_str("\n\n## 1.2 违约金条款\n\n若乙方逾期交付超过 15 日，违约金按合同总额的千分之五计算。\n\n");
        doc.push_str(&"后续补充说明内容。".repeat(200));

        let insp = inspect_document_markdown("测试合同", "PDF文档", &doc);
        assert!(insp.is_large);
        assert_eq!(insp.outline.len(), 2);
        assert_eq!(insp.outline[1].title, "1.2 违约金条款");
        assert!(insp.outline[1].chunk_start >= 1);
        assert!(insp.outline[1].chunk_end >= insp.outline[1].chunk_start);

        let hits = search_in_document(&doc, "违约金", 1, 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].chunk_index, insp.outline[1].chunk_start);
        assert!(hits[0].heading_path.contains("违约金条款"));
    }

    #[test]
    fn test_pseudo_outline_for_headingless_large_doc() {
        let doc = "无标题会议纪要内容条目，记录了大量项目细节与排期安排。\n".repeat(300);
        let insp = inspect_document_markdown("会议记录", "TXT文本", &doc);
        assert!(insp.has_pseudo_outline);
        assert!(!insp.outline.is_empty());
    }

    #[test]
    fn test_markdown_table_repeats_header_across_chunks() {
        let mut doc = String::from("## 财务明细\n\n| 编号 | 项目名称 | 金额 |\n| --- | --- | --- |\n");
        for i in 1..=120 {
            doc.push_str(&format!("| ROW-{:04} | 局域网办公采购设备清单条目说明内容 | {} 元 |\n", i, i * 100));
        }
        let chunks = chunk_document_markdown(&doc, 1000, 100);
        assert!(chunks.len() >= 2);
        assert!(chunks[1].content.contains("| 编号 | 项目名称 | 金额 |"));

        let insp = inspect_document_markdown("财务报表", "Excel表格", &doc);
        assert_eq!(insp.sheets.len(), 1);
        assert_eq!(insp.sheets[0].row_count, 120);
    }

    #[test]
    fn test_oversized_single_line_and_log_tail() {
        let huge_line = "这是一段没有任何换行符的超长日志内容。".repeat(400);
        let chunks = chunk_document_markdown(&huge_line, 1000, 100);
        assert!(chunks.len() >= 5);
        assert!(chunks.iter().all(|c| c.char_count <= 1050));

        let log_text = (1..=50).map(|i| format!("INFO line {}", i)).collect::<Vec<_>>().join("\n");
        let (s, e, total, content, _) = read_lines_with_budget(&log_text, None, None, Some(5), 2000);
        assert_eq!(total, 50);
        assert_eq!(s, 46);
        assert_eq!(e, 50);
        assert!(content.contains("L50: INFO line 50"));
    }
}
