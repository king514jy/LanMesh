use axum::{
    extract::{Query, State},
    response::{Html, Json},
};
use mesh_core::MeshDatabase;
use mesh_protocol::rest::ApiResponse;
use mesh_protocol::ws::WsServerMessage;
use serde::Deserialize;
use std::sync::Arc;

use crate::state::DaemonState;

#[derive(Debug, Deserialize)]
pub struct OpenQuery {
    pub hash: String,
    pub mode: Option<String>, // "preview" | "reveal" | "card"
    pub auto: Option<String>, // "0" disables auto-trigger on page load
}

#[derive(Debug, Deserialize)]
pub struct PreviewGalleryQuery {
    pub q: Option<String>,
    pub media_type: Option<String>,
    pub topic_id: Option<String>,
    pub category: Option<String>,
    pub person: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct OpenInAppPayload {
    pub file_hash: String,
    pub mode: Option<String>,
}

pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn is_image_fmt(fmt: &str) -> bool {
    let f = fmt.trim().to_lowercase();
    f == "image" || matches!(f.as_str(), "jpg" | "jpeg" | "png" | "webp" | "heic" | "gif" | "bmp")
}

fn is_video_fmt(fmt: &str) -> bool {
    let f = fmt.trim().to_lowercase();
    f == "video" || matches!(f.as_str(), "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v")
}

fn format_badge(fmt: &str) -> String {
    if is_image_fmt(fmt) {
        "图片".to_string()
    } else if is_video_fmt(fmt) {
        "视频".to_string()
    } else {
        let up = fmt.trim().to_uppercase();
        if up.is_empty() { "文档".to_string() } else { up }
    }
}

fn reveal_path_on_os(file_path: &str) -> bool {
    let p = std::path::Path::new(file_path);
    if !p.exists() {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(format!("/select,{}", file_path));
        return cmd.spawn().is_ok();
    }
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("open")
            .arg("-R")
            .arg(file_path)
            .spawn()
            .is_ok();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(parent) = p.parent() {
            return std::process::Command::new("xdg-open").arg(parent).spawn().is_ok();
        }
        false
    }
}

/// 公共底层动作：唤起 LanMesh 桌面端并跳转到指定文件，或直接在系统文件夹中定位原文件
pub fn trigger_open_in_app(
    state: &DaemonState,
    file_hash: &str,
    mode: &str,
) -> Result<serde_json::Value, String> {
    let hash = file_hash.trim();
    if hash.is_empty() {
        return Err("缺少 file_hash".to_string());
    }
    let normalized_mode = match mode.trim().to_lowercase().as_str() {
        "reveal" => "reveal",
        "card" => "card",
        "workbuddy_guide" => "workbuddy_guide",
        _ => "preview",
    };

    if normalized_mode == "workbuddy_guide" {
        let target_section = if hash.is_empty() { "wb-plugins" } else { hash };
        let _ = state.ws_sender.send(WsServerMessage::OpenInApp {
            file_hash: target_section.to_string(),
            mode: "workbuddy_guide".to_string(),
            file_path: None,
            query: Some("workbuddy".to_string()),
        });
        return Ok(serde_json::json!({
            "ok": true,
            "mode": "workbuddy_guide",
            "section": target_section,
            "message": "已唤起 LanMesh 主窗口并打开 WorkBuddy 完整教程",
        }));
    }

    let (title, file_path) = {
        let conn = state.content_read_conn.lock().unwrap();
        let fp: Option<String> = conn
            .query_row(
                "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                rusqlite::params![hash],
                |r| r.get(0),
            )
            .ok();
        let t: Option<String> = conn
            .query_row(
                "SELECT title FROM kb_document_contents WHERE file_hash = ?1 LIMIT 1",
                rusqlite::params![hash],
                |r| r.get(0),
            )
            .ok()
            .or_else(|| {
                conn.query_row(
                    "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                    rusqlite::params![hash],
                    |r| r.get(0),
                )
                .ok()
            });
        (t.unwrap_or_else(|| hash.to_string()), fp)
    };

    if normalized_mode == "reveal" {
        if let Some(ref fp) = file_path {
            let ok = reveal_path_on_os(fp);
            return Ok(serde_json::json!({
                "ok": ok,
                "mode": "reveal",
                "file_hash": hash,
                "title": title,
                "file_path": fp,
                "message": if ok { "已在系统文件夹中定位原文件" } else { "文件不存在或无法打开文件夹" },
            }));
        }
        return Err("未找到该条目对应的本地文件路径".to_string());
    }

    let _ = state.ws_sender.send(WsServerMessage::OpenInApp {
        file_hash: hash.to_string(),
        mode: normalized_mode.to_string(),
        file_path: file_path.clone(),
        query: None,
    });

    Ok(serde_json::json!({
        "ok": true,
        "mode": normalized_mode,
        "file_hash": hash,
        "title": title,
        "file_path": file_path,
        "message": "已通知 LanMesh 窗口置顶并打开预览",
    }))
}

