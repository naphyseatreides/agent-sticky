use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use sticky_protocol::{
    infer_mime_type, resolve_color, AttachmentData, CreateNoteRequest, NoteContentType,
    NotePayload, NotePriority,
};
use tauri::{AppHandle, Emitter};
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

use crate::store::AppStore;
use crate::window_manager::spawn_or_focus_sticky_window;

#[derive(Clone)]
struct LocalServerState {
    app: AppHandle,
    store: Arc<AppStore>,
    session_key: Arc<String>,
}

pub fn spawn_local_server(app: AppHandle, store: Arc<AppStore>, session_key: String) {
    let port = store.get_settings().local_port;
    let bind_lan = store.get_settings().bind_lan;
    let host = if bind_lan { [0, 0, 0, 0] } else { [127, 0, 0, 1] };
    let addr = SocketAddr::from((host, port));

    tauri::async_runtime::spawn(async move {
        let state = LocalServerState {
            app,
            store,
            session_key: Arc::new(session_key),
        };

        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);

        let router = Router::new()
            .route("/healthz", get(healthz))
            .route("/api/v1/notes", post(create_local_note))
            .route("/api/v1/notes/{id}/attachment", get(get_attachment))
            .layer(DefaultBodyLimit::max(25 * 1024 * 1024))
            .layer(cors)
            .with_state(state);

        match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => {
                tracing::info!("AgentSticky local HTTP API listening on http://{addr}");
                if let Err(e) = axum::serve(listener, router).await {
                    tracing::error!("local HTTP API exited with error: {e}");
                }
            }
            Err(e) => {
                tracing::error!("failed to bind local HTTP API on {addr}: {e}");
            }
        }
    });
}

async fn healthz() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "mode": "desktop-local",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

fn token_matches(expected: &str, headers: &HeaderMap, query: &HashMap<String, String>) -> bool {
    if expected.is_empty() {
        return true;
    }
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .map(str::trim);
    let custom = headers
        .get("x-sticky-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim);
    let qp = query.get("token").map(|s| s.trim());

    bearer == Some(expected) || custom == Some(expected) || qp == Some(expected)
}

async fn parse_multipart(mut multipart: Multipart) -> Result<NotePayload, String> {
    let mut agent = None::<String>;
    let mut title = None::<String>;
    let mut priority = NotePriority::Normal;
    let mut color = None::<String>;
    let mut pinned = None::<bool>;
    let mut explicit_type = None::<NoteContentType>;
    let mut body = None::<String>;
    let mut attachment = None::<AttachmentData>;

    while let Some(field) = multipart.next_field().await.map_err(|e| e.to_string())? {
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
                pinned = Some(!matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no"));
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
                let detected = NoteContentType::detect(Some(&filename), Some(&mime), None, false);
                if body.is_none()
                    && matches!(
                        detected,
                        NoteContentType::Json | NoteContentType::Markdown | NoteContentType::Text
                    )
                {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        body = Some(text.to_string());
                    }
                }
                attachment = Some(AttachmentData::from_bytes(filename, mime, &bytes));
            }
            _ => {}
        }
    }

    let agent_final = agent.unwrap_or_else(|| "local-agent".to_string());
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
        source: "local".to_string(),
        content_type,
        priority,
        color: color_final,
        pinned: pinned.unwrap_or(true),
        body,
        attachment,
        created_at: Utc::now(),
    })
}

async fn create_local_note(
    State(state): State<LocalServerState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    request: axum::extract::Request,
) -> Response {
    let settings = state.store.get_settings();
    if !token_matches(&settings.local_token, &headers, &query) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "unauthorized local token" })),
        )
            .into_response();
    }

    let content_type_hdr = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut payload = if content_type_hdr.starts_with("multipart/form-data") {
        let mp = match <Multipart as axum::extract::FromRequest<LocalServerState>>::from_request(
            request, &state,
        )
        .await
        {
            Ok(mp) => mp,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": format!("multipart error: {e}") })),
                )
                    .into_response()
            }
        };
        match parse_multipart(mp).await {
            Ok(p) => p,
            Err(msg) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": msg })),
                )
                    .into_response()
            }
        }
    } else {
        let body_bytes: Bytes = match <Bytes as axum::extract::FromRequest<LocalServerState>>::from_request(
            request, &state,
        )
        .await
        {
            Ok(b) => b,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": e.to_string() })),
                )
                    .into_response()
            }
        };
        let mut req: CreateNoteRequest = match serde_json::from_slice(&body_bytes) {
            Ok(r) => r,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": format!("invalid JSON: {e}") })),
                )
                    .into_response()
            }
        };
        if req.pinned.is_none() {
            req.pinned = Some(settings.default_pinned);
        }
        req.into_payload("local")
    };

    if payload.source.is_empty() {
        payload.source = "local".to_string();
    }

    let (record, _is_new) = match state.store.insert_note(payload) {
        Ok(res) => res,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };

    let _ = state.app.emit("notes-changed", &record.note.id);
    if !settings.dnd_mode {
        let app_clone = state.app.clone();
        let store_clone = state.store.clone();
        let rec_clone = record.clone();
        let _ = state.app.run_on_main_thread(move || {
            if let Err(e) = spawn_or_focus_sticky_window(&app_clone, store_clone, &rec_clone) {
                tracing::error!("failed to spawn sticky window: {e}");
            }
        });
    }

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": record.note.id,
            "content_type": record.note.content_type,
            "color": record.note.color,
            "dnd_queued": settings.dnd_mode,
        })),
    )
        .into_response()
}

async fn get_attachment(
    State(state): State<LocalServerState>,
    Path(id): Path<Uuid>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if query.get("k").map(String::as_str) != Some(state.session_key.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(record) = state.store.get_note(id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = record.attachment_path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = record
        .note
        .attachment
        .as_ref()
        .map(|a| a.mime_type.as_str())
        .unwrap_or("application/octet-stream");

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .body(axum::body::Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
