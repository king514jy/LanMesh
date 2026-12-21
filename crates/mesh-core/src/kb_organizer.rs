use anyhow::Result;
use rusqlite::{params, Connection};
use crate::db::MeshDatabase;
use crate::db_kb::{
    KbDigestDto, KbOverviewDto, KbTopicDto,
};

/// 知识库组织与认知全景引擎 (负责语义主题聚类、实体超边聚合与 AI 宏观简报生成)
pub struct KbOrganizer;

struct TopicDefinition {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    icon: &'static str,
    summary: &'static str,
    keywords: &'static [&'static str],
}

const PRESET_TOPICS: &[TopicDefinition] = &[
    TopicDefinition {
        id: "topic_tech_architecture",
        name: "系统技术与分布式架构",
        category: "tech",
        icon: "cpu",
        summary: "聚合网格通信、分布式节点、底层算法、接口协议与核心开发技术规范。",
        keywords: &["架构", "网格", "分布式", "协议", "算法", "接口", "代码", "开发", "api", "设计", "daemon", "core", "rust", "tauri", "ts", "json", "md"],
    },
    TopicDefinition {
        id: "topic_business_contracts",
        name: "商务法务与合作协议",
        category: "business",
        icon: "file-text",
        summary: "聚合采购合同、保密协议(NDA)、服务条款、供应商对接与商业合作文书。",
        keywords: &["合同", "协议", "采购", "甲方", "乙方", "条款", "签约", "保密", "nda", "法务", "合作", "商业", "报价"],
    },
    TopicDefinition {
        id: "topic_finance_reports",
        name: "财务审计与数据资产",
        category: "finance",
        icon: "bar-chart-2",
        summary: "聚合财务对账、报销凭证、资产清单、预算规划与季度财务汇总。",
        keywords: &["财务", "报表", "报销", "发票", "预算", "营收", "审计", "资产", "成本", "清单", "xlsx", "xls", "csv"],
    },
    TopicDefinition {
        id: "topic_work_planning",
        name: "工作规划与会议纪要",
        category: "planning",
        icon: "calendar",
        summary: "聚合团队周报、里程碑总结、季度战略规划与跨部门会议决议。",
        keywords: &["会议", "纪要", "周报", "月报", "总结", "规划", "日程", "进度", "评估", "计划", "汇报", "讨论", "复盘"],
    },
    TopicDefinition {
        id: "topic_general_archives",
        name: "综合档案与知识备忘",
        category: "general",
        icon: "folder",
        summary: "聚合日常个人备忘、操作指南、参考资料与综合文档资产。",
        keywords: &["文档", "资料", "手册", "说明", "备忘", "指南", "笔记", "readme"],
    },
];

impl KbOrganizer {
    /// 执行全量知识库聚类与组织 (单连接兼容接口)
    pub fn organize(conn: &Connection) -> Result<()> {
        Self::organize_with_read_conn(conn, conn)
    }

    /// 双连接读写分离架构：使用只读连接执行全量文档扫描与特征比对，极速事务内一次性写入主题成员与全局简报
    pub fn organize_with_read_conn(read_conn: &Connection, write_conn: &Connection) -> Result<()> {
        let docs = MeshDatabase::list_all_kb_document_summaries(read_conn)?;
        Self::organize_from_summaries(docs, write_conn)
    }

    /// 严格分离读锁与写锁生命周期：先短时持有读锁拉取摘要并立即释放，无锁完成内存聚类，再短时持有写锁落库。
    /// 彻底杜绝“拿着 content_read_conn 读锁死等 content_conn 写锁”导致的全局只读查询雪崩阻塞。
    pub fn organize_with_mutexes(
        read_conn: &std::sync::Arc<std::sync::Mutex<Connection>>,
        write_conn: &std::sync::Arc<std::sync::Mutex<Connection>>,
    ) -> Result<()> {
        let docs = {
            let guard = read_conn
                .lock()
                .map_err(|e| anyhow::anyhow!("read_conn lock poisoned: {}", e))?;
            MeshDatabase::list_all_kb_document_summaries(&guard)?
        };
        if docs.is_empty() {
            return Ok(());
        }

        let topic_matched_docs = Self::cluster_summaries(&docs);

        let guard = write_conn
            .lock()
            .map_err(|e| anyhow::anyhow!("write_conn lock poisoned: {}", e))?;
        Self::persist_clusters(&guard, &topic_matched_docs)
    }

    fn organize_from_summaries(
        docs: Vec<(String, String, String, String, usize)>,
        write_conn: &Connection,
    ) -> Result<()> {
        if docs.is_empty() {
            return Ok(());
        }
        let topic_matched_docs = Self::cluster_summaries(&docs);
        Self::persist_clusters(write_conn, &topic_matched_docs)
    }

    fn cluster_summaries(
        docs: &[(String, String, String, String, usize)],
    ) -> Vec<(usize, Vec<(String, f64)>)> {
        // 统计每个主题命中的文档 (完全在内存中无锁完成)
        let mut topic_matched_docs: Vec<(usize, Vec<(String, f64)>)> =
            vec![(0, Vec::new()); PRESET_TOPICS.len()];

        for (hash, title, format, preview, _) in docs {
            let combined = format!(
                "{} {} {}",
                title.to_lowercase(),
                format.to_lowercase(),
                preview.to_lowercase()
            );
            let mut best_topic_idx = PRESET_TOPICS.len() - 1; // 默认归入 "综合档案"
            let mut highest_score: f64 = 0.0;

            for (idx, topic) in PRESET_TOPICS.iter().enumerate() {
                let mut score = 0.0;
                for &kw in topic.keywords {
                    if combined.contains(kw) {
                        score += 1.0;
                    }
                }
                if score > highest_score {
                    highest_score = score;
                    best_topic_idx = idx;
                }
            }

            topic_matched_docs[best_topic_idx]
                .1
                .push((hash.clone(), highest_score.max(1.0)));
        }

        topic_matched_docs
    }

