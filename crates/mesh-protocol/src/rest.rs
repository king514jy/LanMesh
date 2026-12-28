use crate::capability::NodeInfo;
use serde::{Deserialize, Serialize};

/// Standard API response wrapper
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub code: i32,
    pub message: String,
    pub data: Option<T>,
}

impl<T> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        Self {
            success: true,
            code: 0,
            message: "ok".to_string(),
            data: Some(data),
        }
    }

    pub fn err(code: i32, message: impl Into<String>) -> Self {
        Self {
            success: false,
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// Active background task snapshot for polling
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveTaskInfo {
    pub task_id: String,
    pub title: String,
    pub progress: f32, // 0.0 to 1.0
    pub completed: usize,
    pub total: usize,
    pub status: String, // "running", "completed", "idle"
    pub updated_at: i64,
}

/// Dual-track task snapshot separating short-lived foreground interactive tasks
/// (floating pill) from long-running background content/index tasks (footer status bar).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveTasksSnapshot {
    pub foreground: Option<ActiveTaskInfo>,
    pub background: Vec<ActiveTaskInfo>,
    pub indexed_files_count: u64,
}

/// Node health, status and configuration summary
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatusResponse {
    pub node: NodeInfo,
    pub uptime_secs: u64,
    pub online_peers_count: usize,
    pub indexed_files_count: u64,
    pub pending_tasks_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_task: Option<ActiveTaskInfo>,
}

/// Request to launch dedicated external media player (e.g. mpv / vlc)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchPlayerRequest {
    pub url: String,
    pub title: Option<String>,
    pub file_path: Option<String>,
}

/// Dedicated media player execution status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerStatusResponse {
    pub is_running: bool,
    pub player_name: Option<String>,
    pub current_title: Option<String>,
}

/// Search request parameters
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
    pub federated: Option<bool>, // Whether to query peers in LAN
    pub file_types: Option<Vec<String>>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub directory: Option<String>, // Optional directory or path prefix filter
}

fn default_search_limit() -> usize {
    50
}

/// Music metadata for audio search/browse item
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicMetaItem {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub has_lyrics: bool,
}

/// Music folder processing summary
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicFolderSummary {
    pub total_tracks: usize,
    pub completed_tracks: usize,
    pub pending_tasks: usize,
    pub is_processing: bool,
}

/// Photo EXIF & GPS metadata for image search/browse item
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhotoMetaItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default)]
    pub orientation: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_make: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal_length: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aperture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutter_speed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso: Option<u32>,
}

/// Single search hit item
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResultItem {
    pub file_hash: String,
    pub file_name: String,
    pub file_path: String,
    pub file_size: u64,
    pub mime_type: String,
    pub source_node_id: String,
    pub source_node_name: String,
    pub score: f32,
    pub snippet: Option<String>,
    pub created_at: Option<String>,
    pub thumbnail_url: Option<String>,
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movie_title: Option<String>,
    #[serde(default)]
    pub music_meta: Option<MusicMetaItem>,
    #[serde(default)]
    pub has_lyrics: Option<bool>,
    #[serde(default)]
    pub image_width: Option<u32>,
    #[serde(default)]
    pub image_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo_meta: Option<PhotoMetaItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_dir: Option<bool>,
}

/// Search response with hits and peer stats
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub total_hits: usize,
    pub hits: Vec<SearchResultItem>,
    pub responding_nodes: Vec<String>,
    pub elapsed_ms: u64,
}

/// Clipboard payload for REST /api/v1/clipboard
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardPayload {
    pub content_type: String, // "text/plain", "image/png"
    pub data: String,         // UTF-8 text or Base64 data
    pub source_device: Option<String>,
    pub timestamp: Option<i64>,
}

