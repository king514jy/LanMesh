use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use anyhow::Result;
use mesh_core::{save_cover_as_thumbnail, MeshDatabase, MusicEnrichTask, ThumbnailGenerator};
use rusqlite::Connection;
use serde::Deserialize;
use tracing::{info, warn};

#[derive(Deserialize)]
struct ItunesSearchResult {
    #[serde(default)]
    results: Vec<ItunesTrackItem>,
}

#[derive(Deserialize)]
struct ItunesTrackItem {
    #[serde(rename = "artworkUrl100")]
    artwork_url_100: Option<String>,
}

#[derive(Deserialize)]
struct LrclibItem {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

pub struct MusicEnrichmentWorker;

impl MusicEnrichmentWorker {
    /// 启动 Rust 后台单 Worker 调度器 (严格单并发、串行限速、防封禁 Jitter、VIP 插队优先)
    pub fn start(
        conn: Arc<Mutex<Connection>>,
        thumbnails: Arc<ThumbnailGenerator>,
        ai_dispatcher: Arc<crate::ai_dispatcher::AiDispatcher>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            info!("Music enrichment single sequential worker started.");

            // 启动延迟 5 秒，等待局域网节点发现、网络与数据库初始化就绪，避免冷启动争抢锁与本地模型
            tokio::time::sleep(Duration::from_secs(5)).await;

            // 启动自愈：下沉至 spawn_blocking 并严格分离锁与磁盘 I/O，绝不在持有 content_conn 锁期间读磁盘封面
            let conn_init = conn.clone();
            let thumbs_init = thumbnails.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let thumb_dir = thumbs_init.get_thumb_dir();
                let (cover_rows, title_rows, online_cover_enabled) = {
                    let Ok(guard) = conn_init.lock() else {
                        return;
                    };
                    let online_cover = MeshDatabase::get_setting(&guard, "music_online_cover")
                        .unwrap_or(None)
                        .map(|v| v != "false")
                        .unwrap_or(true);
                    let online_lyrics = MeshDatabase::get_setting(&guard, "music_online_lyrics")
                        .unwrap_or(None)
                        .map(|v| v != "false")
                        .unwrap_or(true);
                    let _ = guard.execute(
                        "UPDATE music_enrich_tasks SET status = 'pending' WHERE status = 'processing'",
                        [],
                    );
                    if online_cover {
                        let _ = guard.execute(
                            "UPDATE music_enrich_tasks SET status = 'pending' WHERE status = 'done' AND needs_cover = 1",
                            [],
                        );
                    }
                    if online_lyrics {
                        let _ = guard.execute(
                            "UPDATE music_enrich_tasks SET status = 'pending' WHERE status = 'done' AND needs_lyrics = 1",
                            [],
                        );
                    }
                    let c_rows: Vec<(i64, String, String)> = guard
                        .prepare(
                            "SELECT m.id, m.file_hash, m.file_path
                             FROM music_enrich_tasks m
                             WHERE m.needs_cover = 1
                                OR EXISTS (
                                    SELECT 1 FROM files f
                                    WHERE f.file_hash = m.file_hash
                                      AND f.thumbnail_file IS NOT NULL
                                      AND f.thumbnail_file != ''
                                      AND f.thumbnail_file != 'none'
                                )",
                        )
                        .ok()
                        .map(|mut stmt| {
                            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                                .map(|it| it.filter_map(|r| r.ok()).collect())
                                .unwrap_or_default()
                        })
                        .unwrap_or_default();
                    let t_rows: Vec<(i64, String, String, String)> = guard
                        .prepare("SELECT id, file_name, artist, title FROM music_enrich_tasks")
                        .ok()
                        .map(|mut stmt| {
                            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                                .map(|it| it.filter_map(|r| r.ok()).collect())
                                .unwrap_or_default()
                        })
                        .unwrap_or_default();
                    (c_rows, t_rows, online_cover)
                };

                // 锁外完成物理缩略图检测与内嵌封面提取
                let mut extracted_covers: Vec<(i64, String, String)> = Vec::new();
                let mut missing_covers: Vec<(i64, String)> = Vec::new();
                for (tid, fhash, fpath) in cover_rows {
                    let thumb_file = thumb_dir.join(format!("{}.webp", fhash));
                    if !thumb_file.exists() {
                        let p = std::path::Path::new(&fpath);
                        let meta = mesh_core::extract_music_metadata(p);
                        if let Some(bytes) = meta.embedded_cover_bytes {
                            if let Ok(tname) = mesh_core::save_cover_as_thumbnail(&bytes, &fhash, &thumb_dir) {
                                extracted_covers.push((tid, fhash, tname));
                                continue;
                            }
                        }
                        missing_covers.push((tid, fhash));
                    }
                }

                let mut sanitized_titles: Vec<(i64, String, String)> = Vec::new();
                for (tid, fname, art, tit) in title_rows {
                    if tit.contains('-') || tit.contains('—') || tit == "母带" || art.is_empty() {
                        let (c_art, c_tit) = mesh_core::sanitize_music_title(&fname);
                        let new_art = if !c_art.is_empty() { c_art } else { art };
                        let new_tit = if !c_tit.is_empty() { c_tit } else { tit };
                        sanitized_titles.push((tid, new_art, new_tit));
                    }
                }

                if !extracted_covers.is_empty() || !missing_covers.is_empty() || !sanitized_titles.is_empty() {
                    if let Ok(guard) = conn_init.lock() {
                        let _ = guard.execute_batch("BEGIN IMMEDIATE;");
                        for (tid, fhash, tname) in extracted_covers {
                            let _ = guard.execute(
                                "UPDATE files SET thumbnail_file = ?1 WHERE file_hash = ?2",
                                rusqlite::params![tname, fhash],
                            );
                            let _ = guard.execute(
                                "UPDATE music_enrich_tasks SET needs_cover = 0 WHERE id = ?1",
                                rusqlite::params![tid],
                            );
                        }
                        for (tid, fhash) in missing_covers {
                            if online_cover_enabled {
                                let _ = guard.execute(
                                    "UPDATE music_enrich_tasks SET needs_cover = 1, status = 'pending' WHERE id = ?1",
                                    rusqlite::params![tid],
                                );
                            } else {
                                let _ = guard.execute(
                                    "UPDATE music_enrich_tasks SET needs_cover = 1 WHERE id = ?1",
                                    rusqlite::params![tid],
                                );
                            }
                            let _ = guard.execute(
                                "UPDATE files SET thumbnail_file = NULL WHERE file_hash = ?1 AND thumbnail_file != 'none'",
                                rusqlite::params![fhash],
                            );
                        }
                        for (tid, new_art, new_tit) in sanitized_titles {
                            let _ = guard.execute(
                                "UPDATE music_enrich_tasks SET artist = ?1, title = ?2 WHERE id = ?3",
                                rusqlite::params![new_art, new_tit, tid],
                            );
                        }
                        let _ = guard.execute_batch("COMMIT;");
                    }
                }
            })
            .await;

