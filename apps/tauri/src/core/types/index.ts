export interface DeviceModel {
  id: string;
  name: string;
  remark?: string;
  ip: string;
  port: number;
  mac_address: string;
  is_local: boolean;
  is_online: boolean;
  last_seen_unix_ms?: number;
  endpoint: string;
  shared_count?: number;
  os_type?: string;
  capabilities?: any;
}

export interface SubdirectoryModel {
  name: string;
  path: string;
  item_count: number;
  modified_at: number;
}

export interface MusicMeta {
  title?: string;
  artist?: string;
  album?: string;
  duration?: number;
  format?: string;
  bitrate?: number;
  has_lyrics?: boolean;
  associated_lrc?: string;
}

export interface PhotoMeta {
  width?: number;
  height?: number;
  orientation?: number;
  taken_at?: number;
  latitude?: number;
  longitude?: number;
  altitude?: number;
  camera_make?: string;
  camera_model?: string;
  lens_model?: string;
  focal_length?: string;
  aperture?: string;
  shutter_speed?: string;
  iso?: number;
}

export interface FileItemModel {
  id: string;
  name: string;
  path: string;
  size: number;
  mime_type: string;
  hash: string;
  modified_at: number;
  thumbnail_url?: string;
  is_writable?: boolean;
  music_meta?: MusicMeta;
  movie_title?: string;
  associated_lrc?: string;
  has_lyrics?: boolean;
  image_width?: number;
  image_height?: number;
  photo_meta?: PhotoMeta;
  mount_id?: string;
  thumbnail_file?: string;
  thumbnail_version?: number;
}

export interface MusicFolderSummary {
  total_tracks: number;
  completed_tracks: number;
  pending_tasks: number;
  is_processing: boolean;
}

export interface PhotoGeoPointDto {
  hash: string;
  name: string;
  path: string;
  size: number;
  latitude: number;
  longitude: number;
  taken_at?: number;
  thumbnail_file?: string;
  width?: number;
  height?: number;
}

export interface BrowseResultModel {
  current_path: string;
  is_share_root: boolean;
  parent_path?: string | null;
  is_writable: boolean;
  subdirectories: SubdirectoryModel[];
  files: FileItemModel[];
  total_files: number;
  has_more?: boolean;
  is_music_folder?: boolean;
  music_summary?: MusicFolderSummary;
  index_status?: "shared" | "local_indexed" | "unindexed";
  managed_root?: string | null;
}

export interface LocalDriveModel {
  path: string;
  name: string;
  available_bytes: number;
  drive_type: string;
}

export interface ShareFilterConfig {
  ignored_subdirs: string[];
  ignored_enums: string[];
  custom_rules: string[];
}

export interface SubdirTreeNode {
  key: string;
  label: string;
  data: string;
  leaf: boolean;
  children?: SubdirTreeNode[];
}

export interface ShareFolderModel {
  id?: string;
  name?: string;
  path: string;
  alias?: string;
  is_shared?: boolean;
  is_writable: boolean;
  write_mode: "all" | "whitelist";
  allowed_macs: string[];
  created_at?: number;
  filter?: ShareFilterConfig;
}

export interface ActiveTaskInfo {
  task_id: string;
  title: string;
  progress: number; // 0.0 - 1.0
  completed: number;
  total: number;
  status: "running" | "completed" | "idle";
  updated_at: number;
}

export interface ActiveTasksSnapshot {
  foreground: ActiveTaskInfo | null;
  background: ActiveTaskInfo[];
  indexed_files_count: number;
}

export interface SystemSettings {
  port: number;
  inbox_dir: string;
  default_inbox_dir?: string;
  download_dir?: string;
  autostart: boolean;
  close_action: "tray" | "ask" | "exit";
  tray_click_action?: "mini" | "main";
  mini_window_hotkey?: string;
  drag_sensing_enabled?: boolean;
  screenshot_hotkey?: string;
  enable_compute?: boolean;
  hardware_gpu?: string;
  can_compute_assist?: boolean;
  compute_assist_mode?: "local" | "cloud" | "none" | string;
  compute_assist_reason?: string;
  has_external_ai?: boolean;
  hardware_summary?: string;
  version?: string;
}