/// Filter configuration for shared directories
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShareFilterConfig {
    /// 勾选的被过滤子目录（存储相对于共享根的相对路径，如 ["temp", "docs/secret"]）
    #[serde(default)]
    pub ignored_subdirs: Vec<String>,
    /// 常规过滤枚举项（如 "hidden", "system", "dev_build", "temp"）
    #[serde(default = "default_ignored_enums")]
    pub ignored_enums: Vec<String>,
    /// 自定义规则（类似 Syncthing 语法，如 "*.log", "!important.log", "dist/**"）
    #[serde(default)]
    pub custom_rules: Vec<String>,
}

impl Default for ShareFilterConfig {
    fn default() -> Self {
        Self {
            ignored_subdirs: Vec::new(),
            ignored_enums: default_ignored_enums(),
            custom_rules: Vec::new(),
        }
    }
}

pub fn default_ignored_enums() -> Vec<String> {
    vec![
        "hidden".to_string(),
        "system".to_string(),
        "dev_build".to_string(),
        "temp".to_string(),
    ]
}

/// Request to update directory filter configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateShareFilterRequest {
    pub path: String,
    pub filter: ShareFilterConfig,
}

/// Request to fetch subdirectory tree nodes for TreeSelect
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubdirTreeNodeRequest {
    pub path: String,
    #[serde(default)]
    pub relative_path: Option<String>,
}

/// Subdirectory tree node for TreeSelect component
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubdirTreeNode {
    pub key: String,       // 相对路径，如 "src" 或 "src/components"
    pub label: String,     // 目录名，如 "components"
    pub data: String,      // 相对路径
    pub leaf: bool,        // 是否没有下级子目录
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SubdirTreeNode>,
}

/// Shared directory configuration (also represents local-only private indexed libraries when is_shared=false)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedDirectoryConfig {
    pub path: String,
    pub name: String,
    pub enabled: bool,
    pub watch: bool,
    #[serde(default = "default_is_shared")]
    pub is_shared: bool,
    pub is_read_only: bool,
    #[serde(default = "default_is_writable")]
    pub is_writable: bool,
    #[serde(default = "default_write_mode")]
    pub write_mode: String, // "all" | "whitelist" | "readonly"
    #[serde(default)]
    pub allowed_macs: Vec<String>,
    #[serde(default)]
    pub filter: ShareFilterConfig,
}

fn default_is_shared() -> bool {
    true
}

fn default_is_writable() -> bool {
    true
}

fn default_write_mode() -> String {
    "all".to_string()
}

/// Request to update directory write permissions & whitelist
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSharePermissionRequest {
    pub path: String,
    pub is_writable: bool,
    pub write_mode: String, // "all", "whitelist", "readonly"
    #[serde(default)]
    pub allowed_macs: Vec<String>,
}

/// Request to toggle LAN sharing visibility for a managed directory
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateShareVisibilityRequest {
    pub path: String,
    pub is_shared: bool,
}

/// Local physical drive / shortcut entry for unindexed full-disk browsing
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDriveDto {
    pub path: String,
    pub name: String,
    pub available_bytes: u64,
    pub drive_type: String, // "fixed" | "shortcut"
}

/// Result returned after uploading / writing a file
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileUploadResult {
    pub file_name: String,
    pub file_path: String,
    pub file_size: u64,
    pub file_hash: String,
}

/// Compute Task Batch DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskBatchRequest {
    pub batch_id: String,
    pub operator: String, // "vlm_caption", "ocr", "face_encoding"
    pub file_hashes: Vec<String>,
    pub priority: i32,
}

/// Compute Task Result DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskResultReport {
    pub batch_id: String,
    pub worker_node_id: String,
    pub file_hash: String,
    pub success: bool,
    pub result_json: Option<String>,
    pub error_message: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_screenshot_hotkey() -> String {
    "Ctrl+Alt+A".to_string()
}

fn default_receive_mode() -> String {
    "auto".to_string()
}

fn default_tray_click_action() -> String {
    "main".to_string()
}

fn default_mini_window_hotkey() -> String {
    "Ctrl+`".to_string()
}

