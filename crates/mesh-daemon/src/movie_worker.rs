use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};
use tracing::{info, warn};

use mesh_core::media::cleaner::MediaNameCleaner;
use mesh_core::media::save_poster_as_thumbnail;
use mesh_core::MeshDatabase;
use mesh_protocol::rest::{ActiveTaskInfo, MediaPosterCandidate, MovieMetadataDto};

use crate::state::DaemonState;

/// 单个电影海报与元数据全自动匹配作业
#[derive(Clone, Debug)]
pub struct MovieEnrichJob {
    pub file_path: String,
    pub virtual_hash: Option<String>,
}

/// 全局单队列内部共享状态（严格单总队列）
struct MovieQueueInner {
    queue: VecDeque<MovieEnrichJob>,
    enqueued_paths: HashSet<String>,
    total_jobs: AtomicUsize,
    completed_jobs: AtomicUsize,
    in_flight: AtomicUsize,
}

#[derive(Clone)]
pub struct MovieEnrichWorker {
    inner: Arc<Mutex<MovieQueueInner>>,
    notify: Arc<Notify>,
    state: Arc<DaemonState>,
}

impl MovieEnrichWorker {
    /// 启动常驻单 Worker 消费者调度器（单并发有序处理，防止 TMDB 限流及本地 AI 瞬时高负载）
    pub fn start(state: Arc<DaemonState>) -> Self {
        let inner = Arc::new(Mutex::new(MovieQueueInner {
            queue: VecDeque::new(),
            enqueued_paths: HashSet::new(),
            total_jobs: AtomicUsize::new(0),
            completed_jobs: AtomicUsize::new(0),
            in_flight: AtomicUsize::new(0),
        }));
        let notify = Arc::new(Notify::new());

        let worker = Self {
            inner,
            notify,
            state: state.clone(),
        };

        let worker_clone = worker.clone();
        tokio::spawn(async move {
            worker_clone.run_worker_loop().await;
        });

        info!("MovieEnrichWorker started in background.");
        worker
    }

    /// 生产者入口：追加批量文件到全局单总队列
    pub async fn enqueue_jobs(&self, jobs: Vec<MovieEnrichJob>) {
        if jobs.is_empty() {
            return;
        }

        let mut newly_added = 0;
        {
            let mut q = self.inner.lock().await;
            for job in jobs {
                if q.enqueued_paths.insert(job.file_path.clone()) {
                    q.queue.push_back(job);
                    newly_added += 1;
                }
            }
            if newly_added > 0 {
                q.total_jobs.fetch_add(newly_added, Ordering::SeqCst);
            }
        }

        if newly_added > 0 {
            self.sync_active_task().await;
            self.notify.notify_waiters();
        }
    }

    /// 常驻单消费循环
    async fn run_worker_loop(&self) {
        loop {
            let job_opt = {
                let mut q = self.inner.lock().await;
                if let Some(job) = q.queue.pop_front() {
                    q.in_flight.fetch_add(1, Ordering::SeqCst);
                    Some(job)
                } else {
                    None
                }
            };

            let job = match job_opt {
                Some(j) => j,
                None => {
                    self.notify.notified().await;
                    continue;
                }
            };

            self.process_job(&job).await;

            {
                let q = self.inner.lock().await;
                q.in_flight.fetch_sub(1, Ordering::SeqCst);
                q.completed_jobs.fetch_add(1, Ordering::SeqCst);
            }

            self.sync_active_task().await;

            // 礼貌限速 300ms，防止触发 TMDB 频率限制
            tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;
        }
    }

    /// 核心自治处理流程：规则/AI 片名清洗 -> TMDB 搜索 -> AI/首选过滤决策 -> 海报落库
    async fn process_job(&self, job: &MovieEnrichJob) {
        let p = PathBuf::from(&job.file_path);
        let filename = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&job.file_path)
            .to_string();

