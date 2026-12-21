use crate::state::DaemonState;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use mesh_protocol::ws::{WsClientMessage, WsServerMessage};
use std::sync::Arc;
use tracing::{debug, info, warn};

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<DaemonState>>,
) -> Response {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<DaemonState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut broadcast_rx = state.ws_sender.subscribe();

    info!("New WebSocket client connected.");

    // Task 1: Forward server broadcast messages to client
    let send_task = tokio::spawn(async move {
        while let Ok(msg) = broadcast_rx.recv().await {
            if let Ok(json_text) = serde_json::to_string(&msg) {
                if sender.send(Message::Text(json_text)).await.is_err() {
                    break;
                }
            }
        }
    });

    // Task 2: Process messages incoming from client
    let state_clone = state.clone();
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(text) => {
                    if let Ok(client_msg) = serde_json::from_str::<WsClientMessage>(&text) {
                        handle_client_message(client_msg, &state_clone).await;
                    } else {
                        warn!("Unrecognized WebSocket client message: {}", text);
                    }
                }
                Message::Ping(_bytes) => {
                    debug!("Received WebSocket ping frame");
                    let _ = state_clone.ws_sender.send(WsServerMessage::Pong {
                        timestamp: chrono::Utc::now().timestamp_millis(),
                    });
                }
                Message::Close(_) => {
                    debug!("WebSocket client initiated close.");
                    break;
                }
                _ => {}
            }
        }
    });

    // If either task finishes (disconnect/error), abort the other
    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }

    info!("WebSocket client disconnected.");
}

async fn handle_client_message(msg: WsClientMessage, state: &Arc<DaemonState>) {
    match msg {
        WsClientMessage::Ping { timestamp } => {
            let _ = state.ws_sender.send(WsServerMessage::Pong { timestamp });
        }
        WsClientMessage::Subscribe { topics } => {
            debug!("Client subscribed to topics: {:?}", topics);
        }
        WsClientMessage::BroadcastClipboard { content_type, data } => {
            let local_node_id = {
                let cfg = state.config.lock().unwrap();
                cfg.node_id.clone()
            };

            // Write locally
            if content_type == "text/plain" {
                let _ = state.clipboard.write_text(&data);
            } else if content_type == "image/png" {
                let _ = state.clipboard.write_image_png_base64(&data);
            }

            // Broadcast to mesh
            let _ = state.ws_sender.send(WsServerMessage::ClipboardUpdated {
                source_node_id: local_node_id,
                content_type,
                data,
            });
        }
        WsClientMessage::QuerySearch {
            query_id,
            query,
            limit,
        } => {
            let (node_id, node_name) = {
                let cfg = state.config.lock().unwrap();
                (cfg.node_id.clone(), cfg.node_name.clone())
            };
            let read_conn = state.content_read_conn.clone();
            let q = query.clone();
            let nid = node_id.clone();
            let nname = node_name.clone();
            let lim = limit.unwrap_or(20);
            if let Ok(Ok(hits)) = tokio::task::spawn_blocking(move || {
                let conn = read_conn.lock().unwrap();
                mesh_core::MeshDatabase::search_files(&conn, &q, None, &nid, &nname, lim)
            })
            .await
            {
                for hit in hits {
                    let _ = state.ws_sender.send(WsServerMessage::SearchHit {
                        query_id: query_id.clone(),
                        node_id: node_id.clone(),
                        hit,
                    });
                }
            }
        }
        WsClientMessage::CancelTask { task_id } => {
            info!("Client requested task cancellation: {}", task_id);
        }
    }
}
