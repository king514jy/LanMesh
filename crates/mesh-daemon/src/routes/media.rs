use crate::state::DaemonState;
use axum::{extract::State, response::Json};
use mesh_core::media::cleaner::MediaNameCleaner;
use mesh_core::media::save_poster_as_thumbnail;
use mesh_core::MeshDatabase;
use mesh_protocol::rest::{
    ApiResponse, ApplyPosterReq, MediaPosterCandidate, SearchPosterReq, SearchPosterResponse,
    TmdbConfigDto,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{info, warn};

pub async fn get_tmdb_config_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<TmdbConfigDto>> {
    let conn = state.read_conn.lock().unwrap();
    let api_key = MeshDatabase::get_setting(&conn, "tmdb_api_key")
        .ok()
        .flatten()
        .unwrap_or_default();
    let base_url = MeshDatabase::get_setting(&conn, "tmdb_base_url")
        .ok()
        .flatten();

    Json(ApiResponse::ok(TmdbConfigDto {
        has_key: !api_key.trim().is_empty(),
        api_key,
        base_url,
    }))
}

pub async fn set_tmdb_config_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<TmdbConfigDto>,
) -> Json<ApiResponse<bool>> {
    let conn = state.conn.lock().unwrap();
    let _ = MeshDatabase::set_setting(&conn, "tmdb_api_key", payload.api_key.trim());
    if let Some(ref base) = payload.base_url {
        let trimmed = base.trim();
        let val = if trimmed.is_empty() {
            "https://api.themoviedb.org"
        } else {
            trimmed
        };
        let _ = MeshDatabase::set_setting(&conn, "tmdb_base_url", val);
    }
    Json(ApiResponse::ok(true))
}

pub async fn search_poster_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<SearchPosterReq>,
) -> Json<ApiResponse<SearchPosterResponse>> {
    let p = PathBuf::from(&payload.file_path);
    let filename = p
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&payload.file_path);

    // 1. 清洗文件名提取核心片名与年代
    let cleaned = MediaNameCleaner::clean(filename);
    let query_title = payload
        .custom_query
        .as_deref()
        .unwrap_or(&cleaned.clean_title);
    let search_year = payload.custom_year.or(cleaned.year);

    println!(
        "\n================ [TMDB Poster Search] ================\n\
         📂 原始文件: \"{}\"\n\
         🎯 识别片名: \"{}\"\n\
         📅 识别年代: {:?}\n\
         📺 识别类型: {}\n\
         =======================================================",
        filename,
        query_title,
        search_year,
        if cleaned.is_tv { "电视剧/剧集" } else { "电影" }
    );
    info!(
        "[TMDB Search] File: \"{}\" => Cleaned Title: \"{}\", Year: {:?}, is_tv: {}",
        filename, query_title, search_year, cleaned.is_tv
    );

    // 2. 读取 TMDB 配置
    let (api_key, base_url) = {
        let conn = state.read_conn.lock().unwrap();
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
        return Json(ApiResponse {
            success: false,
            code: 4001, // 4001: TMDB Key 未配置，通知前端弹窗
            message: "TMDB API Key 未配置，请先绑定个人免费 Key".to_string(),
            data: Some(SearchPosterResponse {
                cleaned_title: query_title.to_string(),
                cleaned_year: search_year,
                is_tv: cleaned.is_tv,
                candidates: Vec::new(),
            }),
        });
    }

    // 3. 请求 TMDB 搜索接口 (Multi 搜索兼顾电影与剧集)
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();

    let search_endpoint = format!("{}/3/search/multi", base_url.trim_end_matches('/'));
    let mut req = client
        .get(&search_endpoint)
        .query(&[
            ("query", query_title),
            ("language", "zh-CN"),
            ("include_adult", "false"),
        ]);

    let trimmed_key = api_key.trim();
    if trimmed_key.starts_with("ey") || trimmed_key.len() > 60 {
        // 自动兼容 TMDB v4 "API 读访问令牌" (Bearer Token)
        req = req.bearer_auth(trimmed_key);
    } else {
        // 标准 TMDB v3 "API 密钥" (32位十六进制字符串)
        req = req.query(&[("api_key", trimmed_key)]);
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            warn!("TMDB search request failed: {}", e);
            return Json(ApiResponse::err(500, format!("TMDB 请求失败: {}", e)));
        }
    };

    let tmdb_json: serde_json::Value = match resp.json().await {
        Ok(j) => j,
        Err(e) => {
            return Json(ApiResponse::err(500, format!("TMDB 结果解析失败: {}", e)));
        }
    };

    let mut candidates = Vec::new();
    if let Some(results) = tmdb_json.get("results").and_then(|r| r.as_array()) {
        for item in results {
            let media_type = item
                .get("media_type")
                .and_then(|v| v.as_str())
                .unwrap_or("movie");

            // 过滤人物 (person)
            if media_type != "movie" && media_type != "tv" {
                continue;
            }

            let poster_path = item
                .get("poster_path")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            // 过滤掉完全没有海报的项
            if poster_path.is_none() {
                continue;
            }

            let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
            let title = if media_type == "tv" {
                item.get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
            } else {
                item.get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
            };
            let original_title = if media_type == "tv" {
                item.get("original_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
            } else {
                item.get("original_title")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
            };

            let release_date = if media_type == "tv" {
                item.get("first_air_date")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
            } else {
                item.get("release_date")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
            };

            let release_year = release_date.split('-').next().map(|s| s.to_string());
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
                .map(|p| format!("https://image.tmdb.org/t/p/w500{}", p));

            candidates.push(MediaPosterCandidate {
                id,
                title: title.to_string(),
                original_title: original_title.to_string(),
                release_year,
                media_type: media_type.to_string(),
                poster_path,
                poster_url,
                overview,
                vote_average,
            });

            if candidates.len() >= 8 {
                break;
            }
        }
    }

    println!(
        "✅ [TMDB Search] 搜索成功，找到 {} 个候选海报",
        candidates.len()
    );
    for (i, c) in candidates.iter().enumerate() {
        println!(
            "   [{}] 《{}》 ({}) 评分: {:.1} 类型: {}",
            i + 1,
            c.title,
            c.release_year.as_deref().unwrap_or("未知年份"),
            c.vote_average,
            c.media_type
        );
    }

    Json(ApiResponse::ok(SearchPosterResponse {
        cleaned_title: query_title.to_string(),
        cleaned_year: search_year,
        is_tv: cleaned.is_tv,
        candidates,
    }))
}

