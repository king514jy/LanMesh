use crate::state::{ActivePlayerSession, DaemonState};
use axum::{extract::State, response::Json};
use mesh_protocol::rest::{ApiResponse, LaunchPlayerRequest, PlayerStatusResponse};
use mesh_protocol::ws::WsServerMessage;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tracing::{info, warn};

#[derive(Debug, Clone, PartialEq, Eq)]
enum PlayerKind {
    Mpv,
    Vlc,
    PotPlayer,
    SystemDefault,
}

#[derive(Debug, Clone)]
struct PlayerCandidate {
    kind: PlayerKind,
    name: String,
    exe_path: Option<PathBuf>,
}

fn is_mpv_healthy(path: &Path) -> bool {
    // 运行轻量测试，确保该 mpv 二进制文件不缺依赖、不报 OpenSSL assertion 崩溃
    let mut cmd = Command::new(path);
    cmd.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW = 0x08000000
        cmd.creation_flags(0x08000000);
    }
    match cmd.output() {
        Ok(output) => {
            if output.status.success() {
                true
            } else {
                let err_str = String::from_utf8_lossy(&output.stderr);
                warn!(
                    "MPV binary at {:?} failed sanity check (exit code {:?}): {}",
                    path,
                    output.status.code(),
                    err_str.trim()
                );
                false
            }
        }
        Err(e) => {
            warn!("Failed to execute MPV candidate at {:?}: {}", path, e);
            false
        }
    }
}

