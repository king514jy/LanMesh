use axum::{
    extract::{Multipart, Path as AxumPath, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Json, Response},
};
use base64::Engine;
use mesh_core::MeshDatabase;
use mesh_protocol::rest::ApiResponse;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

use crate::state::DaemonState;

struct CachedFaceCandidate {
    candidate_id: String,
    embedding: Vec<f32>,
    crop_jpeg: Vec<u8>,
}

static FACE_CANDIDATES: OnceLock<Mutex<VecDeque<CachedFaceCandidate>>> = OnceLock::new();
static GLOBAL_UI_FACE_ENGINE: OnceLock<Mutex<Option<mesh_core::face::FaceEngine>>> = OnceLock::new();

fn candidate_cache() -> &'static Mutex<VecDeque<CachedFaceCandidate>> {
    FACE_CANDIDATES.get_or_init(|| Mutex::new(VecDeque::with_capacity(64)))
}

fn with_face_engine<T, F>(f: F) -> anyhow::Result<T>
where
    F: FnOnce(&mut mesh_core::face::FaceEngine) -> anyhow::Result<T>,
{
    let lock = GLOBAL_UI_FACE_ENGINE.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().map_err(|_| anyhow::anyhow!("人脸识别引擎锁异常"))?;
    if guard.is_none() {
        if let Ok(env) = mesh_ocr::engine::get_shared_ort_environment() {
            mesh_core::face::set_shared_ort_environment(env);
        }
        *guard = Some(mesh_core::face::FaceEngine::try_init()?);
    }
    let engine = guard.as_mut().unwrap();
    f(engine)
}

fn face_avatars_dir(state: &DaemonState) -> PathBuf {
    let dir = state.config.lock().unwrap().data_dir.join("face_avatars");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[derive(Debug, Serialize)]
pub struct RegisteredPersonItem {
    pub name: String,
    pub role: Option<String>,
    pub sample_count: usize,
    pub primary_id: i64,
    pub sample_ids: Vec<i64>,
    pub created_at: i64,
    pub has_avatar: bool,
}

#[derive(Debug, Serialize)]
pub struct FaceListResponse {
    pub engine_ready: bool,
    pub models_dir: String,
    pub persons: Vec<RegisteredPersonItem>,
}

#[derive(Debug, Serialize)]
pub struct DetectedFaceItem {
    pub candidate_id: String,
    pub score: f32,
    pub preview_data_url: String,
}

#[derive(Debug, Serialize)]
pub struct DetectFacesResponse {
    pub faces: Vec<DetectedFaceItem>,
}

#[derive(Debug, Deserialize)]
pub struct ImagePathPayload {
    pub image_path: String,
}

#[derive(Debug, Deserialize)]
pub struct RegisterFacePayload {
    pub candidate_id: String,
    pub name: String,
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePersonPayload {
    pub old_name: String,
    pub new_name: String,
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DeletePersonQuery {
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct TestFaceMatchItem {
    pub matched_name: Option<String>,
    pub role: Option<String>,
    pub similarity: f32,
    pub preview_data_url: String,
}

#[derive(Debug, Serialize)]
pub struct TestFacesResponse {
    pub faces: Vec<TestFaceMatchItem>,
}

/// GET /api/v1/ai/faces
pub async fn list_faces_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<FaceListResponse>> {
    let (engine_ready, _, dir_opt) = mesh_core::face::check_face_engine_ready();
    let models_dir = dir_opt
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| {
            mesh_core::config::resolve_default_data_dir()
                .join("models")
                .join("face")
                .to_string_lossy()
                .to_string()
        });

    let avatar_dir = face_avatars_dir(&state);
    let rows = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::list_registered_faces(&conn).unwrap_or_default()
    };

    // 按姓名聚合样本（同一人可能录了多张不同角度照片）
    let mut grouped: BTreeMap<String, RegisteredPersonItem> = BTreeMap::new();
    for (id, name, role, _emb, _src, created_at) in rows {
        let has_avatar_this = avatar_dir.join(format!("{}.jpg", id)).exists();
        let entry = grouped.entry(name.clone()).or_insert_with(|| RegisteredPersonItem {
            name: name.clone(),
            role: role.clone(),
            sample_count: 0,
            primary_id: id,
            sample_ids: Vec::new(),
            created_at,
            has_avatar: has_avatar_this,
        });
        entry.sample_count += 1;
        entry.sample_ids.push(id);
        if entry.role.is_none() && role.is_some() {
            entry.role = role;
        }
        if !entry.has_avatar && has_avatar_this {
            entry.primary_id = id;
            entry.has_avatar = true;
        }
        if created_at > entry.created_at {
            entry.created_at = created_at;
        }
    }

    let mut persons: Vec<RegisteredPersonItem> = grouped.into_values().collect();
    persons.sort_by(|a, b| b.created_at.cmp(&a.created_at));

    Json(ApiResponse::ok(FaceListResponse {
        engine_ready,
        models_dir,
        persons,
    }))
}

async fn read_uploaded_image_bytes(multipart: &mut Multipart) -> Result<Vec<u8>, String> {
    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" || name == "image" || name.is_empty() {
            match field.bytes().await {
                Ok(bytes) if !bytes.is_empty() => return Ok(bytes.to_vec()),
                Ok(_) => return Err("上传的图片内容为空".to_string()),
                Err(e) => return Err(format!("读取上传图片失败: {}", e)),
            }
        }
    }
    Err("未收到图片文件".to_string())
}