export interface WsEventPayload {
  type: string;
  payload: any;
}

export interface AiProviderConfig {
  id: string;
  name: string;
  driver_type: "ollama" | "openai_compatible" | "embedded_onnx" | string;
  base_url?: string;
  api_key?: string;
  enabled?: boolean;
  timeout_ms?: number;
  tags?: string[];
  created_at?: number;
}

export interface AiSlotBinding {
  slot_id: "translation" | "doc_reading" | "multimodal_vision" | string;
  provider_id: string;
  model_name: string;
  system_prompt?: string;
  temperature?: number;
  fallback_provider_id?: string;
  updated_at?: number;
}

export interface AiModelItem {
  name: string;
  size?: number;
  modified_at?: string;
  description?: string;
}

export interface AiProviderTestRequest {
  driver_type: string;
  base_url?: string;
  api_key?: string;
  timeout_ms?: number;
}

export interface AiProviderTestResponse {
  success: boolean;
  latency_ms: number;
  message: string;
  models_found: number;
}

export interface SystemHardwareInfo {
  gpu_name: string;
  vram_mb: number;
  total_ram_mb: number;
  is_dedicated_gpu: boolean;
  recommendation_tag: string;
  recommended_concurrency?: number;
}

export interface AiConcurrencyConfig {
  max_concurrency: number;
  recommended_concurrency: number;
}

export interface AiModelDeployResponse {
  success: boolean;
  message: string;
  command_executed: string;
}

export interface FavoriteTrackItem {
  id: string;
  device_id: string;
  device_mac?: string;
  device_name: string;
  device_ip?: string;
  device_port?: number;
  device_endpoint: string;
  is_local: boolean;
  file_path: string;
  file_name: string;
  file_size: number;
  mime_type: string;
  file_hash: string;
  thumbnail_url?: string;
  title?: string;
  artist?: string;
  album?: string;
  duration?: number;
  format?: string;
  bitrate?: number;
  associated_lrc?: string;
  has_lyrics?: boolean;
  created_at: number;
}

export type AlbumLayoutMode = "grid" | "masonry" | "coverflow" | "timeline" | "map" | "normal";

export interface DiscoveredMediaDirItem {
  id: string;
  media_type: "music" | "album" | "video" | "movie" | string;
  device_id: string;
  device_mac?: string;
  device_name: string;
  device_ip?: string;
  device_port?: number;
  device_endpoint: string;
  is_local: boolean;
  dir_path: string;
  dir_name: string;
  item_count: number;
  cover_url?: string;
  is_excluded?: boolean;
  updated_at: number;
  mount_id?: string;
  is_movie?: boolean;
}

// 外部网络存储挂载 (WebDAV / SMB) 类型定义
export interface StorageMountDto {
  mount_id: string;
  name: string;
  protocol: "webdav" | "smb" | string;
  endpoint_url: string;
  root_path: string;
  auth_type: string;
  username?: string;
  is_readonly: boolean;
  is_enabled: boolean;
  bind_interface: string;
  status: "active" | "offline" | "error" | "auth_expired" | string;
  last_error?: string;
  last_synced_at: number;
  created_at: number;
  updated_at: number;
  extra_json?: string;
  server_mac?: string;
  allow_index_search?: boolean;
  allow_mcp_read?: boolean;
}

export interface CreateMountRequest {
  name: string;
  protocol: "webdav" | "smb" | "baidu" | "aliyun" | string;
  endpoint_url: string;
  root_path?: string;
  auth_type?: string;
  username?: string;
  password?: string;
  is_readonly?: boolean;
  bind_interface?: string;
  extra_json?: string;
  allow_index_search?: boolean;
  allow_mcp_read?: boolean;
}

export interface UpdateMountRequest {
  name?: string;
  endpoint_url?: string;
  root_path?: string;
  auth_type?: string;
  username?: string;
  password?: string;
  is_readonly?: boolean;
  is_enabled?: boolean;
  bind_interface?: string;
  extra_json?: string;
  allow_index_search?: boolean;
  allow_mcp_read?: boolean;
}

