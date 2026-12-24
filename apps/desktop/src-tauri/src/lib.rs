mod local_server;
mod relay_client;
mod store;
mod window_manager;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use chrono::Utc;
use relay_client::RelayConnectionStatus;
use sticky_protocol::{AttachmentData, NoteContentType, NotePayload, NotePriority};
use store::{AppSettings, AppStore, NoteViewRecord};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::watch;
use uuid::Uuid;
use window_manager::{close_sticky_window, spawn_or_focus_sticky_window, window_label_for, COLLAPSED_HEIGHT};

struct AppState {
    store: Arc<AppStore>,
    session_key: String,
    settings_tx: watch::Sender<AppSettings>,
    relay_status: Arc<RwLock<RelayConnectionStatus>>,
    should_quit: AtomicBool,
}

fn generate_sample_pdf_bytes() -> Vec<u8> {
    let page1_stream = b"BT /F1 18 Tf 42 740 Td (AgentSticky - Ornek Rapor (Sayfa 1/2)) Tj /F1 12 Tf 0 -34 Td (Kaynak: cloud-report-agent) Tj 0 -22 Td (Durum: Gunluk ihale ve fiyat taramasi tamamlandi.) Tj 0 -22 Td (Toplam Islenen Kayit: 128 adet) Tj 0 -22 Td (Kritik Uyari: 3 urunde %12 uzeri fiyat dususu.) Tj ET";
    let page2_stream = b"BT /F1 18 Tf 42 740 Td (Ozet Bulgular (Sayfa 2/2)) Tj /F1 12 Tf 0 -34 Td (1. Cloud VM WebSocket hatti uzerinden anlik geldi.) Tj 0 -22 Td (2. Telegram kanali yerine dogrudan Windows 11 ekraninda.) Tj 0 -22 Td (3. Bu PDF dosyasini disarida acabilir veya sabitleyebilirsiniz.) Tj ET";

    let mut pdf = Vec::new();
    let mut offsets = vec![0usize];
    pdf.extend_from_slice(b"%PDF-1.4\n");

    let mut push_obj = |id: usize, body: &[u8]| {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    };

    push_obj(1, b"<< /Type /Catalog /Pages 2 0 R >>");
    push_obj(2, b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>");
    push_obj(3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 5 0 R /Resources << /Font << /F1 7 0 R >> >> >>");
    push_obj(4, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>");

    let mut c1 = format!("<< /Length {} >>\nstream\n", page1_stream.len()).into_bytes();
    c1.extend_from_slice(page1_stream);
    c1.extend_from_slice(b"\nendstream");
    push_obj(5, &c1);

    let mut c2 = format!("<< /Length {} >>\nstream\n", page2_stream.len()).into_bytes();
    c2.extend_from_slice(page2_stream);
    c2.extend_from_slice(b"\nendstream");
    push_obj(6, &c2);

    push_obj(7, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");

    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    pdf
}

fn generate_sample_svg_chart() -> Vec<u8> {
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="380" viewBox="0 0 640 380">
  <rect width="640" height="380" rx="16" fill="#0f172a"/>
  <text x="32" y="46" fill="#f8fafc" font-family="Segoe UI, sans-serif" font-size="22" font-weight="700">Agent Gorev Ozeti (Son 24 Saat)</text>
  <text x="32" y="72" fill="#94a3b8" font-family="Segoe UI, sans-serif" font-size="13">Kaynak: local-analytics-agent • Gorsel cikti onizlemesi</text>
  <line x1="48" y1="312" x2="592" y2="312" stroke="#334155" stroke-width="2"/>
  <rect x="78" y="190" width="64" height="122" rx="8" fill="#38bdf8"/>
  <rect x="174" y="138" width="64" height="174" rx="8" fill="#4ade80"/>
  <rect x="270" y="164" width="64" height="148" rx="8" fill="#fbbf24"/>
  <rect x="366" y="108" width="64" height="204" rx="8" fill="#a78bfa"/>
  <rect x="462" y="216" width="64" height="96" rx="8" fill="#fb7185"/>
  <text x="110" y="336" text-anchor="middle" fill="#cbd5e1" font-family="Segoe UI, sans-serif" font-size="12">Scraper</text>
  <text x="206" y="336" text-anchor="middle" fill="#cbd5e1" font-family="Segoe UI, sans-serif" font-size="12">Parser</text>
  <text x="302" y="336" text-anchor="middle" fill="#cbd5e1" font-family="Segoe UI, sans-serif" font-size="12">PDF</text>
  <text x="398" y="336" text-anchor="middle" fill="#cbd5e1" font-family="Segoe UI, sans-serif" font-size="12">Monitor</text>
  <text x="494" y="336" text-anchor="middle" fill="#cbd5e1" font-family="Segoe UI, sans-serif" font-size="12">Alerts</text>
</svg>"##.as_bytes().to_vec()
}

fn create_sample_payload(kind: &str, pinned: bool) -> NotePayload {
    match kind {
        "pdf" => NotePayload {
            id: Uuid::new_v4(),
            agent: "cloud-report-agent".to_string(),
            title: "Günlük Özet Raporu.pdf".to_string(),
            source: "cloud".to_string(),
            content_type: NoteContentType::Pdf,
            priority: NotePriority::High,
            color: "sky".to_string(),
            pinned,
            body: None,
            attachment: Some(AttachmentData::from_bytes(
                "gunluk-rapor.pdf",
                "application/pdf",
                &generate_sample_pdf_bytes(),
            )),
            created_at: Utc::now(),
        },
        "image" => NotePayload {
            id: Uuid::new_v4(),
            agent: "local-analytics-agent".to_string(),
            title: "24 Saatlik Agent Grafiği".to_string(),
            source: "local".to_string(),
            content_type: NoteContentType::Image,
            priority: NotePriority::Normal,
            color: "mint".to_string(),
            pinned,
            body: None,
            attachment: Some(AttachmentData::from_bytes(
                "agent-ozet-grafik.svg",
                "image/svg+xml",
                &generate_sample_svg_chart(),
            )),
            created_at: Utc::now(),
        },
        _ => {
            let sample_json = serde_json::json!({
                "job": "ihale-tarama-rutini",
                "status": "ok",
                "processed_items": 128,
                "duration_sec": 4.72,
                "alerts": [
                    { "item": "Sunucu Paketi B", "change_pct": -14.2, "priority": "high" },
                    { "item": "Depolama Node 4", "change_pct": -6.8, "priority": "normal" }
                ],
                "next_run": "2026-12-25T09:00:00Z"
            });
            NotePayload {
                id: Uuid::new_v4(),
                agent: "cloud-scraper-01".to_string(),
                title: "Parsed JSON Çıktısı".to_string(),
                source: "cloud".to_string(),
                content_type: NoteContentType::Json,
                priority: NotePriority::Normal,
                color: "yellow".to_string(),
                pinned,
                body: Some(serde_json::to_string_pretty(&sample_json).unwrap()),
                attachment: None,
                created_at: Utc::now(),
            }
        }
    }
}

fn parse_uuid(id: &str) -> Result<Uuid, String> {
    Uuid::parse_str(id).map_err(|e| format!("invalid uuid: {e}"))
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.store.get_settings()
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<(), String> {
    state
        .store
        .save_settings(settings.clone())
        .map_err(|e| e.to_string())?;
    let _ = state.settings_tx.send(settings);
    Ok(())
}

#[tauri::command]
fn get_relay_status(state: State<'_, AppState>) -> RelayConnectionStatus {
    state.relay_status.read().expect("status lock").clone()
}

#[tauri::command]
fn set_dnd_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    let mut settings = state.store.get_settings();
    settings.dnd_mode = enabled;
    state
        .store
        .save_settings(settings.clone())
        .map_err(|e| e.to_string())?;
    let _ = state.settings_tx.send(settings);
    let _ = app.emit("dnd-changed", enabled);
    Ok(())
}

#[tauri::command]
fn get_note(state: State<'_, AppState>, id: String) -> Result<NoteViewRecord, String> {
    let uuid = parse_uuid(&id)?;
    let rec = state
        .store
        .get_note(uuid)
        .ok_or_else(|| "note not found".to_string())?;
    let port = state.store.get_settings().local_port;
    Ok(rec.to_view(port, &state.session_key))
}

#[tauri::command]
fn list_notes(state: State<'_, AppState>) -> Vec<NoteViewRecord> {
    let port = state.store.get_settings().local_port;
    state
        .store
        .list_notes()
        .into_iter()
        .map(|r| r.to_view(port, &state.session_key))
        .collect()
}

#[tauri::command]
async fn set_note_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> Result<(), String> {
    let uuid = parse_uuid(&id)?;
    state
        .store
        .update_note(uuid, |rec| rec.note.pinned = pinned)
        .map_err(|e| e.to_string())?;
    if let Some(win) = app.get_webview_window(&window_label_for(uuid)) {
        let _ = win.set_always_on_top(pinned);
    }
    let _ = app.emit("note-updated", serde_json::json!({ "id": id }));
    Ok(())
}

#[tauri::command]
async fn set_note_color(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    color: String,
) -> Result<(), String> {
    let uuid = parse_uuid(&id)?;
    state
        .store
        .update_note(uuid, |rec| rec.note.color = color.clone())
        .map_err(|e| e.to_string())?;
    let _ = app.emit("note-updated", serde_json::json!({ "id": id }));
    Ok(())
}

#[tauri::command]
async fn toggle_note_collapsed(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    let uuid = parse_uuid(&id)?;
    let updated = state
        .store
        .update_note(uuid, |rec| {
            rec.collapsed = !rec.collapsed;
        })
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "note not found".to_string())?;

    if let Some(win) = app.get_webview_window(&window_label_for(uuid)) {
        let target_h = if updated.collapsed {
            COLLAPSED_HEIGHT
        } else {
            updated.expanded_height.max(220.0)
        };
        let _ = win.set_size(LogicalSize::new(updated.width.max(240.0), target_h));
    }
    let _ = app.emit("note-updated", serde_json::json!({ "id": id }));
    Ok(updated.collapsed)
}

#[tauri::command]
async fn dismiss_note(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let uuid = parse_uuid(&id)?;
    state
        .store
        .update_note(uuid, |rec| rec.dismissed = true)
        .map_err(|e| e.to_string())?;
    close_sticky_window(&app, uuid);
    let _ = app.emit("notes-changed", &id);
    Ok(())
}

#[tauri::command]
async fn reopen_note(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let uuid = parse_uuid(&id)?;
    let rec = state
        .store
        .update_note(uuid, |rec| rec.dismissed = false)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "note not found".to_string())?;
    spawn_or_focus_sticky_window(&app, state.store.clone(), &rec).map_err(|e| e.to_string())?;
    let _ = app.emit("notes-changed", &id);
    Ok(())
}

#[tauri::command]
async fn delete_note(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let uuid = parse_uuid(&id)?;
    close_sticky_window(&app, uuid);
    state.store.delete_note(uuid).map_err(|e| e.to_string())?;
    let _ = app.emit("notes-changed", &id);
    Ok(())
}

#[tauri::command]
async fn bring_all_notes_front(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    for rec in state.store.list_notes() {
        if !rec.dismissed {
            let _ = spawn_or_focus_sticky_window(&app, state.store.clone(), &rec);
        }
    }
    Ok(())
}

#[tauri::command]
async fn dismiss_all_notes(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    for rec in state.store.list_notes() {
        if !rec.dismissed {
            let _ = state.store.update_note(rec.note.id, |r| r.dismissed = true);
            close_sticky_window(&app, rec.note.id);
        }
    }
    let _ = app.emit("notes-changed", "all");
    Ok(())
}

#[tauri::command]
async fn open_note_external(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let uuid = parse_uuid(&id)?;
    let rec = state
        .store
        .get_note(uuid)
        .ok_or_else(|| "note not found".to_string())?;

    let target_path = if let Some(p) = rec.attachment_path {
        p
    } else if let Some(body) = rec.note.body {
        let ext = if rec.note.content_type == NoteContentType::Json {
            "json"
        } else if rec.note.content_type == NoteContentType::Markdown {
            "md"
        } else {
            "txt"
        };
        let out_path = state
            .store
            .data_dir()
            .join("notes")
            .join(uuid.to_string())
            .join(format!("output.{ext}"));
        std::fs::write(&out_path, body).map_err(|e| e.to_string())?;
        out_path
    } else {
        return Err("no content to open".to_string());
    };

    app.opener()
        .open_path(target_path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_sample_note(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
) -> Result<String, String> {
    let pinned = state.store.get_settings().default_pinned;
    let payload = create_sample_payload(&kind, pinned);
    let (record, _) = state.store.insert_note(payload).map_err(|e| e.to_string())?;
    spawn_or_focus_sticky_window(&app, state.store.clone(), &record).map_err(|e| e.to_string())?;
    let _ = app.emit("notes-changed", &record.note.id);
    Ok(record.note.id.to_string())
}

#[tauri::command]
fn quit_app(app: AppHandle, state: State<'_, AppState>) {
    state.should_quit.store(true, Ordering::SeqCst);
    app.exit(0);
}

fn show_hub_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            let store = Arc::new(AppStore::open(data_dir).expect("failed to open AppStore"));
            let initial_settings = store.get_settings();
            let (settings_tx, settings_rx) = watch::channel(initial_settings.clone());
            let session_key = Uuid::new_v4().to_string();
            let relay_status = Arc::new(RwLock::new(RelayConnectionStatus::Disabled));

            app.manage(AppState {
                store: store.clone(),
                session_key: session_key.clone(),
                settings_tx,
                relay_status: relay_status.clone(),
                should_quit: AtomicBool::new(false),
            });

            // Start embedded localhost receiver and Cloud VM WebSocket relay client
            local_server::spawn_local_server(
                app.handle().clone(),
                store.clone(),
                session_key,
            );
            relay_client::spawn_relay_client(
                app.handle().clone(),
                store.clone(),
                settings_rx,
                relay_status,
            );

            // Build System Tray icon & menu
            let open_hub = MenuItem::with_id(app, "open_hub", "Kontrol Panelini Aç", true, None::<&str>)?;
            let sample_json = MenuItem::with_id(app, "sample_json", "Örnek Not Oluştur (JSON)", true, None::<&str>)?;
            let show_all = MenuItem::with_id(app, "show_all", "Tüm Açık Notları Öne Getir", true, None::<&str>)?;
            let dnd_item = CheckMenuItem::with_id(
                app,
                "toggle_dnd",
                "Rahatsız Etme (Sessiz Biriktir)",
                true,
                initial_settings.dnd_mode,
                None::<&str>,
            )?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_hub, &sample_json, &show_all, &dnd_item, &sep, &quit])?;

            let dnd_item_clone = dnd_item.clone();
            let mut tray_builder = TrayIconBuilder::with_id("agent-sticky-tray")
                .tooltip("AgentSticky — Agent Yapışkan Notlar")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_hub_window(tray.app_handle());
                    }
                })
                .on_menu_event(move |app, event| {
                    let state = app.state::<AppState>();
                    match event.id.as_ref() {
                        "open_hub" => show_hub_window(app),
                        "sample_json" => {
                            let pinned = state.store.get_settings().default_pinned;
                            let payload = create_sample_payload("json", pinned);
                            if let Ok((rec, _)) = state.store.insert_note(payload) {
                                let app_c = app.clone();
                                let store_c = state.store.clone();
                                let rec_id = rec.note.id;
                                tauri::async_runtime::spawn(async move {
                                    let _ = spawn_or_focus_sticky_window(&app_c, store_c, &rec);
                                    let _ = app_c.emit("notes-changed", &rec_id);
                                });
                            }
                        }
                        "show_all" => {
                            let app_c = app.clone();
                            let store_c = state.store.clone();
                            tauri::async_runtime::spawn(async move {
                                for rec in store_c.list_notes() {
                                    if !rec.dismissed {
                                        let _ = spawn_or_focus_sticky_window(&app_c, store_c.clone(), &rec);
                                    }
                                }
                            });
                        }
                        "toggle_dnd" => {
                            let mut s = state.store.get_settings();
                            s.dnd_mode = !s.dnd_mode;
                            let next = s.dnd_mode;
                            let _ = dnd_item_clone.set_checked(next);
                            let _ = state.store.save_settings(s.clone());
                            let _ = state.settings_tx.send(s);
                            let _ = app.emit("dnd-changed", next);
                        }
                        "quit" => {
                            state.should_quit.store(true, Ordering::SeqCst);
                            app.exit(0);
                        }
                        _ => {}
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            // Minimize Control Hub window to tray instead of quitting when X is pressed
            if let Some(main_win) = app.get_webview_window("main") {
                let win_clone = main_win.clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
            }

            // Restore previously open (non-dismissed) sticky notes off the main Win32 thread
            let app_restore = app.handle().clone();
            let store_restore = store.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                for rec in store_restore.list_notes() {
                    if !rec.dismissed {
                        let _ = spawn_or_focus_sticky_window(&app_restore, store_restore.clone(), &rec);
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_relay_status,
            set_dnd_mode,
            get_note,
            list_notes,
            set_note_pinned,
            set_note_color,
            toggle_note_collapsed,
            dismiss_note,
            reopen_note,
            delete_note,
            bring_all_notes_front,
            dismiss_all_notes,
            open_note_external,
            send_sample_note,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build AgentSticky Tauri app");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            let quitting = app_handle
                .state::<AppState>()
                .should_quit
                .load(Ordering::SeqCst);
            if !quitting {
                api.prevent_exit();
            }
        }
    });
}