/// POST /api/v1/ai/faces/detect
pub async fn detect_faces_handler(
    mut multipart: Multipart,
) -> Json<ApiResponse<DetectFacesResponse>> {
    let img_bytes = match read_uploaded_image_bytes(&mut multipart).await {
        Ok(b) => b,
        Err(msg) => return Json(ApiResponse::err(400, msg)),
    };

    let detected = tokio::task::spawn_blocking(move || {
        with_face_engine(|engine| engine.detect_faces_with_crops_from_bytes(&img_bytes))
    })
    .await;

    let crops = match detected {
        Ok(Ok(list)) => list,
        Ok(Err(e)) => return Json(ApiResponse::err(500, format!("识别照片中的人脸失败: {}", e))),
        Err(e) => return Json(ApiResponse::err(500, format!("后台任务异常: {}", e))),
    };

    let mut items = Vec::with_capacity(crops.len());
    let mut cache = candidate_cache().lock().unwrap();

    for c in crops {
        let candidate_id = Uuid::new_v4().to_string();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&c.crop_jpeg);
        items.push(DetectedFaceItem {
            candidate_id: candidate_id.clone(),
            score: (c.score * 100.0).round() / 100.0,
            preview_data_url: format!("data:image/jpeg;base64,{}", b64),
        });

        cache.push_back(CachedFaceCandidate {
            candidate_id,
            embedding: c.embedding,
            crop_jpeg: c.crop_jpeg,
        });
        while cache.len() > 64 {
            cache.pop_front();
        }
    }

    Json(ApiResponse::ok(DetectFacesResponse { faces: items }))
}

/// POST /api/v1/ai/faces/detect-path — 支持桌面端直接拖入本地照片路径
pub async fn detect_faces_by_path_handler(
    Json(payload): Json<ImagePathPayload>,
) -> Json<ApiResponse<DetectFacesResponse>> {
    let path = payload.image_path.trim().to_string();
    if path.is_empty() {
        return Json(ApiResponse::err(400, "缺少照片路径"));
    }
    let img_bytes = match tokio::fs::read(&path).await {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => return Json(ApiResponse::err(400, "照片内容为空")),
        Err(e) => return Json(ApiResponse::err(400, format!("无法读取照片文件: {}", e))),
    };

    let detected = tokio::task::spawn_blocking(move || {
        with_face_engine(|engine| engine.detect_faces_with_crops_from_bytes(&img_bytes))
    })
    .await;

    let crops = match detected {
        Ok(Ok(list)) => list,
        Ok(Err(e)) => return Json(ApiResponse::err(500, format!("识别照片中的人脸失败: {}", e))),
        Err(e) => return Json(ApiResponse::err(500, format!("后台任务异常: {}", e))),
    };

    let mut items = Vec::with_capacity(crops.len());
    let mut cache = candidate_cache().lock().unwrap();

    for c in crops {
        let candidate_id = Uuid::new_v4().to_string();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&c.crop_jpeg);
        items.push(DetectedFaceItem {
            candidate_id: candidate_id.clone(),
            score: (c.score * 100.0).round() / 100.0,
            preview_data_url: format!("data:image/jpeg;base64,{}", b64),
        });

        cache.push_back(CachedFaceCandidate {
            candidate_id,
            embedding: c.embedding,
            crop_jpeg: c.crop_jpeg,
        });
        while cache.len() > 64 {
            cache.pop_front();
        }
    }

    Json(ApiResponse::ok(DetectFacesResponse { faces: items }))
}