export interface MountedFileDto {
  mount_id: string;
  relative_path: string;
  parent_dir: string;
  file_name: string;
  file_size: number;
  mime_type: string;
  etag?: string;
  modified_at: number;
  virtual_hash: string;
  thumbnail_file?: string;
  is_dir: boolean;
  movie_title?: string;
  has_gps: boolean;
  latitude?: number;
  longitude?: number;
  taken_at?: number;
  width?: number;
  height?: number;
}

export interface MountedBrowseResponse {
  mount_id: string;
  current_path: string;
  parent_path?: string;
  directories: string[];
  files: MountedFileDto[];
}

export interface ExploreRemoteRequest {
  protocol: string;
  endpoint_url: string;
  path?: string;
  auth_type?: string;
  username?: string;
  password?: string;
  bind_interface?: string;
}

export interface ExploreRemoteResponse {
  current_path: string;
  directories: string[];
}

export interface TmdbConfigDto {
  api_key: string;
  base_url?: string;
  has_key: boolean;
}

export interface MediaPosterCandidate {
  id: number;
  title: string;
  original_title: string;
  release_year?: string;
  media_type: "movie" | "tv" | string;
  poster_path?: string;
  poster_url?: string;
  overview: string;
  vote_average: number;
}

export interface SearchPosterResponse {
  cleaned_title: string;
  cleaned_year?: number;
  is_tv: boolean;
  candidates: MediaPosterCandidate[];
}

export interface MovieMetadataDto {
  file_hash: string;
  tmdb_id?: number;
  title: string;
  original_title?: string;
  release_year?: string;
  release_date?: string;
  overview?: string;
  vote_average?: number;
  directors?: string;
  actors?: string;
  genres?: string;
  runtime_minutes?: number;
  poster_file?: string;
  poster_url?: string;
  updated_at: number;
}

// 百度网盘 OAuth 相关类型定义
export interface BaiduTokenDto {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  scope?: string;
}

export interface BaiduUserInfoDto {
  baidu_name: string;
  netdisk_name: string;
  uk: number;
  avatar_url?: string;
  vip_type?: number;
}

export interface BaiduAuthStartRequest {
  mode: "device_code" | "web_oauth" | string;
  client_id?: string;
  client_secret?: string;
  redirect_uri?: string;
}

export interface BaiduAuthStartResponse {
  session_id: string;
  mode: string;
  device_code?: string;
  user_code?: string;
  verification_url?: string;
  qrcode_url?: string;
  authorize_url?: string;
  interval: number;
  expires_in: number;
}

export interface BaiduAuthStatusResponse {
  status: "pending" | "success" | "expired" | "error" | string;
  message?: string;
  tokens?: BaiduTokenDto;
  user_info?: BaiduUserInfoDto;
}

export interface BaiduAuthCodeRequest {
  session_id: string;
  code: string;
  redirect_uri?: string;
  client_id?: string;
  client_secret?: string;
}

export interface BaiduReauthRequest {
  mount_id: string;
  mode: string;
  client_id?: string;
  client_secret?: string;
}

// 阿里云盘 (AliyunDrive Open) OAuth 相关类型定义
export interface AliyunTokenDto {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  token_type?: string;
  user_id?: string;
  user_name?: string;
  avatar?: string;
  default_drive_id?: string;
}

export interface AliyunAuthStartRequest {
  mode: "qrcode" | "web_oauth" | string;
  client_id?: string;
  client_secret?: string;
  redirect_uri?: string;
}

export interface AliyunAuthStartResponse {
  session_id: string;
  mode: string;
  sid?: string;
  qr_code_url?: string;
  authorize_url?: string;
  interval: number;
  expires_in: number;
}

export interface AliyunAuthStatusResponse {
  status: "pending" | "scanned" | "success" | "expired" | "error" | string;
  message?: string;
  tokens?: AliyunTokenDto;
  auth_code?: string;
}

export interface AliyunAuthCodeRequest {
  session_id?: string;
  code: string;
  client_id?: string;
  client_secret?: string;
  redirect_uri?: string;
}

export interface AliyunReauthRequest {
  mount_id: string;
  mode: string;
  client_id?: string;
  client_secret?: string;
}

export type PluginFileActionSurface = "context_menu" | "preview_toolbar" | string;
export type PluginRemoteSupportMode = "none" | "writable_only" | "readonly_fallback";

