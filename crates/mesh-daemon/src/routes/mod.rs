pub mod ai;
pub mod archive_stream;
pub mod clipboard;
pub mod faces;
pub mod files;
pub mod peers;
pub mod player;
pub mod search;
pub mod status;
pub mod system;
pub mod themes;
pub mod ws;
pub mod mounts;
pub mod media;
pub mod plugins;
pub mod compute;
pub mod kb;
pub mod kb_bridge;
pub mod mcp;
pub mod quick_index;

use crate::state::DaemonState;
use axum::{
    extract::DefaultBodyLimit,
    routing::{any, get, post},
    Router,
};
use std::sync::Arc;

pub fn create_api_router(state: Arc<DaemonState>) -> Router {
    Router::new()
        // Lightweight Health Ping
        .route("/api/v1/ping", get(themes::ping_handler))
        // Status & Node
        .route("/api/v1/status", get(status::get_status))
        .route("/api/v1/node", get(status::get_node_info))
        .route("/api/v1/tasks/active", get(status::get_active_task))
        .route("/api/v1/tasks/snapshot", get(status::get_tasks_snapshot))
        // System Config (Port, Name, SQLite persistence & Auto-restart)
        .route("/api/v1/system/config", get(system::get_system_config).post(system::update_system_config))
        .route("/api/v1/system/window", get(system::get_window_state).post(system::set_window_state))
        .route("/api/v1/system/screenshot", post(system::trigger_screenshot_api))
        .route("/api/v1/system/shutdown", post(system::shutdown_daemon))
        .route("/api/v1/system/open-explorer", post(system::open_explorer_handler))
        .route("/api/v1/system/logs", get(system::get_system_logs))
        .route("/api/v1/system/firewall/status", get(system::get_firewall_status_handler))
        .route("/api/v1/system/firewall/authorize", post(system::authorize_firewall_handler))
        .route("/api/v1/system/storage/stats", get(system::get_storage_stats_handler))
        .route("/api/v1/system/storage/preflight", post(system::storage_preflight_handler))
        .route("/api/v1/system/storage/migrate", post(system::storage_migrate_handler))
        // Auxiliary Tools (mpv, face_models)
        .route("/api/v1/tools/status", get(system::get_aux_tools_status_handler))
        .route("/api/v1/tools/:id/download", post(system::start_aux_tool_download_handler))
        .route("/api/v1/tools/:id/import", post(system::import_aux_tool_archive_handler))
        .route("/api/v1/tools/:id/cancel", post(system::cancel_aux_tool_download_handler))
        .route("/api/v1/tools/:id/uninstall", post(system::uninstall_aux_tool_handler))
        // Peers & Remarks & Manual Connect & Subnet Rescan
        .route("/api/v1/peers", get(peers::list_peers))
        .route("/api/v1/peers/connect", post(peers::connect_peer))
        .route("/api/v1/peers/rescan", post(peers::rescan_peers))
        .route("/api/v1/peers/remarks", get(peers::get_peer_remarks).post(peers::set_peer_remark))
        .route("/api/v1/peers/remark", post(peers::set_peer_remark))
        .route("/api/v1/peers/:id", axum::routing::delete(peers::remove_peer_handler))
        // Compute Capabilities & Hardware Probing
        .route("/api/v1/compute/capability", get(ai::get_compute_capability_handler))
        .route("/api/v1/compute/probe", post(ai::trigger_compute_probe_handler))
        // Distributed Compute Tasks & Atomic CAS Claiming (Phase 2)
        .route("/api/v1/compute/tasks/publish", post(compute::publish_task_handler))
        .route("/api/v1/compute/tasks/unclaimed", get(compute::list_unclaimed_tasks_handler))
        .route("/api/v1/compute/tasks", get(compute::list_all_tasks_handler))
        .route("/api/v1/compute/tasks/:id", get(compute::get_task_handler))
        .route("/api/v1/compute/tasks/claim", post(compute::claim_task_handler))
        .route("/api/v1/compute/tasks/heartbeat", post(compute::heartbeat_task_handler))
        .route("/api/v1/compute/tasks/submit_result", post(compute::submit_task_result_handler))
        .route("/api/v1/compute/tasks/watchdog/trigger", post(compute::trigger_watchdog_handler))
        // Knowledge Base & SAG Hyperedge Search (Phase 4)
        .route("/api/v1/kb/search", post(kb::search_kb_handler))
        .route("/api/v1/kb/documents/:file_hash", get(kb::get_kb_document_handler))
        .route("/api/v1/kb/stats", get(kb::get_kb_stats_handler))
        .route("/api/v1/kb/sync", post(kb::trigger_kb_sync_handler))
        .route("/api/v1/kb/hyperedges", get(kb::get_kb_hyperedges_handler))
        .route("/api/v1/kb/overview", get(kb::get_kb_overview_handler))
        .route("/api/v1/kb/topics/:topic_id/documents", get(kb::get_topic_documents_handler))
        .route("/api/v1/kb/overview/refresh", post(kb::refresh_kb_overview_handler))
        .route("/api/v1/kb/overview/refine", post(kb::refine_kb_overview_handler))
        .route("/api/v1/kb/cards", get(kb::list_kb_cards_handler))
        .route("/api/v1/kb/cards/:file_hash", get(kb::get_kb_card_handler))
        .route("/api/v1/kb/agentic_status", get(kb::get_agentic_kb_status_handler))
        .route("/api/v1/kb/agentic_trigger", post(kb::trigger_agentic_kb_handler))
        .route("/api/v1/kb/agentic/toggle", post(kb::toggle_agentic_kb_handler))
        .route("/api/v1/kb/burst-groups/query", post(kb::query_burst_groups_handler))
        .route("/api/v1/kb/burst-groups/set-primary", post(kb::set_burst_primary_handler))
        .route("/api/v1/kb/burst-groups/clean-alternates", post(kb::clean_burst_alternates_handler))
        .route("/api/v1/kb/open-in-app", post(kb_bridge::open_in_app_api_handler))
        // Local HTML Preview Gallery & Deep-Link Bridge (WorkBuddy Safe Preview & Buddy App iframe)
        .route("/open", get(kb_bridge::open_item_html_handler))
        .route("/kb-preview", get(kb_bridge::kb_preview_gallery_handler))
        // Search (Local + Federated + Quick Index)
        .route("/api/v1/search", post(search::search_files))
        .route("/api/v1/quick-index/status", get(quick_index::get_quick_index_status))
        .route("/api/v1/quick-index/config", post(quick_index::update_quick_index_config))
        .route("/api/v1/quick-index/refresh", post(quick_index::trigger_quick_index_refresh))
        // Clipboard
        .route("/api/v1/clipboard", get(clipboard::get_clipboard_content).post(clipboard::set_clipboard))
        // Files & Shares & Chunked Transfer
        .route("/api/v1/local/drives", get(files::list_local_drives))
        .route("/api/v1/mobile/access", get(files::get_mobile_access_config).post(files::update_mobile_access_config))
        .route("/api/v1/local/thumbnail", get(files::get_local_temp_thumbnail))
        .route("/api/v1/local/thumbnail/window", post(files::prewarm_local_thumbnail_window))
        .route("/api/v1/files/browse", post(files::browse_directory))
        .route("/api/v1/files/inspect", post(files::inspect_paths))
        .route("/api/v1/files/reveal", post(files::reveal_path_handler))
        .route("/api/v1/files/geo-footprints", post(files::get_geo_footprints_handler))
        .route("/api/v1/files/shares", get(files::list_shares).post(files::add_share).delete(files::remove_share))
        .route("/api/v1/files/shares/permissions", post(files::update_share_permissions))
        .route("/api/v1/files/shares/visibility", post(files::update_share_visibility))
        .route("/api/v1/files/shares/filter", post(files::update_share_filter))
        .route("/api/v1/files/subdirs-tree", post(files::get_subdirs_tree))
        .route("/api/v1/files/upload", post(files::upload_file))
        .route("/api/v1/files/upload/init", post(files::chunk_upload_init))
        .route("/api/v1/files/upload/chunk", post(files::chunk_upload_chunk))
        .route("/api/v1/files/upload/finish", post(files::chunk_upload_finish))
        .route("/api/v1/files/write", post(files::write_file_direct))
        .route(
            "/api/v1/transfers/history",
            get(files::get_transfer_history_handler).delete(files::clear_transfer_history_handler),
        )
        .route("/api/v1/transfers/history/:id", axum::routing::delete(files::delete_transfer_history_handler))
        .route("/api/v1/transfers/record", post(files::record_transfer_handler))
        .route("/api/v1/transfers/send", post(files::send_transfer_handler))
        .route("/api/v1/transfers/:id/cancel", post(files::cancel_transfer_handler))
        // High-Speed Streaming Archive Pipeline (Zero-Copy Tar+Zstd for folders / node_modules)
        .route("/api/v1/files/stream-archive/init", post(archive_stream::stream_archive_init))
        .route("/api/v1/files/stream-archive/upload/:stream_id", post(archive_stream::stream_archive_upload))
        .route("/api/v1/transfers/send-folder-stream", post(archive_stream::send_folder_stream_handler))
        .route("/api/v1/files/stream-archive/download", get(archive_stream::stream_archive_download))
        .route("/api/v1/files/pull-folder-stream", post(archive_stream::pull_folder_stream_handler))
        .route("/api/v1/files/scan", post(files::trigger_scan))
        .route("/api/v1/files/stream", get(files::stream_file_unified))
        .route("/api/v1/files/:hash/download", get(files::download_file_by_hash))
        .route("/api/v1/files/:hash/stream", get(files::stream_file_by_hash))
        .route("/api/v1/files/:hash/thumbnail", get(files::get_file_thumbnail))
        // External Network Storage Mounts (WebDAV / SMB / BaiduPan)
        .route("/api/v1/mounts", get(mounts::list_mounts).post(mounts::create_mount))
        .route("/api/v1/mounts/explore-remote", post(mounts::explore_remote))
        .route("/api/v1/mounts/:id/test", post(mounts::test_mount))
        .route("/api/v1/mounts/:id/crawl", post(mounts::crawl_mount_handler))
        .route("/api/v1/mounts/:id", axum::routing::delete(mounts::delete_mount).put(mounts::update_mount))
        .route("/api/v1/mounts/:id/browse", post(mounts::browse_mount))
        .route("/api/v1/mounts/:id/geo-footprints", post(mounts::get_mount_geo_footprints))
        .route("/api/v1/mounts/:id/thumbnail", get(mounts::get_mount_thumbnail))
        .route(
            "/api/v1/mounts/:id/raw",
            get(mounts::get_mount_raw_file).put(mounts::put_mount_raw_file),
        )
        .route("/api/v1/mounts/baidu/auth/start", post(mounts::baidu_auth_start))
        .route("/api/v1/mounts/baidu/auth/status", post(mounts::baidu_auth_status))
        .route("/api/v1/mounts/baidu/auth/code", post(mounts::baidu_auth_code))
        .route("/api/v1/mounts/baidu/reauth", post(mounts::baidu_reauth))
        .route("/api/v1/mounts/aliyun/auth/start", post(mounts::aliyun_auth_start))
        .route("/api/v1/mounts/aliyun/auth/status", post(mounts::aliyun_auth_status))
        .route("/api/v1/mounts/aliyun/auth/code", post(mounts::aliyun_auth_code))
        .route("/api/v1/mounts/aliyun/reauth", post(mounts::aliyun_reauth))
        // High-performance static thumbnails endpoint
        .route("/static/thumbnails/:filename", get(files::serve_static_thumbnail))
        .route("/api/v1/thumbnails/:filename", get(files::serve_static_thumbnail))
        // Theme Config Persistence (Theme Package Autonomous Settings)
        .route("/api/v1/themes/config", get(themes::get_theme_config).post(themes::set_theme_config))
        .route("/api/v1/themes/active", get(themes::get_active_theme))
        // Dedicated Player Service
        .route("/api/v1/player/launch", post(player::launch_player_handler))
        .route("/api/v1/player/status", get(player::get_player_status_handler))
        // Music Media Enrichment (Priority Boost) & Media Center (Favorites & Discovered Dirs)
        .route("/api/v1/music/enrich/priority", post(files::boost_music_enrich_priority))
        .route(
            "/api/v1/media/favorites",
            get(files::list_favorite_tracks_handler)
                .post(files::upsert_favorite_track_handler)
                .delete(files::remove_favorite_track_handler),
        )
        .route(
            "/api/v1/media/directories",
            get(files::list_discovered_media_dirs_handler)
                .post(files::upsert_discovered_media_dir_handler)
                .delete(files::remove_discovered_media_dir_handler),
        )
        // Media TMDB & Poster Enrichment
        .route("/api/v1/media/tmdb/config", get(media::get_tmdb_config_handler).post(media::set_tmdb_config_handler))
        .route("/api/v1/media/poster/search", post(media::search_poster_handler))
        .route("/api/v1/media/poster/apply", post(media::apply_poster_handler))
        .route("/api/v1/media/poster/batch-auto", post(media::batch_auto_poster_handler))
        .route("/api/v1/media/movie/details", post(media::get_movie_details_handler))
        // WebSocket Full-Duplex Channel
        .route("/api/v1/ws", get(ws::ws_handler))
        // Unified AI Providers & Feature Slots
        .route("/api/v1/ai/providers", get(ai::list_ai_providers_handler).post(ai::save_ai_provider_handler))
        .route("/api/v1/ai/providers/:id", axum::routing::delete(ai::delete_ai_provider_handler))
        .route("/api/v1/ai/providers/test", post(ai::test_ai_provider_handler))
        .route("/api/v1/ai/providers/:id/models", get(ai::get_provider_models_handler))
        .route("/api/v1/ai/slots", get(ai::list_ai_slots_handler).post(ai::save_ai_slot_handler))
        .route("/api/v1/ai/hardware", get(ai::get_system_hardware_handler))
        .route("/api/v1/ai/concurrency", get(ai::get_ai_concurrency_handler).post(ai::update_ai_concurrency_handler))
        .route("/api/v1/ai/models/deploy", post(ai::deploy_ai_model_handler))
        .route("/api/v1/ai/execute", post(ai::execute_ai_handler))
        .route("/api/v1/ai/queue/status", get(ai::get_ai_queue_status_handler))
        // Face Recognition / Key Person Tagging
        .route("/api/v1/ai/faces", get(faces::list_faces_handler))
        .route("/api/v1/ai/faces/model-status", get(faces::get_face_model_status_handler))
        .route("/api/v1/ai/faces/model-download", post(faces::download_face_model_handler))
        .route("/api/v1/ai/faces/model-cancel", post(faces::cancel_face_model_download_handler))
        .route("/api/v1/ai/faces/detect", post(faces::detect_faces_handler))
        .route("/api/v1/ai/faces/detect-path", post(faces::detect_faces_by_path_handler))
        .route("/api/v1/ai/faces/register", post(faces::register_face_handler))
        .route("/api/v1/ai/faces/test", post(faces::test_faces_handler))
        .route("/api/v1/ai/faces/test-path", post(faces::test_faces_by_path_handler))
        .route(
            "/api/v1/ai/faces/person",
            axum::routing::put(faces::update_face_person_handler)
                .delete(faces::delete_face_person_handler),
        )
        .route("/api/v1/ai/faces/:id/avatar", get(faces::get_face_avatar_handler))
        // Standard MCP Gateway & WorkBuddy One-Click Integration
        .route(
            "/mcp",
            post(mcp::mcp_rpc_handler)
                .get(mcp::mcp_sse_stream_handler)
                .delete(mcp::mcp_delete_session_handler),
        )
        .route("/mcp/sse", get(mcp::mcp_legacy_sse_handler))
        .route("/mcp/messages", post(mcp::mcp_legacy_messages_handler))
        .route("/api/v1/mcp/workbuddy/status", get(mcp::get_workbuddy_status_handler))
        .route("/api/v1/mcp/workbuddy/install", post(mcp::install_workbuddy_plugin_handler))
        // High-Performance Plugin Engine & Marketplace & Hosted Window Bridge
        .route("/api/v1/plugins", get(plugins::list_plugins))
        .route("/api/v1/plugins/match", post(plugins::match_plugins))
        .route("/api/v1/plugins/file-actions", post(plugins::match_file_actions))
        .route("/api/v1/plugins/theme-sync", post(plugins::sync_plugin_theme))
        .route("/api/v1/plugins/trigger", post(plugins::trigger_plugin))
        .route("/api/v1/plugins/windows/open", post(plugins::open_plugin_window))
        .route("/api/v1/plugins/windows/closed", post(plugins::close_plugin_window))
        .route("/api/v1/plugins/:id", get(plugins::get_plugin))
        .route("/api/v1/plugins/:id/hotkeys", post(plugins::update_plugin_hotkey))
        .route("/api/v1/plugins/:id/ui", get(plugins::serve_plugin_ui_index))
        .route("/api/v1/plugins/:id/ui/", get(plugins::serve_plugin_ui_index))
        .route("/api/v1/plugins/:id/ui/*path", get(plugins::serve_plugin_ui_asset))
        .route("/api/v1/plugins/:id/rpc/:session_id/*path", any(plugins::proxy_plugin_rpc))
        .layer(DefaultBodyLimit::disable())
        .with_state(state)
}