/// System configuration update request (port, name, thumbnail directory, autostart, auto restart)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemConfigUpdateReq {
    pub port: Option<u16>,
    pub node_name: Option<String>,
    pub thumbnail_dir: Option<String>,
    pub inbox_dir: Option<String>,
    pub autostart: Option<bool>,
    pub screenshot_hotkey: Option<String>,
    pub receive_mode: Option<String>,
    pub tray_click_action: Option<String>,
    pub mini_window_hotkey: Option<String>,
    pub enable_compute: Option<bool>,
    pub drag_sensing_enabled: Option<bool>,
    #[serde(default = "default_true")]
    pub restart: bool,
}

/// System configuration response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemConfigResponse {
    pub current_port: u16,
    pub saved_port: Option<u16>,
    pub node_name: String,
    pub node_id: String,
    pub mac_address: String,
    pub ip: String,
    #[serde(default)]
    pub thumbnail_dir: String,
    #[serde(default)]
    pub inbox_dir: String,
    #[serde(default)]
    pub default_inbox_dir: Option<String>,
    #[serde(default)]
    pub download_dir: Option<String>,
    #[serde(default = "default_true")]
    pub autostart: bool,
    #[serde(default = "default_screenshot_hotkey")]
    pub screenshot_hotkey: String,
    #[serde(default = "default_receive_mode")]
    pub receive_mode: String,
    #[serde(default = "default_tray_click_action")]
    pub tray_click_action: String,
    #[serde(default = "default_mini_window_hotkey")]
    pub mini_window_hotkey: String,
    #[serde(default = "default_true")]
    pub drag_sensing_enabled: bool,
    #[serde(default)]
    pub enable_compute: bool,
    #[serde(default)]
    pub hardware_gpu: Option<String>,
    #[serde(default)]
    pub can_compute_assist: bool,
    #[serde(default)]
    pub compute_assist_mode: String,
    #[serde(default)]
    pub compute_assist_reason: String,
    #[serde(default)]
    pub has_external_ai: bool,
    #[serde(default)]
    pub hardware_summary: Option<String>,
}

/// Transfer Record DTO for SQLite transfer_history
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferRecordDto {
    pub id: String,
    pub direction: String, // "send" or "receive"
    pub peer_id: Option<String>,
    pub peer_name: String,
    pub peer_ip: Option<String>,
    pub file_name: String,
    pub file_size: u64,
    pub local_path: String,
    pub status: String, // "success", "failed", "canceled"
    pub error_msg: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub group_id: Option<String>,
    pub item_type: Option<String>, // "file" or "text"
    pub text_content: Option<String>,
}

/// Request to initialize a 10MB chunked upload session
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadInitRequest {
    pub file_name: String,
    pub total_size: u64,
    pub total_chunks: usize,
    #[serde(default = "default_chunk_size")]
    pub chunk_size: u64,
    pub file_hash: Option<String>,
    pub target_dir: Option<String>,
    pub relative_path: Option<String>,
    pub client_mac: Option<String>,
    pub client_name: Option<String>,
    pub group_id: Option<String>,
}

fn default_chunk_size() -> u64 {
    10 * 1024 * 1024 // 10MB 标准规范分片
}

/// Response returned when a 10MB chunked upload session is initialized
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadInitResponse {
    pub transfer_id: String,
    pub chunk_size: u64,
    pub total_chunks: usize,
    pub target_path: String,
    #[serde(default)]
    pub resumed_offset: u64,
}

/// Request to finalize a chunked upload
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkUploadFinishRequest {
    pub transfer_id: String,
}

/// Request payload for POST /api/v1/files/browse
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrowseRequest {
    /// Target physical directory path to browse. If None or empty, returns share roots.
    pub directory: Option<String>,
    /// Whether to include direct files under this directory (default: true).
    pub include_files: Option<bool>,
    /// Limit of direct files to return (default: 200).
    pub limit: Option<usize>,
    /// Paging offset of files (default: 0).
    #[serde(default)]
    pub offset: Option<usize>,
}