        // 1. 读取 TMDB 配置
        let (api_key, base_url) = {
            let conn = self.state.read_conn.lock().unwrap();
            let key = MeshDatabase::get_setting(&conn, "tmdb_api_key")
                .ok()
                .flatten()
                .unwrap_or_default();
            let base = MeshDatabase::get_setting(&conn, "tmdb_base_url")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "https://api.themoviedb.org".to_string());
            (key, base)
        };

        if api_key.trim().is_empty() {
            warn!("[MovieEnrichWorker] TMDB API Key not configured, skipping {}", filename);
            return;
        }

        // 1.1 前置防重校验：若该文件已拥有有效的官方海报，直接跳过，杜绝全量重复执行
        let thumb_dir = self.state.thumbnails.get_thumb_dir();
        let path_str = p.to_str().unwrap_or(&job.file_path).to_string();
        let norm_mounted_path = if path_str.starts_with('/') {
            path_str.clone()
        } else {
            format!("/{}", path_str)
        };

        let file_hash_probe = {
            let from_local: Option<String> = {
                let conn = self.state.content_read_conn.lock().unwrap();
                conn.query_row(
                    "SELECT file_hash FROM files WHERE file_path = ?1 LIMIT 1",
                    rusqlite::params![path_str],
                    |r| r.get(0),
                )
                .ok()
            };
            from_local
                .or_else(|| {
                    let conn = self.state.core_read_conn.lock().unwrap();
                    conn.query_row(
                        "SELECT virtual_hash FROM mounted_files WHERE relative_path = ?1 OR relative_path = ?2 LIMIT 1",
                        rusqlite::params![path_str, norm_mounted_path],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or(job.virtual_hash.clone())
        };

        if let Some(ref h) = file_hash_probe {
            let poster_file: Option<String> = {
                let conn = self.state.content_read_conn.lock().unwrap();
                conn.query_row(
                    "SELECT poster_file FROM movie_metadata WHERE file_hash = ?1 LIMIT 1",
                    rusqlite::params![h],
                    |r| r.get(0),
                )
                .ok()
                .flatten()
            };
            if let Some(ref pf) = poster_file {
                if !pf.trim().is_empty() && thumb_dir.join(pf).exists() {
                    info!("[MovieEnrichWorker] \"{}\" 已存在官方海报 ({})，自动跳过重复搜刮", filename, pf);
                    return;
                }
            }
        }

        // 2. 初始正则提取
        let cleaned = MediaNameCleaner::clean(&filename);
        let mut query_title = cleaned.clean_title;
        let mut query_year = cleaned.year;

        // 3. 检查是否有本地模型配置
        let has_ai = self.check_has_ai_model().await;

        // 4. 若有模型且片名较长或疑似异常，向 AI 预提炼
        if has_ai && (query_title.chars().count() > 14 || query_title.contains('_') || query_title.contains('-')) {
            if let Some((ai_title, ai_year)) = self.ask_ai_for_title(&filename).await {
                query_title = ai_title;
                if ai_year.is_some() {
                    query_year = ai_year;
                }
            }
        }

        // 5. 首次请求 TMDB
        let mut candidates = self
            .search_tmdb(&api_key, &base_url, &query_title, query_year)
            .await;

        // 若未搜到且有 AI 且尚未问过 AI，尝试向 AI 提炼重搜一次
        if candidates.is_empty() && has_ai {
            if let Some((ai_title, ai_year)) = self.ask_ai_for_title(&filename).await {
                candidates = self
                    .search_tmdb(&api_key, &base_url, &ai_title, ai_year)
                    .await;
            }
        }

        if candidates.is_empty() {
            info!("[MovieEnrichWorker] 未找到匹配影视条目: \"{}\"，自动跳过", filename);
            return;
        }

        // 6. 决策目标候选项
        let selected_candidate = if candidates.len() == 1 || !has_ai {
            // 没有模型或只有 1 项，自动选 [0]
            candidates.remove(0)
        } else {
            // 有本地模型且有多个候选：询问模型挑选最精准项
            let pick_idx = self
                .ask_ai_to_choose_candidate(&filename, &candidates)
                .await
                .unwrap_or(0);
            if pick_idx < candidates.len() {
                candidates.remove(pick_idx)
            } else {
                candidates.remove(0)
            }
        };

        // 7. 下载海报并保存落库
        let poster_url = match selected_candidate.poster_url {
            Some(ref u) if !u.is_empty() => u.clone(),
            _ => return,
        };

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_default();

        let img_bytes = match client.get(&poster_url).send().await {
            Ok(resp) => match resp.bytes().await {
                Ok(b) => b,
                Err(_) => return,
            },
            Err(_) => return,
        };

        let thumb_dir = self.state.thumbnails.get_thumb_dir();
        let path_str = p.to_str().unwrap_or(&job.file_path).to_string();
        let norm_mounted_path = if path_str.starts_with('/') {
            path_str.clone()
        } else {
            format!("/{}", path_str)
        };

        // 确定该文件已有的 virtual_hash 或 file_hash
        let file_hash = {
            let from_local: Option<String> = {
                let conn = self.state.content_read_conn.lock().unwrap();
                conn.query_row(
                    "SELECT file_hash FROM files WHERE file_path = ?1 LIMIT 1",
                    rusqlite::params![path_str],
                    |r| r.get(0),
                )
                .ok()
            };
            from_local
                .or_else(|| {
                    let conn = self.state.core_read_conn.lock().unwrap();
                    conn.query_row(
                        "SELECT virtual_hash FROM mounted_files WHERE relative_path = ?1 OR relative_path = ?2 LIMIT 1",
                        rusqlite::params![path_str, norm_mounted_path],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or(job.virtual_hash.clone())
        };

        let p_clone = p.clone();
        let thumb_dir_clone = thumb_dir.clone();
        let save_res = tokio::task::spawn_blocking(move || {
            save_poster_as_thumbnail(
                &img_bytes,
                &p_clone,
                file_hash.as_deref(),
                &thumb_dir_clone,
                true, // 默认在同级目录写回 poster.jpg
            )
        })
        .await;

        let out_name = match save_res {
            Ok(Ok(name)) => name,
            _ => return,
        };

        let effective_hash = out_name
            .trim_end_matches(".webp")
            .trim_end_matches("_poster")
            .to_string();

        // 8. 原子写入内容库与挂载缓存表（严格分库落盘）
        {
            let conn = self.state.core_conn.lock().unwrap();
            let _ = conn.execute(
                "UPDATE mounted_files SET thumbnail_file = ?1 WHERE relative_path = ?2 OR relative_path = ?3",
                rusqlite::params![out_name, path_str, norm_mounted_path],
            );
        }
        {
            let conn = self.state.content_conn.lock().unwrap();
            let _ = conn.execute(
                "UPDATE files SET thumbnail_file = ?1 WHERE file_path = ?2",
                rusqlite::params![out_name, path_str],
            );

            let meta_dto = MovieMetadataDto {
                file_hash: effective_hash,
                tmdb_id: Some(selected_candidate.id),
                title: selected_candidate.title.clone(),
                original_title: Some(selected_candidate.original_title.clone()),
                release_year: selected_candidate.release_year.clone(),
                release_date: None,
                overview: Some(selected_candidate.overview.clone()),
                vote_average: Some(selected_candidate.vote_average),
                directors: None,
                actors: None,
                genres: None,
                runtime_minutes: None,
                poster_file: Some(out_name.clone()),
                poster_url: Some(format!("/static/thumbnails/{}", out_name)),
                updated_at: chrono::Utc::now().timestamp_millis(),
            };

            let _ = MeshDatabase::upsert_movie_metadata(&conn, &meta_dto);
        }

        info!(
            "✅ [MovieEnrichWorker] 自动匹配成功: \"{}\" => 《{}》 ({})",
            filename,
            selected_candidate.title,
            selected_candidate.release_year.as_deref().unwrap_or("未知年份")
        );
    }

    /// 解析可用的 AI 模型目标（优先专用槽位，平滑降级至文档阅读、翻译等已配置槽位）
    async fn resolve_active_ai_target(&self) -> Option<(Option<String>, Option<String>, Option<String>)> {
        let conn = self.state.read_conn.lock().unwrap();
        if let Ok(slots) = MeshDatabase::list_ai_slot_bindings(&conn) {
            // 优先级 1: movie_ner 或 music_ner 专精提取
            if let Some(s) = slots
                .iter()
                .find(|s| (s.slot_id == "movie_ner" || s.slot_id == "music_ner") && !s.model_name.trim().is_empty())
            {
                return Some((Some(s.slot_id.clone()), Some(s.provider_id.clone()), Some(s.model_name.clone())));
            }
            // 优先级 2: doc_reading 或 translation 通用本地小模型 (如 qwen2.5)
            if let Some(s) = slots
                .iter()
                .find(|s| (s.slot_id == "doc_reading" || s.slot_id == "translation") && !s.model_name.trim().is_empty())
            {
                return Some((Some(s.slot_id.clone()), Some(s.provider_id.clone()), Some(s.model_name.clone())));
            }
            // 优先级 3: 任意配置了模型名称的非视觉槽位
            if let Some(s) = slots
                .iter()
                .find(|s| s.slot_id != "multimodal_vision" && !s.model_name.trim().is_empty())
            {
                return Some((Some(s.slot_id.clone()), Some(s.provider_id.clone()), Some(s.model_name.clone())));
            }
        }
        None
    }

    /// 检查是否有配置 AI 槽位
    async fn check_has_ai_model(&self) -> bool {
        self.resolve_active_ai_target().await.is_some()
    }

    /// 询问 AI 模型提炼准确片名与年份（兼容 3B/7B 本地小模型极简格式输出）
    async fn ask_ai_for_title(&self, filename: &str) -> Option<(String, Option<u32>)> {
        let (slot, provider, model) = self.resolve_active_ai_target().await?;
        let prompt = format!(
            "从电影视频文件名提取中文片名和年份。文件名：{}\n只输出格式：电影名,年份（例如：海洋奇缘,2016），若无年份则只输出电影名。不要输出任何解释！",
            filename
        );
        let req = mesh_protocol::rest::AiExecuteRequest {
            slot_id: slot,
            provider_id: provider,
            model_name: model,
            prompt,
            system_prompt: Some("你是一个电影片名提取工具。只输出提取到的电影中文名和年份，格式为：片名,年份，严禁输出任何其它多余文本。".to_string()),
            priority: 0,
            temperature: Some(0.1),
            max_tokens: Some(40),
        };

        if let Ok(resp) = self.state.ai_dispatcher.execute(req).await {
            if resp.success {
                let cleaned = crate::ai_dispatcher::clean_think_tags(&resp.output_text);
                let text = cleaned.trim().trim_matches(|c| c == '`' || c == '"' || c == '\'' || c == '\n');
                
                // 1. 优先尝试以逗号/换行切分解析 片名,年份
                let parts: Vec<&str> = text
                    .split(|c| c == ',' || c == '，' || c == '\n')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect();
                if let Some(first) = parts.first() {
                    let t = first.trim_matches(|c| c == '"' || c == '\'' || c == '《' || c == '》').trim().to_string();
                    let mut y: Option<u32> = None;
                    if parts.len() > 1 {
                        if let Ok(val) = parts[1].trim().parse::<u32>() {
                            if (1900..=2035).contains(&val) {
                                y = Some(val);
                            }
                        }
                    }
                    if !t.is_empty() && t.chars().count() < 30 {
                        info!("[MovieEnrichWorker] AI 智能提炼片名成功: \"{}\" -> \"{}\" (年份: {:?})", filename, t, y);
                        return Some((t, y));
                    }
                }

                // 2. 备用尝试解析可能输出的 JSON
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&cleaned) {
                    let title = v.get("title").and_then(|t| t.as_str()).map(|s| s.trim().to_string());
                    let year = v.get("year").and_then(|y| y.as_u64()).map(|u| u as u32);
                    if let Some(t) = title {
                        if !t.is_empty() {
                            info!("[MovieEnrichWorker] AI (JSON) 提炼片名成功: \"{}\" -> \"{}\" (年份: {:?})", filename, t, year);
                            return Some((t, year));
                        }
                    }
                }
            }
        }
        None
    }

    /// 当有多个 TMDB 候选条目时，请 AI 智能判定哪一项最契合
    async fn ask_ai_to_choose_candidate(&self, filename: &str, candidates: &[MediaPosterCandidate]) -> Option<usize> {
        let (slot, provider, model) = self.resolve_active_ai_target().await?;
        let mut list_desc = String::new();
        for (i, c) in candidates.iter().take(5).enumerate() {
            let desc_brief = if c.overview.chars().count() > 40 {
                format!("{}...", c.overview.chars().take(40).collect::<String>())
            } else {
                c.overview.clone()
            };
            list_desc.push_str(&format!(
                "[{}] 《{}》 ({}) 类型:{} 评分:{:.1} 简介:{}\n",
                i,
                c.title,
                c.release_year.as_deref().unwrap_or("未知年份"),
                c.media_type,
                c.vote_average,
                desc_brief
            ));
        }

        let prompt = format!(
            "原始文件名：\"{}\"\n候选影视列表：\n{}请挑选最匹配的一项序号（如 0 或 1）。只输出单个数字，严禁任何多余解释！",
            filename, list_desc
        );

        let req = mesh_protocol::rest::AiExecuteRequest {
            slot_id: slot,
            provider_id: provider,
            model_name: model,
            prompt,
            system_prompt: Some("你是一个电影条目匹配助手。从候选列表中挑出最符合文件名的那一项，只输出该项的序号数字（如 0），不要输出任何多余字符。".to_string()),
            priority: 0,
            temperature: Some(0.1),
            max_tokens: Some(15),
        };

        if let Ok(resp) = self.state.ai_dispatcher.execute(req).await {
            if resp.success {
                let cleaned = crate::ai_dispatcher::clean_think_tags(&resp.output_text);
                let trimmed = cleaned.trim().trim_matches(|c| c == '`' || c == '"' || c == '\'' || c == '[' || c == ']');
                // 1. 优先尝试直接提取首个出现的数字
                for ch in trimmed.chars() {
                    if let Some(digit) = ch.to_digit(10) {
                        let i = digit as usize;
                        if i < candidates.len() {
                            info!("[MovieEnrichWorker] AI 智能选择候选条目: [{}] 《{}》", i, candidates[i].title);
                            return Some(i);
                        }
                    }
                }
                // 2. 备用尝试解析 JSON
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&cleaned) {
                    if let Some(idx) = v.get("selected_index").and_then(|i| i.as_u64()) {
                        let i = idx as usize;
                        if i < candidates.len() {
                            info!("[MovieEnrichWorker] AI (JSON) 选择候选条目: [{}] 《{}》", i, candidates[i].title);
                            return Some(i);
                        }
                    }
                }
            }
        }
        None
    }

    /// 请求 TMDB 多源搜索
    async fn search_tmdb(
        &self,
        api_key: &str,
        base_url: &str,
        title: &str,
        year: Option<u32>,
    ) -> Vec<MediaPosterCandidate> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_default();

        let search_endpoint = format!("{}/3/search/multi", base_url.trim_end_matches('/'));
        let mut req = client
            .get(&search_endpoint)
            .query(&[
                ("query", title),
                ("language", "zh-CN"),
                ("include_adult", "false"),
            ]);

        let trimmed_key = api_key.trim();
        if trimmed_key.starts_with("ey") || trimmed_key.len() > 60 {
            req = req.bearer_auth(trimmed_key);
        } else {
            req = req.query(&[("api_key", trimmed_key)]);
        }

        if let Some(y) = year {
            req = req.query(&[("year", &y.to_string())]);
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };

        let tmdb_json: serde_json::Value = match resp.json().await {
            Ok(j) => j,
            Err(_) => return Vec::new(),
        };

        let mut list = Vec::new();
        if let Some(results) = tmdb_json.get("results").and_then(|r| r.as_array()) {
            for item in results {
                let media_type = item
                    .get("media_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("movie");

                if media_type != "movie" && media_type != "tv" {
                    continue;
                }

                let poster_path = item
                    .get("poster_path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());

                if poster_path.is_none() {
                    continue;
                }

                let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                let t = if media_type == "tv" {
                    item.get("name").and_then(|v| v.as_str()).unwrap_or(title)
                } else {
                    item.get("title").and_then(|v| v.as_str()).unwrap_or(title)
                };

                let original_title = if media_type == "tv" {
                    item.get("original_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(t)
                        .to_string()
                } else {
                    item.get("original_title")
                        .and_then(|v| v.as_str())
                        .unwrap_or(t)
                        .to_string()
                };

                let release_date = if media_type == "tv" {
                    item.get("first_air_date").and_then(|v| v.as_str())
                } else {
                    item.get("release_date").and_then(|v| v.as_str())
                };

                let release_year = release_date
                    .and_then(|d| d.split('-').next())
                    .map(|s| s.to_string());

                let overview = item
                    .get("overview")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();

                let vote_average = item
                    .get("vote_average")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);

                let poster_url = poster_path
                    .as_ref()
                    .map(|path| format!("https://image.tmdb.org/t/p/w500{}", path));

                list.push(MediaPosterCandidate {
                    id,
                    title: t.to_string(),
                    original_title,
                    release_year,
                    media_type: media_type.to_string(),
                    poster_path,
                    poster_url,
                    overview,
                    vote_average,
                });
            }
        }
        list
    }

    /// 同步更新全局 ActiveTask 状态（左下角任务栏平滑呈现）
    async fn sync_active_task(&self) {
        let (total, completed, in_flight, queue_len) = {
            let q = self.inner.lock().await;
            (
                q.total_jobs.load(Ordering::SeqCst),
                q.completed_jobs.load(Ordering::SeqCst),
                q.in_flight.load(Ordering::SeqCst),
                q.queue.len(),
            )
        };

        if total == 0 {
            return;
        }

        let is_all_done = queue_len == 0 && in_flight == 0 && completed >= total;
        let progress = if total > 0 {
            (completed as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };

        self.state.set_active_task(Some(ActiveTaskInfo {
            task_id: "movie_enrich_batch".to_string(),
            title: if is_all_done {
                "电影封面与影视信息匹配完成".to_string()
            } else {
                format!("智能匹配电影海报与信息 ({}/{})", completed, total)
            },
            progress,
            completed,
            total,
            status: if is_all_done {
                "completed".to_string()
            } else {
                "running".to_string()
            },
            updated_at: chrono::Utc::now().timestamp_millis(),
        }));

        if is_all_done {
            let inner_clone = self.inner.clone();
            let state_clone = self.state.clone();
            tokio::spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_secs(4)).await;
                let mut q = inner_clone.lock().await;
                if q.queue.is_empty() && q.in_flight.load(Ordering::SeqCst) == 0 {
                    q.total_jobs.store(0, Ordering::SeqCst);
                    q.completed_jobs.store(0, Ordering::SeqCst);
                    q.enqueued_paths.clear();
                    state_clone.set_active_task(None);
                }
            });
        }
    }
}