export interface PluginFileActionItem {
  id: string;
  label: string;
  icon?: string | null;
  extensions: string[];
  mime_prefixes?: string[];
  surfaces: PluginFileActionSurface[];
  supports_multiple?: boolean;
  local_only?: boolean;
  remote_support?: PluginRemoteSupportMode | null;
  args_template?: string[];
}

export interface MatchedPluginFileAction {
  plugin_id: string;
  plugin_name: string;
  action: PluginFileActionItem;
  disabled?: boolean;
  disabled_reason?: string;
  is_readonly_remote?: boolean;
}

export interface PluginHotkeyItem {
  id: string;
  name: string;
  enabled: boolean;
  default_key: string;
  current_key?: string | null;
  description?: string;
  conflict_with?: string | null;
}

export interface PluginAgentUserGuide {
  summary: string;
  examples: string[];
  note?: string | null;
}

export interface PluginAgentAction {
  id: string;
  label: string;
  description?: string;
  mode: "headless" | "gui" | string;
  safety: "read_only" | "create_copy" | "open_gui" | string;
  timeout_ms?: number;
}

export interface PluginAgentConfig {
  enabled: boolean;
  manual?: string | null;
  protocol?: string;
  user_guide?: PluginAgentUserGuide | null;
  actions?: PluginAgentAction[];
}

export interface PluginUiConfig {
  mode: "native" | "hosted_window" | string;
  dir?: string;
  entry?: string;
  title?: string | null;
  width?: number;
  height?: number;
  min_width?: number;
  min_height?: number;
  decorations?: boolean;
  singleton?: boolean;
  maximized?: boolean;
}

export interface HostedPluginWindowPayload {
  window_label: string;
  plugin_id: string;
  session_id: string;
  title: string;
  url: string;
  width: number;
  height: number;
  min_width: number;
  min_height: number;
  decorations: boolean;
  singleton: boolean;
  maximized?: boolean;
}

export interface PluginLocalizedText {
  name?: string | null;
  label?: string | null;
  description?: string | null;
}

export interface PluginLocaleBundle {
  name?: string | null;
  description?: string | null;
  category?: string | null;
  ui_title?: string | null;
  hotkeys?: Record<string, PluginLocalizedText>;
  file_actions?: Record<string, string>;
  agent_user_guide?: PluginAgentUserGuide | null;
  agent_actions?: Record<string, PluginLocalizedText>;
}

export interface PluginItemModel {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  category: string;
  price: number;
  license_type: string;
  is_builtin: boolean;
  status: string;
  keywords: string[];
  hotkeys: PluginHotkeyItem[];
  global_hotkey?: string;
  support_clipboard: string[];
  accept_extensions?: string[];
  file_actions?: PluginFileActionItem[];
  ui?: PluginUiConfig | null;
  agent?: PluginAgentConfig | null;
  i18n?: Record<string, PluginLocaleBundle>;
  base_dir?: string;
  entry_path?: string;
}

// 知识库与全景认知大厅类型
export interface KbTopicDto {
  topic_id: string;
  name: string;
  category: string;
  summary: string;
  icon: string;
  doc_count: number;
  parent_topic_id?: string | null;
  sort_order?: number;
  created_at: number;
  updated_at: number;
}

export interface KbDigestDto {
  summary_text: string;
  total_docs: number;
  total_chars: number;
  top_topics: string[];
  top_entities: string[];
  generated_at: number;
  is_ai_refined?: boolean;
  refinement_model?: string;
  has_available_model?: boolean;
}

export interface KbTimelineItemDto {
  file_hash: string;
  title: string;
  format: string;
  preview: string;
  time_label: string;
  timestamp: number;
  char_count?: number;
}

export interface KbOverviewDto {
  digest?: KbDigestDto | null;
  topics: KbTopicDto[];
  top_entities: any[];
  recent_timeline: KbTimelineItemDto[];
  stats: {
    total_documents: number;
    total_chars: number;
    total_hyperedges: number;
    indexed_percentage: number;
    unorganized_docs?: number;
    unorganized_images?: number;
    unorganized_videos?: number;
  };
}

