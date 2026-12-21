use chrono::{Datelike, Local};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TimeConstraint {
    Year(i32),
    Month(i32, u32),
    RecentDays(u32),
    Holiday(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbSearchIntent {
    pub raw_query: String,
    pub keywords: Vec<String>,
    pub time_constraint: Option<TimeConstraint>,
    pub doc_type: Option<String>,
    pub entity_anchor: Option<String>,
}

impl KbSearchIntent {
    /// 将强类型意图转化为规范的 SQLite FTS5 MATCH 查询与过滤参数
    pub fn to_fts_query(&self) -> String {
        let mut terms = Vec::new();
        for kw in &self.keywords {
            let clean: String = kw
                .chars()
                .filter(|c| c.is_alphanumeric() || *c > '\u{007F}')
                .collect();
            if !clean.is_empty() {
                terms.push(format!("\"{}\"*", clean));
            }
        }
        if let Some(ref dt) = self.doc_type {
            terms.push(format!("\"{}\"", dt));
        }
        if let Some(ref ea) = self.entity_anchor {
            terms.push(format!("\"{}\"", ea));
        }

        if terms.is_empty() {
            "\"*\"".to_string()
        } else {
            terms.join(" OR ")
        }
    }
}

/// Jev 范式确定性强类型意图解析引擎 (< 1ms 毫秒级抽取，0 幻觉率)
pub struct JevIntentParser;

impl JevIntentParser {
    pub fn parse(raw_query: &str) -> KbSearchIntent {
        let trimmed = raw_query.trim();
        let query_lower = trimmed.to_lowercase();

        // 1. 时间约束解析
        let time_constraint = Self::resolve_time(&query_lower);

        // 2. 文档类型推断
        let doc_type = Self::resolve_doc_type(&query_lower);

        // 3. 实体锚点抽取 (人名、机构、项目名)
        let entity_anchor = Self::resolve_entity(&trimmed);

        // 4. 抽取核心检索词并剔除口语停用短语
        let keywords = Self::extract_keywords(trimmed);

        KbSearchIntent {
            raw_query: trimmed.to_string(),
            keywords,
            time_constraint,
            doc_type,
            entity_anchor,
        }
    }

    fn resolve_time(query: &str) -> Option<TimeConstraint> {
        let now = Local::now();
        let current_year = now.year();

        for y in (2015..=current_year + 1).rev() {
            let yr_str = format!("{}年", y);
            let yr_num = format!("{}", y);
            if query.contains(&yr_str) || query.contains(&yr_num) {
                for m in 1..=12 {
                    if query.contains(&format!("{}月", m)) {
                        return Some(TimeConstraint::Month(y, m));
                    }
                }
                return Some(TimeConstraint::Year(y));
            }
        }

        if query.contains("今天") || query.contains("today") {
            return Some(TimeConstraint::RecentDays(1));
        }
        if query.contains("昨天") || query.contains("yesterday") {
            return Some(TimeConstraint::RecentDays(2));
        }
        if query.contains("这周") || query.contains("本周") {
            return Some(TimeConstraint::RecentDays(7));
        }
        if query.contains("上周") {
            return Some(TimeConstraint::RecentDays(14));
        }
        if query.contains("最近") || query.contains("近期") {
            return Some(TimeConstraint::RecentDays(30));
        }

        None
    }

    fn resolve_doc_type(query: &str) -> Option<String> {
        let candidates = [
            ("PDF文档", &["pdf", "扫描件"][..]),
            ("Word文档", &["word", "docx", "doc", "合同", "文书"][..]),
            ("Excel表格", &["excel", "xlsx", "xls", "表格", "报表", "数据表", "清单"][..]),
            ("PPT幻灯片", &["ppt", "pptx", "演示", "幻灯片", "汇报", "讲义"][..]),
            ("代码脚本", &["代码", "脚本", "源码", "python", "rust", "js", "ts", "sql"][..]),
            ("Markdown笔记", &["markdown", "md", "笔记", "备忘", "文档"][..]),
        ];

        for (type_name, triggers) in candidates {
            for &trigger in triggers {
                if query.contains(trigger) {
                    return Some(type_name.to_string());
                }
            }
        }

        None
    }

    fn resolve_entity(query: &str) -> Option<String> {
        // 模式识别：查找《书名号》或引号中的核心实体
        if let Some(start) = query.find('《') {
            if let Some(end) = query[start..].find('》') {
                let inside = &query[start + '《'.len_utf8()..start + end];
                if !inside.trim().is_empty() {
                    return Some(inside.trim().to_string());
                }
            }
        }
        if let Some(start) = query.find('“') {
            if let Some(end) = query[start..].find('”') {
                let inside = &query[start + '“'.len_utf8()..start + end];
                if !inside.trim().is_empty() {
                    return Some(inside.trim().to_string());
                }
            }
        }

        // 识别常见的“关于XX”、“关于XX的”
        if let Some(pos) = query.find("关于") {
            let after = &query[pos + "关于".len()..];
            let entity: String = after
                .chars()
                .take_while(|c| *c != '的' && *c != '在' && *c != '和' && !c.is_whitespace() && *c != '，' && *c != ',')
                .collect();
            if entity.chars().count() >= 2 && entity.chars().count() <= 12 {
                return Some(entity);
            }
        }

        None
    }

    fn extract_keywords(raw: &str) -> Vec<String> {
        let stop_phrases = [
            "帮我找找", "帮我找一下", "找一下", "搜索一下", "查询一下",
            "我想看", "有没有关于", "有哪些关于", "列出", "相关的",
            "文件", "文档", "资料", "请问", "请列出"
        ];

        let mut cleaned = raw.to_string();
        for &stop in &stop_phrases {
            cleaned = cleaned.replace(stop, " ");
        }

        cleaned
            .split_whitespace()
            .filter(|w| w.chars().count() >= 2)
            .map(|s| s.to_string())
            .collect()
    }
}