pub async fn apply_poster_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ApplyPosterReq>,
) -> Json<ApiResponse<bool>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_default();

    // 1. 下载海报图片字节流
    let img_bytes = match client.get(&payload.poster_url).send().await {
        Ok(resp) => match resp.bytes().await {
            Ok(b) => b,
            Err(e) => return Json(ApiResponse::err(500, format!("海报下载中断: {}", e))),
        },
        Err(e) => return Json(ApiResponse::err(500, format!("海报请求失败: {}", e))),
    };

    let p = PathBuf::from(&payload.file_path);
    let thumb_dir = state.thumbnails.get_thumb_dir();

    // 2. 确定该文件的文件 hash (本地物理文件查 files 表，WebDAV/挂载文件查 mounted_files 表)
    let path_str = p.to_str().unwrap_or(&payload.file_path).to_string();
    let norm_mounted_path = if path_str.starts_with('/') {
        path_str.clone()
    } else {
        format!("/{}", path_str)
    };

    let file_hash = {
        let from_local: Option<String> = {
            let conn = state.content_read_conn.lock().unwrap();
            conn.query_row(
                "SELECT file_hash FROM files WHERE file_path = ?1 LIMIT 1",
                rusqlite::params![path_str],
                |r| r.get(0),
            )
            .ok()
        };
        from_local.or_else(|| {
            let conn = state.core_read_conn.lock().unwrap();
            conn.query_row(
                "SELECT virtual_hash FROM mounted_files WHERE relative_path = ?1 OR relative_path = ?2 LIMIT 1",
                rusqlite::params![path_str, norm_mounted_path],
                |r| r.get(0),
            )
            .ok()
        })
    };

    // 3. 核心保存与 WebP 转换 (转交 mesh_core 业务库)
    let p_clone = p.clone();
    let thumb_dir_clone = thumb_dir.clone();
    let save_res = tokio::task::spawn_blocking(move || {
        save_poster_as_thumbnail(
            &img_bytes,
            &p_clone,
            file_hash.as_deref(),
            &thumb_dir_clone,
            payload.save_to_folder,
        )
    })
    .await;

    let out_name = match save_res {
        Ok(Ok(name)) => name,
        Ok(Err(e)) => return Json(ApiResponse::err(500, format!("保存海报失败: {}", e))),
        Err(e) => return Json(ApiResponse::err(500, format!("内部线程错误: {:?}", e))),
    };

    // 4. 更新挂载表(核心库)与内容库关联及元数据入库
    let effective_hash = out_name
        .trim_end_matches(".webp")
        .trim_end_matches("_poster")
        .to_string();
    {
        let core_conn = state.core_conn.lock().unwrap();
        let _ = core_conn.execute(
            "UPDATE mounted_files SET thumbnail_file = ?1 WHERE relative_path = ?2 OR relative_path = ?3",
            rusqlite::params![out_name, path_str, norm_mounted_path],
        );
    }
    {
        let conn = mesh_core::lock_conn_safe(&state.content_conn);
        let _ = conn.execute(
            "UPDATE files SET thumbnail_file = ?1 WHERE file_path = ?2",
            rusqlite::params![out_name, path_str],
        );

        // 持久化存储电影元数据
        let title_str = payload.title.clone().unwrap_or_else(|| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("未知影片")
                .to_string()
        });

        let meta_dto = mesh_protocol::rest::MovieMetadataDto {
            file_hash: effective_hash,
            tmdb_id: payload.tmdb_id,
            title: title_str,
            original_title: payload.original_title.clone(),
            release_year: payload.year.clone(),
            release_date: None,
            overview: payload.overview.clone(),
            vote_average: payload.vote_average,
            directors: None,
            actors: None,
            genres: None,
            runtime_minutes: None,
            poster_file: Some(out_name.clone()),
            poster_url: Some(format!("/static/thumbnails/{}", out_name)),
            updated_at: chrono::Utc::now().timestamp_millis(),
        };

        if let Err(e) = MeshDatabase::upsert_movie_metadata(&conn, &meta_dto) {
            warn!("Failed to upsert movie metadata: {:?}", e);
        }
    }

    info!("Applied poster successfully for {}", payload.file_path);
    Json(ApiResponse::ok(true))
}