export interface KbDocumentDto {
  file_hash: string;
  title: string;
  format: string;
  markdown_content: string;
  preview: string;
  word_count: number;
  char_count: number;
  extracted_at: number;
  file_path?: string | null;
  burst_primary_hash?: string | null;
  burst_primary_title?: string | null;
}

export interface KbSearchResultItem {
  file_hash: string;
  title: string;
  format: string;
  preview: string;
  snippet: string;
  score: number;
  matched_hyperedges: string[];
}

export interface KbSearchResponseDto {
  total: number;
  intent: {
    intent_type: string;
    keywords: string[];
    date_filter?: any;
    format_filter?: string[];
  };
  hits: KbSearchResultItem[];
}

export interface KbDocumentCard {
  file_hash: string;
  title: string;
  executive_summary: string;
  key_takeaways: string[];
  entities: string[];
  triage_intent?: string;
  reading_level: 'deep' | 'outline' | 'skipped';
  model_used?: string;
  format?: string;
  file_path?: string | null;
  created_at: number;
  updated_at: number;
}

export interface KbCardsPageResponse {
  items: KbDocumentCard[];
  total: number;
  all_total: number;
  limit: number;
  offset: number;
  has_more: boolean;
}

export interface AgenticKbStatus {
  is_enabled: boolean;
  is_active: boolean;
  total_indexed: number;
  total_carded: number;
  deep_read_count: number;
  skipped_count: number;
  current_file: string | null;
  current_phase: 'disabled' | 'idle' | 'triage' | 'reading' | 'map_reading' | 'reduce_synthesis';
  updated_at: number;
}

export interface StorageStatsModel {
  current_data_dir: string;
  default_data_dir: string;
  is_custom: boolean;
  total_used_bytes: number;
  core_db_bytes: number;
  content_db_bytes: number;
  wal_bytes: number;
  thumbnails_bytes: number;
  logs_bytes: number;
  other_bytes: number;
  disk_free_bytes: number;
  disk_total_bytes: number;
}

export interface StoragePreflightModel {
  target_dir: string;
  is_same_as_current: boolean;
  is_writable: boolean;
  current_used_bytes: number;
  required_bytes: number;
  target_disk_free_bytes: number;
  target_disk_total_bytes: number;
  can_migrate: boolean;
  reason?: string;
}

export interface StorageMigrateResultModel {
  success: boolean;
  new_data_dir: string;
  moved_bytes: number;
  message: string;
}

export interface InspectedPathItem {
  path: string;
  name: string;
  size: number;
  is_dir: boolean;
  exists: boolean;
  modified_at?: number;
}

export interface InspectPathsResponse {
  items: InspectedPathItem[];
}

export interface AuxToolItem {
  id: string;
  name: string;
  description: string;
  size_hint: string;
  installed: boolean;
  can_uninstall: boolean;
  source: "user_downloaded" | "bundled" | "none" | string;
  state: "idle" | "downloading" | "extracting" | "ready" | "failed";
  progress_pct: number;
  speed_text: string;
  target_dir: string;
  download_url: string;
  mirror_urls: string[];
  configured: boolean;
  error_message?: string | null;
}

export interface QuickIndexConfig {
  enabled: boolean;
  system_whitelist: string[];
  included_drives: string[];
  exclude_dirs: string[];
  max_depth: number;
}

export interface QuickIndexStats {
  enabled: boolean;
  is_running: boolean;
  total_files: number;
  total_dirs: number;
  db_size_bytes: number;
  last_reconciled_at?: number | null;
  last_duration_ms: number;
}

export interface QuickIndexStatusResponse {
  config: QuickIndexConfig;
  stats: QuickIndexStats;
  available_drives: string[];
}

export interface GlobalSearchHit {
  file_hash: string;
  file_name: string;
  file_path: string;
  file_size: number;
  mime_type: string;
  source_node_id: string;
  source_node_name: string;
  score: number;
  snippet?: string | null;
  created_at?: string | null;
  thumbnail_url?: string | null;
  download_url?: string | null;
  source_kind?: "quick_index" | "deep_indexed" | "mounted" | "peer" | string | null;
  is_dir?: boolean | null;
}

export interface GlobalSearchResponse {
  query: string;
  total_hits: number;
  hits: GlobalSearchHit[];
  responding_nodes: string[];
  elapsed_ms: number;
}