/// Directory entry DTO for physical subfolders
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderEntryDto {
    pub name: String,
    pub path: String,
    pub modified_at: i64,
    pub item_count: usize,
    pub is_empty: bool,
}

/// Standardized directory browsing response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowseResponse {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub is_share_root: bool,
    pub is_writable: bool,
    pub subdirectories: Vec<FolderEntryDto>,
    pub files: Vec<SearchResultItem>,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub total_subdirectories: usize,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub music_summary: Option<MusicFolderSummary>,
    #[serde(default)]
    pub index_status: Option<String>,
    #[serde(default)]
    pub managed_root: Option<String>,
}

/// AI Provider configuration entity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderConfig {
    pub id: String,
    pub name: String,
    /// "ollama" | "openai_compatible" | "embedded_onnx"
    pub driver_type: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub custom_headers: Option<String>,
    #[serde(default = "default_ai_timeout")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_at: i64,
}

fn default_ai_timeout() -> u64 {
    30000
}

/// Business feature slot to AI provider & model binding
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiSlotBinding {
    /// e.g. "translation" | "doc_reading" | "multimodal_vision"
    pub slot_id: String,
    pub provider_id: String,
    pub model_name: String,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default)]
    pub fallback_provider_id: Option<String>,
    #[serde(default)]
    pub updated_at: i64,
}

fn default_temperature() -> f32 {
    0.3
}

/// Request to test provider connectivity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderTestRequest {
    pub driver_type: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// Connectivity test response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderTestResponse {
    pub success: bool,
    pub latency_ms: u64,
    pub message: String,
    #[serde(default)]
    pub models_found: usize,
}

/// Detected model item from provider
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelItem {
    pub name: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub modified_at: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Response containing available models for a provider
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderModelsResponse {
    pub provider_id: String,
    pub models: Vec<AiModelItem>,
}

fn default_recommended_concurrency() -> usize {
    1
}

/// System hardware and GPU information snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemHardwareInfo {
    pub gpu_name: String,
    pub vram_mb: u64,
    pub total_ram_mb: u64,
    pub is_dedicated_gpu: bool,
    pub recommendation_tag: String,
    #[serde(default = "default_recommended_concurrency")]
    pub recommended_concurrency: usize,
}

/// Request to deploy and run an Ollama model via native terminal
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelDeployRequest {
    pub model_name: String,
}

/// Response after launching model deployment process
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelDeployResponse {
    pub success: bool,
    pub message: String,
    pub command_executed: String,
}

/// Unified AI execution request dispatched through global queue
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiExecuteRequest {
    /// Slot identifier, e.g. "translate", "music_ner", "doc_reading", "general"
    #[serde(default)]
    pub slot_id: Option<String>,
    /// Explicit provider ID override (optional)
    #[serde(default)]
    pub provider_id: Option<String>,
    /// Explicit model name override (optional)
    #[serde(default)]
    pub model_name: Option<String>,
    /// User prompt content
    pub prompt: String,
    /// Optional system instruction
    #[serde(default)]
    pub system_prompt: Option<String>,
    /// Execution priority: 10 = VIP interactive (screenshot, user click), 0 = background batch
    #[serde(default = "default_ai_priority")]
    pub priority: i32,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

fn default_ai_priority() -> i32 {
    0
}

/// Unified AI execution response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiExecuteResponse {
    pub success: bool,
    pub output_text: String,
    pub provider_used: String,
    pub model_used: String,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
}

/// Status of the global AI dispatcher task queue
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiQueueStatus {
    pub is_busy: bool,
    #[serde(default)]
    pub active_tasks_count: usize,
    pub active_task_slot: Option<String>,
    pub pending_tasks_count: usize,
    pub max_concurrency: usize,
    pub provider_in_use: Option<String>,
}