#[derive(Debug, serde::Deserialize)]
pub struct GetMovieDetailsReq {
    pub file_path: Option<String>,
    pub file_hash: Option<String>,
}

pub async fn get_movie_details_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<GetMovieDetailsReq>,
) -> Json<ApiResponse<Option<mesh_protocol::rest::MovieMetadataDto>>> {
    let target_hash = if let Some(ref h) = payload.file_hash {
        if !h.trim().is_empty() {
            Some(h.clone())
        } else {
            None
        }
    } else {
        None
    };

    let hash_to_query = match target_hash {
        Some(h) => Some(h),
        None => {
            if let Some(ref path_str) = payload.file_path {
                let norm_mounted = if path_str.starts_with('/') {
                    path_str.clone()
                } else {
                    format!("/{}", path_str)
                };

                // Scope A: 先查内容库 files（不嵌套核心库锁）
                let (from_local_hash, from_local_thumb): (Option<String>, Option<String>) = {
                    let conn = state.content_read_conn.lock().unwrap();
                    let h = conn
                        .query_row(
                            "SELECT file_hash FROM files WHERE file_path = ?1 LIMIT 1",
                            rusqlite::params![path_str],
                            |r| r.get(0),
                        )
                        .ok();
                    let t = if h.is_none() {
                        conn.query_row(
                            "SELECT thumbnail_file FROM files WHERE file_path = ?1 LIMIT 1",
                            rusqlite::params![path_str],
                            |r| r.get(0),
                        )
                        .ok()
                    } else {
                        None
                    };
                    (h, t)
                };

                if from_local_hash.is_some() {
                    from_local_hash
                } else {
                    // Scope B: 再查核心库 mounted_files
                    let from_mounted: Option<String> = {
                        let core_conn = state.core_read_conn.lock().unwrap();
                        core_conn
                            .query_row(
                                "SELECT virtual_hash FROM mounted_files WHERE relative_path = ?1 OR relative_path = ?2 LIMIT 1",
                                rusqlite::params![path_str, norm_mounted],
                                |r| r.get(0),
                            )
                            .ok()
                            .or_else(|| {
                                core_conn
                                    .query_row(
                                        "SELECT thumbnail_file FROM mounted_files WHERE relative_path = ?1 OR relative_path = ?2 LIMIT 1",
                                        rusqlite::params![path_str, norm_mounted],
                                        |r| r.get::<_, String>(0),
                                    )
                                    .ok()
                                    .map(|t| t.trim_end_matches(".webp").to_string())
                            })
                    };
                    from_mounted.or_else(|| from_local_thumb.map(|t| t.trim_end_matches(".webp").to_string()))
                }
            } else {
                None
            }
        }
    };

    // Scope C: 查询电影详情（单锁）
    let res = if let Some(h) = hash_to_query {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::get_movie_metadata(&conn, &h).unwrap_or(None)
    } else {
        None
    };

    Json(ApiResponse::ok(res))
}