/// POST /api/v1/ai/faces/register
pub async fn register_face_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<RegisterFacePayload>,
) -> Json<ApiResponse<serde_json::Value>> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Json(ApiResponse::err(400, "请输入人物姓名"));
    }
    let role = payload
        .role
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let candidate = {
        let cache = candidate_cache().lock().unwrap();
        cache
            .iter()
            .find(|c| c.candidate_id == payload.candidate_id)
            .map(|c| (c.embedding.clone(), c.crop_jpeg.clone()))
    };

    let (embedding, crop_jpeg) = match candidate {
        Some(pair) => pair,
        None => return Json(ApiResponse::err(404, "该人脸预览已过期，请重新选择照片")),
    };

    let id = {
        let conn = mesh_core::lock_conn_safe(&state.content_conn);
        match MeshDatabase::register_face(&conn, &name, role.as_deref(), &embedding, None) {
            Ok(id) => id,
            Err(e) => return Json(ApiResponse::err(500, format!("保存人物信息失败: {}", e))),
        }
    };

    // 持久化清晰裁剪头像，原图移动或删除后依然可正常显示
    let avatar_path = face_avatars_dir(&state).join(format!("{}.jpg", id));
    let _ = std::fs::write(&avatar_path, &crop_jpeg);

    Json(ApiResponse::ok(serde_json::json!({
        "id": id,
        "name": name,
        "role": role,
    })))
}

/// PUT /api/v1/ai/faces/person
pub async fn update_face_person_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<UpdatePersonPayload>,
) -> Json<ApiResponse<bool>> {
    let old_name = payload.old_name.trim();
    let new_name = payload.new_name.trim();
    if old_name.is_empty() || new_name.is_empty() {
        return Json(ApiResponse::err(400, "人物姓名不能为空"));
    }
    let role = payload
        .role
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let conn = mesh_core::lock_conn_safe(&state.content_conn);
    match MeshDatabase::update_registered_face_by_name(&conn, old_name, new_name, role) {
        Ok(_) => Json(ApiResponse::ok(true)),
        Err(e) => Json(ApiResponse::err(500, format!("更新人物信息失败: {}", e))),
    }
}

/// DELETE /api/v1/ai/faces/person?name=xxx
pub async fn delete_face_person_handler(
    State(state): State<Arc<DaemonState>>,
    Query(q): Query<DeletePersonQuery>,
) -> Json<ApiResponse<bool>> {
    let name = q.name.trim();
    if name.is_empty() {
        return Json(ApiResponse::err(400, "缺少人物姓名"));
    }

    let avatar_dir = face_avatars_dir(&state);
    let ids_to_remove: Vec<i64> = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::list_registered_faces(&conn)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, n, _, _, _, _)| n == name)
            .map(|(id, _, _, _, _, _)| id)
            .collect()
    };

    let deleted = {
        let conn = mesh_core::lock_conn_safe(&state.content_conn);
        MeshDatabase::delete_registered_face_by_name(&conn, name)
    };

    match deleted {
        Ok(_) => {
            for id in ids_to_remove {
                let _ = std::fs::remove_file(avatar_dir.join(format!("{}.jpg", id)));
            }
            Json(ApiResponse::ok(true))
        }
        Err(e) => Json(ApiResponse::err(500, format!("删除人物失败: {}", e))),
    }
}

