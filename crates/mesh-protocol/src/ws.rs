use crate::capability::NodeInfo;
use serde::{Deserialize, Serialize};

/// Messages sent from Client (Flutter UI / Browser / Peer) to Server Daemon via WebSocket
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum WsClientMessage {
    /// Keep-alive heartbeat ping
    Ping { timestamp: i64 },

    /// Client subscriptions to specific event topics
    Subscribe { topics: Vec<String> },

    /// Client pushes local clipboard change to mesh
    BroadcastClipboard {
        content_type: String, // "text/plain", "image/png"
        data: String,         // UTF-8 string or Base64 data
    },

    /// Client initiates a live federated search query
    QuerySearch {
        query_id: String,
        query: String,
        limit: Option<usize>,
    },

    /// Client cancels an ongoing compute task or file transfer
    CancelTask { task_id: String },
}

/// Messages pushed from Server Daemon to Clients / Peers via WebSocket
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum WsServerMessage {
    /// Keep-alive heartbeat pong
    Pong { timestamp: i64 },

    /// Discovered or updated peer node in LAN
    PeerDiscovered(NodeInfo),

    /// Peer went offline
    PeerLost { node_id: String },

    /// 外部存储挂载点实时状态变化广播
    MountStatusChanged {
        mount_id: String,
        status: String,
        last_error: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint_url: Option<String>,
    },

    /// Real-time clipboard update from LAN mesh
    ClipboardUpdated {
        source_node_id: String,
        content_type: String,
        data: String,
    },

    /// Asynchronous compute / indexing / thumbnail task progress notification
    TaskProgress {
        task_id: String,
        progress: f32, // 0.0 to 1.0
        status: String, // "pending", "running", "completed", "failed"
        message: Option<String>,
        completed: Option<usize>,
        total: Option<usize>,
    },

    /// Real-time federated search hit streamed back
    SearchHit {
        query_id: String,
        node_id: String,
        hit: crate::rest::SearchResultItem,
    },

    /// Real-time file transfer progress
    FileTransferProgress {
        transfer_id: String,
        bytes_transferred: u64,
        total_bytes: u64,
        speed_bytes_sec: u64,
        #[serde(default)]
        file_name: Option<String>,
        #[serde(default)]
        group_id: Option<String>,
    },

    /// Broadcast when incoming file transfer finishes and lands in inbox
    FileReceived {
        transfer_id: String,
        file_name: String,
        file_size: u64,
        sender_name: String,
        sender_ip: Option<String>,
        saved_path: String,
        received_at: i64,
    },

    /// General broadcast event (system notification, errors, etc.)
    SystemEvent {
        level: String, // "info", "warn", "error"
        message: String,
    },

    /// Dedicated media player execution status
    PlayerStatus {
        is_running: bool,
        player_name: Option<String>,
        file_name: Option<String>,
    },

    /// External assistant (WorkBuddy / HTML preview / Buddy App) requests bringing LanMesh to front & opening an item
    OpenInApp {
        file_hash: String,
        mode: String, // "preview" | "reveal" | "card" | "workbuddy_guide"
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        query: Option<String>,
    },

    /// Host window manager request: instruct Tauri host app to open/focus a sandboxed hosted WebView window for a plugin
    OpenPluginWindow {
        window_label: String,
        plugin_id: String,
        session_id: String,
        title: String,
        url: String,
        width: f64,
        height: f64,
        min_width: f64,
        min_height: f64,
        decorations: bool,
        singleton: bool,
        #[serde(default)]
        maximized: bool,
    },

    /// Knowledge base content, cards, or topic hierarchy changed; frontend should refresh
    KbUpdated {
        reason: String,
    },
}