#[derive(Debug, serde::Deserialize)]
pub struct BatchAutoPosterReq {
    pub file_paths: Vec<String>,
}

pub async fn batch_auto_poster_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<BatchAutoPosterReq>,
) -> Json<ApiResponse<usize>> {
    let thumb_dir = state.thumbnails.get_thumb_dir();

    // Pass 1: 查内容库 files.file_hash
    let mut resolved: Vec<(String, String, Option<String>)> = Vec::with_capacity(payload.file_paths.len());
    {
        let conn = state.content_read_conn.lock().unwrap();
        for path in payload.file_paths {
            let norm_mounted_path = if path.starts_with('/') {
                path.clone()
            } else {
                format!("/{}", path)
            };
            let file_hash: Option<String> = conn
                .query_row(
                    "SELECT file_hash FROM files WHERE file_path = ?1 LIMIT 1",
                    rusqlite::params![path],
                    |r| r.get(0),
                )
                .ok();
            resolved.push((path, norm_mounted_path, file_hash));
        }
    }

    // Pass 2: 对未在本地 files 命中的路径，查核心库 mounted_files.virtual_hash
    if resolved.iter().any(|(_, _, h)| h.is_none()) {
        let core_conn = state.core_read_conn.lock().unwrap();
        for (path, norm_mounted_path, file_hash) in resolved.iter_mut() {
            if file_hash.is_none() {
                *file_hash = core_conn
                    .query_row(
                        "SELECT virtual_hash FROM mounted_files WHERE relative_path = ?1 OR relative_path = ?2 LIMIT 1",
                        rusqlite::params![path.as_str(), norm_mounted_path.as_str()],
                        |r| r.get(0),
                    )
                    .ok();
            }
        }
    }

    // Pass 3: 查内容库 movie_metadata，过滤出尚无有效海报的视频文件
    let jobs: Vec<crate::movie_worker::MovieEnrichJob> = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut list = Vec::new();
        for (path, _, file_hash) in resolved {
            let mut has_valid_poster = false;
            if let Some(ref h) = file_hash {
                let poster_file: Option<String> = conn
                    .query_row(
                        "SELECT poster_file FROM movie_metadata WHERE file_hash = ?1 LIMIT 1",
                        rusqlite::params![h],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten();

                if let Some(ref pf) = poster_file {
                    if !pf.trim().is_empty() && thumb_dir.join(pf).exists() {
                        has_valid_poster = true;
                    }
                }
            }

            if !has_valid_poster {
                list.push(crate::movie_worker::MovieEnrichJob {
                    file_path: path,
                    virtual_hash: file_hash,
                });
            }
        }
        list
    };

    let count = jobs.len();
    if count > 0 {
        if let Some(worker) = state.movie_worker.get() {
            worker.enqueue_jobs(jobs).await;
        }
    }

    Json(ApiResponse::ok(count))
}