/// GET /api/v1/ai/faces/:id/avatar
pub async fn get_face_avatar_handler(
    State(state): State<Arc<DaemonState>>,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let path = face_avatars_dir(&state).join(format!("{}.jpg", id));
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "public, max-age=3600"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// POST /api/v1/ai/faces/test — 上传测试照，当场验证能认出哪些已标记人物
pub async fn test_faces_handler(
    State(state): State<Arc<DaemonState>>,
    mut multipart: Multipart,
) -> Json<ApiResponse<TestFacesResponse>> {
    let img_bytes = match read_uploaded_image_bytes(&mut multipart).await {
        Ok(b) => b,
        Err(msg) => return Json(ApiResponse::err(400, msg)),
    };

    let registered = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::list_registered_faces(&conn).unwrap_or_default()
    };

    let detected = tokio::task::spawn_blocking(move || {
        with_face_engine(|engine| engine.detect_faces_with_crops_from_bytes(&img_bytes))
    })
    .await;

    let crops = match detected {
        Ok(Ok(list)) => list,
        Ok(Err(e)) => return Json(ApiResponse::err(500, format!("识别失败: {}", e))),
        Err(e) => return Json(ApiResponse::err(500, format!("后台任务异常: {}", e))),
    };

    const MATCH_THRESHOLD: f32 = 0.42;
    let mut results = Vec::with_capacity(crops.len());

    for c in crops {
        let mut best_sim = 0.0f32;
        let mut best_name: Option<String> = None;
        let mut best_role: Option<String> = None;

        for (_id, name, role, reg_emb, _src, _ts) in &registered {
            if reg_emb.len() == c.embedding.len() && !reg_emb.is_empty() {
                let sim: f32 = c
                    .embedding
                    .iter()
                    .zip(reg_emb.iter())
                    .map(|(a, b)| a * b)
                    .sum();
                if sim > best_sim {
                    best_sim = sim;
                    if sim >= MATCH_THRESHOLD {
                        best_name = Some(name.clone());
                        best_role = role.clone();
                    }
                }
            }
        }

        let b64 = base64::engine::general_purpose::STANDARD.encode(&c.crop_jpeg);
        results.push(TestFaceMatchItem {
            matched_name: best_name,
            role: best_role,
            similarity: (best_sim.clamp(0.0, 1.0) * 100.0).round() / 100.0,
            preview_data_url: format!("data:image/jpeg;base64,{}", b64),
        });
    }

    Json(ApiResponse::ok(TestFacesResponse { faces: results }))
}

/// POST /api/v1/ai/faces/test-path — 支持桌面端直接拖入本地照片路径进行识别测试
pub async fn test_faces_by_path_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ImagePathPayload>,
) -> Json<ApiResponse<TestFacesResponse>> {
    let path = payload.image_path.trim().to_string();
    if path.is_empty() {
        return Json(ApiResponse::err(400, "缺少照片路径"));
    }
    let img_bytes = match tokio::fs::read(&path).await {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => return Json(ApiResponse::err(400, "照片内容为空")),
        Err(e) => return Json(ApiResponse::err(400, format!("无法读取照片文件: {}", e))),
    };

    let registered = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::list_registered_faces(&conn).unwrap_or_default()
    };

    let detected = tokio::task::spawn_blocking(move || {
        with_face_engine(|engine| engine.detect_faces_with_crops_from_bytes(&img_bytes))
    })
    .await;

    let crops = match detected {
        Ok(Ok(list)) => list,
        Ok(Err(e)) => return Json(ApiResponse::err(500, format!("识别失败: {}", e))),
        Err(e) => return Json(ApiResponse::err(500, format!("后台任务异常: {}", e))),
    };

    const MATCH_THRESHOLD: f32 = 0.42;
    let mut results = Vec::with_capacity(crops.len());

    for c in crops {
        let mut best_sim = 0.0f32;
        let mut best_name: Option<String> = None;
        let mut best_role: Option<String> = None;

        for (_id, name, role, reg_emb, _src, _ts) in &registered {
            if reg_emb.len() == c.embedding.len() && !reg_emb.is_empty() {
                let sim: f32 = c
                    .embedding
                    .iter()
                    .zip(reg_emb.iter())
                    .map(|(a, b)| a * b)
                    .sum();
                if sim > best_sim {
                    best_sim = sim;
                    if sim >= MATCH_THRESHOLD {
                        best_name = Some(name.clone());
                        best_role = role.clone();
                    }
                }
            }
        }

        let b64 = base64::engine::general_purpose::STANDARD.encode(&c.crop_jpeg);
        results.push(TestFaceMatchItem {
            matched_name: best_name,
            role: best_role,
            similarity: (best_sim.clamp(0.0, 1.0) * 100.0).round() / 100.0,
            preview_data_url: format!("data:image/jpeg;base64,{}", b64),
        });
    }

    Json(ApiResponse::ok(TestFacesResponse { faces: results }))
}