            let client = reqwest::Client::builder()
                .user_agent("LanMesh/0.1.0 (Desktop P2P Client; https://github.com/lanmesh)")
                .timeout(Duration::from_secs(12))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());

            let mut loop_counter: u64 = 0;

            loop {
                loop_counter = loop_counter.wrapping_add(1);

                // 1. 从 SQLite 待处理表中拉取队首任务 (ORDER BY priority DESC, id ASC LIMIT 1)
                let next_task: Option<MusicEnrichTask> = if let Ok(guard) = conn.lock() {
                    MeshDatabase::fetch_next_pending_music_task(&guard).unwrap_or(None)
                } else {
                    None
                };

                // 若当前队列为空，静默休眠 3 秒后继续轮询
                let Some(task) = next_task else {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                };

                let mut current_task = task;

                // 若任务中的歌名仍带有连字符或未清洗，先用最新清洗规则修正
                if current_task.title.contains('-') || current_task.title.contains('—') || current_task.title == "母带" || current_task.artist.is_empty() {
                    let (c_art, c_tit) = mesh_core::sanitize_music_title(&current_task.file_name);
                    if !c_tit.is_empty() {
                        current_task.title = c_tit;
                    }
                    if !c_art.is_empty() {
                        current_task.artist = c_art;
                    }
                    if let Ok(guard) = conn.lock() {
                        let _ = guard.execute(
                            "UPDATE music_enrich_tasks SET title = ?1, artist = ?2 WHERE id = ?3",
                            rusqlite::params![current_task.title, current_task.artist, current_task.id],
                        );
                    }
                }

                // 2. 标记任务为 processing
                if let Ok(guard) = conn.lock() {
                    let _ = MeshDatabase::update_music_task_status(&guard, current_task.id, "processing", None);
                }

                // 3. 读取用户全局音乐设置开关 (默认均开启自动匹配封面与歌词)
                let (online_cover_enabled, online_lyrics_enabled) = if let Ok(guard) = conn.lock() {
                    let cover = MeshDatabase::get_setting(&guard, "music_online_cover")
                        .unwrap_or(None)
                        .map(|v| v != "false")
                        .unwrap_or(true);
                    let lyrics = MeshDatabase::get_setting(&guard, "music_online_lyrics")
                        .unwrap_or(None)
                        .map(|v| v != "false")
                        .unwrap_or(true);
                    (cover, lyrics)
                } else {
                    (true, true)
                };

                // Tier 3: 若规则未能确定歌手且配置了 AI，通过全局 AiDispatcher (Priority 0 低优排队) 执行语义切分
                if current_task.artist.is_empty() {
                    let ai_req = mesh_protocol::rest::AiExecuteRequest {
                        slot_id: Some("music_ner".to_string()),
                        provider_id: None,
                        model_name: None,
                        prompt: format!(
                            "请分析以下音乐文件名，提取真实的歌曲名(title)和歌手(artist)。仅输出严格合规的JSON：{{\"title\": \"...\", \"artist\": \"...\"}}，不要附加任何其他字符或解释说明：\n{}",
                            current_task.file_name
                        ),
                        system_prompt: Some("You are an expert music metadata extractor. Output strictly JSON with keys 'title' and 'artist'.".to_string()),
                        priority: 0, // 后台低优排队，绝不影响前台交互与电脑响应
                        temperature: Some(0.1),
                        max_tokens: Some(100),
                    };

                    if let Ok(ai_res) = ai_dispatcher.execute(ai_req).await {
                        if ai_res.success {
                            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&ai_res.output_text) {
                                if let (Some(t), Some(a)) = (
                                    parsed.get("title").and_then(|v| v.as_str()),
                                    parsed.get("artist").and_then(|v| v.as_str()),
                                ) {
                                    if !t.trim().is_empty() {
                                        current_task.title = t.trim().to_string();
                                    }
                                    if !a.trim().is_empty() {
                                        current_task.artist = a.trim().to_string();
                                    }
                                    // 回填 SQLite 中的任务与元数据
                                    if let Ok(guard) = conn.lock() {
                                        let _ = guard.execute(
                                            "UPDATE music_enrich_tasks SET title = ?1, artist = ?2 WHERE id = ?3",
                                            rusqlite::params![current_task.title, current_task.artist, current_task.id],
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                let mut failed_err: Option<String> = None;
                let mut rate_limited = false;

                // 4. Step A: 封面海报网络搜索与缓存落库
                if current_task.needs_cover && online_cover_enabled {
                    match search_and_save_cover(&client, &current_task, &thumbnails, &conn).await {
                        Ok(saved) => {
                            if saved {
                                info!(
                                    "Successfully retrieved online album cover for: {} - {}",
                                    current_task.artist, current_task.title
                                );
                            } else if let Ok(guard) = conn.lock() {
                                // 若网络检索确认无海报，标记 thumbnail_file 为 'none' 防止前端目录进度无限卡死
                                let _ = guard.execute(
                                    "UPDATE files SET thumbnail_file = 'none' WHERE file_hash = ?1 AND (thumbnail_file IS NULL OR thumbnail_file = '')",
                                    rusqlite::params![current_task.file_hash],
                                );
                            }
                            if let Ok(guard) = conn.lock() {
                                let _ = guard.execute(
                                    "UPDATE music_enrich_tasks SET needs_cover = 0 WHERE id = ?1",
                                    rusqlite::params![current_task.id],
                                );
                            }
                        }
                        Err(e) => {
                            let err_str = e.to_string();
                            if err_str.contains("RATE_LIMIT_429") {
                                rate_limited = true;
                            }
                            warn!("Online cover retrieval failed for {}: {}", current_task.file_name, err_str);
                            failed_err = Some(err_str);
                        }
                    }

                    // 检索海报后进行极短的步间休眠
                    tokio::time::sleep(Duration::from_millis(800)).await;
                }

                // 5. Step B: 同步歌词网络匹配并写入音频同级 .lrc
                if current_task.needs_lyrics && online_lyrics_enabled && !rate_limited {
                    match search_and_save_lyrics(&client, &current_task).await {
                        Ok(saved) => {
                            if saved {
                                info!(
                                    "Successfully retrieved and saved .lrc lyrics for: {} - {}",
                                    current_task.artist, current_task.title
                                );
                            }
                            if let Ok(guard) = conn.lock() {
                                let _ = guard.execute(
                                    "UPDATE music_enrich_tasks SET needs_lyrics = 0 WHERE id = ?1",
                                    rusqlite::params![current_task.id],
                                );
                            }
                        }
                        Err(e) => {
                            let err_str = e.to_string();
                            if err_str.contains("RATE_LIMIT_429") {
                                rate_limited = true;
                            }
                            warn!("Online lyrics retrieval failed for {}: {}", current_task.file_name, err_str);
                            if failed_err.is_none() {
                                failed_err = Some(err_str);
                            }
                        }
                    }
                }

                // 6. Step C: 结项并持久化任务状态
                if let Ok(guard) = conn.lock() {
                    if let Some(err_msg) = failed_err {
                        let _ = MeshDatabase::update_music_task_status(&guard, current_task.id, "failed", Some(&err_msg));
                    } else {
                        let _ = MeshDatabase::mark_music_task_done(&guard, current_task.id);
                    }
                }

                // 7. 防封禁限速策略 (Rate Limiting & Backoff)
                if rate_limited {
                    warn!("Received HTTP 429 Too Many Requests from music API. Backing off for 45 seconds...");
                    tokio::time::sleep(Duration::from_secs(45)).await;
                } else {
                    // 每次任务间隔 1500ms ~ 2500ms 动态随机抖动，杜绝并发轰炸
                    let jitter_ms = 1500 + ((loop_counter.wrapping_mul(37) ^ (current_task.id as u64)) % 1000);
                    tokio::time::sleep(Duration::from_millis(jitter_ms)).await;
                }
            }
        })
    }
}

/// 将驼峰式英文标题拆词并剔除 Feat 后缀（如 "PrettyBoy" -> "Pretty Boy", "IMissYou" -> "I Miss You"）
fn normalize_search_title(raw: &str) -> String {
    let mut base = raw.trim().to_string();
    for marker in ["Feat.", "feat.", "Feat", "feat", "Ft.", "ft."] {
        if let Some(idx) = base.find(marker) {
            base = base[..idx].trim().to_string();
        }
    }
    let mut spaced = String::new();
    let chars: Vec<char> = base.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 {
            let prev = chars[i - 1];
            if (prev.is_ascii_lowercase() && c.is_ascii_uppercase())
                || (prev.is_ascii_uppercase()
                    && c.is_ascii_uppercase()
                    && i + 1 < chars.len()
                    && chars[i + 1].is_ascii_lowercase())
            {
                spaced.push(' ');
            }
        }
        spaced.push(c);
    }
    spaced.trim().to_string()
}

/// 构建多级候选搜索词列表（歌手+歌名 -> 纯歌名 -> 驼峰拆词歌名）
fn build_candidate_queries(artist: &str, title: &str) -> Vec<String> {
    let mut queries = Vec::new();
    let art = artist.trim();
    let tit = title.trim();
    let norm_tit = normalize_search_title(tit);

    if !art.is_empty() && !tit.is_empty() {
        queries.push(format!("{} {}", art, tit));
    }
    if !tit.is_empty() {
        let q = tit.to_string();
        if !queries.contains(&q) {
            queries.push(q);
        }
    }
    if !norm_tit.is_empty() && norm_tit != tit {
        if !art.is_empty() {
            let q1 = format!("{} {}", art, norm_tit);
            if !queries.contains(&q1) {
                queries.push(q1);
            }
        }
        if !queries.contains(&norm_tit) {
            queries.push(norm_tit);
        }
    }
    queries
}

/// 检索网络高清专辑海报并保存至缩略图目录缓存
async fn search_and_save_cover(
    client: &reqwest::Client,
    task: &MusicEnrichTask,
    thumbnails: &Arc<ThumbnailGenerator>,
    conn: &Arc<Mutex<Connection>>,
) -> Result<bool> {
    let mut queries = build_candidate_queries(&task.artist, &task.title);
    if !task.artist.trim().is_empty() {
        let art_only = task.artist.trim().to_string();
        if !queries.contains(&art_only) {
            queries.push(art_only);
        }
    }

    for query in queries {
        if query.trim().is_empty() {
            continue;
        }

        let resp = client
            .get("https://itunes.apple.com/search")
            .query(&[("term", query.as_str()), ("entity", "song"), ("limit", "1")])
            .send()
            .await?;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            anyhow::bail!("RATE_LIMIT_429");
        }

        if !resp.status().is_success() {
            continue;
        }

        let data: ItunesSearchResult = match resp.json().await {
            Ok(d) => d,
            Err(_) => continue,
        };

        if let Some(first) = data.results.first() {
            if let Some(art100) = &first.artwork_url_100 {
                let hd_url = art100.replace("100x100bb", "600x600bb");
                if let Ok(img_resp) = client.get(&hd_url).send().await {
                    if img_resp.status().is_success() {
                        let bytes = img_resp.bytes().await?;
                        let thumb_dir = thumbnails.get_thumb_dir();
                        let thumb_name = save_cover_as_thumbnail(&bytes, &task.file_hash, &thumb_dir)?;

                        // 回填至 files 表
                        if let Ok(guard) = conn.lock() {
                            let _ = guard.execute(
                                "UPDATE files SET thumbnail_file = ?1 WHERE file_hash = ?2",
                                rusqlite::params![thumb_name, task.file_hash],
                            );
                        }
                        return Ok(true);
                    }
                }
            }
        }
    }

    Ok(false)
}

