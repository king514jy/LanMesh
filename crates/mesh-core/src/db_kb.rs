use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::db::MeshDatabase;

static JIEBA: OnceLock<jieba_rs::Jieba> = OnceLock::new();

pub fn get_jieba() -> &'static jieba_rs::Jieba {
    JIEBA.get_or_init(jieba_rs::Jieba::new)
}

/// 使用 Jieba 分词切分用于全文检索的文本
pub fn tokenize_text_for_fts(text: &str) -> String {
    let jieba = get_jieba();
    let words = jieba.cut_for_search(text, true);
    words.into_iter().map(|t| t.word).collect::<Vec<&str>>().join(" ")
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}')
}

/// 提取 CJK 2-gram 切片（用于查询端避免单字 OR 噪音；仅当整句为单字时保留 1-gram）
pub fn extract_cjk_bigrams(text: &str) -> Vec<String> {
    let mut bigrams = Vec::new();
    let mut singles = Vec::new();
    let mut cjk_buf = Vec::new();

    for ch in text.chars() {
        if is_cjk(ch) {
            singles.push(ch.to_string());
            cjk_buf.push(ch);
        } else {
            if cjk_buf.len() >= 2 {
                for i in 0..cjk_buf.len() - 1 {
                    bigrams.push(cjk_buf[i..=i + 1].iter().collect());
                }
            }
            cjk_buf.clear();
        }
    }
    if cjk_buf.len() >= 2 {
        for i in 0..cjk_buf.len() - 1 {
            bigrams.push(cjk_buf[i..=i + 1].iter().collect());
        }
    }
    if bigrams.is_empty() {
        singles
    } else {
        bigrams
    }
}

/// 常见中英文检索口语停用词（防止长问句里“的/是/一下”稀释 BM25 排序）
fn is_search_stopword(w: &str) -> bool {
    matches!(
        w,
        "的" | "了" | "是" | "在" | "有" | "和" | "与" | "或" | "及" | "等" | "这" | "那" | "个"
            | "我" | "你" | "他" | "她" | "它" | "们" | "啊" | "呢" | "吗" | "吧" | "哦" | "嗯"
            | "帮我" | "请问" | "一下" | "找一下" | "查一下" | "搜一下" | "看看" | "有没有" | "有哪些"
            | "什么" | "怎么" | "如何" | "哪个" | "哪些" | "哪里" | "关于" | "相关" | "以及" | "或者"
            | "文档" | "文件" | "资料" | "内容" | "信息" | "方面" | "里面" | "其中" | "时候" | "一个"
            | "the" | "and" | "for" | "with" | "from" | "that" | "this" | "are" | "was" | "were"
            | "is" | "in" | "on" | "at" | "to" | "of" | "a" | "an"
    )
}

/// 将 SQLite FTS5 的 bm25() 负分正确归一化为 (0.0, 1.0) 正向相关度（越接近 1 越相关）
pub fn normalize_bm25_score(bm25_score: f64) -> f32 {
    let mag = (-bm25_score).max(0.0);
    if mag == 0.0 {
        0.1
    } else {
        (mag / (1.0 + mag)) as f32
    }
}

/// 构造高质量 FTS5 查询：返回 (精确 AND 查询, 宽泛 OR 查询)，自动过滤停用词且杜绝单字 OR 轰炸
pub fn build_fts_queries(raw_query: &str) -> (Option<String>, Option<String>) {
    let jieba = get_jieba();
    let mut core_terms: Vec<String> = Vec::new();
    let mut broad_terms: Vec<String> = Vec::new();

    for word in jieba.cut_for_search(raw_query, true) {
        let clean: String = word
            .word
            .chars()
            .filter(|c| c.is_alphanumeric() || *c > '\u{007F}')
            .collect();
        let lower = clean.to_lowercase();
        if clean.is_empty() || is_search_stopword(&lower) {
            continue;
        }
        let quoted = format!("\"{}\"", clean);
        if clean.chars().count() >= 2 {
            if !core_terms.contains(&quoted) {
                core_terms.push(quoted.clone());
            }
        }
        if !broad_terms.contains(&quoted) {
            broad_terms.push(quoted);
        }
    }

    // 仅补充 CJK 2-gram（不补充单字 1-gram 防止海量无关文档噪音）
    for bg in extract_cjk_bigrams(raw_query) {
        if !is_search_stopword(&bg) {
            let quoted = format!("\"{}\"", bg);
            if !broad_terms.contains(&quoted) {
                broad_terms.push(quoted);
            }
        }
    }

    if broad_terms.is_empty() {
        // 极端情况（全被停用词过滤）：退回原始非空词
        for ch in raw_query.chars().filter(|c| c.is_alphanumeric() || *c > '\u{007F}') {
            broad_terms.push(format!("\"{}\"", ch));
        }
    }

    if broad_terms.is_empty() {
        return (None, None);
    }

    // 当核心实词为 2~4 个时构造精确 AND 查询，优先召回同时命中全部核心词的段落/文档
    let strict = if core_terms.len() >= 2 && core_terms.len() <= 4 {
        Some(core_terms.join(" AND "))
    } else if core_terms.len() == 1 {
        Some(core_terms[0].clone())
    } else {
        None
    };

    let broad = Some(broad_terms.join(" OR "));
    (strict, broad)
}

/// 预计算好的段落切片（可在 SQLite 写锁外完成 Jieba + 2-gram 分词）
#[derive(Debug, Clone)]
pub struct PreparedKbChunk {
    pub chunk_index: usize,
    pub heading_path: String,
    pub line_start: usize,
    pub line_end: usize,
    pub content: String,
    pub fts_content: String,
}

/// 段落级精准证据切片（直接供 MCP / WorkBuddy 溯源作答）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbChunkEvidence {
    pub chunk_index: usize,
    pub line_start: usize,
    pub line_end: usize,
    pub heading_path: String,
    pub excerpt: String,
    pub score: f32,
}

/// 段落级检索聚合后的文档命中结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbChunkSearchDocHit {
    pub file_hash: String,
    pub title: String,
    pub format: String,
    pub preview: String,
    pub snippet: String,
    pub score: f32,
    pub evidence_passages: Vec<KbChunkEvidence>,
}

/// 为整篇文档生成段落级切片与 FTS 词串（覆盖全篇大文档，单文档安全上限 400 块防 OOM）
pub fn prepare_kb_chunks_for_fts(title: &str, markdown: &str) -> Vec<PreparedKbChunk> {
    let raw_chunks = crate::kb_mcp::chunk_document_markdown(markdown, 1400, 120);
    let mut prepared = Vec::with_capacity(raw_chunks.len().min(400));
    for c in raw_chunks.into_iter().take(400) {
        let combined = format!("{} {} {}", title, c.heading_path, c.content);
        let tokenized = tokenize_text_for_fts(&combined);
        let bigrams = extract_cjk_bigrams(&combined).join(" ");
        let fts_content = format!("{} {}", tokenized, bigrams);
        prepared.push(PreparedKbChunk {
            chunk_index: c.chunk_index,
            heading_path: c.heading_path,
            line_start: c.line_start,
            line_end: c.line_end,
            content: c.content,
            fts_content,
        });
    }
    prepared
}

/// 提取 CJK 1-gram 和 2-gram 切片，彻底杜绝中文错分漏分
pub fn extract_cjk_ngrams(text: &str) -> String {
    let mut tokens = Vec::new();
    let mut cjk_buf = Vec::new();

    for ch in text.chars() {
        if is_cjk(ch) {
            tokens.push(ch.to_string()); // 1-gram
            cjk_buf.push(ch);
        } else {
            if cjk_buf.len() >= 2 {
                for i in 0..cjk_buf.len() - 1 {
                    let bi: String = cjk_buf[i..=i + 1].iter().collect();
                    tokens.push(bi); // 2-gram
                }
            }
            cjk_buf.clear();
        }
    }
    if cjk_buf.len() >= 2 {
        for i in 0..cjk_buf.len() - 1 {
            let bi: String = cjk_buf[i..=i + 1].iter().collect();
            tokens.push(bi);
        }
    }
    tokens.join(" ")
}