    fn persist_clusters(
        write_conn: &Connection,
        topic_matched_docs: &[(usize, Vec<(String, f64)>)],
    ) -> Result<()> {
        // 清空历史关联并写入最新主题统计 (短事务内批量处理，防多并发锁冲突与 fsync 慢死)
        write_conn.execute("BEGIN IMMEDIATE", [])?;

        let tx_res: Result<()> = (|| {
            write_conn.execute("DELETE FROM kb_topic_members", [])?;

            let mut insert_stmt = write_conn.prepare(
                "INSERT OR REPLACE INTO kb_topic_members (topic_id, file_hash, relevance_score) VALUES (?1, ?2, ?3)",
            )?;

            for (idx, topic) in PRESET_TOPICS.iter().enumerate() {
                let members = &topic_matched_docs[idx].1;
                let doc_count = members.len();

                // 保存主题信息
                MeshDatabase::upsert_topic(
                    write_conn,
                    topic.id,
                    topic.name,
                    topic.category,
                    topic.summary,
                    topic.icon,
                    doc_count,
                )?;

                // 批量写入文档成员关系
                for (fhash, score) in members {
                    insert_stmt.execute(params![topic.id, fhash, *score])?;
                }
            }
            Ok(())
        })();

        if let Err(e) = tx_res {
            let _ = write_conn.execute("ROLLBACK", []);
            return Err(e);
        }

        write_conn.execute("COMMIT", [])?;

        // 重新生成全局 AI 宏观简报
        Self::generate_and_save_digest(write_conn)?;

        Ok(())
    }

    /// 在内存中组装 AI 宏观知识简报 (不写数据库，支持只读连接)
    pub fn generate_digest_in_memory(conn: &Connection) -> Result<KbDigestDto> {
        let stats = MeshDatabase::get_kb_stats(conn)?;
        let topics = MeshDatabase::list_topics(conn)?;

        // 筛选有文档归属的主题
        let active_topics: Vec<&KbTopicDto> = topics.iter().filter(|t| t.doc_count > 0).collect();
        let top_topic_names: Vec<String> = active_topics.iter().map(|t| t.name.clone()).collect();

        // 获取高频超边实体
        let top_entities_raw = MeshDatabase::get_top_hyperedges(conn, 6).unwrap_or_default();
        let top_entity_names: Vec<String> = top_entities_raw.iter().map(|e| e.edge_name.clone()).collect();

        let now = chrono::Utc::now().timestamp_millis();

        // 构造通俗易懂的宏观概览文本
        let summary_text = if stats.total_documents == 0 {
            "本机知识库当前尚未收录任何文档。添加共享文件夹后，系统将自动读取文档并建立全文搜索。".to_string()
        } else {
            let primary_topic = active_topics.first().map(|t| t.name.as_str()).unwrap_or("综合分类");
            let topic_count = active_topics.len();

            format!(
                "本机已收录并整理 {} 篇文档（累计约 {} 万字）。内容主要涵盖「{}」等 {} 大类，已提取关键知识要点。文档已准备就绪，您可在上方直接搜索文档内容。",
                stats.total_documents,
                (stats.total_chars as f64 / 10000.0).round().max(0.1),
                primary_topic,
                topic_count
            )
        };

        Ok(KbDigestDto {
            summary_text,
            total_docs: stats.total_documents,
            total_chars: stats.total_chars,
            top_topics: top_topic_names,
            top_entities: top_entity_names,
            generated_at: now,
            is_ai_refined: false,
            refinement_model: None,
            has_available_model: false,
        })
    }

    /// 生成并持久化 AI 宏观知识简报 (Executive Knowledge Digest)
    pub fn generate_and_save_digest(conn: &Connection) -> Result<KbDigestDto> {
        let digest = Self::generate_digest_in_memory(conn)?;
        MeshDatabase::save_digest(conn, &digest)?;
        Ok(digest)
    }

    /// 组装“知识大厅”全景数据 (优先读已固化的宏观快照，毫秒级返回，彻底避免 3.5GB 物理全盘重扫)
    pub fn build_overview(conn: &Connection) -> Result<KbOverviewDto> {
        let mut digest = MeshDatabase::get_latest_digest(conn)?;
        let stats = if let Some(ref d) = digest {
            let total_hyperedges: i64 = conn
                .query_row("SELECT COUNT(*) FROM kb_hyperedges", [], |r| r.get(0))
                .unwrap_or(0);

            let (unorganized_docs, unorganized_images, unorganized_videos) =
                MeshDatabase::get_unorganized_counts(conn);

            crate::db_kb::KbStatsDto {
                total_documents: d.total_docs,
                total_chars: d.total_chars,
                total_hyperedges: total_hyperedges as usize,
                indexed_percentage: 1.0,
                unorganized_docs,
                unorganized_images,
                unorganized_videos,
            }
        } else {
            let s = MeshDatabase::get_kb_stats(conn)?;
            if s.total_documents > 0 {
                digest = Self::generate_digest_in_memory(conn).ok();
            }
            s
        };

        let topics = MeshDatabase::list_topics(conn)?;
        let top_entities = MeshDatabase::get_top_hyperedges(conn, 8).unwrap_or_default();
        let recent_timeline = MeshDatabase::list_timeline_items(conn, 200).unwrap_or_default();

        Ok(KbOverviewDto {
            digest,
            topics,
            top_entities,
            recent_timeline,
            stats,
        })
    }
}
