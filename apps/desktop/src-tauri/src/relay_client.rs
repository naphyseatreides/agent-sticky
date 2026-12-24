use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use sticky_protocol::{WsClientMessage, WsServerMessage};
use tauri::{AppHandle, Emitter};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

use crate::store::{AppSettings, AppStore};
use crate::window_manager::spawn_or_focus_sticky_window;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RelayConnectionStatus {
    Disabled,
    Connecting,
    Connected { url: String },
    Disconnected { error: String },
}

pub fn spawn_relay_client(
    app: AppHandle,
    store: Arc<AppStore>,
    mut settings_rx: watch::Receiver<AppSettings>,
    status: Arc<RwLock<RelayConnectionStatus>>,
) {
    let set_status = move |app: &AppHandle, next: RelayConnectionStatus| {
        *status.write().expect("status lock") = next.clone();
        let _ = app.emit("relay-status", next);
    };

    tauri::async_runtime::spawn(async move {
        let mut backoff_secs = 1u64;
        loop {
            let current = settings_rx.borrow_and_update().clone();
            let ws_url_raw = current.relay_ws_url.trim().to_string();

            if ws_url_raw.is_empty() {
                set_status(&app, RelayConnectionStatus::Disabled);
                if settings_rx.changed().await.is_err() {
                    break;
                }
                backoff_secs = 1;
                continue;
            }

            let mut parsed = match Url::parse(&ws_url_raw) {
                Ok(u) => u,
                Err(e) => {
                    set_status(
                        &app,
                        RelayConnectionStatus::Disconnected {
                            error: format!("Geçersiz WebSocket URL: {e}"),
                        },
                    );
                    if settings_rx.changed().await.is_err() {
                        break;
                    }
                    continue;
                }
            };

            if !current.relay_token.is_empty() {
                let has_token = parsed.query_pairs().any(|(k, _)| k == "token");
                if !has_token {
                    parsed
                        .query_pairs_mut()
                        .append_pair("token", &current.relay_token);
                }
            }

            set_status(&app, RelayConnectionStatus::Connecting);
            let mut req = match parsed.as_str().into_client_request() {
                Ok(r) => r,
                Err(e) => {
                    set_status(
                        &app,
                        RelayConnectionStatus::Disconnected {
                            error: format!("İstek oluşturulamadı: {e}"),
                        },
                    );
                    tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                    backoff_secs = (backoff_secs * 2).min(15);
                    continue;
                }
            };

            if !current.relay_token.is_empty() {
                if let Ok(hv) = http::HeaderValue::from_str(&format!("Bearer {}", current.relay_token)) {
                    req.headers_mut().insert(http::header::AUTHORIZATION, hv);
                }
            }

            let connect_res = tokio::select! {
                res = tokio_tungstenite::connect_async(req) => Some(res),
                _ = settings_rx.changed() => None,
            };

            let Some(connect_res) = connect_res else {
                backoff_secs = 1;
                continue;
            };

            match connect_res {
                Ok((ws_stream, _)) => {
                    backoff_secs = 1;
                    set_status(
                        &app,
                        RelayConnectionStatus::Connected {
                            url: ws_url_raw.clone(),
                        },
                    );
                    let (mut write, mut read) = ws_stream.split();
                    let mut reconnect_now = false;

                    loop {
                        tokio::select! {
                            changed = settings_rx.changed() => {
                                if changed.is_ok() {
                                    reconnect_now = true;
                                }
                                let _ = write.send(Message::Close(None)).await;
                                break;
                            }
                            msg = read.next() => {
                                match msg {
                                    Some(Ok(Message::Text(text))) => {
                                        if let Ok(server_msg) = serde_json::from_str::<WsServerMessage>(&text) {
                                            match server_msg {
                                                WsServerMessage::Hello { relay_version, queued_count } => {
                                                    tracing::info!(%relay_version, queued_count, "connected to Cloud VM relay");
                                                }
                                                WsServerMessage::Note { mut payload } => {
                                                    if payload.source.is_empty() {
                                                        payload.source = "cloud".to_string();
                                                    }
                                                    let id = payload.id;
                                                    match store.insert_note(payload) {
                                                        Ok((record, is_new)) => {
                                                            // ACK only after durable disk save succeeds
                                                            let ack = serde_json::to_string(&WsClientMessage::Ack { id }).unwrap();
                                                            if write.send(Message::Text(ack.into())).await.is_err() {
                                                                break;
                                                            }
                                                            if is_new {
                                                                let _ = app.emit("notes-changed", &id);
                                                                if !store.get_settings().dnd_mode {
                                                                    let app_c = app.clone();
                                                                    let store_c = store.clone();
                                                                    let rec_c = record.clone();
                                                                    tauri::async_runtime::spawn(async move {
                                                                        if let Err(e) = spawn_or_focus_sticky_window(&app_c, store_c, &rec_c) {
                                                                            tracing::error!("failed to spawn relay sticky window: {e}");
                                                                        }
                                                                    });
                                                                }
                                                            }
                                                        }
                                                        Err(e) => {
                                                            tracing::error!("failed to save relay note {id}: {e:#}");
                                                        }
                                                    }
                                                }
                                                WsServerMessage::Pong => {}
                                            }
                                        }
                                    }
                                    Some(Ok(Message::Ping(data))) => {
                                        if write.send(Message::Pong(data)).await.is_err() {
                                            break;
                                        }
                                    }
                                    Some(Ok(Message::Close(_))) | None => break,
                                    Some(Err(e)) => {
                                        tracing::warn!("relay websocket error: {e}");
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }

                    if reconnect_now {
                        continue;
                    }
                    set_status(
                        &app,
                        RelayConnectionStatus::Disconnected {
                            error: "Bağlantı koptu, yeniden bağlanılıyor…".to_string(),
                        },
                    );
                }
                Err(e) => {
                    set_status(
                        &app,
                        RelayConnectionStatus::Disconnected {
                            error: e.to_string(),
                        },
                    );
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {
                    backoff_secs = (backoff_secs * 2).min(15);
                }
                _ = settings_rx.changed() => {
                    backoff_secs = 1;
                }
            }
        }
    });
}