/// 将文本生成包含 Jieba 分词 + CJK N-grams 的 FTS5 复合索引串
pub fn build_kb_fts_content(title: &str, content: &str, tags: &str) -> String {
    let mut parts = Vec::new();
    parts.push(title.replace(['/', '\\', '_', '-', '.', '@'], " "));
    parts.push(tags.replace('#', " "));

    // 内容前 20000 字符建立索引（保障检索深度与索引体积的绝佳平衡）
    let content_snippet: String = content.chars().take(20000).collect();
    parts.push(content_snippet);

    let combined = parts.join(" ");
    let tokenized = tokenize_text_for_fts(&combined);
    let ngrams = extract_cjk_ngrams(&combined);

    format!("{} {} {}", tokenized, ngrams, title)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbDocumentDto {
    pub file_hash: String,
    pub title: String,
    pub format: String,
    pub markdown_content: String,
    pub preview: String,
    pub word_count: usize,
    pub char_count: usize,
    pub extracted_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbSearchResult {
    pub file_hash: String,
    pub title: String,
    pub format: String,
    pub preview: String,
    pub snippet: String,
    pub score: f32,
    pub matched_hyperedges: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbHyperedgeDto {
    pub edge_id: String,
    pub edge_type: String, // "entity", "topic", "project", "temporal"
    pub edge_name: String,
    pub weight: f32,
    pub member_hashes: Vec<String>,
    pub metadata: Option<serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbStatsDto {
    pub total_documents: usize,
    pub total_chars: usize,
    pub total_hyperedges: usize,
    pub indexed_percentage: f32,
    #[serde(default)]
    pub unorganized_docs: usize,
    #[serde(default)]
    pub unorganized_images: usize,
    #[serde(default)]
    pub unorganized_videos: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbTopicDto {
    pub topic_id: String,
    pub name: String,
    pub category: String,
    pub summary: String,
    pub icon: String,
    pub doc_count: usize,
    #[serde(default)]
    pub parent_topic_id: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbDigestDto {
    pub summary_text: String,
    pub total_docs: usize,
    pub total_chars: usize,
    pub top_topics: Vec<String>,
    pub top_entities: Vec<String>,
    pub generated_at: i64,
    #[serde(default)]
    pub is_ai_refined: bool,
    #[serde(default)]
    pub refinement_model: Option<String>,
    #[serde(default)]
    pub has_available_model: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbTimelineItemDto {
    pub file_hash: String,
    pub title: String,
    pub format: String,
    pub preview: String,
    pub time_label: String,
    pub timestamp: i64,
    #[serde(default)]
    pub char_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbDocumentCardDto {
    pub file_hash: String,
    pub title: String,
    pub executive_summary: String,
    pub key_takeaways: Vec<String>,
    pub entities: Vec<String>,
    #[serde(default)]
    pub triage_intent: Option<String>,
    #[serde(default = "default_reading_level")]
    pub reading_level: String, // "deep" | "outline" | "skipped"
    #[serde(default)]
    pub model_used: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 连拍内容组系统派生标签常量（统一由服务端事务自动维护，不依赖 AI 手填）
pub const BURST_TAG_BEST: &str = "精选";
pub const BURST_TAG_PRIMARY: &str = "连拍代表";
pub const BURST_TAG_ALTERNATE: &str = "连拍备选";
pub const BURST_TAG_GROUP: &str = "连拍";
pub const LEGACY_BURST_TAG_BEST: &str = "优";

/// 剥离所有连拍系统状态标签（含历史遗留「优」），保留纯净的场景/人物/事件实体标签
pub fn strip_burst_system_tags(entities: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(entities.len());
    for raw in entities {
        let t = raw.trim();
        if t.is_empty()
            || matches!(
                t,
                BURST_TAG_BEST
                    | BURST_TAG_PRIMARY
                    | BURST_TAG_ALTERNATE
                    | BURST_TAG_GROUP
                    | LEGACY_BURST_TAG_BEST
            )
        {
            continue;
        }
        if !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// 根据组内角色（"primary" / "alternate" / None）自动派生系统标签，确保单张绝不误标「精选」
pub fn derive_burst_entities(base_entities: &[String], role: Option<&str>) -> Vec<String> {
    let mut out = strip_burst_system_tags(base_entities);
    match role {
        Some("primary") => {
            for tag in [BURST_TAG_BEST, BURST_TAG_PRIMARY, BURST_TAG_GROUP] {
                if !out.iter().any(|x| x == tag) {
                    out.push(tag.to_string());
                }
            }
        }
        Some("alternate") => {
            for tag in [BURST_TAG_ALTERNATE, BURST_TAG_GROUP] {
                if !out.iter().any(|x| x == tag) {
                    out.push(tag.to_string());
                }
            }
        }
        _ => {}
    }
    out
}

/// 剥离标题末尾的「（备选N）」「(备选N)」「（...·备选N）」「(...·备选N）」后缀，防止切换代表帧或重编号时叠字
pub fn strip_alternate_title_suffix(title: &str) -> String {
    let mut s = title.trim().to_string();
    loop {
        let trimmed = s.trim_end();
        let next = if let Some(rest) = trimmed.strip_suffix('）') {
            if let Some(pos) = rest.rfind("（备选") {
                let digits = &rest[pos + "（备选".len()..];
                if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                    Some(trimmed[..pos].trim_end().to_string())
                } else {
                    None
                }
            } else if let Some(pos) = rest.rfind("·备选").or_else(|| rest.rfind("・备选")) {
                let sep_len = if rest[pos..].starts_with("·备选") {
                    "·备选".len()
                } else {
                    "・备选".len()
                };
                let digits = &rest[pos + sep_len..];
                if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                    // e.g. "标题（11月12日·备选1）" -> "标题（11月12日）"
                    Some(format!("{}）", rest[..pos].trim_end()))
                } else {
                    None
                }
            } else {
                None
            }
        } else if let Some(rest) = trimmed.strip_suffix(')') {
            if let Some(pos) = rest.rfind("(备选") {
                let digits = &rest[pos + "(备选".len()..];
                if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                    Some(trimmed[..pos].trim_end().to_string())
                } else {
                    None
                }
            } else if let Some(pos) = rest.rfind("·备选").or_else(|| rest.rfind("・备选")) {
                let sep_len = if rest[pos..].starts_with("·备选") {
                    "·备选".len()
                } else {
                    "・备选".len()
                };
                let digits = &rest[pos + sep_len..];
                if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                    Some(format!("{})", rest[..pos].trim_end()))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(cleaned) = next {
            s = cleaned;
        } else {
            break;
        }
    }
    s
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaGroupMemberInput {
    pub file_hash: String,
    #[serde(default)]
    pub taken_at: Option<i64>,
    #[serde(default)]
    pub hamming_dist: Option<i32>,
    #[serde(default)]
    pub diff_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaGroupMemberDto {
    pub group_id: String,
    pub file_hash: String,
    pub role: String, // "primary" | "alternate"
    pub alt_index: i32,
    #[serde(default)]
    pub taken_at: Option<i64>,
    #[serde(default)]
    pub hamming_dist: Option<i32>,
    #[serde(default)]
    pub diff_note: Option<String>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaGroupDto {
    pub group_id: String,
    pub group_type: String,
    pub primary_hash: String,
    pub member_count: usize,
    pub source: String,
    pub members: Vec<MediaGroupMemberDto>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_reading_level() -> String {
    "deep".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgenticKbStatsDto {
    pub total_indexed_docs: usize,
    pub triaged_docs: usize,
    pub deep_read_cards: usize,
    pub high_value_docs: usize,
    pub active_mesh_workers: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbOverviewDto {
    pub digest: Option<KbDigestDto>,
    pub topics: Vec<KbTopicDto>,
    pub top_entities: Vec<KbHyperedgeDto>,
    pub recent_timeline: Vec<KbTimelineItemDto>,
    pub stats: KbStatsDto,
}

impl MeshDatabase {
    /// 初始化统一知识库表结构（全部收拢在主库 mesh.sqlite 中）
    pub fn init_kb_tables(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            r#"
            -- 知识库文档内容与结构化 Markdown 表
            CREATE TABLE IF NOT EXISTS kb_document_contents (
                file_hash TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                format TEXT NOT NULL,
                markdown_content TEXT NOT NULL,
                preview TEXT NOT NULL,
                word_count INTEGER NOT NULL DEFAULT 0,
                char_count INTEGER NOT NULL DEFAULT 0,
                extracted_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_kb_doc_format ON kb_document_contents(format);
            CREATE INDEX IF NOT EXISTS idx_kb_doc_extracted ON kb_document_contents(extracted_at);
            CREATE INDEX IF NOT EXISTS idx_kb_doc_char_count ON kb_document_contents(char_count);

            -- 工业级 FTS5 全文索引虚拟表（文档级）
            CREATE VIRTUAL TABLE IF NOT EXISTS kb_documents_fts USING fts5(
                file_hash UNINDEXED,
                title,
                content,
                tags,
                tokenize='unicode61'
            );

            -- SAG2 段落级切片表（覆盖整篇长文档，支持行号与章节面包屑精准溯源）
            CREATE TABLE IF NOT EXISTS kb_chunks (
                chunk_id TEXT PRIMARY KEY,
                file_hash TEXT NOT NULL,
                chunk_index INTEGER NOT NULL,
                heading_path TEXT NOT NULL,
                line_start INTEGER NOT NULL,
                line_end INTEGER NOT NULL,
                content TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_kb_chunks_file ON kb_chunks(file_hash);

            -- SAG2 段落级 FTS5 倒排索引（不受大文档长度稀释，精准命中目标段落）
            CREATE VIRTUAL TABLE IF NOT EXISTS kb_chunks_fts USING fts5(
                chunk_id UNINDEXED,
                file_hash UNINDEXED,
                title,
                heading_path,
                content,
                tokenize='unicode61'
            );

            -- SAG 动态超边关系表 (Hyperedges)
            CREATE TABLE IF NOT EXISTS kb_hyperedges (
                edge_id TEXT PRIMARY KEY,
                edge_type TEXT NOT NULL,
                edge_name TEXT NOT NULL,
                weight REAL NOT NULL DEFAULT 1.0,
                member_hashes_json TEXT NOT NULL,
                metadata_json TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_kb_edges_type ON kb_hyperedges(edge_type);
            CREATE INDEX IF NOT EXISTS idx_kb_edges_name ON kb_hyperedges(edge_name);

            -- 业务主题聚类表 (Topics)
            CREATE TABLE IF NOT EXISTS kb_topics (
                topic_id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                category TEXT NOT NULL,
                summary TEXT NOT NULL,
                icon TEXT NOT NULL,
                doc_count INTEGER NOT NULL DEFAULT 0,
                parent_topic_id TEXT,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_kb_topics_cat ON kb_topics(category);

            -- 主题与文档的多对多归属表
            CREATE TABLE IF NOT EXISTS kb_topic_members (
                topic_id TEXT NOT NULL,
                file_hash TEXT NOT NULL,
                relevance_score REAL NOT NULL DEFAULT 1.0,
                PRIMARY KEY (topic_id, file_hash)
            );
            CREATE INDEX IF NOT EXISTS idx_kb_tm_hash ON kb_topic_members(file_hash);
            CREATE INDEX IF NOT EXISTS idx_kb_tm_topic_rel ON kb_topic_members(topic_id, relevance_score DESC);

            -- AI 宏观知识简报表 (Digest)
            CREATE TABLE IF NOT EXISTS kb_digest (
                digest_id TEXT PRIMARY KEY,
                summary_text TEXT NOT NULL,
                total_docs INTEGER NOT NULL,
                total_chars INTEGER NOT NULL,
                top_topics_json TEXT NOT NULL,
                top_entities_json TEXT NOT NULL,
                generated_at INTEGER NOT NULL,
                is_ai_refined INTEGER NOT NULL DEFAULT 0,
                refinement_model TEXT
            );

            -- 权威知识卡片表 (Canonical Knowledge Cards)
            CREATE TABLE IF NOT EXISTS kb_document_cards (
                file_hash TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                executive_summary TEXT NOT NULL,
                key_takeaways_json TEXT NOT NULL,
                entities_json TEXT NOT NULL,
                triage_intent TEXT,
                reading_level TEXT NOT NULL DEFAULT 'deep',
                model_used TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_kb_cards_hash ON kb_document_cards(file_hash);
            CREATE INDEX IF NOT EXISTS idx_kb_cards_level ON kb_document_cards(reading_level);

            -- 重点人物/领导人脸特征注册表（Phase B：不注册时零开销，注册后自动匹配照片与视频）
            CREATE TABLE IF NOT EXISTS registered_faces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                role TEXT,
                embedding_json TEXT NOT NULL,
                source_image_path TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reg_faces_name ON registered_faces(name);

            -- 连拍与近似内容组主表 (Media Burst / Near-Duplicate Groups)
            CREATE TABLE IF NOT EXISTS media_groups (
                group_id TEXT PRIMARY KEY,
                group_type TEXT NOT NULL DEFAULT 'burst',
                primary_hash TEXT NOT NULL,
                member_count INTEGER NOT NULL DEFAULT 0,
                source TEXT NOT NULL DEFAULT 'ai_confirmed',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_media_groups_primary ON media_groups(primary_hash);

            -- 连拍内容组成员表（单图最多属一组，明确区分代表与备选序号）
            CREATE TABLE IF NOT EXISTS media_group_members (
                group_id TEXT NOT NULL,
                file_hash TEXT PRIMARY KEY,
                role TEXT NOT NULL,
                alt_index INTEGER NOT NULL DEFAULT 0,
                taken_at INTEGER,
                hamming_dist INTEGER,
                diff_note TEXT,
                added_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_mgm_group_role ON media_group_members(group_id, role, alt_index);
            CREATE INDEX IF NOT EXISTS idx_mgm_role ON media_group_members(role);
            "#,
        )?;

        // 兼容已有旧数据库结构平滑迁移
        let _ = conn.execute("ALTER TABLE kb_digest ADD COLUMN is_ai_refined INTEGER NOT NULL DEFAULT 0", []);
        let _ = conn.execute("ALTER TABLE kb_digest ADD COLUMN refinement_model TEXT", []);
        let _ = conn.execute("ALTER TABLE kb_topics ADD COLUMN parent_topic_id TEXT", []);
        let _ = conn.execute("ALTER TABLE kb_topics ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0", []);

        // 自动清理因历史调度失败或模型无法连通被误标记为跳过的卡片，确保大模型/局域网算力就绪后能重新自动阅读
        let _ = conn.execute(
            "DELETE FROM kb_document_cards WHERE reading_level = 'skipped' AND (executive_summary LIKE '%超时%' OR executive_summary LIKE '%轻量资产%')",
            [],
        );

        // 幂等迁移历史「优 / 连拍代表 / 连拍备选」卡片到 media_groups，并将「优」统一归并为「精选」
        let _ = Self::migrate_legacy_burst_cards(conn);

        Ok(())
    }

    /// 插入或更新文档 Markdown 内容，并原子同步到 FTS5 虚拟索引
    pub fn upsert_kb_document(
        conn: &Connection,
        file_hash: &str,
        title: &str,
        format: &str,
        markdown: &str,
        preview: &str,
        word_count: usize,
        char_count: usize,
        tags: &str,
    ) -> Result<()> {
        let fts_content = build_kb_fts_content(title, markdown, tags);
        Self::upsert_kb_document_with_fts(
            conn,
            file_hash,
            title,
            format,
            markdown,
            preview,
            word_count,
            char_count,
            tags,
            &fts_content,
        )
    }

    /// 插入或更新文档（使用在锁外预计算好的 FTS 全文索引串，杜绝在全局写锁内执行 Jieba / CJK 分词）
    pub fn upsert_kb_document_with_fts(
        conn: &Connection,
        file_hash: &str,
        title: &str,
        format: &str,
        markdown: &str,
        preview: &str,
        word_count: usize,
        char_count: usize,
        tags: &str,
        fts_content: &str,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();

        conn.execute(
            r#"
            INSERT INTO kb_document_contents 
            (file_hash, title, format, markdown_content, preview, word_count, char_count, extracted_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(file_hash) DO UPDATE SET
                title = excluded.title,
                format = excluded.format,
                markdown_content = excluded.markdown_content,
                preview = excluded.preview,
                word_count = excluded.word_count,
                char_count = excluded.char_count,
                extracted_at = excluded.extracted_at
            "#,
            params![file_hash, title, format, markdown, preview, word_count as i64, char_count as i64, now],
        )?;

        // 同步更新文档级 FTS5 虚拟索引
        conn.execute("DELETE FROM kb_documents_fts WHERE file_hash = ?1", params![file_hash])?;
        conn.execute(
            "INSERT INTO kb_documents_fts (file_hash, title, content, tags) VALUES (?1, ?2, ?3, ?4)",
            params![file_hash, title, fts_content, tags],
        )?;

        Ok(())
    }

    /// 原子替换指定文档的段落级切片与段落 FTS5 索引（全篇覆盖，突破 2 万字限制）
    pub fn upsert_kb_chunks(
        conn: &Connection,
        file_hash: &str,
        title: &str,
        chunks: &[PreparedKbChunk],
    ) -> Result<()> {
        conn.execute("DELETE FROM kb_chunks WHERE file_hash = ?1", params![file_hash])?;
        conn.execute("DELETE FROM kb_chunks_fts WHERE file_hash = ?1", params![file_hash])?;

        let mut stmt_chunk = conn.prepare(
            r#"
            INSERT INTO kb_chunks (chunk_id, file_hash, chunk_index, heading_path, line_start, line_end, content)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
        )?;
        let mut stmt_fts = conn.prepare(
            r#"
            INSERT INTO kb_chunks_fts (chunk_id, file_hash, title, heading_path, content)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
        )?;

        for c in chunks {
            let chunk_id = format!("{}:{}", file_hash, c.chunk_index);
            stmt_chunk.execute(params![
                chunk_id,
                file_hash,
                c.chunk_index as i64,
                c.heading_path,
                c.line_start as i64,
                c.line_end as i64,
                c.content,
            ])?;
            stmt_fts.execute(params![
                chunk_id,
                file_hash,
                title,
                c.heading_path,
                c.fts_content,
            ])?;
        }
        Ok(())
    }

    /// 为已有 kb_document_contents 中尚未建立段落索引的文档增量补齐 kb_chunks（锁外分词，锁内快写）
    pub fn backfill_missing_kb_chunks(
        read_conn_mutex: &std::sync::Mutex<Connection>,
        write_conn_mutex: &std::sync::Mutex<Connection>,
        batch_limit: usize,
    ) -> Result<usize> {
        let missing: Vec<(String, String, String)> = {
            let conn = crate::lock_conn_safe(read_conn_mutex);
            let mut stmt = conn.prepare(
                r#"
                SELECT c.file_hash, c.title, c.markdown_content
                FROM kb_document_contents c
                WHERE LENGTH(TRIM(c.markdown_content)) > 0
                  AND NOT EXISTS (SELECT 1 FROM kb_chunks k WHERE k.file_hash = c.file_hash)
                LIMIT ?1
                "#,
            )?;
            let rows = stmt.query_map(params![batch_limit as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            rows.flatten().collect()
        };

        let mut processed = 0usize;
        for (file_hash, title, markdown) in missing {
            let prepared = prepare_kb_chunks_for_fts(&title, &markdown);
            if prepared.is_empty() {
                continue;
            }
            let conn = crate::lock_conn_safe(write_conn_mutex);
            if Self::upsert_kb_chunks(&conn, &file_hash, &title, &prepared).is_ok() {
                processed += 1;
            }
        }
        Ok(processed)
    }

    /// 获取单个知识库文档详情
    pub fn get_kb_document(conn: &Connection, file_hash: &str) -> Result<Option<KbDocumentDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, title, format, markdown_content, preview, word_count, char_count, extracted_at
            FROM kb_document_contents
            WHERE file_hash = ?1
            "#,
        )?;

        let mut rows = stmt.query_map(params![file_hash], |row| {
            Ok(KbDocumentDto {
                file_hash: row.get(0)?,
                title: row.get(1)?,
                format: row.get(2)?,
                markdown_content: row.get(3)?,
                preview: row.get(4)?,
                word_count: row.get::<_, i64>(5)? as usize,
                char_count: row.get::<_, i64>(6)? as usize,
                extracted_at: row.get(7)?,
            })
        })?;

        if let Some(r) = rows.next() {
            Ok(Some(r?))
        } else {
            Ok(None)
        }
    }

    /// 执行 FTS5 BM25 全文检索并关联 SAG 超边（支持停用词过滤、精确 AND 优先 + 宽泛 OR 兜底、正确 BM25 归一化）
    pub fn search_kb_documents(conn: &Connection, raw_query: &str, limit: usize) -> Result<Vec<KbSearchResult>> {
        let (strict_q, broad_q) = build_fts_queries(raw_query);
        if broad_q.is_none() {
            return Ok(Vec::new());
        }

        let sql = r#"
            SELECT f.file_hash, d.title, d.format, d.preview, snippet(kb_documents_fts, 2, '<b>', '</b>', '...', 25), bm25(kb_documents_fts)
            FROM kb_documents_fts f
            JOIN kb_document_contents d ON d.file_hash = f.file_hash
            WHERE kb_documents_fts MATCH ?1
            ORDER BY bm25(kb_documents_fts) ASC
            LIMIT ?2
        "#;

        let mut list = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for q in [strict_q, broad_q].into_iter().flatten() {
            if list.len() >= limit {
                break;
            }
            let remaining = (limit - list.len()) as i64;
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map(params![q, remaining], |row| {
                let file_hash: String = row.get(0)?;
                let title: String = row.get(1)?;
                let format: String = row.get(2)?;
                let preview: String = row.get(3)?;
                let snippet: String = row.get(4)?;
                let bm25_score: f64 = row.get(5)?;

                Ok(KbSearchResult {
                    file_hash,
                    title,
                    format,
                    preview,
                    snippet,
                    score: normalize_bm25_score(bm25_score),
                    matched_hyperedges: Vec::new(),
                })
            })?;

            for r in rows {
                let mut item = r?;
                if seen.insert(item.file_hash.clone()) {
                    if let Ok(edges) = Self::query_hyperedges_for_file(conn, &item.file_hash) {
                        item.matched_hyperedges = edges.into_iter().map(|e| e.edge_name).collect();
                    }
                    list.push(item);
                }
            }
        }

        Ok(list)
    }

    /// SAG2 段落级精准全文检索：直接对 kb_chunks_fts 打分召回，按文档聚合保留最相关 1~2 条原文证据切片（含精确行号与面包屑）
    pub fn search_kb_chunks(
        conn: &Connection,
        raw_query: &str,
        doc_limit: usize,
    ) -> Result<Vec<KbChunkSearchDocHit>> {
        let (strict_q, broad_q) = build_fts_queries(raw_query);
        if broad_q.is_none() {
            return Ok(Vec::new());
        }

        let sql = r#"
            SELECT k.file_hash, d.title, d.format, d.preview,
                   k.chunk_index, k.line_start, k.line_end, k.heading_path, k.content,
                   bm25(kb_chunks_fts) AS rank_score
            FROM kb_chunks_fts f
            JOIN kb_chunks k ON k.chunk_id = f.chunk_id
            JOIN kb_document_contents d ON d.file_hash = k.file_hash
            WHERE kb_chunks_fts MATCH ?1
            ORDER BY rank_score ASC
            LIMIT ?2
        "#;

        let chunk_fetch_limit = (doc_limit * 5).clamp(25, 200) as i64;
        let mut doc_order: Vec<String> = Vec::new();
        let mut doc_map: std::collections::HashMap<String, KbChunkSearchDocHit> = std::collections::HashMap::new();
        let mut seen_chunks: std::collections::HashSet<(String, usize)> = std::collections::HashSet::new();

        for q in [strict_q, broad_q].into_iter().flatten() {
            if doc_order.len() >= doc_limit {
                break;
            }
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map(params![q, chunk_fetch_limit], |row| {
                let file_hash: String = row.get(0)?;
                let title: String = row.get(1)?;
                let format: String = row.get(2)?;
                let preview: String = row.get(3)?;
                let chunk_index: usize = row.get::<_, i64>(4)? as usize;
                let line_start: usize = row.get::<_, i64>(5)? as usize;
                let line_end: usize = row.get::<_, i64>(6)? as usize;
                let heading_path: String = row.get(7)?;
                let content: String = row.get(8)?;
                let bm25_score: f64 = row.get(9)?;
                Ok((file_hash, title, format, preview, chunk_index, line_start, line_end, heading_path, content, bm25_score))
            })?;

            for r in rows {
                let (file_hash, title, format, preview, chunk_index, line_start, line_end, heading_path, content, bm25_score) = r?;
                if !seen_chunks.insert((file_hash.clone(), chunk_index)) {
                    continue;
                }
                let score = normalize_bm25_score(bm25_score);
                let excerpt: String = content.chars().take(420).collect();

                if let Some(existing) = doc_map.get_mut(&file_hash) {
                    if existing.evidence_passages.len() < 2 {
                        existing.evidence_passages.push(KbChunkEvidence {
                            chunk_index,
                            line_start,
                            line_end,
                            heading_path,
                            excerpt,
                            score,
                        });
                    }
                    if score > existing.score {
                        existing.score = score;
                    }
                } else {
                    if doc_order.len() >= doc_limit {
                        continue;
                    }
                    doc_order.push(file_hash.clone());
                    let snippet: String = content.chars().take(180).collect();
                    doc_map.insert(
                        file_hash.clone(),
                        KbChunkSearchDocHit {
                            file_hash,
                            title,
                            format,
                            preview,
                            snippet,
                            score,
                            evidence_passages: vec![KbChunkEvidence {
                                chunk_index,
                                line_start,
                                line_end,
                                heading_path,
                                excerpt,
                                score,
                            }],
                        },
                    );
                }
            }
        }

        let mut results = Vec::with_capacity(doc_order.len());
        for h in doc_order {
            if let Some(hit) = doc_map.remove(&h) {
                results.push(hit);
            }
        }
        Ok(results)
    }

    /// 删除指定文件哈希的知识库全部资产（正文、FTS、卡片、主题成员、空主题及超边成员）
    pub fn purge_kb_assets_for_hashes(conn: &Connection, hashes: &[String]) -> Result<usize> {
        if hashes.is_empty() {
            return Ok(0);
        }

        let hash_set: std::collections::HashSet<&str> = hashes.iter().map(|s| s.as_str()).collect();
        let mut affected_groups: std::collections::HashSet<String> = std::collections::HashSet::new();
        for h in &hash_set {
            if let Ok(gid) = conn.query_row(
                "SELECT group_id FROM media_group_members WHERE file_hash = ?1",
                params![h],
                |r| r.get::<_, String>(0),
            ) {
                affected_groups.insert(gid);
            }
            let _ = conn.execute("DELETE FROM media_group_members WHERE file_hash = ?1", params![h]);
        }

        let mut removed_docs = 0usize;

        for h in &hash_set {
            removed_docs += conn
                .execute("DELETE FROM kb_document_contents WHERE file_hash = ?1", params![h])
                .unwrap_or(0);
            let _ = conn.execute("DELETE FROM kb_documents_fts WHERE file_hash = ?1", params![h]);
            let _ = conn.execute("DELETE FROM kb_chunks WHERE file_hash = ?1", params![h]);
            let _ = conn.execute("DELETE FROM kb_chunks_fts WHERE file_hash = ?1", params![h]);
            let _ = conn.execute("DELETE FROM kb_document_cards WHERE file_hash = ?1", params![h]);
            let _ = conn.execute("DELETE FROM kb_topic_members WHERE file_hash = ?1", params![h]);
        }

        for gid in affected_groups {
            let _ = Self::rebalance_or_dissolve_group(conn, &gid);
        }

        // 重新同步所有主题的 doc_count，并清理成员数为 0 的空主题
        let _ = conn.execute(
            r#"
            UPDATE kb_topics
            SET doc_count = (
                SELECT COUNT(*) FROM kb_topic_members tm WHERE tm.topic_id = kb_topics.topic_id
            )
            "#,
            [],
        );
        let _ = conn.execute("DELETE FROM kb_topics WHERE doc_count <= 0", []);

        // 清理 SAG 超边中的失效成员哈希；若超边无剩余成员则整条移除
        let mut edges_to_update: Vec<(String, String)> = Vec::new();
        let mut edges_to_delete: Vec<String> = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT edge_id, member_hashes_json FROM kb_hyperedges") {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for (edge_id, members_json) in rows.flatten() {
                    if let Ok(members) = serde_json::from_str::<Vec<String>>(&members_json) {
                        let orig_len = members.len();
                        let filtered: Vec<String> = members
                            .into_iter()
                            .filter(|m| !hash_set.contains(m.as_str()))
                            .collect();
                        if filtered.len() != orig_len {
                            if filtered.is_empty() {
                                edges_to_delete.push(edge_id);
                            } else if let Ok(new_json) = serde_json::to_string(&filtered) {
                                edges_to_update.push((edge_id, new_json));
                            }
                        }
                    }
                }
            }
        }

        let now_ms = chrono::Utc::now().timestamp_millis();
        for edge_id in edges_to_delete {
            let _ = conn.execute("DELETE FROM kb_hyperedges WHERE edge_id = ?1", params![edge_id]);
        }
        for (edge_id, new_json) in edges_to_update {
            let _ = conn.execute(
                "UPDATE kb_hyperedges SET member_hashes_json = ?1, updated_at = ?2 WHERE edge_id = ?3",
                params![new_json, now_ms, edge_id],
            );
        }

        Ok(removed_docs)
    }

    /// 保存注册的重点人物/领导 512 维人脸特征向量
    pub fn register_face(
        conn: &Connection,
        name: &str,
        role: Option<&str>,
        embedding: &[f32],
        source_image_path: Option<&str>,
    ) -> Result<i64> {
        let now = chrono::Utc::now().timestamp();
        let emb_json = serde_json::to_string(embedding)?;
        conn.execute(
            r#"
            INSERT INTO registered_faces (name, role, embedding_json, source_image_path, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
            params![name, role, emb_json, source_image_path, now],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// 列出全部已注册的重点人物特征（供按需人脸匹配使用）
    pub fn list_registered_faces(
        conn: &Connection,
    ) -> Result<Vec<(i64, String, Option<String>, Vec<f32>, Option<String>, i64)>> {
        let mut stmt = conn.prepare(
            "SELECT id, name, role, embedding_json, source_image_path, created_at FROM registered_faces ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let emb_str: String = r.get(3)?;
            let emb: Vec<f32> = serde_json::from_str(&emb_str).unwrap_or_default();
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                emb,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut list = Vec::new();
        for row in rows {
            list.push(row?);
        }
        Ok(list)
    }

    /// 删除指定已注册人物（按姓名）
    pub fn delete_registered_face_by_name(conn: &Connection, name: &str) -> Result<usize> {
        let n = conn.execute("DELETE FROM registered_faces WHERE name = ?1", params![name])?;
        Ok(n)
    }

    /// 删除指定单条人脸样本（按 ID）
    pub fn delete_registered_face_by_id(conn: &Connection, id: i64) -> Result<usize> {
        let n = conn.execute("DELETE FROM registered_faces WHERE id = ?1", params![id])?;
        Ok(n)
    }

    /// 更新指定人物的姓名与职务备注（同步更新该人物的全部参考样本）
    pub fn update_registered_face_by_name(
        conn: &Connection,
        old_name: &str,
        new_name: &str,
        new_role: Option<&str>,
    ) -> Result<usize> {
        let n = conn.execute(
            "UPDATE registered_faces SET name = ?1, role = ?2 WHERE name = ?3",
            params![new_name, new_role, old_name],
        )?;
        Ok(n)
    }

    /// 关联或创建 SAG 知识超边
    pub fn upsert_hyperedge(
        conn: &Connection,
        edge_type: &str,
        edge_name: &str,
        member_hashes: &[String],
        metadata: Option<&serde_json::Value>,
    ) -> Result<()> {
        let edge_id = format!("{}:{}", edge_type, edge_name);
        let now = chrono::Utc::now().timestamp_millis();
        let hashes_json = serde_json::to_string(member_hashes)?;
        let meta_json = metadata.map(|m| serde_json::to_string(m).unwrap_or_default());

        conn.execute(
            r#"
            INSERT INTO kb_hyperedges (edge_id, edge_type, edge_name, weight, member_hashes_json, metadata_json, created_at, updated_at)
            VALUES (?1, ?2, ?3, 1.0, ?4, ?5, ?6, ?6)
            ON CONFLICT(edge_id) DO UPDATE SET
                member_hashes_json = excluded.member_hashes_json,
                metadata_json = excluded.metadata_json,
                updated_at = excluded.updated_at
            "#,
            params![edge_id, edge_type, edge_name, hashes_json, meta_json, now],
        )?;

        Ok(())
    }

    /// 查询某文件关联的所有知识超边
    pub fn query_hyperedges_for_file(conn: &Connection, file_hash: &str) -> Result<Vec<KbHyperedgeDto>> {
        let pattern = format!("%\"{}\"%", file_hash);
        let mut stmt = conn.prepare(
            r#"
            SELECT edge_id, edge_type, edge_name, weight, member_hashes_json, metadata_json, created_at, updated_at
            FROM kb_hyperedges
            WHERE member_hashes_json LIKE ?1
            "#,
        )?;

        let rows = stmt.query_map(params![pattern], |row| {
            let hashes_str: String = row.get(4)?;
            let meta_str: Option<String> = row.get(5)?;
            Ok(KbHyperedgeDto {
                edge_id: row.get(0)?,
                edge_type: row.get(1)?,
                edge_name: row.get(2)?,
                weight: row.get::<_, f64>(3)? as f32,
                member_hashes: serde_json::from_str(&hashes_str).unwrap_or_default(),
                metadata: meta_str.and_then(|s| serde_json::from_str(&s).ok()),
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 获取全局权重最高或关联最多的前 N 条主要超边
    pub fn get_top_hyperedges(conn: &Connection, limit: usize) -> Result<Vec<KbHyperedgeDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT edge_id, edge_type, edge_name, weight, member_hashes_json, metadata_json, created_at, updated_at
            FROM kb_hyperedges
            ORDER BY updated_at DESC, weight DESC
            LIMIT ?1
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            let hashes_str: String = row.get(4)?;
            let meta_str: Option<String> = row.get(5)?;
            Ok(KbHyperedgeDto {
                edge_id: row.get(0)?,
                edge_type: row.get(1)?,
                edge_name: row.get(2)?,
                weight: row.get::<_, f64>(3)? as f32,
                member_hashes: serde_json::from_str(&hashes_str).unwrap_or_default(),
                metadata: meta_str.and_then(|s| serde_json::from_str(&s).ok()),
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 统计当前尚未生成知识卡片的文档、图片（≥15KB）与视频数量，用于搜索兜底与冷启动引导
    pub fn get_unorganized_counts(conn: &Connection) -> (usize, usize, usize) {
        let docs: i64 = conn
            .query_row(
                r#"
                SELECT COUNT(*)
                FROM kb_document_contents d
                WHERE d.format NOT IN ('image', 'video')
                  AND NOT EXISTS (SELECT 1 FROM kb_document_cards c WHERE c.file_hash = d.file_hash)
                "#,
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let images: i64 = conn
            .query_row(
                r#"
                SELECT COUNT(DISTINCT f.file_hash)
                FROM files f
                WHERE f.file_hash != '' AND f.file_size >= 15360
                  AND (LOWER(f.file_name) LIKE '%.jpg' OR LOWER(f.file_name) LIKE '%.jpeg'
                       OR LOWER(f.file_name) LIKE '%.png' OR LOWER(f.file_name) LIKE '%.webp'
                       OR LOWER(f.file_name) LIKE '%.heic')
                  AND NOT EXISTS (SELECT 1 FROM kb_document_cards c WHERE c.file_hash = f.file_hash)
                "#,
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let videos: i64 = conn
            .query_row(
                r#"
                SELECT COUNT(DISTINCT f.file_hash)
                FROM files f
                WHERE f.file_hash != ''
                  AND (LOWER(f.file_name) LIKE '%.mp4' OR LOWER(f.file_name) LIKE '%.mov'
                       OR LOWER(f.file_name) LIKE '%.mkv' OR LOWER(f.file_name) LIKE '%.avi'
                       OR LOWER(f.file_name) LIKE '%.webm')
                  AND NOT EXISTS (SELECT 1 FROM kb_document_cards c WHERE c.file_hash = f.file_hash)
                "#,
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        (docs.max(0) as usize, images.max(0) as usize, videos.max(0) as usize)
    }

    /// 获取知识库整体健康统计
    pub fn get_kb_stats(conn: &Connection) -> Result<KbStatsDto> {
        let (total_documents, total_chars): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(char_count), 0) FROM kb_document_contents",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((0, 0));

        let total_hyperedges: i64 = conn.query_row(
            "SELECT COUNT(*) FROM kb_hyperedges",
            [],
            |r| r.get(0),
        ).unwrap_or(0);

        let (unorganized_docs, unorganized_images, unorganized_videos) =
            Self::get_unorganized_counts(conn);

        Ok(KbStatsDto {
            total_documents: total_documents as usize,
            total_chars: total_chars as usize,
            total_hyperedges: total_hyperedges as usize,
            indexed_percentage: 1.0,
            unorganized_docs,
            unorganized_images,
            unorganized_videos,
        })
    }

    /// 保存或更新业务主题聚类
    pub fn upsert_topic(
        conn: &Connection,
        topic_id: &str,
        name: &str,
        category: &str,
        summary: &str,
        icon: &str,
        doc_count: usize,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO kb_topics (topic_id, name, category, summary, icon, doc_count, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(topic_id) DO UPDATE SET
                name = excluded.name,
                category = excluded.category,
                summary = excluded.summary,
                icon = excluded.icon,
                doc_count = excluded.doc_count,
                updated_at = excluded.updated_at
            "#,
            params![topic_id, name, category, summary, icon, doc_count as i64, now, now],
        )?;
        Ok(())
    }

    /// 关联文档至指定主题
    pub fn add_document_to_topic(
        conn: &Connection,
        topic_id: &str,
        file_hash: &str,
        relevance_score: f64,
    ) -> Result<()> {
        conn.execute(
            r#"
            INSERT OR REPLACE INTO kb_topic_members (topic_id, file_hash, relevance_score)
            VALUES (?1, ?2, ?3)
            "#,
            params![topic_id, file_hash, relevance_score],
        )?;
        Ok(())
    }

    /// 获取所有主题列表（按树排序权重与包含文档数排序）
    pub fn list_topics(conn: &Connection) -> Result<Vec<KbTopicDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT topic_id, name, category, summary, icon, doc_count,
                   parent_topic_id, COALESCE(sort_order, 0), created_at, updated_at
            FROM kb_topics
            ORDER BY COALESCE(sort_order, 0) ASC, doc_count DESC, updated_at DESC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(KbTopicDto {
                topic_id: row.get(0)?,
                name: row.get(1)?,
                category: row.get(2)?,
                summary: row.get(3)?,
                icon: row.get(4)?,
                doc_count: row.get::<_, i64>(5)? as usize,
                parent_topic_id: row.get(6)?,
                sort_order: row.get::<_, i64>(7)? as i32,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 递归获取某主题及其最多 3 级子主题下的文档列表（去重）
    pub fn get_topic_documents(conn: &Connection, topic_id: &str) -> Result<Vec<KbDocumentDto>> {
        let mut stmt = conn.prepare(
            r#"
            WITH RECURSIVE sub_topics(tid, depth) AS (
                SELECT ?1, 1
                UNION ALL
                SELECT t.topic_id, st.depth + 1
                FROM kb_topics t
                JOIN sub_topics st ON t.parent_topic_id = st.tid
                WHERE st.depth < 3
            )
            SELECT d.file_hash, d.title, d.format, d.preview, d.word_count, d.char_count, d.extracted_at
            FROM kb_topic_members tm
            JOIN sub_topics st ON tm.topic_id = st.tid
            JOIN kb_document_contents d ON d.file_hash = tm.file_hash
            GROUP BY d.file_hash
            ORDER BY MAX(tm.relevance_score) DESC, d.extracted_at DESC
            LIMIT 300
            "#,
        )?;

        let rows = stmt.query_map(params![topic_id], |row| {
            let preview: String = row.get(3)?;
            Ok(KbDocumentDto {
                file_hash: row.get(0)?,
                title: row.get(1)?,
                format: row.get(2)?,
                markdown_content: String::new(),
                preview,
                word_count: row.get::<_, i64>(4)? as usize,
                char_count: row.get::<_, i64>(5)? as usize,
                extracted_at: row.get(6)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 轻量列出指定主题下直属资产的极简清单（供目录树分流拆分时一次性读取，不拉取全文）
    pub fn list_topic_items_compact(
        conn: &Connection,
        topic_id: &str,
        limit: usize,
        offset: usize,
    ) -> Result<(usize, Vec<serde_json::Value>)> {
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM kb_topic_members WHERE topic_id = ?1",
            params![topic_id],
            |r| r.get(0),
        )?;

        let mut stmt = conn.prepare(
            r#"
            SELECT m.file_hash,
                   COALESCE(c.title, d.title, '') AS title,
                   COALESCE(c.triage_intent, '') AS intent,
                   COALESCE(c.entities_json, '[]') AS entities,
                   COALESCE(d.format, '') AS fmt
            FROM kb_topic_members m
            LEFT JOIN kb_document_cards c ON m.file_hash = c.file_hash
            LEFT JOIN kb_document_contents d ON m.file_hash = d.file_hash
            WHERE m.topic_id = ?1
            ORDER BY m.rowid ASC
            LIMIT ?2 OFFSET ?3
            "#,
        )?;

        let rows = stmt.query_map(params![topic_id, limit as i64, offset as i64], |r| {
            let file_hash: String = r.get(0)?;
            let title: String = r.get(1)?;
            let intent: String = r.get(2)?;
            let entities_raw: String = r.get(3)?;
            let fmt: String = r.get(4)?;
            let tags: Vec<String> = serde_json::from_str(&entities_raw).unwrap_or_default();
            Ok(serde_json::json!({
                "file_hash": file_hash,
                "title": title,
                "intent": intent,
                "format": fmt,
                "tags": tags,
            }))
        })?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok((total.max(0) as usize, items))
    }

    /// 原子执行目录树归并整理：合并碎片主题 + 更新/新建 ≤3 级父子层级与排序 + 批量迁移资产归属（强校验防环与最大深度 3）
    pub fn reorganize_topics_atomic(
        conn: &mut Connection,
        merges: &[(String, String)], // (from_topic_id, to_topic_id)
        tree_nodes: &[(String, String, Option<String>, Option<String>, Option<String>, i32)],
        // (topic_id, name, category, summary, parent_topic_id, sort_order)
        reassigns: &[(Option<String>, String, Vec<String>)],
        // (optional from_topic_id, to_topic_id, file_hashes)
    ) -> Result<(usize, usize, usize)> {
        // 1. 预校验树深度 ≤ 3 且无循环引用
        let mut parent_map: std::collections::HashMap<String, Option<String>> =
            std::collections::HashMap::new();
        for t in Self::list_topics(conn).unwrap_or_default() {
            parent_map.insert(t.topic_id, t.parent_topic_id);
        }
        for (from_id, _) in merges {
            parent_map.remove(from_id);
        }
        let mut explicit_tree_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for (tid, _, _, _, pid, _) in tree_nodes {
            let tid_s = tid.trim().to_string();
            if tid_s.is_empty() {
                continue;
            }
            explicit_tree_ids.insert(tid_s.clone());
            let clean_pid = pid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != tid_s.as_str())
                .map(|s| s.to_string());
            parent_map.insert(tid_s, clean_pid);
        }

        for (tid, _) in &parent_map {
            let mut cur = tid.as_str();
            let mut depth = 1usize;
            let mut visited = std::collections::HashSet::new();
            visited.insert(cur);
            while let Some(Some(p)) = parent_map.get(cur) {
                if !visited.insert(p.as_str()) {
                    return Err(anyhow::anyhow!("目录树存在循环引用，涉及主题: {}", p));
                }
                depth += 1;
                if depth > 3 {
                    return Err(anyhow::anyhow!("目录树层级超过最大限制（最多 3 级），涉及主题: {}", tid));
                }
                cur = p.as_str();
            }
        }

        let now = chrono::Utc::now().timestamp_millis();
        let tx = conn.transaction()?;

        // 2. 执行碎片主题合并
        let mut merged_count = 0usize;
        for (from_id, to_id) in merges {
            let from = from_id.trim();
            let to = to_id.trim();
            if from.is_empty() || to.is_empty() || from == to {
                continue;
            }
            tx.execute(
                "INSERT OR IGNORE INTO kb_topic_members (topic_id, file_hash, relevance_score) SELECT ?1, file_hash, relevance_score FROM kb_topic_members WHERE topic_id = ?2",
                params![to, from],
            )?;
            tx.execute("DELETE FROM kb_topic_members WHERE topic_id = ?1", params![from])?;
            tx.execute("UPDATE kb_topics SET parent_topic_id = ?1 WHERE parent_topic_id = ?2", params![to, from])?;
            let deleted = tx.execute("DELETE FROM kb_topics WHERE topic_id = ?1", params![from])?;
            if deleted > 0 {
                merged_count += 1;
            }
        }

        // 3. 写入/更新树节点（支持直接新建 1~3 级任意主题节点）
        let mut updated_nodes = 0usize;
        for (tid, name, category, summary, parent_id, sort_order) in tree_nodes {
            let tid_s = tid.trim();
            let name_s = name.trim();
            if tid_s.is_empty() || name_s.is_empty() {
                continue;
            }
            let clean_pid = parent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != tid_s)
                .map(|s| s.to_string());
            let cat_s = category.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("知识目录");
            let sum_s = summary.as_deref().map(str::trim).unwrap_or("");

            tx.execute(
                r#"
                INSERT INTO kb_topics (topic_id, name, category, summary, icon, doc_count, parent_topic_id, sort_order, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, 'folder', 0, ?5, ?6, ?7, ?7)
                ON CONFLICT(topic_id) DO UPDATE SET
                    name = excluded.name,
                    category = COALESCE(NULLIF(excluded.category, ''), kb_topics.category),
                    summary = CASE WHEN excluded.summary != '' THEN excluded.summary ELSE kb_topics.summary END,
                    parent_topic_id = excluded.parent_topic_id,
                    sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at
                "#,
                params![tid_s, name_s, cat_s, sum_s, clean_pid, sort_order, now],
            )?;
            updated_nodes += 1;
        }

        // 3.5 执行批量资产归属迁移（只改 kb_topic_members，绝不修改卡片摘要与标签）
        let mut reassigned_items = 0usize;
        for (from_opt, to_id, hashes) in reassigns {
            let to = to_id.trim();
            if to.is_empty() || hashes.is_empty() {
                continue;
            }
            // 确保目标主题存在
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM kb_topics WHERE topic_id = ?1)",
                    params![to],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !exists {
                continue;
            }
            let clean_from = from_opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != to);

            for h in hashes {
                let fh = h.trim();
                if fh.is_empty() {
                    continue;
                }
                if let Some(from_id) = clean_from {
                    tx.execute(
                        "DELETE FROM kb_topic_members WHERE topic_id = ?1 AND file_hash = ?2",
                        params![from_id, fh],
                    )?;
                } else {
                    tx.execute(
                        "DELETE FROM kb_topic_members WHERE file_hash = ?1 AND topic_id != ?2",
                        params![fh, to],
                    )?;
                }
                tx.execute(
                    "INSERT OR IGNORE INTO kb_topic_members (topic_id, file_hash, relevance_score) VALUES (?1, ?2, 1.0)",
                    params![to, fh],
                )?;
                reassigned_items += 1;
            }
        }

        // 4. 重算所有主题的直属文档数；仅清理“未在本次 tree 显式声明”的历史孤立空节点
        tx.execute(
            "UPDATE kb_topics SET doc_count = (SELECT COUNT(*) FROM kb_topic_members m WHERE m.topic_id = kb_topics.topic_id)",
            [],
        )?;
        let empty_orphans: Vec<String> = {
            let mut stmt = tx.prepare(
                r#"
                SELECT topic_id FROM kb_topics
                WHERE doc_count = 0
                  AND NOT EXISTS (SELECT 1 FROM kb_topics child WHERE child.parent_topic_id = kb_topics.topic_id)
                "#,
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.flatten()
                .filter(|tid| !explicit_tree_ids.contains(tid))
                .collect()
        };
        for orphan_id in empty_orphans {
            tx.execute("DELETE FROM kb_topics WHERE topic_id = ?1", params![orphan_id])?;
        }

        tx.commit()?;
        Ok((merged_count, updated_nodes, reassigned_items))
    }

    /// 保存全局 AI 宏观知识简报
    pub fn save_digest(conn: &Connection, digest: &KbDigestDto) -> Result<()> {
        let digest_id = "global_latest";
        let top_topics_json = serde_json::to_string(&digest.top_topics)?;
        let top_entities_json = serde_json::to_string(&digest.top_entities)?;

        conn.execute(
            r#"
            INSERT OR REPLACE INTO kb_digest
            (digest_id, summary_text, total_docs, total_chars, top_topics_json, top_entities_json, generated_at, is_ai_refined, refinement_model)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            "#,
            params![
                digest_id,
                digest.summary_text,
                digest.total_docs as i64,
                digest.total_chars as i64,
                top_topics_json,
                top_entities_json,
                digest.generated_at,
                if digest.is_ai_refined { 1i64 } else { 0i64 },
                digest.refinement_model,
            ],
        )?;
        Ok(())
    }

    /// 获取最新的全局 AI 宏观知识简报
    pub fn get_latest_digest(conn: &Connection) -> Result<Option<KbDigestDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT summary_text, total_docs, total_chars, top_topics_json, top_entities_json, generated_at,
                   COALESCE(is_ai_refined, 0), refinement_model
            FROM kb_digest
            WHERE digest_id = 'global_latest'
            "#,
        )?;

        let mut rows = stmt.query_map([], |row| {
            let top_topics_str: String = row.get(3)?;
            let top_entities_str: String = row.get(4)?;
            let is_refined_num: i64 = row.get(6).unwrap_or(0);
            let refinement_model: Option<String> = row.get(7).unwrap_or(None);
            Ok(KbDigestDto {
                summary_text: row.get(0)?,
                total_docs: row.get::<_, i64>(1)? as usize,
                total_chars: row.get::<_, i64>(2)? as usize,
                top_topics: serde_json::from_str(&top_topics_str).unwrap_or_default(),
                top_entities: serde_json::from_str(&top_entities_str).unwrap_or_default(),
                generated_at: row.get(5)?,
                is_ai_refined: is_refined_num == 1,
                refinement_model,
                has_available_model: false,
            })
        })?;

        if let Some(r) = rows.next() {
            Ok(Some(r?))
        } else {
            Ok(None)
        }
    }

    /// 获取时序脉络归纳（最近文档按时间线流式编排）
    pub fn list_timeline_items(conn: &Connection, limit: usize) -> Result<Vec<KbTimelineItemDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, title, format, preview, extracted_at, char_count
            FROM kb_document_contents
            ORDER BY extracted_at DESC
            LIMIT ?1
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            let extracted_at: i64 = row.get(4)?;
            let dt = chrono::DateTime::from_timestamp_millis(extracted_at)
                .unwrap_or_else(chrono::Utc::now);
            let time_label = dt.format("%Y-%m-%d").to_string();

            Ok(KbTimelineItemDto {
                file_hash: row.get(0)?,
                title: row.get(1)?,
                format: row.get(2)?,
                preview: row.get(3)?,
                time_label,
                timestamp: extracted_at,
                char_count: row.get(5).unwrap_or(0),
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 获取所有已被索引的文档列表摘要
    pub fn list_all_kb_document_summaries(conn: &Connection) -> Result<Vec<(String, String, String, String, usize)>> {
        let mut stmt = conn.prepare(
            "SELECT file_hash, title, format, preview, char_count FROM kb_document_contents ORDER BY extracted_at DESC"
        )?;

        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)? as usize,
            ))
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 插入或更新权威知识卡片 (Canonical Knowledge Card)
    pub fn upsert_document_card(conn: &Connection, card: &KbDocumentCardDto) -> Result<()> {
        let takeaways_json = serde_json::to_string(&card.key_takeaways)?;
        let entities_json = serde_json::to_string(&card.entities)?;

        conn.execute(
            r#"
            INSERT INTO kb_document_cards (
                file_hash, title, executive_summary, key_takeaways_json,
                entities_json, triage_intent, reading_level, model_used,
                created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(file_hash) DO UPDATE SET
                title = excluded.title,
                executive_summary = excluded.executive_summary,
                key_takeaways_json = excluded.key_takeaways_json,
                entities_json = excluded.entities_json,
                triage_intent = excluded.triage_intent,
                reading_level = excluded.reading_level,
                model_used = excluded.model_used,
                updated_at = excluded.updated_at
            "#,
            params![
                card.file_hash,
                card.title,
                card.executive_summary,
                takeaways_json,
                entities_json,
                card.triage_intent,
                card.reading_level,
                card.model_used,
                card.created_at,
                card.updated_at,
            ],
        )?;
        Ok(())
    }

    /// 获取单个文档的权威知识卡片
    pub fn get_document_card(conn: &Connection, file_hash: &str) -> Result<Option<KbDocumentCardDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, title, executive_summary, key_takeaways_json,
                   entities_json, triage_intent, reading_level, model_used,
                   created_at, updated_at
            FROM kb_document_cards WHERE file_hash = ?1
            "#,
        )?;

        let mut rows = stmt.query(params![file_hash])?;
        if let Some(row) = rows.next()? {
            let takeaways_str: String = row.get(3)?;
            let entities_str: String = row.get(4)?;
            let takeaways: Vec<String> = serde_json::from_str(&takeaways_str).unwrap_or_default();
            let entities: Vec<String> = serde_json::from_str(&entities_str).unwrap_or_default();

            Ok(Some(KbDocumentCardDto {
                file_hash: row.get(0)?,
                title: row.get(1)?,
                executive_summary: row.get(2)?,
                key_takeaways: takeaways,
                entities,
                triage_intent: row.get(5)?,
                reading_level: row.get(6)?,
                model_used: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// 列出所有已生成的知识卡片
    pub fn list_document_cards(conn: &Connection, limit: usize, offset: usize) -> Result<Vec<KbDocumentCardDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, title, executive_summary, key_takeaways_json,
                   entities_json, triage_intent, reading_level, model_used,
                   created_at, updated_at
            FROM kb_document_cards
            ORDER BY updated_at DESC
            LIMIT ?1 OFFSET ?2
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64, offset as i64], |row| {
            let takeaways_str: String = row.get(3)?;
            let entities_str: String = row.get(4)?;
            let takeaways: Vec<String> = serde_json::from_str(&takeaways_str).unwrap_or_default();
            let entities: Vec<String> = serde_json::from_str(&entities_str).unwrap_or_default();

            Ok(KbDocumentCardDto {
                file_hash: row.get(0)?,
                title: row.get(1)?,
                executive_summary: row.get(2)?,
                key_takeaways: takeaways,
                entities,
                triage_intent: row.get(5)?,
                reading_level: row.get(6)?,
                model_used: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 按主题（含最多 3 级子主题）、媒体类型与跳过状态分页查询知识卡片
    /// 返回：(卡片及 format/file_path, 筛选后总数, 全库非 skipped 卡片总数)
    pub fn list_document_cards_filtered(
        conn: &Connection,
        limit: usize,
        offset: usize,
        topic_ids: &[String],
        media_type: &str,
        include_skipped: bool,
    ) -> Result<(Vec<(KbDocumentCardDto, String, Option<String>)>, usize, usize)> {
        let all_non_skipped_total: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM kb_document_cards WHERE reading_level != 'skipped'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;

        let clean_topics: Vec<String> = topic_ids
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let mut cte_prefix = String::new();
        let mut cte_params: Vec<rusqlite::types::Value> = Vec::new();
        let mut conditions: Vec<String> = Vec::new();

        if !clean_topics.is_empty() {
            let placeholders = vec!["?"; clean_topics.len()].join(", ");
            cte_prefix = format!(
                r#"
                WITH RECURSIVE sub_topics(tid, depth) AS (
                    SELECT topic_id, 1 FROM kb_topics WHERE topic_id IN ({})
                    UNION ALL
                    SELECT t.topic_id, st.depth + 1
                    FROM kb_topics t
                    JOIN sub_topics st ON t.parent_topic_id = st.tid
                    WHERE st.depth < 3
                )
                "#,
                placeholders
            );
            for tid in &clean_topics {
                cte_params.push(rusqlite::types::Value::Text(tid.clone()));
            }
            conditions.push(
                "EXISTS (SELECT 1 FROM kb_topic_members tm JOIN sub_topics st ON tm.topic_id = st.tid WHERE tm.file_hash = c.file_hash)".to_string(),
            );
        }

        if !include_skipped {
            conditions.push("c.reading_level != 'skipped'".to_string());
        }

        let normalized_media = media_type.trim().to_lowercase();
        match normalized_media.as_str() {
            "image" => {
                conditions.push(
                    "LOWER(COALESCE(d.format, 'doc')) IN ('image', 'jpg', 'jpeg', 'png', 'webp', 'heic', 'gif', 'bmp')".to_string(),
                );
            }
            "video" => {
                conditions.push(
                    "LOWER(COALESCE(d.format, 'doc')) IN ('video', 'mp4', 'mov', 'mkv', 'avi', 'webm', 'm4v')".to_string(),
                );
            }
            "doc" => {
                conditions.push(
                    "LOWER(COALESCE(d.format, 'doc')) NOT IN ('image', 'jpg', 'jpeg', 'png', 'webp', 'heic', 'gif', 'bmp', 'video', 'mp4', 'mov', 'mkv', 'avi', 'webm', 'm4v')".to_string(),
                );
            }
            _ => {}
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        let count_sql = format!(
            "{} SELECT COUNT(*) FROM kb_document_cards c LEFT JOIN kb_document_contents d ON d.file_hash = c.file_hash {}",
            cte_prefix, where_clause
        );
        let filtered_total: usize = conn
            .query_row(&count_sql, rusqlite::params_from_iter(cte_params.iter()), |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;

        let list_sql = format!(
            r#"
            {}
            SELECT c.file_hash, c.title, c.executive_summary, c.key_takeaways_json,
                   c.entities_json, c.triage_intent, c.reading_level, c.model_used,
                   c.created_at, c.updated_at, COALESCE(d.format, 'doc') AS doc_format
            FROM kb_document_cards c
            LEFT JOIN kb_document_contents d ON d.file_hash = c.file_hash
            {}
            ORDER BY c.updated_at DESC, c.file_hash ASC
            LIMIT ? OFFSET ?
            "#,
            cte_prefix, where_clause
        );

        let mut list_params = cte_params;
        list_params.push(rusqlite::types::Value::Integer(limit as i64));
        list_params.push(rusqlite::types::Value::Integer(offset as i64));

        let mut stmt = conn.prepare(&list_sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(list_params.iter()), |row| {
            let takeaways_str: String = row.get(3)?;
            let entities_str: String = row.get(4)?;
            let takeaways: Vec<String> = serde_json::from_str(&takeaways_str).unwrap_or_default();
            let entities: Vec<String> = serde_json::from_str(&entities_str).unwrap_or_default();
            let format: String = row.get(10)?;

            Ok((
                KbDocumentCardDto {
                    file_hash: row.get(0)?,
                    title: row.get(1)?,
                    executive_summary: row.get(2)?,
                    key_takeaways: takeaways,
                    entities,
                    triage_intent: row.get(5)?,
                    reading_level: row.get(6)?,
                    model_used: row.get(7)?,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                },
                format,
            ))
        })?;

        let mut result = Vec::new();
        for r in rows {
            let (card, format) = r?;
            let file_path: Option<String> = conn
                .query_row(
                    "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                    params![&card.file_hash],
                    |row| row.get(0),
                )
                .ok();
            result.push((card, format, file_path));
        }

        Ok((result, filtered_total, all_non_skipped_total))
    }

    /// 解析连拍/近似素材备选卡所属代表卡的 file_hash 与展示名称
    pub fn resolve_burst_primary_info(
        conn: &Connection,
        file_hash: &str,
        markdown_content: &str,
    ) -> (Option<String>, Option<String>) {
        let mut primary_hash: Option<String> = conn
            .query_row(
                r#"
                SELECT mg.primary_hash
                FROM media_group_members mgm
                JOIN media_groups mg ON mg.group_id = mgm.group_id
                WHERE mgm.file_hash = ?1 AND mgm.role = 'alternate'
                LIMIT 1
                "#,
                params![file_hash],
                |r| r.get(0),
            )
            .ok();

        if primary_hash.is_none() {
            for line in markdown_content.lines() {
                let trimmed = line.trim();
                let raw = trimmed
                    .strip_prefix("- 所属代表卡：")
                    .or_else(|| trimmed.strip_prefix("- 所属代表卡:"));
                if let Some(val) = raw {
                    let candidate = val.trim();
                    if (32..=64).contains(&candidate.len())
                        && candidate.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        primary_hash = Some(candidate.to_string());
                        break;
                    }
                }
            }
        }

        let Some(ph) = primary_hash.filter(|h| !h.is_empty() && h != file_hash) else {
            return (None, None);
        };

        let title: Option<String> = conn
            .query_row(
                "SELECT title FROM kb_document_cards WHERE file_hash = ?1 LIMIT 1",
                params![&ph],
                |r| r.get(0),
            )
            .ok()
            .or_else(|| {
                conn.query_row(
                    "SELECT title FROM kb_document_contents WHERE file_hash = ?1 LIMIT 1",
                    params![&ph],
                    |r| r.get(0),
                )
                .ok()
            })
            .or_else(|| {
                conn.query_row(
                    "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                    params![&ph],
                    |r| r.get(0),
                )
                .ok()
            });

        (Some(ph), title)
    }

    /// 查询尚未生成知识卡片的文档（用于大模型批量初判与分块精读流水线）
    pub fn list_uncarded_document_summaries(
        conn: &Connection,
        limit: usize,
    ) -> Result<Vec<(String, String, String, String, usize)>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT c.file_hash, c.title, c.format, c.preview, c.char_count
            FROM kb_document_contents c
            LEFT JOIN kb_document_cards k ON c.file_hash = k.file_hash
            WHERE k.file_hash IS NULL
            ORDER BY c.extracted_at DESC
            LIMIT ?1
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)? as usize,
            ))
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// SQL 差集查询：从 files 表找出尚未入库知识库 (kb_document_contents) 的候选文档路径，
    /// 彻底替代启动时的重复全盘 WalkDir 扫描。
    pub fn list_unindexed_kb_file_paths(
        conn: &Connection,
        limit: usize,
    ) -> Result<Vec<String>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT f.file_path
            FROM files f
            LEFT JOIN kb_document_contents c ON f.file_hash = c.file_hash
            WHERE c.file_hash IS NULL
              AND f.file_size > 0
              AND f.file_size <= 52428800
              AND f.file_path NOT LIKE '%\\node_modules\\%'
              AND f.file_path NOT LIKE '%\\target\\%'
              AND f.file_path NOT LIKE '%\\.git\\%'
              AND (
                  LOWER(f.file_name) LIKE '%.pdf'
                  OR LOWER(f.file_name) LIKE '%.docx'
                  OR LOWER(f.file_name) LIKE '%.doc'
                  OR LOWER(f.file_name) LIKE '%.docm'
                  OR LOWER(f.file_name) LIKE '%.xlsx'
                  OR LOWER(f.file_name) LIKE '%.xls'
                  OR LOWER(f.file_name) LIKE '%.xlsm'
                  OR LOWER(f.file_name) LIKE '%.xlsb'
                  OR LOWER(f.file_name) LIKE '%.pptx'
                  OR LOWER(f.file_name) LIKE '%.ppt'
                  OR LOWER(f.file_name) LIKE '%.pps'
                  OR LOWER(f.file_name) LIKE '%.ppsx'
                  OR LOWER(f.file_name) LIKE '%.pot'
                  OR LOWER(f.file_name) LIKE '%.odt'
                  OR LOWER(f.file_name) LIKE '%.ods'
                  OR LOWER(f.file_name) LIKE '%.odp'
                  OR LOWER(f.file_name) LIKE '%.rtf'
                  OR LOWER(f.file_name) LIKE '%.epub'
                  OR LOWER(f.file_name) LIKE '%.csv'
                  OR LOWER(f.file_name) LIKE '%.md'
                  OR LOWER(f.file_name) LIKE '%.markdown'
                  OR LOWER(f.file_name) LIKE '%.txt'
              )
            ORDER BY f.modified_at DESC
            LIMIT ?1
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| row.get::<_, String>(0))?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 创建或更新连拍内容组（强制保证：至少 2 张图、单图单组、组内唯一 primary）
    pub fn upsert_media_group(
        conn: &Connection,
        group_id_opt: Option<&str>,
        group_type: &str,
        primary_hash: &str,
        primary_taken_at: Option<i64>,
        alternates: &[MediaGroupMemberInput],
        source: &str,
    ) -> Result<MediaGroupDto> {
        let primary_hash = primary_hash.trim();
        if primary_hash.is_empty() {
            return Err(anyhow::anyhow!("primary_hash 不能为空"));
        }

        let mut dedup_alts: Vec<MediaGroupMemberInput> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        seen.insert(primary_hash.to_string());
        for alt in alternates {
            let h = alt.file_hash.trim();
            if h.is_empty() || !seen.insert(h.to_string()) {
                continue;
            }
            dedup_alts.push(MediaGroupMemberInput {
                file_hash: h.to_string(),
                taken_at: alt.taken_at,
                hamming_dist: alt.hamming_dist,
                diff_note: alt
                    .diff_note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            });
        }

        if dedup_alts.is_empty() {
            return Err(anyhow::anyhow!("连拍内容组至少需要 2 张不同照片"));
        }

        let group_id = group_id_opt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                conn.query_row(
                    "SELECT group_id FROM media_group_members WHERE file_hash = ?1",
                    params![primary_hash],
                    |r| r.get::<_, String>(0),
                )
                .ok()
            })
            .unwrap_or_else(|| {
                let prefix_len = primary_hash.len().min(16);
                format!("burst:{}", &primary_hash[..prefix_len])
            });

        // 收集所有涉及哈希原本所在的旧组，清理迁移后的残余组
        let mut old_groups: std::collections::HashSet<String> = std::collections::HashSet::new();
        for h in &seen {
            if let Ok(old_gid) = conn.query_row(
                "SELECT group_id FROM media_group_members WHERE file_hash = ?1",
                params![h],
                |r| r.get::<_, String>(0),
            ) {
                if old_gid != group_id {
                    old_groups.insert(old_gid);
                }
            }
            let _ = conn.execute("DELETE FROM media_group_members WHERE file_hash = ?1", params![h]);
        }

        // 若目标组原先存在不在本次成员集合里的旧成员，剥离其连拍系统标签并移出组
        let mut evicted_hashes: Vec<String> = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT file_hash FROM media_group_members WHERE group_id = ?1") {
            if let Ok(rows) = stmt.query_map(params![&group_id], |r| r.get::<_, String>(0)) {
                for old_h in rows.flatten() {
                    if !seen.contains(&old_h) {
                        evicted_hashes.push(old_h);
                    }
                }
            }
        }
        let _ = conn.execute("DELETE FROM media_group_members WHERE group_id = ?1", params![&group_id]);
        for eh in evicted_hashes {
            let _ = Self::strip_card_burst_state(conn, &eh);
        }

        let now_sec = chrono::Utc::now().timestamp();
        let member_count = 1 + dedup_alts.len();
        conn.execute(
            r#"
            INSERT INTO media_groups (group_id, group_type, primary_hash, member_count, source, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
            ON CONFLICT(group_id) DO UPDATE SET
                group_type = excluded.group_type,
                primary_hash = excluded.primary_hash,
                member_count = excluded.member_count,
                source = excluded.source,
                updated_at = excluded.updated_at
            "#,
            params![
                &group_id,
                group_type,
                primary_hash,
                member_count as i64,
                source,
                now_sec,
            ],
        )?;

        conn.execute(
            r#"
            INSERT INTO media_group_members (group_id, file_hash, role, alt_index, taken_at, hamming_dist, diff_note, added_at)
            VALUES (?1, ?2, 'primary', 0, ?3, 0, NULL, ?4)
            "#,
            params![&group_id, primary_hash, primary_taken_at, now_sec],
        )?;

        for (idx, alt) in dedup_alts.iter().enumerate() {
            conn.execute(
                r#"
                INSERT INTO media_group_members (group_id, file_hash, role, alt_index, taken_at, hamming_dist, diff_note, added_at)
                VALUES (?1, ?2, 'alternate', ?3, ?4, ?5, ?6, ?7)
                "#,
                params![
                    &group_id,
                    &alt.file_hash,
                    (idx + 1) as i32,
                    alt.taken_at,
                    alt.hamming_dist,
                    alt.diff_note.as_deref(),
                    now_sec,
                ],
            )?;
        }

        for old_gid in old_groups {
            let _ = Self::rebalance_or_dissolve_group(conn, &old_gid);
        }

        Self::get_media_group_by_id(conn, &group_id)?
            .ok_or_else(|| anyhow::anyhow!("读取新建连拍组失败"))
    }

    /// 按 group_id 查询完整连拍内容组及其成员列表
    pub fn get_media_group_by_id(conn: &Connection, group_id: &str) -> Result<Option<MediaGroupDto>> {
        let row = conn.query_row(
            "SELECT group_id, group_type, primary_hash, member_count, source, created_at, updated_at FROM media_groups WHERE group_id = ?1",
            params![group_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? as usize,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            },
        );
        let (gid, group_type, primary_hash, member_count, source, created_at, updated_at) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e.into()),
        };

        let mut stmt = conn.prepare(
            r#"
            SELECT group_id, file_hash, role, alt_index, taken_at, hamming_dist, diff_note, added_at
            FROM media_group_members
            WHERE group_id = ?1
            ORDER BY CASE WHEN role = 'primary' THEN 0 ELSE 1 END, alt_index ASC, added_at ASC
            "#,
        )?;
        let members = stmt
            .query_map(params![&gid], |r| {
                Ok(MediaGroupMemberDto {
                    group_id: r.get(0)?,
                    file_hash: r.get(1)?,
                    role: r.get(2)?,
                    alt_index: r.get(3)?,
                    taken_at: r.get(4)?,
                    hamming_dist: r.get(5)?,
                    diff_note: r.get(6)?,
                    added_at: r.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(Some(MediaGroupDto {
            group_id: gid,
            group_type,
            primary_hash,
            member_count: members.len().max(member_count),
            source,
            members,
            created_at,
            updated_at,
        }))
    }

    /// 按任意成员 file_hash 查询其所属的连拍内容组
    pub fn get_media_group_by_hash(conn: &Connection, file_hash: &str) -> Result<Option<MediaGroupDto>> {
        let gid: Option<String> = conn
            .query_row(
                "SELECT group_id FROM media_group_members WHERE file_hash = ?1",
                params![file_hash],
                |r| r.get(0),
            )
            .ok();
        match gid {
            Some(g) => Self::get_media_group_by_id(conn, &g),
            None => Ok(None),
        }
    }

    /// 批量查询一批 file_hash 对应的连拍组与各自成员角色
    pub fn get_media_groups_map_for_hashes(
        conn: &Connection,
        hashes: &[String],
    ) -> Result<std::collections::HashMap<String, (MediaGroupDto, MediaGroupMemberDto)>> {
        let mut out = std::collections::HashMap::new();
        if hashes.is_empty() {
            return Ok(out);
        }

        let mut group_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for h in hashes {
            if let Ok(gid) = conn.query_row(
                "SELECT group_id FROM media_group_members WHERE file_hash = ?1",
                params![h],
                |r| r.get::<_, String>(0),
            ) {
                group_ids.insert(gid);
            }
        }

        for gid in group_ids {
            if let Some(grp) = Self::get_media_group_by_id(conn, &gid)? {
                for m in &grp.members {
                    out.insert(m.file_hash.clone(), (grp.clone(), m.clone()));
                }
            }
        }
        Ok(out)
    }

    /// 内部辅助：剥离单张卡片的连拍系统标签与「（备选N）」标题后缀
    fn strip_card_burst_state(conn: &Connection, file_hash: &str) -> Result<()> {
        if let Some(mut card) = Self::get_document_card(conn, file_hash)? {
            let clean_title = strip_alternate_title_suffix(&card.title);
            let clean_entities = strip_burst_system_tags(&card.entities);
            if clean_title != card.title || clean_entities != card.entities {
                card.title = clean_title;
                card.entities = clean_entities;
                card.updated_at = chrono::Utc::now().timestamp();
                Self::upsert_document_card(conn, &card)?;
            }
        }
        Ok(())
    }

    /// 成员变动后自动重平衡或解散（成员数 < 2 时自动解散并还原单张状态）
    pub fn rebalance_or_dissolve_group(conn: &Connection, group_id: &str) -> Result<()> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, role
            FROM media_group_members
            WHERE group_id = ?1
            ORDER BY CASE WHEN role = 'primary' THEN 0 ELSE 1 END, alt_index ASC, added_at ASC
            "#,
        )?;
        let members: Vec<(String, String)> = stmt
            .query_map(params![group_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        if members.len() < 2 {
            for (fh, _) in &members {
                let _ = Self::strip_card_burst_state(conn, fh);
            }
            let _ = conn.execute("DELETE FROM media_group_members WHERE group_id = ?1", params![group_id]);
            let _ = conn.execute("DELETE FROM media_groups WHERE group_id = ?1", params![group_id]);
            return Ok(());
        }

        let new_primary = members[0].0.clone();
        let now_sec = chrono::Utc::now().timestamp();
        conn.execute(
            "UPDATE media_group_members SET role = 'primary', alt_index = 0 WHERE group_id = ?1 AND file_hash = ?2",
            params![group_id, &new_primary],
        )?;
        for (idx, (fh, _)) in members.iter().skip(1).enumerate() {
            conn.execute(
                "UPDATE media_group_members SET role = 'alternate', alt_index = ?1 WHERE group_id = ?2 AND file_hash = ?3",
                params![(idx + 1) as i32, group_id, fh],
            )?;
        }
        conn.execute(
            "UPDATE media_groups SET primary_hash = ?1, member_count = ?2, updated_at = ?3 WHERE group_id = ?4",
            params![&new_primary, members.len() as i64, now_sec, group_id],
        )?;
        Ok(())
    }

    /// 切换连拍组内唯一最佳代表帧（精选 / 连拍代表），原子重排「（备选N）」并同步卡片与 FTS5 索引
    pub fn set_media_group_primary(
        conn: &Connection,
        group_id_or_hash: &str,
        new_primary_hash: &str,
    ) -> Result<MediaGroupDto> {
        let new_primary_hash = new_primary_hash.trim();
        let group = Self::get_media_group_by_id(conn, group_id_or_hash)?
            .or_else(|| Self::get_media_group_by_hash(conn, group_id_or_hash).ok().flatten())
            .or_else(|| Self::get_media_group_by_hash(conn, new_primary_hash).ok().flatten())
            .ok_or_else(|| anyhow::anyhow!("未找到对应的连拍内容组"))?;

        if !group.members.iter().any(|m| m.file_hash == new_primary_hash) {
            return Err(anyhow::anyhow!("目标照片不属于该连拍内容组"));
        }

        let now_sec = chrono::Utc::now().timestamp();
        conn.execute(
            "UPDATE media_groups SET primary_hash = ?1, source = 'user_locked', updated_at = ?2 WHERE group_id = ?3",
            params![new_primary_hash, now_sec, &group.group_id],
        )?;

        conn.execute(
            "UPDATE media_group_members SET role = 'primary', alt_index = 0 WHERE group_id = ?1 AND file_hash = ?2",
            params![&group.group_id, new_primary_hash],
        )?;

        let mut alts: Vec<MediaGroupMemberDto> = group
            .members
            .iter()
            .filter(|m| m.file_hash != new_primary_hash)
            .cloned()
            .collect();
        alts.sort_by(|a, b| {
            a.taken_at
                .unwrap_or(i64::MAX)
                .cmp(&b.taken_at.unwrap_or(i64::MAX))
                .then_with(|| a.added_at.cmp(&b.added_at))
                .then_with(|| a.file_hash.cmp(&b.file_hash))
        });

        for (idx, alt) in alts.iter().enumerate() {
            conn.execute(
                "UPDATE media_group_members SET role = 'alternate', alt_index = ?1 WHERE group_id = ?2 AND file_hash = ?3",
                params![(idx + 1) as i32, &group.group_id, &alt.file_hash],
            )?;
        }

        // 以原代表卡（或任一成员卡）为权威文案源，同步整组卡片与全文索引
        let canonical_card = Self::get_document_card(conn, &group.primary_hash)?
            .or_else(|| {
                group
                    .members
                    .iter()
                    .find_map(|m| Self::get_document_card(conn, &m.file_hash).ok().flatten())
            });

        if let Some(base_card) = canonical_card {
            let base_title = strip_alternate_title_suffix(&base_card.title);
            let base_entities = strip_burst_system_tags(&base_card.entities);

            let sync_member = |fh: &str, role: &str, alt_idx: usize, diff_note: Option<&str>| -> Result<()> {
                let target_title = if role == "primary" {
                    base_title.clone()
                } else {
                    format!("{}（备选{}）", base_title, alt_idx)
                };
                let target_entities = derive_burst_entities(&base_entities, Some(role));
                let card = KbDocumentCardDto {
                    file_hash: fh.to_string(),
                    title: target_title.clone(),
                    executive_summary: base_card.executive_summary.clone(),
                    key_takeaways: base_card.key_takeaways.clone(),
                    entities: target_entities.clone(),
                    triage_intent: base_card.triage_intent.clone(),
                    reading_level: "deep".to_string(),
                    model_used: base_card.model_used.clone(),
                    created_at: Self::get_document_card(conn, fh)?
                        .map(|c| c.created_at)
                        .unwrap_or(now_sec),
                    updated_at: now_sec,
                };
                Self::upsert_document_card(conn, &card)?;

                let file_info: Option<(String, String)> = conn
                    .query_row(
                        "SELECT file_path, mime_type FROM files WHERE file_hash = ?1 LIMIT 1",
                        params![fh],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();
                let fmt = file_info
                    .as_ref()
                    .map(|(_, m)| if m.starts_with("video/") { "video" } else { "image" })
                    .unwrap_or("image");

                let mut md = format!("# {}\n\n", target_title);
                md.push_str(&format!("- 类型：{}\n", if fmt == "video" { "视频" } else { "图片" }));
                if let Some((ref fpath, _)) = file_info {
                    md.push_str(&format!("- 路径：{}\n", fpath));
                }
                if role == "alternate" {
                    md.push_str(&format!("- 所属代表卡：{}\n", base_title));
                    if let Some(note) = diff_note {
                        md.push_str(&format!("- 备选差异：{}\n", note));
                    }
                }
                if !target_entities.is_empty() {
                    md.push_str(&format!("- 标签：{}\n", target_entities.join("、")));
                }
                md.push_str(&format!("\n## 内容总结\n{}\n", base_card.executive_summary));
                if !base_card.key_takeaways.is_empty() {
                    md.push_str("\n## 关键要点\n");
                    for pt in &base_card.key_takeaways {
                        md.push_str(&format!("- {}\n", pt));
                    }
                }

                let tags_str = target_entities.join(" ");
                let preview: String = base_card.executive_summary.chars().take(200).collect();
                let char_count = md.chars().count();
                let fts_content = build_kb_fts_content(&target_title, &md, &tags_str);
                let chunks = prepare_kb_chunks_for_fts(&target_title, &md);
                Self::upsert_kb_document_with_fts(
                    conn,
                    fh,
                    &target_title,
                    fmt,
                    &md,
                    &preview,
                    char_count,
                    char_count,
                    &tags_str,
                    &fts_content,
                )?;
                Self::upsert_kb_chunks(conn, fh, &target_title, &chunks)?;
                Ok(())
            };

            sync_member(new_primary_hash, "primary", 0, None)?;
            for (idx, alt) in alts.iter().enumerate() {
                sync_member(&alt.file_hash, "alternate", idx + 1, alt.diff_note.as_deref())?;
            }
        }

        Self::get_media_group_by_id(conn, &group.group_id)?
            .ok_or_else(|| anyhow::anyhow!("切换代表帧后读取组信息失败"))
    }

    /// 幂等迁移历史「优 / 连拍代表 / 连拍备选」卡片到 media_groups，并将「优」统一归并为「精选」
    pub fn migrate_legacy_burst_cards(conn: &Connection) -> Result<usize> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, title, entities_json
            FROM kb_document_cards
            WHERE entities_json LIKE '%"优"%'
               OR entities_json LIKE '%"连拍代表"%'
               OR entities_json LIKE '%"连拍备选"%'
            "#,
        )?;
        let legacy_rows: Vec<(String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        if legacy_rows.is_empty() {
            return Ok(0);
        }

        let mut card_entities: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        let mut card_titles: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for (fh, title, ent_json) in &legacy_rows {
            card_titles.insert(fh.clone(), title.clone());
            if let Ok(ents) = serde_json::from_str::<Vec<String>>(ent_json) {
                card_entities.insert(fh.clone(), ents);
            }
        }

        // 加载 relation 超边以寻找同组备选
        let mut relations: Vec<Vec<String>> = Vec::new();
        if let Ok(mut rel_stmt) =
            conn.prepare("SELECT member_hashes_json FROM kb_hyperedges WHERE edge_type = 'relation'")
        {
            if let Ok(rows) = rel_stmt.query_map([], |r| r.get::<_, String>(0)) {
                for j in rows.flatten() {
                    if let Ok(m) = serde_json::from_str::<Vec<String>>(&j) {
                        if m.len() >= 2 {
                            relations.push(m);
                        }
                    }
                }
            }
        }

        let is_primary_ents = |ents: &[String]| -> bool {
            ents.iter()
                .any(|e| e == BURST_TAG_PRIMARY || e == LEGACY_BURST_TAG_BEST || e == BURST_TAG_BEST)
        };

        let mut migrated_groups = 0usize;
        for (fh, _, _) in &legacy_rows {
            let Some(ents) = card_entities.get(fh) else {
                continue;
            };
            if !is_primary_ents(ents) {
                continue;
            }
            if Self::get_media_group_by_hash(conn, fh)?.is_some() {
                continue;
            }

            let primary_base_title = card_titles
                .get(fh)
                .map(|t| strip_alternate_title_suffix(t))
                .unwrap_or_default();

            let mut alt_hashes: Vec<String> = Vec::new();
            for rel in &relations {
                if rel.iter().any(|m| m == fh) {
                    let primary_count_in_rel = rel
                        .iter()
                        .filter(|m| {
                            card_entities
                                .get(m.as_str())
                                .map(|e| is_primary_ents(e))
                                .unwrap_or(false)
                        })
                        .count();
                    for m in rel {
                        if m != fh && !alt_hashes.contains(m) {
                            if let Some(m_ents) = card_entities.get(m) {
                                if m_ents.iter().any(|e| e == BURST_TAG_ALTERNATE) {
                                    // 若该 relation 超边混入了多个代表帧，必须校验剥离备选后缀后的标题一致，防止跨组误抢
                                    if primary_count_in_rel > 1 {
                                        let m_base = card_titles
                                            .get(m)
                                            .map(|t| strip_alternate_title_suffix(t))
                                            .unwrap_or_default();
                                        if m_base != primary_base_title {
                                            continue;
                                        }
                                    }
                                    alt_hashes.push(m.clone());
                                }
                            }
                        }
                    }
                }
            }

            if !alt_hashes.is_empty() {
                let alt_inputs: Vec<MediaGroupMemberInput> = alt_hashes
                    .into_iter()
                    .map(|ah| MediaGroupMemberInput {
                        file_hash: ah,
                        taken_at: None,
                        hamming_dist: None,
                        diff_note: None,
                    })
                    .collect();
                if Self::upsert_media_group(conn, None, "burst", fh, None, &alt_inputs, "migrated").is_ok() {
                    migrated_groups += 1;
                }
            }
        }

        // 将历史「优」统一标准化：在组内且为代表帧 -> 替换为「精选」；孤立单张误标「优」-> 剥离系统标签
        for (fh, _, _) in &legacy_rows {
            if let Ok(Some(mut card)) = Self::get_document_card(conn, fh) {
                let has_legacy_best = card.entities.iter().any(|e| e == LEGACY_BURST_TAG_BEST);
                if !has_legacy_best {
                    continue;
                }
                let role_in_group: Option<String> = conn
                    .query_row(
                        "SELECT role FROM media_group_members WHERE file_hash = ?1",
                        params![fh],
                        |r| r.get(0),
                    )
                    .ok();
                let new_entities = derive_burst_entities(&card.entities, role_in_group.as_deref());
                if new_entities != card.entities {
                    card.entities = new_entities;
                    card.updated_at = chrono::Utc::now().timestamp();
                    let _ = Self::upsert_document_card(conn, &card);
                }
            }
        }

        Ok(migrated_groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kb_search_and_fts() {
        let conn = Connection::open_in_memory().unwrap();
        MeshDatabase::init_kb_tables(&conn).unwrap();

        let title = "LanMesh 动态超边与分布式网格架构规范";
        let content = "本文档阐述 LanMesh 在去中心化局域网环境下的动态超边（SAG）图谱构建与文件全文索引技术方案。";
        MeshDatabase::upsert_kb_document(&conn, "hash123", title, "markdown", content, "preview", 100, 200, "").unwrap();

        let results = MeshDatabase::search_kb_documents(&conn, "动态超边 架构规范", 10).unwrap();
        println!("Search results count: {}", results.len());
        assert!(!results.is_empty(), "Should hit document");
    }

    #[test]
    fn test_list_unindexed_kb_file_paths() {
        let conn = MeshDatabase::open_in_memory().unwrap();
        MeshDatabase::upsert_file(
            &conn,
            "hash_doc_1",
            "E:/docs/report.pdf",
            "report.pdf",
            1024,
            "application/pdf",
            1700000000000,
            None,
        )
        .unwrap();
        MeshDatabase::upsert_file(
            &conn,
            "hash_bin_1",
            "E:/docs/app.exe",
            "app.exe",
            2048,
            "application/octet-stream",
            1700000000000,
            None,
        )
        .unwrap();
        MeshDatabase::upsert_file(
            &conn,
            "hash_src_1",
            "E:/docs/main.rs",
            "main.rs",
            512,
            "text/rust",
            1700000000000,
            None,
        )
        .unwrap();

        let paths = MeshDatabase::list_unindexed_kb_file_paths(&conn, 50).unwrap();
        assert_eq!(paths, vec!["E:/docs/report.pdf".to_string()]);
    }
}

#[cfg(test)]
mod burst_group_tests {
    use super::*;

    fn seed_card(conn: &Connection, hash: &str, title: &str, entities: Vec<&str>) {
        let now = chrono::Utc::now().timestamp();
        let card = KbDocumentCardDto {
            file_hash: hash.to_string(),
            title: title.to_string(),
            executive_summary: "橘子洲头江边合影".to_string(),
            key_takeaways: vec!["清晰".to_string()],
            entities: entities.into_iter().map(|s| s.to_string()).collect(),
            triage_intent: Some("现场照片".to_string()),
            reading_level: "deep".to_string(),
            model_used: Some("workbuddy".to_string()),
            created_at: now,
            updated_at: now,
        };
        MeshDatabase::upsert_document_card(conn, &card).unwrap();
    }

    #[test]
    fn test_upsert_requires_at_least_two_photos() {
        let conn = Connection::open_in_memory().unwrap();
        MeshDatabase::init_kb_tables(&conn).unwrap();

        let err = MeshDatabase::upsert_media_group(&conn, None, "burst", "h1", None, &[], "ai_confirmed");
        assert!(err.is_err());

        let dup_err = MeshDatabase::upsert_media_group(
            &conn,
            None,
            "burst",
            "h1",
            None,
            &[MediaGroupMemberInput {
                file_hash: "h1".to_string(),
                taken_at: None,
                hamming_dist: None,
                diff_note: None,
            }],
            "ai_confirmed",
        );
        assert!(dup_err.is_err());
    }

    #[test]
    fn test_set_primary_and_dissolve_invariants() {
        let conn = Connection::open_in_memory().unwrap();
        MeshDatabase::init_kb_tables(&conn).unwrap();

        seed_card(&conn, "h1", "江边合影", vec!["长沙出行", "精选", "连拍代表", "连拍"]);
        seed_card(&conn, "h2", "江边合影（备选1）", vec!["长沙出行", "连拍备选", "连拍"]);

        let grp = MeshDatabase::upsert_media_group(
            &conn,
            None,
            "burst",
            "h1",
            Some(100),
            &[MediaGroupMemberInput {
                file_hash: "h2".to_string(),
                taken_at: Some(102),
                hamming_dist: None,
                diff_note: Some("轻微闭眼".to_string()),
            }],
            "ai_confirmed",
        )
        .unwrap();
        assert_eq!(grp.member_count, 2);
        assert_eq!(grp.primary_hash, "h1");

        // 切换最佳帧为 h2
        let updated = MeshDatabase::set_media_group_primary(&conn, &grp.group_id, "h2").unwrap();
        assert_eq!(updated.primary_hash, "h2");
        let c2 = MeshDatabase::get_document_card(&conn, "h2").unwrap().unwrap();
        let c1 = MeshDatabase::get_document_card(&conn, "h1").unwrap().unwrap();
        assert_eq!(c2.title, "江边合影");
        assert!(c2.entities.contains(&"精选".to_string()));
        assert!(c2.entities.contains(&"连拍代表".to_string()));
        assert_eq!(c1.title, "江边合影（备选1）");
        assert!(c1.entities.contains(&"连拍备选".to_string()));
        assert!(!c1.entities.contains(&"精选".to_string()));

        // 删除 h1 后仅剩 1 张，组自动解散且 h2 剥离「精选 / 连拍代表」
        MeshDatabase::purge_kb_assets_for_hashes(&conn, &["h1".to_string()]).unwrap();
        assert!(MeshDatabase::get_media_group_by_hash(&conn, "h2").unwrap().is_none());
        let c2_after = MeshDatabase::get_document_card(&conn, "h2").unwrap().unwrap();
        assert!(!c2_after.entities.contains(&"精选".to_string()));
        assert!(!c2_after.entities.contains(&"连拍代表".to_string()));
        assert!(c2_after.entities.contains(&"长沙出行".to_string()));
    }

    #[test]
    fn test_migrate_legacy_you_cards() {
        let conn = Connection::open_in_memory().unwrap();
        MeshDatabase::init_kb_tables(&conn).unwrap();

        seed_card(&conn, "p1", "出门照片", vec!["上学出门", "优", "连拍代表", "连拍"]);
        seed_card(&conn, "p2", "出门照片（备选1）", vec!["上学出门", "连拍备选", "连拍"]);
        seed_card(&conn, "s1", "误标单张", vec!["上学出门", "优"]);
        MeshDatabase::upsert_hyperedge(
            &conn,
            "relation",
            "出门照片",
            &["p1".to_string(), "p2".to_string()],
            None,
        )
        .unwrap();

        let migrated = MeshDatabase::migrate_legacy_burst_cards(&conn).unwrap();
        assert_eq!(migrated, 1);

        let grp = MeshDatabase::get_media_group_by_hash(&conn, "p1").unwrap().unwrap();
        assert_eq!(grp.primary_hash, "p1");
        assert_eq!(grp.member_count, 2);

        let p1_card = MeshDatabase::get_document_card(&conn, "p1").unwrap().unwrap();
        assert!(p1_card.entities.contains(&"精选".to_string()));
        assert!(!p1_card.entities.contains(&"优".to_string()));

        let s1_card = MeshDatabase::get_document_card(&conn, "s1").unwrap().unwrap();
        assert!(!s1_card.entities.contains(&"优".to_string()));
        assert!(!s1_card.entities.contains(&"精选".to_string()));
    }

    #[test]
    fn test_dot_alt_suffix_and_cross_group_relation_guard() {
        assert_eq!(
            strip_alternate_title_suffix("秦逍悦在中式石牌坊前自拍留影（11月12日·备选1）"),
            "秦逍悦在中式石牌坊前自拍留影（11月12日）"
        );
        assert_eq!(
            strip_alternate_title_suffix("江边合影（备选2）"),
            "江边合影"
        );

        let conn = Connection::open_in_memory().unwrap();
        MeshDatabase::init_kb_tables(&conn).unwrap();

        seed_card(&conn, "w1", "秦逍悦在球场围网前挥手（11月12日）", vec!["优", "连拍代表", "连拍"]);
        seed_card(&conn, "w2", "秦逍悦在球场围网前挥手（11月12日·备选1）", vec!["连拍备选", "连拍"]);
        seed_card(&conn, "d1", "秦逍悦在球场围网前蹲姿留影（11月12日）", vec!["优", "连拍代表", "连拍"]);
        seed_card(&conn, "d2", "秦逍悦在球场围网前蹲姿留影（11月12日·备选1）", vec!["连拍备选", "连拍"]);

        // 模拟真实库中出现的跨组 relation 超边（同时含 w1、w2 和 d1）
        MeshDatabase::upsert_hyperedge(
            &conn,
            "relation",
            "球场围网前挥手",
            &["w1".to_string(), "w2".to_string(), "d1".to_string()],
            None,
        )
        .unwrap();
        MeshDatabase::upsert_hyperedge(
            &conn,
            "relation",
            "球场围网前蹲姿留影",
            &["d1".to_string(), "d2".to_string()],
            None,
        )
        .unwrap();

        let migrated = MeshDatabase::migrate_legacy_burst_cards(&conn).unwrap();
        assert_eq!(migrated, 2);

        let g_w = MeshDatabase::get_media_group_by_hash(&conn, "w1").unwrap().unwrap();
        let g_d = MeshDatabase::get_media_group_by_hash(&conn, "d1").unwrap().unwrap();
        assert_ne!(g_w.group_id, g_d.group_id);
        assert_eq!(g_w.member_count, 2);
        assert_eq!(g_d.member_count, 2);
        assert!(g_w.members.iter().any(|m| m.file_hash == "w2"));
        assert!(g_d.members.iter().any(|m| m.file_hash == "d2"));
    }

    #[test]
    #[ignore]
    fn test_dry_run_on_db_copy() {
        let copy_path = std::env::var("LANMESH_TEST_DB_COPY")
            .expect("Set LANMESH_TEST_DB_COPY to a temporary copy of lanmesh_content.db");
        let conn = Connection::open(&copy_path).unwrap();
        MeshDatabase::init_kb_tables(&conn).unwrap();

        let group_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM media_groups", [], |r| r.get(0))
            .unwrap();
        let member_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM media_group_members", [], |r| r.get(0))
            .unwrap();
        let remaining_you: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM kb_document_cards WHERE entities_json LIKE '%\"优\"%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        println!(
            "Dry-run migration result: groups={}, members={}, remaining_优={}",
            group_count, member_count, remaining_you
        );
        assert_eq!(group_count, 16);
        assert_eq!(member_count, 49);
        assert_eq!(remaining_you, 0);

        // 验证「挥手」与「蹲姿留影」未串组
        let wave_gid: String = conn
            .query_row(
                "SELECT m.group_id FROM media_group_members m JOIN kb_document_cards c ON m.file_hash = c.file_hash WHERE c.title LIKE '%球场围网前挥手（11月12日）' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let squat_gid: String = conn
            .query_row(
                "SELECT m.group_id FROM media_group_members m JOIN kb_document_cards c ON m.file_hash = c.file_hash WHERE c.title LIKE '%球场围网前蹲姿留影（11月12日）' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_ne!(wave_gid, squat_gid);

        // 验证组内切换最佳帧在真实数据上正常工作
        let grp = MeshDatabase::get_media_group_by_id(&conn, &wave_gid).unwrap().unwrap();
        let alt_hash = grp
            .members
            .iter()
            .find(|m| m.role == "alternate")
            .unwrap()
            .file_hash
            .clone();
        let swapped = MeshDatabase::set_media_group_primary(&conn, &wave_gid, &alt_hash).unwrap();
        assert_eq!(swapped.primary_hash, alt_hash);
        println!("Dry-run set_media_group_primary OK on group {}", wave_gid);
    }
}