fn collect_player_candidates() -> Vec<PlayerCandidate> {
    let mut candidates = Vec::new();

    // 1. 搜寻并校验 MPV
    let mut mpv_paths = Vec::new();

    // 1.0 环境变量最高优先级直指 MPV 路径
    if let Ok(custom_mpv) = std::env::var("LANMESH_MPV_PATH") {
        mpv_paths.push(PathBuf::from(custom_mpv));
    }

    // 1.1 从分离配置的 bin 目录中查找 mpv (优先子目录 bin/mpv/mpv[.exe]，兼容 bin/mpv[.exe] 及 macOS .app bundle)
    for bin_dir in mesh_core::config::resolve_bin_dirs() {
        #[cfg(windows)]
        {
            mpv_paths.push(bin_dir.join("mpv").join("mpv.exe"));
            mpv_paths.push(bin_dir.join("mpv.exe"));
        }
        #[cfg(not(windows))]
        {
            mpv_paths.push(bin_dir.join("mpv").join("mpv"));
            mpv_paths.push(bin_dir.join("mpv"));
        }
        #[cfg(target_os = "macos")]
        {
            mpv_paths.push(
                bin_dir
                    .join("mpv")
                    .join("mpv.app")
                    .join("Contents")
                    .join("MacOS")
                    .join("mpv"),
            );
            mpv_paths.push(
                bin_dir
                    .join("mpv.app")
                    .join("Contents")
                    .join("MacOS")
                    .join("mpv"),
            );
        }
    }

    // 1.2 系统 PATH 及常见安装路径中的 mpv
    #[cfg(windows)]
    {
        if let Ok(output) = Command::new("where.exe").arg("mpv").output() {
            if output.status.success() {
                let s = String::from_utf8_lossy(&output.stdout);
                for line in s.lines() {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        mpv_paths.push(PathBuf::from(trimmed));
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(output) = Command::new("which").arg("mpv").output() {
            if output.status.success() {
                let s = String::from_utf8_lossy(&output.stdout);
                for line in s.lines() {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        mpv_paths.push(PathBuf::from(trimmed));
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        mpv_paths.push(PathBuf::from("/opt/homebrew/bin/mpv"));
        mpv_paths.push(PathBuf::from("/usr/local/bin/mpv"));
        mpv_paths.push(PathBuf::from("/Applications/mpv.app/Contents/MacOS/mpv"));
    }

    for p in mpv_paths {
        if p.exists() && is_mpv_healthy(&p) {
            info!("Found healthy MPV player at: {:?}", p);
            candidates.push(PlayerCandidate {
                kind: PlayerKind::Mpv,
                name: "MPV 硬件加速播放器".to_string(),
                exe_path: Some(p),
            });
            break;
        }
    }

    // 2. 搜寻 VLC
    #[cfg(windows)]
    {
        let vlc_candidates = [
            PathBuf::from(r"C:\Program Files\VideoLAN\VLC\vlc.exe"),
            PathBuf::from(r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe"),
        ];
        for v in &vlc_candidates {
            if v.exists() {
                info!("Found VLC player at: {:?}", v);
                candidates.push(PlayerCandidate {
                    kind: PlayerKind::Vlc,
                    name: "VLC 高清播放器".to_string(),
                    exe_path: Some(v.clone()),
                });
                break;
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let vlc_mac = PathBuf::from("/Applications/VLC.app/Contents/MacOS/VLC");
        if vlc_mac.exists() {
            info!("Found VLC player at: {:?}", vlc_mac);
            candidates.push(PlayerCandidate {
                kind: PlayerKind::Vlc,
                name: "VLC 高清播放器".to_string(),
                exe_path: Some(vlc_mac),
            });
        }
    }

    // 3. 搜寻 PotPlayer
    #[cfg(windows)]
    {
        let pot_candidates = [
            PathBuf::from(r"C:\Program Files\DAUM\PotPlayer\PotPlayer64.exe"),
            PathBuf::from(r"C:\Program Files (x86)\DAUM\PotPlayer\PotPlayerMini64.exe"),
            PathBuf::from(r"C:\Program Files\PotPlayer\PotPlayer64.exe"),
            PathBuf::from(r"C:\Program Files (x86)\PotPlayer\PotPlayerMini64.exe"),
        ];
        for p in &pot_candidates {
            if p.exists() {
                info!("Found PotPlayer at: {:?}", p);
                candidates.push(PlayerCandidate {
                    kind: PlayerKind::PotPlayer,
                    name: "PotPlayer 播放器".to_string(),
                    exe_path: Some(p.clone()),
                });
                break;
            }
        }
    }

    // 4. 兜底方案：系统默认播放器
    candidates.push(PlayerCandidate {
        kind: PlayerKind::SystemDefault,
        name: "系统关联播放器".to_string(),
        exe_path: None,
    });

    candidates
}

fn build_player_command(
    candidate: &PlayerCandidate,
    target_source: &str,
    display_title: &str,
) -> Command {
    match &candidate.kind {
        PlayerKind::Mpv => {
            let path = candidate
                .exe_path
                .clone()
                .unwrap_or_else(|| PathBuf::from("mpv"));
            let mut c = Command::new(&path);
            if let Some(parent) = path.parent() {
                c.current_dir(parent);
            }
            c.arg(target_source)
                .arg("--hwdec=auto-safe")
                .arg(format!("--title=LanMesh 影音 · {}", display_title))
                .arg("--force-window=yes")
                .arg("--keep-open=no");
            c
        }
        PlayerKind::Vlc => {
            let path = candidate
                .exe_path
                .clone()
                .unwrap_or_else(|| PathBuf::from("vlc"));
            let mut c = Command::new(path);
            c.arg(target_source)
                .arg(format!("--meta-title=LanMesh 影音 · {}", display_title));
            c
        }
        PlayerKind::PotPlayer => {
            let path = candidate
                .exe_path
                .clone()
                .unwrap_or_else(|| PathBuf::from("PotPlayer64.exe"));
            let mut c = Command::new(path);
            c.arg(target_source);
            c
        }
        PlayerKind::SystemDefault => {
            #[cfg(windows)]
            {
                let mut c = Command::new("rundll32.exe");
                c.args(["url.dll,FileProtocolHandler", target_source]);
                c
            }
            #[cfg(target_os = "macos")]
            {
                let mut c = Command::new("open");
                c.arg(target_source);
                c
            }
            #[cfg(all(not(windows), not(target_os = "macos")))]
            {
                let mut c = Command::new("xdg-open");
                c.arg(target_source);
                c
            }
        }
    }
}

pub async fn get_player_status_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<PlayerStatusResponse>> {
    let session = state.active_player.lock().unwrap().clone();
    let res = match session {
        Some(s) => PlayerStatusResponse {
            is_running: true,
            player_name: Some(s.player_name),
            current_title: Some(s.title),
        },
        None => PlayerStatusResponse {
            is_running: false,
            player_name: None,
            current_title: None,
        },
    };
    Json(ApiResponse::ok(res))
}

pub async fn launch_player_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<LaunchPlayerRequest>,
) -> Json<ApiResponse<bool>> {
    info!(
        "Received launch player request: url={}, file_path={:?}",
        payload.url, payload.file_path
    );

    let display_title = payload
        .title
        .clone()
        .unwrap_or_else(|| "LanMesh 媒体播放".to_string());

    // 决定播放源：如果本地物理路径真实存在，优先直传本地物理路径避免网络开销；否则直传 HTTP 串流 URL
    let target_source = if let Some(ref fp) = payload.file_path {
        let p = Path::new(fp);
        if p.exists() {
            p.to_string_lossy().to_string()
        } else {
            payload.url.clone()
        }
    } else {
        payload.url.clone()
    };

    let candidates = collect_player_candidates();
    info!("Collected {} player candidates for launch", candidates.len());

    let mut last_err = String::from("无可用播放器");

    for cand in candidates {
        info!("Attempting to launch player: {} ({:?})", cand.name, cand.kind);
        let mut cmd = build_player_command(&cand, &target_source, &display_title);

        match cmd.spawn() {
            Ok(mut child) => {
                // 等待微小时间 (80ms) 探知进程是否瞬间自毁崩溃 (如遇到 OpenSSL 断言错误)
                std::thread::sleep(std::time::Duration::from_millis(80));
                match child.try_wait() {
                    Ok(Some(status)) if !status.success() => {
                        warn!(
                            "Player {} exited prematurely with error status: {:?}, falling back to next candidate",
                            cand.name, status
                        );
                        last_err = format!("播放器 {} 异常退出: {:?}", cand.name, status);
                        continue;
                    }
                    _ => {}
                }

                let player_name = cand.name.clone();
                info!("Successfully launched {} for media: {}", player_name, display_title);

                // 更新状态
                {
                    let mut p = state.active_player.lock().unwrap();
                    *p = Some(ActivePlayerSession {
                        player_name: player_name.clone(),
                        title: display_title.clone(),
                        started_at: chrono::Utc::now().timestamp_millis(),
                    });
                }

                // WebSocket 广播：播放器启动
                let _ = state.ws_sender.send(WsServerMessage::PlayerStatus {
                    is_running: true,
                    player_name: Some(player_name.clone()),
                    file_name: Some(display_title.clone()),
                });

                // 异步后台监控子进程退出生命周期
                let state_clone = state.clone();
                let title_clone = display_title.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = child.wait();
                    info!("Dedicated player exited for media: {}", title_clone);

                    // 清除状态
                    {
                        let mut p = state_clone.active_player.lock().unwrap();
                        *p = None;
                    }

                    // WebSocket 广播：播放器退出，让前端恢复状态
                    let _ = state_clone.ws_sender.send(WsServerMessage::PlayerStatus {
                        is_running: false,
                        player_name: None,
                        file_name: None,
                    });
                });

                return Json(ApiResponse::ok(true));
            }
            Err(e) => {
                warn!("Failed to spawn {}: {}, trying next fallback", cand.name, e);
                last_err = e.to_string();
            }
        }
    }

    warn!("All player candidates failed to launch: {}", last_err);
    Json(ApiResponse::err(500, format!("启动播放器失败: {}", last_err)))
}