/// POST /api/v1/kb/open-in-app
pub async fn open_in_app_api_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<OpenInAppPayload>,
) -> Json<ApiResponse<serde_json::Value>> {
    let mode = payload.mode.as_deref().unwrap_or("preview");
    match trigger_open_in_app(&state, &payload.file_hash, mode) {
        Ok(val) => Json(ApiResponse::ok(val)),
        Err(msg) => Json(ApiResponse::err(400, msg)),
    }
}

/// GET /open?hash=xxx&mode=preview|reveal — 点击即可唤起 LanMesh 并呈现单条精致 HTML 预览卡片
pub async fn open_item_html_handler(
    State(state): State<Arc<DaemonState>>,
    Query(q): Query<OpenQuery>,
) -> Html<String> {
    let hash = q.hash.trim().to_string();
    let mode = q.mode.as_deref().unwrap_or("preview");
    let auto_trigger = q.auto.as_deref() != Some("0");

    if auto_trigger && !hash.is_empty() {
        let _ = trigger_open_in_app(&state, &hash, mode);
    }

    let (title, format, summary, takeaways, entities, file_path) = {
        let conn = state.content_read_conn.lock().unwrap();
        let doc = MeshDatabase::get_kb_document(&conn, &hash).ok().flatten();
        let card = MeshDatabase::get_document_card(&conn, &hash).ok().flatten();
        let fp: Option<String> = conn
            .query_row(
                "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                rusqlite::params![&hash],
                |r| r.get(0),
            )
            .ok();
        let fallback_name: Option<String> = conn
            .query_row(
                "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                rusqlite::params![&hash],
                |r| r.get(0),
            )
            .ok();

        let title = card
            .as_ref()
            .map(|c| c.title.clone())
            .or_else(|| doc.as_ref().map(|d| d.title.clone()))
            .or(fallback_name)
            .unwrap_or_else(|| "未找到该文件".to_string());
        let format = doc
            .as_ref()
            .map(|d| d.format.clone())
            .unwrap_or_else(|| "doc".to_string());
        let summary = card
            .as_ref()
            .map(|c| c.executive_summary.clone())
            .or_else(|| doc.as_ref().map(|d| d.preview.clone()))
            .unwrap_or_default();
        let takeaways = card.as_ref().map(|c| c.key_takeaways.clone()).unwrap_or_default();
        let entities = card.as_ref().map(|c| c.entities.clone()).unwrap_or_default();
        (title, format, summary, takeaways, entities, fp)
    };

    let is_visual = is_image_fmt(&format) || is_video_fmt(&format);
    let media_html = if is_visual {
        format!(
            r#"<div class="media-box"><img src="/api/v1/files/{}/thumbnail" alt="{}" />{}</div>"#,
            encode_uri_component(&hash),
            html_escape(&title),
            if is_video_fmt(&format) {
                r#"<span class="vid-badge">▶ 视频素材</span>"#
            } else {
                ""
            }
        )
    } else {
        String::new()
    };

    let takeaways_html = if !takeaways.is_empty() {
        let lis: String = takeaways
            .iter()
            .map(|p| format!("<li>{}</li>", html_escape(p)))
            .collect();
        format!(r#"<div class="section-title">核心要点</div><ul class="points">{}</ul>"#, lis)
    } else {
        String::new()
    };

    let tags_html = if !entities.is_empty() {
        let spans: String = entities
            .iter()
            .take(12)
            .map(|e| format!(r#"<span class="tag">#{}</span>"#, html_escape(e)))
            .collect();
        format!(r#"<div class="tags">{}</div>"#, spans)
    } else {
        String::new()
    };

    let path_html = file_path
        .as_deref()
        .map(|p| format!(r#"<div class="path" title="{}">{}</div>"#, html_escape(p), html_escape(p)))
        .unwrap_or_default();

    let status_banner = if auto_trigger {
        if mode == "reveal" {
            "已在系统文件夹中为您定位原文件"
        } else {
            "已通知 LanMesh 窗口置顶并打开预览"
        }
    } else {
        "点击下方按钮即可直接唤起 LanMesh 查看"
    };

    let html = format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>{title} · LanMesh</title>
<style>
  :root {{ --bg:#f5f8f5; --card:#ffffff; --line:#e2e8e2; --primary:#2e7d52; --primary-soft:#eaf5ee; --text:#1e293b; --muted:#64748b; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:20px; background:var(--bg); color:var(--text); font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif; }}
  .wrap {{ max-width:680px; margin:0 auto; }}
  .banner {{ background:var(--primary-soft); color:var(--primary); border:1px solid #cce7d6; padding:10px 14px; border-radius:12px; font-size:13px; font-weight:600; margin-bottom:14px; display:flex; align-items:center; justify-content:space-between; gap:10px; }}
  .card {{ background:var(--card); border:1px solid var(--line); border-radius:16px; padding:20px; box-shadow:0 4px 18px rgba(15,23,42,.05); }}
  .head {{ display:flex; align-items:center; gap:8px; flex-wrap:wrap; margin-bottom:8px; }}
  .badge {{ background:var(--primary-soft); color:var(--primary); font-size:11px; font-weight:700; padding:3px 8px; border-radius:999px; }}
  h1 {{ margin:0; font-size:17px; line-height:1.4; word-break:break-all; }}
  .path {{ font-family:ui-monospace,Consolas,monospace; font-size:11px; color:var(--muted); margin-bottom:14px; word-break:break-all; }}
  .media-box {{ position:relative; border-radius:12px; overflow:hidden; background:#0f172a0d; border:1px solid var(--line); margin-bottom:14px; text-align:center; }}
  .media-box img {{ max-width:100%; max-height:360px; object-fit:contain; display:block; margin:0 auto; }}
  .vid-badge {{ position:absolute; right:10px; bottom:10px; background:rgba(0,0,0,.72); color:#fff; font-size:11px; padding:3px 9px; border-radius:8px; }}
  .summary {{ font-size:13px; line-height:1.7; background:#f8faf8; border:1px solid var(--line); padding:12px 14px; border-radius:12px; margin-bottom:14px; white-space:pre-wrap; }}
  .section-title {{ font-size:12px; font-weight:700; color:var(--muted); margin:10px 0 6px; }}
  .points {{ margin:0 0 12px; padding-left:18px; font-size:13px; line-height:1.6; }}
  .tags {{ display:flex; flex-wrap:wrap; gap:6px; margin-bottom:16px; }}
  .tag {{ font-size:11px; color:var(--muted); background:#f1f5f9; padding:3px 8px; border-radius:6px; }}
  .actions {{ display:flex; flex-wrap:wrap; gap:10px; padding-top:12px; border-top:1px solid var(--line); }}
  .btn {{ border:1px solid var(--line); background:#fff; color:var(--text); padding:8px 14px; border-radius:10px; font-size:13px; font-weight:600; cursor:pointer; transition:.15s; }}
  .btn:hover {{ background:#f1f5f9; }}
  .btn-primary {{ background:var(--primary); color:#fff; border-color:var(--primary); }}
  .btn-primary:hover {{ filter:brightness(1.06); }}
</style>
</head>
<body>
<div class="wrap">
  <div class="banner">
    <span id="status-text">✓ {status_banner}</span>
    <span style="font-size:11px;opacity:.75;">LanMesh 本机直连</span>
  </div>
  <div class="card">
    <div class="head">
      <span class="badge">{badge}</span>
      <h1>{title}</h1>
    </div>
    {path_html}
    {media_html}
    <div class="summary">{summary}</div>
    {takeaways_html}
    {tags_html}
    <div class="actions">
      <button class="btn btn-primary" onclick="openInApp('preview')">在 LanMesh 窗口中查看</button>
      <button class="btn" onclick="openInApp('reveal')">在文件夹中定位原文件</button>
    </div>
  </div>
</div>
<script>
async function openInApp(mode) {{
  const el = document.getElementById('status-text');
  try {{
    const res = await fetch('/api/v1/kb/open-in-app', {{
      method: 'POST',
      headers: {{ 'Content-Type': 'application/json' }},
      body: JSON.stringify({{ file_hash: {hash_json}, mode }})
    }});
    const data = await res.json();
    el.textContent = data.success ? ('✓ ' + (data.data?.message || '已触发')) : ('⚠ ' + (data.message || '操作失败'));
  }} catch (e) {{
    el.textContent = '⚠ 无法连接本机 LanMesh 服务';
  }}
}}
</script>
</body>
</html>"#,
        title = html_escape(&title),
        badge = html_escape(&format_badge(&format)),
        path_html = path_html,
        media_html = media_html,
        summary = html_escape(&summary),
        takeaways_html = takeaways_html,
        tags_html = tags_html,
        status_banner = html_escape(status_banner),
        hash_json = serde_json::to_string(&hash).unwrap_or_else(|_| "\"\"".to_string()),
    );

    Html(html)
}

/// GET /kb-preview?q=xxx&media_type=all|doc|image|video&topic_id=xxx&person=xxx — 固定左树 + 右画廊（兼容 WorkBuddy 网页预览与未来 Buddy 应用 iframe）
pub async fn kb_preview_gallery_handler(
    State(state): State<Arc<DaemonState>>,
    Query(q): Query<PreviewGalleryQuery>,
) -> Html<String> {
    let query_str = q.q.unwrap_or_default().trim().to_string();
    let topic_id_filter = q.topic_id.unwrap_or_default().trim().to_string();
    let category_filter = q.category.unwrap_or_default().trim().to_string();
    let person_filter = q.person.unwrap_or_default().trim().to_string();
    let media_type = q
        .media_type
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "all".to_string());
    let limit = q.limit.unwrap_or(24).clamp(1, 60);

    let effective_query = if !query_str.is_empty() {
        query_str.clone()
    } else if !person_filter.is_empty() {
        person_filter.clone()
    } else {
        String::new()
    };

    let (items, all_topics, persons, total_cards) = {
        let conn = state.content_read_conn.lock().unwrap();
        let topics = MeshDatabase::list_topics(&conn).unwrap_or_default();

        // 去重人物列表（name, role）
        let mut seen_persons = std::collections::BTreeMap::<String, Option<String>>::new();
        for (_, name, role, _, _, _) in MeshDatabase::list_registered_faces(&conn).unwrap_or_default() {
            seen_persons.entry(name).or_insert(role);
        }
        let persons: Vec<(String, Option<String>)> = seen_persons.into_iter().collect();

        let total_cards: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM kb_document_cards WHERE reading_level != 'skipped'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize;

        let mut out: Vec<(String, String, String, String, Vec<String>, Option<String>)> = Vec::new();

        if !effective_query.is_empty() {
            let hits = MeshDatabase::search_kb_documents(&conn, &effective_query, limit * 3).unwrap_or_default();
            for h in hits {
                let is_img = is_image_fmt(&h.format);
                let is_vid = is_video_fmt(&h.format);
                let keep = match media_type.as_str() {
                    "image" => is_img,
                    "video" => is_vid,
                    "doc" => !is_img && !is_vid,
                    _ => true,
                };
                if !keep {
                    continue;
                }
                let card = MeshDatabase::get_document_card(&conn, &h.file_hash).ok().flatten();
                let summary = card
                    .as_ref()
                    .filter(|c| c.reading_level != "skipped")
                    .map(|c| c.executive_summary.clone())
                    .unwrap_or_else(|| if !h.snippet.is_empty() { h.snippet.clone() } else { h.preview.clone() });
                let tags = card.as_ref().map(|c| c.entities.clone()).unwrap_or_default();
                let fp: Option<String> = conn
                    .query_row(
                        "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                        rusqlite::params![&h.file_hash],
                        |r| r.get(0),
                    )
                    .ok();
                out.push((h.file_hash, h.title, h.format, summary, tags, fp));
                if out.len() >= limit {
                    break;
                }
            }
        } else if !topic_id_filter.is_empty() {
            let docs = MeshDatabase::get_topic_documents(&conn, &topic_id_filter).unwrap_or_default();
            for d in docs {
                let is_img = is_image_fmt(&d.format);
                let is_vid = is_video_fmt(&d.format);
                let keep = match media_type.as_str() {
                    "image" => is_img,
                    "video" => is_vid,
                    "doc" => !is_img && !is_vid,
                    _ => true,
                };
                if !keep {
                    continue;
                }
                let card = MeshDatabase::get_document_card(&conn, &d.file_hash).ok().flatten();
                if let Some(ref c) = card {
                    if c.reading_level == "skipped" {
                        continue;
                    }
                }
                let summary = card
                    .as_ref()
                    .map(|c| c.executive_summary.clone())
                    .unwrap_or_else(|| d.preview.clone());
                let tags = card.as_ref().map(|c| c.entities.clone()).unwrap_or_default();
                let fp: Option<String> = conn
                    .query_row(
                        "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                        rusqlite::params![&d.file_hash],
                        |r| r.get(0),
                    )
                    .ok();
                out.push((d.file_hash, d.title, d.format, summary, tags, fp));
                if out.len() >= limit {
                    break;
                }
            }
        } else if !category_filter.is_empty() {
            let matching_tids: Vec<String> = topics
                .iter()
                .filter(|t| t.category == category_filter)
                .map(|t| t.topic_id.clone())
                .collect();
            let mut seen_hashes = std::collections::HashSet::new();
            for tid in matching_tids {
                for d in MeshDatabase::get_topic_documents(&conn, &tid).unwrap_or_default() {
                    if !seen_hashes.insert(d.file_hash.clone()) {
                        continue;
                    }
                    let is_img = is_image_fmt(&d.format);
                    let is_vid = is_video_fmt(&d.format);
                    let keep = match media_type.as_str() {
                        "image" => is_img,
                        "video" => is_vid,
                        "doc" => !is_img && !is_vid,
                        _ => true,
                    };
                    if !keep {
                        continue;
                    }
                    let card = MeshDatabase::get_document_card(&conn, &d.file_hash).ok().flatten();
                    if let Some(ref c) = card {
                        if c.reading_level == "skipped" {
                            continue;
                        }
                    }
                    let summary = card
                        .as_ref()
                        .map(|c| c.executive_summary.clone())
                        .unwrap_or_else(|| d.preview.clone());
                    let tags = card.as_ref().map(|c| c.entities.clone()).unwrap_or_default();
                    out.push((d.file_hash, d.title, d.format, summary, tags, None));
                    if out.len() >= limit {
                        break;
                    }
                }
                if out.len() >= limit {
                    break;
                }
            }
        } else {
            let cards = MeshDatabase::list_document_cards(&conn, limit * 2, 0).unwrap_or_default();
            for c in cards {
                if c.reading_level == "skipped" {
                    continue;
                }
                let fmt: String = conn
                    .query_row(
                        "SELECT format FROM kb_document_contents WHERE file_hash = ?1 LIMIT 1",
                        rusqlite::params![&c.file_hash],
                        |r| r.get(0),
                    )
                    .unwrap_or_else(|_| "doc".to_string());
                let is_img = is_image_fmt(&fmt);
                let is_vid = is_video_fmt(&fmt);
                let keep = match media_type.as_str() {
                    "image" => is_img,
                    "video" => is_vid,
                    "doc" => !is_img && !is_vid,
                    _ => true,
                };
                if !keep {
                    continue;
                }
                out.push((c.file_hash, c.title, fmt, c.executive_summary, c.entities, None));
                if out.len() >= limit {
                    break;
                }
            }
        }

        (out, topics, persons, total_cards)
    };

    // 构建左侧固定树状导航 HTML（支持 ≤3 级显式 parent_topic_id，未整树时自动按 category → topic 呈现 2 级树）
    let mut tree_html = String::new();
    let is_all_active =
        effective_query.is_empty() && topic_id_filter.is_empty() && category_filter.is_empty() && person_filter.is_empty();
    tree_html.push_str(&format!(
        r#"<a class="tree-node {}" href="/kb-preview?media_type={}"><span class="tree-label">全部沉淀</span><span class="tree-cnt">{}</span></a>"#,
        if is_all_active { "active" } else { "" },
        encode_uri_component(&media_type),
        total_cards
    ));

    if !persons.is_empty() {
        tree_html.push_str(r#"<div class="tree-sec">重点人物</div>"#);
        for (name, role) in &persons {
            let active = if person_filter == *name { "active" } else { "" };
            let label = match role.as_deref().filter(|s| !s.is_empty()) {
                Some(r) => format!("{} ({})", name, r),
                None => name.clone(),
            };
            tree_html.push_str(&format!(
                r#"<a class="tree-node tree-l2 {}" href="/kb-preview?person={}&media_type={}"><span class="tree-label">👤 {}</span></a>"#,
                active,
                encode_uri_component(name),
                encode_uri_component(&media_type),
                html_escape(&label)
            ));
        }
    }

    if !all_topics.is_empty() {
        tree_html.push_str(r#"<div class="tree-sec">知识目录</div>"#);
        let has_explicit_tree = all_topics.iter().any(|t| t.parent_topic_id.as_deref().is_some_and(|p| !p.is_empty()));

        if has_explicit_tree {
            // 显式 ≤3 级树
            let children_of = |pid: Option<&str>| -> Vec<&mesh_core::KbTopicDto> {
                all_topics
                    .iter()
                    .filter(|t| t.parent_topic_id.as_deref().filter(|s| !s.is_empty()) == pid)
                    .collect()
            };
            for r1 in children_of(None) {
                let c2 = children_of(Some(&r1.topic_id));
                let mut r1_total = r1.doc_count;
                for n2 in &c2 {
                    r1_total += n2.doc_count;
                    for n3 in children_of(Some(&n2.topic_id)) {
                        r1_total += n3.doc_count;
                    }
                }
                if r1_total == 0 && c2.is_empty() {
                    continue;
                }
                let act1 = if topic_id_filter == r1.topic_id { "active" } else { "" };
                tree_html.push_str(&format!(
                    r#"<a class="tree-node tree-l1 {}" href="/kb-preview?topic_id={}&media_type={}"><span class="tree-label">📁 {}</span><span class="tree-cnt">{}</span></a>"#,
                    act1,
                    encode_uri_component(&r1.topic_id),
                    encode_uri_component(&media_type),
                    html_escape(&r1.name),
                    r1_total
                ));
                for n2 in c2 {
                    let c3 = children_of(Some(&n2.topic_id));
                    let n2_total = n2.doc_count + c3.iter().map(|x| x.doc_count).sum::<usize>();
                    let act2 = if topic_id_filter == n2.topic_id { "active" } else { "" };
                    tree_html.push_str(&format!(
                        r#"<a class="tree-node tree-l2 {}" href="/kb-preview?topic_id={}&media_type={}"><span class="tree-label">{}</span><span class="tree-cnt">{}</span></a>"#,
                        act2,
                        encode_uri_component(&n2.topic_id),
                        encode_uri_component(&media_type),
                        html_escape(&n2.name),
                        n2_total
                    ));
                    for n3 in c3 {
                        let act3 = if topic_id_filter == n3.topic_id { "active" } else { "" };
                        tree_html.push_str(&format!(
                            r#"<a class="tree-node tree-l3 {}" href="/kb-preview?topic_id={}&media_type={}"><span class="tree-label">{}</span><span class="tree-cnt">{}</span></a>"#,
                            act3,
                            encode_uri_component(&n3.topic_id),
                            encode_uri_component(&media_type),
                            html_escape(&n3.name),
                            n3.doc_count
                        ));
                    }
                }
            }
        } else {
            // 默认自动按 category (1级) → topic (2级) 分组渲染
            let mut by_cat: std::collections::BTreeMap<String, Vec<&mesh_core::KbTopicDto>> =
                std::collections::BTreeMap::new();
            for t in &all_topics {
                if t.doc_count == 0 {
                    continue;
                }
                let cat = if t.category.trim().is_empty() {
                    "未分类".to_string()
                } else {
                    t.category.trim().to_string()
                };
                by_cat.entry(cat).or_default().push(t);
            }
            for (cat, list) in by_cat {
                let cat_total: usize = list.iter().map(|t| t.doc_count).sum();
                let act_cat = if category_filter == cat { "active" } else { "" };
                tree_html.push_str(&format!(
                    r#"<a class="tree-node tree-l1 {}" href="/kb-preview?category={}&media_type={}"><span class="tree-label">📁 {}</span><span class="tree-cnt">{}</span></a>"#,
                    act_cat,
                    encode_uri_component(&cat),
                    encode_uri_component(&media_type),
                    html_escape(&cat),
                    cat_total
                ));
                for t in list {
                    let act_t = if topic_id_filter == t.topic_id { "active" } else { "" };
                    tree_html.push_str(&format!(
                        r#"<a class="tree-node tree-l2 {}" href="/kb-preview?topic_id={}&media_type={}"><span class="tree-label">{}</span><span class="tree-cnt">{}</span></a>"#,
                        act_t,
                        encode_uri_component(&t.topic_id),
                        encode_uri_component(&media_type),
                        html_escape(&t.name),
                        t.doc_count
                    ));
                }
            }
        }
    }

    let render_card = |idx: usize,
                       is_top_badge: bool,
                       (hash, title, fmt, summary, tags, _fp): &(
                           String,
                           String,
                           String,
                           String,
                           Vec<String>,
                           Option<String>,
                       )|
     -> String {
        let is_visual = is_image_fmt(fmt) || is_video_fmt(fmt);
        let thumb_html = if is_visual {
            format!(
                r#"<div class="thumb"><img src="/api/v1/files/{}/thumbnail" loading="lazy" alt="{}" />{}</div>"#,
                encode_uri_component(hash),
                html_escape(title),
                if is_video_fmt(fmt) {
                    r#"<span class="vid">▶ 视频</span>"#
                } else {
                    ""
                }
            )
        } else {
            String::new()
        };
        let tags_str: String = tags
            .iter()
            .take(4)
            .map(|t| format!(r#"<span class="tag">#{}</span>"#, html_escape(t)))
            .collect();
        let top_html = if is_top_badge {
            format!(r#"<span class="top-badge">Top {}</span>"#, idx + 1)
        } else {
            String::new()
        };
        let hash_js = serde_json::to_string(hash).unwrap_or_else(|_| "\"\"".to_string());
        format!(
            r#"<div class="item">
  <div class="item-top">
    {thumb_html}
    <div class="meta">
      <div class="title-row">{top_html}<span class="badge">{badge}</span><span class="title" title="{title}">{title}</span></div>
      <div class="desc">{summary}</div>
    </div>
  </div>
  <div class="foot">
    <div class="tags">{tags_str}</div>
    <div class="btns">
      <button class="btn-sm primary" onclick='openInApp({hash_js},"preview",this)'>在 LanMesh 打开</button>
      <button class="btn-sm" onclick='openInApp({hash_js},"reveal",this)'>定位文件</button>
    </div>
  </div>
</div>"#,
            thumb_html = thumb_html,
            top_html = top_html,
            badge = html_escape(&format_badge(fmt)),
            title = html_escape(title),
            summary = html_escape(&summary.chars().take(140).collect::<String>()),
            tags_str = tags_str,
            hash_js = hash_js,
        )
    };

    let content_html = if items.is_empty() {
        r#"<div class="empty">当前目录下暂无已整理的知识库内容</div>"#.to_string()
    } else if !effective_query.is_empty() {
        // 搜索模式：最相关 Top 3 精选卡片 + 第 4 条起紧凑纯索引列表
        let top_count = items.len().min(3);
        let mut top_cards = String::new();
        for (i, item) in items.iter().take(top_count).enumerate() {
            top_cards.push_str(&render_card(i, true, item));
        }
        let mut html_out = format!(
            r#"<div class="sec-title">✨ 最相关推荐（Top {}）</div><div class="grid">{}</div>"#,
            top_count, top_cards
        );
        if items.len() > 3 {
            let mut rows = String::new();
            for (offset, (hash, title, fmt, summary, _tags, _fp)) in items.iter().skip(3).enumerate() {
                let hash_js = serde_json::to_string(hash).unwrap_or_else(|_| "\"\"".to_string());
                let short_sum: String = summary
                    .replace(['\r', '\n'], " ")
                    .chars()
                    .take(80)
                    .collect();
                rows.push_str(&format!(
                    r#"<div class="idx-row">
  <span class="idx-num">{}</span>
  <span class="badge">{}</span>
  <span class="idx-title" title="{}">{}</span>
  <span class="idx-desc">{}</span>
  <div class="btns">
    <button class="btn-sm primary" onclick='openInApp({},"preview",this)'>打开</button>
    <button class="btn-sm" onclick='openInApp({},"reveal",this)'>定位</button>
  </div>
</div>"#,
                    offset + 4,
                    html_escape(&format_badge(fmt)),
                    html_escape(title),
                    html_escape(title),
                    html_escape(&short_sum),
                    hash_js,
                    hash_js,
                ));
            }
            html_out.push_str(&format!(
                r#"<div class="sec-title" style="margin-top:18px;">更多相关索引（{} 项）</div><div class="idx-list">{}</div>"#,
                items.len() - 3,
                rows
            ));
        }
        html_out
    } else {
        // 目录浏览模式：完整视觉卡片网格
        let mut all_cards = String::new();
        for (i, item) in items.iter().enumerate() {
            all_cards.push_str(&render_card(i, false, item));
        }
        format!(r#"<div class="grid">{}</div>"#, all_cards)
    };

    let tabs = [("all", "全部"), ("doc", "文档"), ("image", "图片"), ("video", "视频")];
    let mut tabs_html = String::new();
    for (val, label) in tabs {
        let active = if media_type == val { "active" } else { "" };
        let mut qs = format!("media_type={}", val);
        if !query_str.is_empty() {
            qs.push_str(&format!("&q={}", encode_uri_component(&query_str)));
        }
        if !topic_id_filter.is_empty() {
            qs.push_str(&format!("&topic_id={}", encode_uri_component(&topic_id_filter)));
        }
        if !category_filter.is_empty() {
            qs.push_str(&format!("&category={}", encode_uri_component(&category_filter)));
        }
        if !person_filter.is_empty() {
            qs.push_str(&format!("&person={}", encode_uri_component(&person_filter)));
        }
        tabs_html.push_str(&format!(
            r#"<a class="pill {}" href="/kb-preview?{}">{}</a>"#,
            active, qs, label
        ));
    }

    let active_topic_name = all_topics
        .iter()
        .find(|t| t.topic_id == topic_id_filter)
        .map(|t| t.name.clone());

    let heading = if !query_str.is_empty() {
        format!("“{}” 检索结果（{} 项）", html_escape(&query_str), items.len())
    } else if !person_filter.is_empty() {
        format!("人物：{}（{} 项）", html_escape(&person_filter), items.len())
    } else if let Some(tn) = active_topic_name {
        format!("{}（{} 项）", html_escape(&tn), items.len())
    } else if !category_filter.is_empty() {
        format!("{}（{} 项）", html_escape(&category_filter), items.len())
    } else {
        format!("全部沉淀（{} 项）", items.len())
    };

    let html = format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>LanMesh 全媒体知识库</title>
<style>
  :root {{ --bg:#f5f8f5; --card:#ffffff; --line:#e2e8e2; --primary:#2e7d52; --primary-soft:#eaf5ee; --text:#1e293b; --muted:#64748b; }}
  * {{ box-sizing:border-box; }}
  html, body {{ height:100%; margin:0; background:var(--bg); color:var(--text); font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif; }}
  .layout {{ display:flex; height:100vh; overflow:hidden; }}
  .sidebar {{ width:228px; flex-shrink:0; background:#fff; border-right:1px solid var(--line); display:flex; flex-direction:column; overflow-y:auto; padding:12px 10px; gap:2px; }}
  .sidebar.collapsed {{ display:none; }}
  .brand {{ font-size:13px; font-weight:700; color:var(--primary); padding:4px 8px 10px; border-bottom:1px solid var(--line); margin-bottom:6px; }}
  .tree-sec {{ font-size:11px; font-weight:700; color:#94a3b8; padding:10px 8px 4px; letter-spacing:.03em; }}
  .tree-node {{ display:flex; align-items:center; justify-content:space-between; gap:6px; text-decoration:none; color:#334155; font-size:12px; padding:6px 8px; border-radius:8px; transition:.12s; }}
  .tree-node:hover {{ background:#f1f5f9; }}
  .tree-node.active {{ background:var(--primary-soft); color:var(--primary); font-weight:700; }}
  .tree-l1 {{ font-weight:600; }}
  .tree-l2 {{ padding-left:20px; font-size:12px; }}
  .tree-l3 {{ padding-left:34px; font-size:11.5px; color:var(--muted); }}
  .tree-label {{ white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }}
  .tree-cnt {{ font-size:10px; font-family:ui-monospace,Consolas,monospace; opacity:.7; flex-shrink:0; }}
  .main {{ flex:1; min-width:0; overflow-y:auto; padding:16px 18px; }}
  .topbar {{ display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; margin-bottom:12px; }}
  .title-wrap {{ display:flex; align-items:center; gap:8px; }}
  .toggle-btn {{ border:1px solid var(--line); background:#fff; color:var(--text); padding:5px 9px; border-radius:8px; font-size:12px; cursor:pointer; }}
  .heading {{ font-size:15px; font-weight:700; }}
  .search-form {{ display:flex; gap:6px; flex-wrap:wrap; align-items:center; }}
  .search-form input {{ padding:6px 10px; border:1px solid var(--line); border-radius:9px; font-size:12px; width:210px; background:#fff; }}
  .search-form button {{ padding:6px 12px; border:none; border-radius:9px; background:var(--primary); color:#fff; font-size:12px; font-weight:600; cursor:pointer; }}
  .pills {{ display:flex; gap:6px; margin-bottom:14px; flex-wrap:wrap; }}
  .pill {{ text-decoration:none; font-size:12px; padding:4px 12px; border-radius:999px; border:1px solid var(--line); background:#fff; color:var(--muted); font-weight:500; }}
  .pill.active {{ background:var(--primary); color:#fff; border-color:var(--primary); }}
  .grid {{ display:grid; grid-template-columns:repeat(auto-fill,minmax(300px,1fr)); gap:12px; }}
  .item {{ background:var(--card); border:1px solid var(--line); border-radius:14px; padding:13px; display:flex; flex-direction:column; justify-content:space-between; gap:10px; box-shadow:0 2px 8px rgba(15,23,42,.04); }}
  .item-top {{ display:flex; gap:11px; align-items:flex-start; }}
  .thumb {{ position:relative; width:76px; height:76px; border-radius:10px; overflow:hidden; flex-shrink:0; border:1px solid var(--line); background:#f1f5f9; }}
  .thumb img {{ width:100%; height:100%; object-fit:cover; display:block; }}
  .vid {{ position:absolute; right:4px; bottom:4px; background:rgba(0,0,0,.72); color:#fff; font-size:10px; padding:1px 5px; border-radius:5px; }}
  .meta {{ min-width:0; flex:1; }}
  .title-row {{ display:flex; align-items:center; gap:6px; margin-bottom:5px; }}
  .badge {{ background:var(--primary-soft); color:var(--primary); font-size:10px; font-weight:700; padding:2px 6px; border-radius:6px; flex-shrink:0; }}
  .top-badge {{ background:var(--primary); color:#fff; font-size:10px; font-weight:700; padding:2px 6px; border-radius:6px; flex-shrink:0; }}
  .sec-title {{ font-size:12px; font-weight:700; color:var(--muted); margin:0 0 10px; }}
  .idx-list {{ background:#fff; border:1px solid var(--line); border-radius:12px; overflow:hidden; }}
  .idx-row {{ display:flex; align-items:center; gap:10px; padding:9px 12px; border-bottom:1px solid #f1f5f9; font-size:12px; }}
  .idx-row:last-child {{ border-bottom:none; }}
  .idx-row:hover {{ background:#f8fafc; }}
  .idx-num {{ width:20px; text-align:right; color:#94a3b8; font-family:ui-monospace,Consolas,monospace; font-size:11px; flex-shrink:0; }}
  .idx-title {{ font-weight:600; color:var(--text); max-width:240px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; flex-shrink:0; }}
  .idx-desc {{ color:var(--muted); font-size:11.5px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; flex:1; min-width:0; }}
  .title {{ font-size:13px; font-weight:600; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }}
  .desc {{ font-size:12px; color:var(--muted); line-height:1.5; display:-webkit-box; -webkit-line-clamp:3; -webkit-box-orient:vertical; overflow:hidden; }}
  .foot {{ display:flex; align-items:center; justify-content:space-between; gap:8px; padding-top:8px; border-top:1px solid #f1f5f9; flex-wrap:wrap; }}
  .tags {{ display:flex; gap:4px; flex-wrap:wrap; }}
  .tag {{ font-size:10px; color:var(--muted); background:#f1f5f9; padding:2px 6px; border-radius:5px; }}
  .btns {{ display:flex; gap:6px; flex-shrink:0; }}
  .btn-sm {{ border:1px solid var(--line); background:#fff; color:var(--text); font-size:11px; padding:4px 9px; border-radius:8px; cursor:pointer; font-weight:600; }}
  .btn-sm.primary {{ background:var(--primary); color:#fff; border-color:var(--primary); }}
  .empty {{ text-align:center; padding:48px 16px; color:var(--muted); font-size:13px; background:#fff; border-radius:14px; border:1px dashed var(--line); }}
  .toast {{ position:fixed; right:16px; bottom:16px; background:#1e293b; color:#fff; font-size:12px; padding:8px 14px; border-radius:10px; opacity:0; transition:.2s; pointer-events:none; }}
  .toast.show {{ opacity:1; }}
  @media (max-width: 720px) {{ .sidebar {{ width:180px; }} }}
</style>
</head>
<body>
<div class="layout">
  <aside id="sidebar" class="sidebar">
    <div class="brand">LanMesh 知识目录</div>
    {tree_html}
  </aside>
  <main class="main">
    <div class="topbar">
      <div class="title-wrap">
        <button class="toggle-btn" onclick="document.getElementById('sidebar').classList.toggle('collapsed')" title="展开/收起目录树">☰ 目录</button>
        <div class="heading">{heading}</div>
      </div>
      <form class="search-form" method="get" action="/kb-preview">
        <input type="text" name="q" value="{q_val}" placeholder="搜索文档、照片、视频或人物..." />
        <input type="hidden" name="media_type" value="{media_type}" />
        <button type="submit">搜索</button>
      </form>
    </div>
    <div class="pills">{tabs_html}</div>
    {content_html}
  </main>
</div>
<div id="toast" class="toast"></div>
<script>
let toastTimer = null;
function showToast(msg) {{
  const el = document.getElementById('toast');
  el.textContent = msg;
  el.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 2500);
}}
async function openInApp(fileHash, mode, btn) {{
  const old = btn.textContent;
  btn.disabled = true;
  try {{
    const res = await fetch('/api/v1/kb/open-in-app', {{
      method: 'POST',
      headers: {{ 'Content-Type': 'application/json' }},
      body: JSON.stringify({{ file_hash: fileHash, mode }})
    }});
    const data = await res.json();
    showToast(data.success ? (data.data?.message || '已触发') : (data.message || '操作失败'));
  }} catch (e) {{
    showToast('无法连接本机 LanMesh 服务');
  }} finally {{
    btn.disabled = false;
    btn.textContent = old;
  }}
}}
</script>
</body>
</html>"#,
        tree_html = tree_html,
        heading = heading,
        q_val = html_escape(&query_str),
        media_type = html_escape(&media_type),
        tabs_html = tabs_html,
        content_html = content_html,
    );

    Html(html)
}