#[derive(Debug, Deserialize)]
pub struct DownloadFaceModelPayload {
    pub download_url: Option<String>,
}

/// GET /api/v1/ai/faces/model-status
pub async fn get_face_model_status_handler() -> Json<ApiResponse<mesh_core::FaceModelStatusDto>> {
    let downloader = mesh_core::get_face_downloader();
    let status = downloader.get_status();
    Json(ApiResponse::ok(status))
}

/// POST /api/v1/ai/faces/model-download
pub async fn download_face_model_handler(
    payload: Option<Json<DownloadFaceModelPayload>>,
) -> Json<ApiResponse<mesh_core::FaceModelStatusDto>> {
    let downloader = mesh_core::get_face_downloader();
    let custom_url = payload.and_then(|p| p.download_url.clone());
    match downloader.trigger_download(custom_url) {
        Ok(status) => Json(ApiResponse::ok(status)),
        Err(e) => Json(ApiResponse::err(500, format!("触发人脸识别组件下载失败: {}", e))),
    }
}

/// POST /api/v1/ai/faces/model-cancel
pub async fn cancel_face_model_download_handler() -> Json<ApiResponse<bool>> {
    let downloader = mesh_core::get_face_downloader();
    downloader.cancel_download();
    Json(ApiResponse::ok(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn test_face_detect_real_photo_with_shared_ort_env() {
        let photo_path = r"E:\视频照片\2025印\IMG_20251115_093008.jpg";
        let bytes = std::fs::read(photo_path).expect("读取测试照片失败");

        // 1. 先模拟 mesh-ocr 已在同一进程内初始化过 ONNX Runtime Environment
        let ocr_env = mesh_ocr::engine::get_shared_ort_environment()
            .expect("mesh-ocr 初始化共享 ORT Environment 失败");
        assert!(Arc::strong_count(&ocr_env) >= 2);

        // 2. 通过 with_face_engine 复用同一 Environment 检测照片人脸与裁剪头像
        let crops = with_face_engine(|engine| engine.detect_faces_with_crops_from_bytes(&bytes))
            .expect("FaceEngine 检测测试照片失败");

        println!("✅ 共享 ORT Environment 成功！共检测到 {} 张人脸", crops.len());
        assert!(!crops.is_empty(), "应至少检测到 1 张人脸");

        for (i, c) in crops.iter().enumerate() {
            println!(
                "  人脸 #{}: bbox={:?}, score={:.3}, embedding_dim={}, avatar_jpeg={} bytes",
                i + 1,
                c.bbox,
                c.score,
                c.embedding.len(),
                c.crop_jpeg.len()
            );
            assert_eq!(c.embedding.len(), 512);
            assert!(c.crop_jpeg.len() > 1000);
        }

        // 3. 在纯内存 SQLite 中验证 注册 → 识别匹配 → 删除（绝不污染用户真实数据库）
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        MeshDatabase::init_content(&conn).unwrap();
        let test_name = "__临时测试人物__";
        let id = MeshDatabase::register_face(&conn, test_name, Some("测试职务"), &crops[0].embedding, None)
            .expect("注册测试人物失败");
        assert!(id > 0);

        let rows = MeshDatabase::list_registered_faces(&conn).unwrap();
        let reg_pairs: Vec<(String, Vec<f32>)> = rows.into_iter().map(|(_, n, _, e, _, _)| (n, e)).collect();

        let matched = with_face_engine(|engine| {
            Ok(engine.match_registered_names_in_file(std::path::Path::new(photo_path), &reg_pairs, 0.42))
        })
        .expect("自匹配验证失败");

        println!("✅ 注册后自匹配结果: {:?}", matched);
        assert!(matched.iter().any(|n| n == test_name));

        let deleted = MeshDatabase::delete_registered_face_by_name(&conn, test_name).unwrap();
        assert_eq!(deleted, 1);
        assert!(MeshDatabase::list_registered_faces(&conn).unwrap().is_empty());
        println!("✅ 临时测试数据已清理完毕");
    }
}