/// 检索网络同步歌词并保存为音频同级 .lrc 文件
async fn search_and_save_lyrics(
    client: &reqwest::Client,
    task: &MusicEnrichTask,
) -> Result<bool> {
    let audio_path = PathBuf::from(&task.file_path);
    if !audio_path.exists() {
        return Ok(false);
    }

    let lrc_path = audio_path.with_extension("lrc");
    if lrc_path.exists() {
        return Ok(true);
    }

    let queries = build_candidate_queries(&task.artist, &task.title);

    for query in queries {
        if query.trim().is_empty() {
            continue;
        }

        let resp = client
            .get("https://lrclib.net/api/search")
            .query(&[("q", query.as_str())])
            .send()
            .await?;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            anyhow::bail!("RATE_LIMIT_429");
        }

        if !resp.status().is_success() {
            continue;
        }

        let list: Vec<LrclibItem> = match resp.json().await {
            Ok(l) => l,
            Err(_) => continue,
        };

        // 优先匹配带精确时间轴的 synced_lyrics
        for item in &list {
            if let Some(ref synced) = item.synced_lyrics {
                let trimmed = synced.trim();
                if !trimmed.is_empty() {
                    let _ = tokio::fs::write(&lrc_path, trimmed).await?;
                    return Ok(true);
                }
            }
        }

        // 次选降级匹配纯文本歌词 plain_lyrics
        for item in &list {
            if let Some(ref plain) = item.plain_lyrics {
                let trimmed = plain.trim();
                if !trimmed.is_empty() {
                    let _ = tokio::fs::write(&lrc_path, trimmed).await?;
                    return Ok(true);
                }
            }
        }
    }

    Ok(false)
}