/// AI concurrency settings and hardware recommendation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConcurrencyConfig {
    pub max_concurrency: usize,
    pub recommended_concurrency: usize,
}

/// Request to update AI concurrency limit
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateAiConcurrencyRequest {
    pub max_concurrency: usize,
}

// ==================== 流式归档高速管道协议 (Tar + Zstd Zero-Copy) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamArchiveInitRequest {
    pub folder_name: String,
    pub total_files: usize,
    pub total_dirs: usize,
    pub uncompressed_bytes: u64,
    pub target_dir: Option<String>,
    pub client_mac: Option<String>,
    pub client_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamArchiveInitResponse {
    pub stream_id: String,
    pub target_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendFolderStreamRequest {
    pub folder_path: String,
    pub target_ip: String,
    pub target_port: u16,
    pub candidate_ips: Option<Vec<String>>,
    pub target_dir: Option<String>,
    pub client_mac: Option<String>,
    pub client_name: Option<String>,
    pub peer_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendFolderStreamResponse {
    pub stream_id: String,
    pub folder_name: String,
    pub total_files: usize,
    pub uncompressed_bytes: u64,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullFolderStreamRequest {
    pub remote_ip: String,
    pub remote_port: u16,
    pub candidate_ips: Option<Vec<String>>,
    pub remote_folder_path: String,
    pub target_dir: Option<String>,
    pub folder_name: Option<String>,
    pub peer_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullFolderStreamResponse {
    pub stream_id: String,
    pub folder_name: String,
    pub saved_to: String,
    pub total_files: usize,
    pub uncompressed_bytes: u64,
    pub success: bool,
    pub message: String,
}

// ==========================================
// External Storage Mounts (WebDAV / SMB) DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageMountDto {
    pub mount_id: String,
    pub name: String,
    pub protocol: String, // "webdav" | "smb"
    pub endpoint_url: String,
    pub root_path: String,
    pub auth_type: String, // "none" | "basic" | "ntlm"
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub is_readonly: bool,
    pub is_enabled: bool,
    pub bind_interface: String, // "auto" or specific IP
    pub status: String, // "active" | "offline" | "error"
    pub last_error: Option<String>,
    pub last_synced_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_mac: Option<String>,
    #[serde(default = "default_true")]
    pub allow_index_search: bool,
    #[serde(default = "default_true")]
    pub allow_mcp_read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateMountRequest {
    pub name: String,
    pub protocol: String, // "webdav" | "smb" | "baidu"
    pub endpoint_url: String,
    pub root_path: Option<String>,
    pub auth_type: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub is_readonly: Option<bool>,
    pub bind_interface: Option<String>,
    pub extra_json: Option<String>,
    pub allow_index_search: Option<bool>,
    pub allow_mcp_read: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateMountRequest {
    pub name: Option<String>,
    pub endpoint_url: Option<String>,
    pub root_path: Option<String>,
    pub auth_type: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub is_readonly: Option<bool>,
    pub is_enabled: Option<bool>,
    pub bind_interface: Option<String>,
    pub extra_json: Option<String>,
    pub allow_index_search: Option<bool>,
    pub allow_mcp_read: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MountedFileDto {
    pub mount_id: String,
    pub relative_path: String,
    pub parent_dir: String,
    pub file_name: String,
    pub file_size: u64,
    pub mime_type: String,
    pub etag: Option<String>,
    pub modified_at: i64,
    pub virtual_hash: String,
    pub thumbnail_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movie_title: Option<String>,
    pub is_dir: bool,
    pub has_gps: bool,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub taken_at: Option<i64>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MountedBrowseResponse {
    pub mount_id: String,
    pub current_path: String,
    pub parent_path: Option<String>,
    pub directories: Vec<String>,
    pub files: Vec<MountedFileDto>,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExploreRemoteRequest {
    pub protocol: String,
    pub endpoint_url: String,
    pub path: Option<String>,
    pub auth_type: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub bind_interface: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExploreRemoteResponse {
    pub current_path: String,
    pub directories: Vec<String>,
}

/// Request payload for fetching all photo footprint coordinates in an album/directory
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GeoFootprintsRequest {
    /// Directory path (physical directory for local share, or virtual relative path for mount)
    pub directory: String,
}

/// Lightweight photo geographic footprint point
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoGeoPointDto {
    pub hash: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TmdbConfigDto {
    pub api_key: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub has_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPosterReq {
    pub file_path: String,
    #[serde(default)]
    pub custom_query: Option<String>,
    #[serde(default)]
    pub custom_year: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaPosterCandidate {
    pub id: u64,
    pub title: String,
    pub original_title: String,
    pub release_year: Option<String>,
    pub media_type: String, // "movie" | "tv"
    pub poster_path: Option<String>,
    pub poster_url: Option<String>,
    pub overview: String,
    pub vote_average: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPosterResponse {
    pub cleaned_title: String,
    pub cleaned_year: Option<u32>,
    pub is_tv: bool,
    pub candidates: Vec<MediaPosterCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyPosterReq {
    pub file_path: String,
    pub poster_url: String,
    #[serde(default)]
    pub tmdb_id: Option<u64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub original_title: Option<String>,
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub vote_average: Option<f64>,
    #[serde(default)]
    pub media_type: Option<String>,
    #[serde(default = "default_apply_poster_save_to_folder")]
    pub save_to_folder: bool,
}

fn default_apply_poster_save_to_folder() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MovieMetadataDto {
    pub file_hash: String,
    pub tmdb_id: Option<u64>,
    pub title: String,
    pub original_title: Option<String>,
    pub release_year: Option<String>,
    pub release_date: Option<String>,
    pub overview: Option<String>,
    pub vote_average: Option<f64>,
    pub directors: Option<String>,
    pub actors: Option<String>,
    pub genres: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub poster_file: Option<String>,
    pub poster_url: Option<String>,
    pub updated_at: i64,
}

// ==========================================
// Baidu Netdisk OAuth2 DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduTokenDto {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduUserInfoDto {
    pub baidu_name: String,
    pub netdisk_name: String,
    pub uk: u64,
    pub avatar_url: Option<String>,
    pub vip_type: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduAuthStartRequest {
    pub mode: String, // "device_code" | "web_oauth"
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduAuthStartResponse {
    pub session_id: String,
    pub mode: String,
    pub device_code: Option<String>,
    pub user_code: Option<String>,
    pub verification_url: Option<String>,
    pub qrcode_url: Option<String>,
    pub authorize_url: Option<String>,
    pub interval: u64,
    pub expires_in: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduAuthStatusRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduAuthStatusResponse {
    pub status: String, // "pending" | "success" | "expired" | "error"
    pub message: Option<String>,
    pub tokens: Option<BaiduTokenDto>,
    pub user_info: Option<BaiduUserInfoDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduAuthCodeRequest {
    pub session_id: String,
    pub code: String,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaiduReauthRequest {
    pub mount_id: String,
    pub mode: String, // "device_code" | "web_oauth"
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

// ================= 阿里云盘 (AliyunDrive Open) 专属 DTO =================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunTokenDto {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
    pub token_type: Option<String>,
    pub default_drive_id: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunUserInfoDto {
    pub user_id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub default_drive_id: Option<String>,
    pub resource_drive_id: Option<String>,
    pub backup_drive_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunAuthStartRequest {
    pub mode: String, // "device_code" | "web_oauth"
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunAuthStartResponse {
    pub session_id: String,
    pub mode: String,
    pub sid: Option<String>,
    pub qrcode_url: Option<String>,
    pub authorize_url: Option<String>,
    pub interval: u64,
    pub expires_in: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunAuthStatusRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunAuthStatusResponse {
    pub status: String, // "pending" | "scan_wait_confirm" | "success" | "expired" | "error"
    pub message: Option<String>,
    pub tokens: Option<AliyunTokenDto>,
    pub user_info: Option<AliyunUserInfoDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunAuthCodeRequest {
    pub session_id: String,
    pub code: String,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliyunReauthRequest {
    pub mount_id: String,
    pub mode: String, // "device_code" | "web_oauth"
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

// ==========================================
// Distributed Compute & Task Claim Mesh DTOs
// ==========================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishTaskRequest {
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub file_hash: Option<String>,
    pub task_type: String, // e.g. "mock_text", "vlm_doc_parse", "ocr_deep"
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OffloadedTaskDto {
    pub task_id: String,
    pub file_hash: String,
    pub task_type: String,
    pub required_capabilities: Vec<String>,
    pub status: String, // "pending", "claimed", "completed", "failed"
    #[serde(default)]
    pub claimant_node_id: Option<String>,
    #[serde(default)]
    pub claimant_name: Option<String>,
    #[serde(default)]
    pub claimed_at: Option<i64>,
    #[serde(default)]
    pub lease_timeout: Option<i64>,
    pub payload: serde_json::Value,
    #[serde(default)]
    pub result: Option<serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimTaskRequest {
    pub task_id: String,
    pub claimant_node_id: String,
    pub claimant_name: String,
    #[serde(default)]
    pub lease_seconds: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimTaskResponse {
    pub task_id: String,
    pub lease_timeout: i64,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeartbeatTaskRequest {
    pub task_id: String,
    pub claimant_node_id: String,
    #[serde(default)]
    pub extend_seconds: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitTaskResultRequest {
    pub task_id: String,
    pub claimant_node_id: String,
    pub result: serde_json::Value,
    #[serde(default)]
    pub consumed_ms: Option<u64>,
}

/// Request payload for POST /api/v1/files/inspect
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InspectPathsRequest {
    pub paths: Vec<String>,
}

/// Metadata information for a single inspected physical path
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectedPathItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub exists: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<i64>,
}

/// Response payload for POST /api/v1/files/inspect
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InspectPathsResponse {
    pub items: Vec<InspectedPathItem>,
}

/// Configuration for local lightweight quick filename index (Everything-style)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickIndexConfig {
    #[serde(default)]
    pub enabled: bool,
    /// System drive whitelist keys: "desktop", "documents", "downloads", "pictures", "videos", "music"
    #[serde(default = "default_quick_system_whitelist")]
    pub system_whitelist: Vec<String>,
    /// Data drives to include (e.g. ["D:\\", "E:\\"]); empty means no data drives are included (manual opt-in)
    #[serde(default)]
    pub included_drives: Vec<String>,
    /// Custom excluded directory paths
    #[serde(default)]
    pub exclude_dirs: Vec<String>,
    #[serde(default = "default_quick_max_depth")]
    pub max_depth: usize,
}

fn default_quick_system_whitelist() -> Vec<String> {
    vec![
        "desktop".to_string(),
        "documents".to_string(),
        "downloads".to_string(),
    ]
}

fn default_quick_max_depth() -> usize {
    10
}

impl Default for QuickIndexConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            system_whitelist: default_quick_system_whitelist(),
            included_drives: Vec::new(),
            exclude_dirs: Vec::new(),
            max_depth: default_quick_max_depth(),
        }
    }
}

/// Runtime stats for local lightweight quick filename index
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuickIndexStats {
    pub enabled: bool,
    pub is_running: bool,
    pub total_files: u64,
    pub total_dirs: u64,
    pub db_size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reconciled_at: Option<i64>,
    pub last_duration_ms: u64,
}

/// Combined status payload for quick index settings panel
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickIndexStatusResponse {
    pub config: QuickIndexConfig,
    pub stats: QuickIndexStats,
    pub available_drives: Vec<String>,
}





