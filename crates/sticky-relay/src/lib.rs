pub mod spool;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Multipart, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use sticky_protocol::{
    infer_mime_type, resolve_color, AttachmentData, CreateNoteRequest, NoteContentType,
    NotePayload, NotePriority, WsClientMessage, WsServerMessage,
};
use tokio::sync::broadcast;
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

use crate::spool::SpoolStore;

#[derive(Debug, Clone)]
pub struct RelayConfig {
    pub agent_token: Option<String>,
    pub client_token: Option<String>,
    pub data_dir: PathBuf,
    pub max_queue: usize,
    pub max_body_mb: usize,
}

#[derive(Clone)]
pub struct RelayState {
    config: Arc<RelayConfig>,
    spool: Arc<SpoolStore>,
    tx: broadcast::Sender<NotePayload>,
    connected_clients: Arc<AtomicUsize>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub queued: usize,
    pub connected_clients: usize,
}

#[derive(Debug, Serialize)]
pub struct CreateNoteResponse {
    pub id: Uuid,
    pub queued: bool,
    pub delivered_live: bool,
    pub content_type: NoteContentType,
    pub color: String,
}

pub fn build_router(config: RelayConfig) -> anyhow::Result<Router> {
    let spool = Arc::new(SpoolStore::open(&config.data_dir, config.max_queue)?);
    let (tx, _) = broadcast::channel(256);
    let max_bytes = config.max_body_mb.max(1) * 1024 * 1024;

    if config.agent_token.is_none() || config.client_token.is_none() {
        tracing::warn!(
            "STICKY_TOKEN / AGENT_TOKEN / CLIENT_TOKEN not fully configured; \
             unauthenticated access is enabled for missing tokens."
        );
    }

    let state = RelayState {
        config: Arc::new(config),
        spool,
        tx,
        connected_clients: Arc::new(AtomicUsize::new(0)),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let router = Router::new()
        .route("/healthz", get(healthz))
        .route("/api/v1/notes", post(create_note))
        .route("/api/v1/ws", get(ws_handler))
        .layer(DefaultBodyLimit::max(max_bytes))
        .layer(cors)
        .with_state(state);

    Ok(router)
}

async fn healthz(State(state): State<RelayState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        queued: state.spool.pending_count(),
        connected_clients: state.connected_clients.load(Ordering::Relaxed),
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_token(headers: &HeaderMap, query: &HashMap<String, String>) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(bearer) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            let trimmed = bearer.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Some(tok) = headers.get("x-sticky-token").and_then(|v| v.to_str().ok()) {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    query
        .get("token")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn check_auth(
    expected: Option<&str>,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> bool {
    let Some(expected_tok) = expected.filter(|s| !s.is_empty()) else {
        return true;
    };
    let Some(provided) = extract_token(headers, query) else {
        return false;
    };
    constant_time_eq(expected_tok.as_bytes(), provided.as_bytes())
}

fn api_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

pub async fn parse_multipart_note(
    mut multipart: Multipart,
    default_source: &str,
) -> Result<NotePayload, String> {
    let mut agent = None::<String>;
    let mut title = None::<String>;
    let mut source = None::<String>;
    let mut priority = NotePriority::Normal;
    let mut color = None::<String>;
    let mut pinned = true;
    let mut explicit_type = None::<NoteContentType>;
    let mut body = None::<String>;
    let mut attachment = None::<AttachmentData>;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| format!("invalid multipart payload: {e}"))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "agent" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                if !v.trim().is_empty() {
                    agent = Some(v.trim().to_string());
                }
            }
            "title" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                if !v.trim().is_empty() {
                    title = Some(v.trim().to_string());
                }
            }
            "source" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                if !v.trim().is_empty() {
                    source = Some(v.trim().to_string());
                }
            }
            "priority" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                priority = NotePriority::parse_lenient(&v);
            }
            "color" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                if !v.trim().is_empty() {
                    color = Some(v.trim().to_string());
                }
            }
            "pinned" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                pinned = !matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no");
            }
            "content_type" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                explicit_type = NoteContentType::parse_lenient(&v);
            }
            "body" => {
                let v = field.text().await.map_err(|e| e.to_string())?;
                if !v.is_empty() {
                    body = Some(v);
                }
            }
            "file" | "attachment" => {
                let filename = field
                    .file_name()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "attachment.bin".to_string());
                let mime = field
                    .content_type()
                    .map(ToString::to_string)
                    .filter(|m| !m.is_empty() && m != "application/octet-stream")
                    .unwrap_or_else(|| infer_mime_type(&filename).to_string());
                let bytes = field.bytes().await.map_err(|e| e.to_string())?;
                let detected_from_file =
                    NoteContentType::detect(Some(&filename), Some(&mime), None, false);

                if body.is_none()
                    && matches!(
                        detected_from_file,
                        NoteContentType::Json | NoteContentType::Markdown | NoteContentType::Text
                    )
                {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        if detected_from_file == NoteContentType::Json {
                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(text) {
                                body = serde_json::to_string_pretty(&val).ok();
                            } else {
                                body = Some(text.to_string());
                            }
                        } else {
                            body = Some(text.to_string());
                        }
                    }
                }

                attachment = Some(AttachmentData::from_bytes(filename, mime, &bytes));
            }
            _ => {}
        }
    }

    let agent_final = agent.unwrap_or_else(|| "agent".to_string());
    let att_name = attachment.as_ref().map(|a| a.filename.as_str());
    let att_mime = attachment.as_ref().map(|a| a.mime_type.as_str());
    let content_type = explicit_type
        .unwrap_or_else(|| NoteContentType::detect(att_name, att_mime, body.as_deref(), false));
    let title_final = title
        .or_else(|| att_name.map(ToString::to_string))
        .unwrap_or_else(|| format!("{} çıktısı", agent_final));
    let color_final = resolve_color(color.as_deref(), &agent_final, &priority);

    Ok(NotePayload {
        id: Uuid::new_v4(),
        agent: agent_final,
        title: title_final,
        source: source.unwrap_or_else(|| default_source.to_string()),
        content_type,
        priority,
        color: color_final,
        pinned,
        body,
        attachment,
        created_at: Utc::now(),
    })
}

async fn create_note(
    State(state): State<RelayState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    request: axum::extract::Request,
) -> Response {
    if !check_auth(state.config.agent_token.as_deref(), &headers, &query) {
        return api_error(StatusCode::UNAUTHORIZED, "unauthorized agent token");
    }

    let content_type_hdr = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let payload = if content_type_hdr.starts_with("multipart/form-data") {
        let multipart = match <Multipart as axum::extract::FromRequest<RelayState>>::from_request(
            request, &state,
        )
        .await
        {
            Ok(mp) => mp,
            Err(e) => return api_error(StatusCode::BAD_REQUEST, format!("multipart error: {e}")),
        };
        match parse_multipart_note(multipart, "cloud").await {
            Ok(p) => p,
            Err(msg) => return api_error(StatusCode::BAD_REQUEST, msg),
        }
    } else {
        let body_bytes: Bytes =
            match <Bytes as axum::extract::FromRequest<RelayState>>::from_request(request, &state)
                .await
            {
                Ok(b) => b,
                Err(e) => {
                    return api_error(StatusCode::BAD_REQUEST, format!("failed to read body: {e}"))
                }
            };
        let req: CreateNoteRequest = match serde_json::from_slice(&body_bytes) {
            Ok(r) => r,
            Err(e) => {
                return api_error(StatusCode::BAD_REQUEST, format!("invalid JSON request: {e}"))
            }
        };
        req.into_payload("cloud")
    };

    if let Err(e) = state.spool.enqueue(payload.clone()) {
        tracing::error!("failed to enqueue note {}: {e:#}", payload.id);
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to persist note to spool queue",
        );
    }

    let live_receivers = state.tx.receiver_count();
    let _ = state.tx.send(payload.clone());

    tracing::info!(
        id = %payload.id,
        agent = %payload.agent,
        title = %payload.title,
        kind = ?payload.content_type,
        live_receivers,
        "note accepted"
    );

    (
        StatusCode::CREATED,
        Json(CreateNoteResponse {
            id: payload.id,
            queued: true,
            delivered_live: live_receivers > 0,
            content_type: payload.content_type,
            color: payload.color,
        }),
    )
        .into_response()
}

async fn ws_handler(
    State(state): State<RelayState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> Response {
    if !check_auth(state.config.client_token.as_deref(), &headers, &query) {
        return api_error(StatusCode::UNAUTHORIZED, "unauthorized client token");
    }
    ws.on_upgrade(move |socket| handle_ws_connection(socket, state))
}

async fn handle_ws_connection(socket: WebSocket, state: RelayState) {
    state.connected_clients.fetch_add(1, Ordering::Relaxed);
    let (mut sender, mut receiver) = socket.split();

    // Subscribe BEFORE listing pending notes so no note arriving in between is lost.
    let mut rx = state.tx.subscribe();
    let pending = state.spool.list_pending();
    let mut sent_ids = HashSet::new();

    let hello = WsServerMessage::Hello {
        relay_version: env!("CARGO_PKG_VERSION").to_string(),
        queued_count: pending.len(),
    };
    if let Ok(json) = serde_json::to_string(&hello) {
        if sender.send(Message::Text(json.into())).await.is_err() {
            state.connected_clients.fetch_sub(1, Ordering::Relaxed);
            return;
        }
    }

    for note in pending {
        sent_ids.insert(note.id);
        let msg = WsServerMessage::Note { payload: note };
        if let Ok(json) = serde_json::to_string(&msg) {
            if sender.send(Message::Text(json.into())).await.is_err() {
                state.connected_clients.fetch_sub(1, Ordering::Relaxed);
                return;
            }
        }
    }

    let mut heartbeat = tokio::time::interval(Duration::from_secs(25));
    heartbeat.tick().await;

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                if sender.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
            }
            live_msg = rx.recv() => {
                match live_msg {
                    Ok(note) => {
                        if sent_ids.insert(note.id) {
                            let msg = WsServerMessage::Note { payload: note };
                            if let Ok(json) = serde_json::to_string(&msg) {
                                if sender.send(Message::Text(json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!("ws subscriber lagged by {skipped} notes; resyncing from spool");
                        for note in state.spool.list_pending() {
                            if sent_ids.insert(note.id) {
                                let msg = WsServerMessage::Note { payload: note };
                                if let Ok(json) = serde_json::to_string(&msg) {
                                    if sender.send(Message::Text(json.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            inbound = receiver.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(client_msg) = serde_json::from_str::<WsClientMessage>(&text) {
                            match client_msg {
                                WsClientMessage::Ack { id } => {
                                    match state.spool.ack(id) {
                                        Ok(removed) => {
                                            tracing::debug!(%id, removed, "client ack processed");
                                        }
                                        Err(e) => {
                                            tracing::error!(%id, "failed to ack note: {e:#}");
                                        }
                                    }
                                }
                                WsClientMessage::Ping => {
                                    if let Ok(pong) = serde_json::to_string(&WsServerMessage::Pong) {
                                        if sender.send(Message::Text(pong.into())).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(e)) => {
                        tracing::debug!("ws receive error: {e}");
                        break;
                    }
                    _ => {}
                }
            }
        }
    }

    state.connected_clients.fetch_sub(1, Ordering::Relaxed);
}
