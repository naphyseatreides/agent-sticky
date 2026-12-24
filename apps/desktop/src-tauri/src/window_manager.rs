use std::sync::Arc;

use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::store::{AppStore, NoteRecord};

pub const COLLAPSED_HEIGHT: f64 = 42.0;

pub fn window_label_for(id: uuid::Uuid) -> String {
    format!("note-{id}")
}

pub fn spawn_or_focus_sticky_window(
    app: &AppHandle,
    store: Arc<AppStore>,
    record: &NoteRecord,
) -> tauri::Result<()> {
    let label = window_label_for(record.note.id);
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.show();
        let _ = existing.set_always_on_top(record.note.pinned);
        let _ = existing.set_focus();
        return Ok(());
    }

    let url = WebviewUrl::App(format!("note.html?id={}", record.note.id).into());
    let target_h = if record.collapsed {
        COLLAPSED_HEIGHT
    } else {
        record.height.max(200.0)
    };
    let target_w = record.width.max(260.0);

    let mut builder = WebviewWindowBuilder::new(app, &label, url)
        .title(&record.note.title)
        .decorations(false)
        .always_on_top(record.note.pinned)
        .skip_taskbar(true)
        .resizable(true)
        .inner_size(target_w, target_h)
        .min_inner_size(240.0, COLLAPSED_HEIGHT)
        .visible(true);

    if let (Some(x), Some(y)) = (record.x, record.y) {
        builder = builder.position(x, y);
    } else {
        // Smart cascade near top-right corner of primary monitor
        let cascade_idx = (store.active_count().saturating_sub(1) % 8) as f64;
        if let Ok(Some(monitor)) = app.primary_monitor() {
            let scale = monitor.scale_factor();
            let mon_w = monitor.size().width as f64 / scale;
            let mon_pos_x = monitor.position().x as f64 / scale;
            let mon_pos_y = monitor.position().y as f64 / scale;
            let x = (mon_pos_x + mon_w - target_w - 28.0 - cascade_idx * 26.0).max(mon_pos_x + 20.0);
            let y = mon_pos_y + 42.0 + cascade_idx * 28.0;
            builder = builder.position(x, y);
        }
    }

    let window = builder.build()?;
    let note_id = record.note.id;
    let win_handle = window.clone();

    let app_for_event = app.clone();
    let store_for_event = store.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) => {
            if let (Ok(pos), Ok(scale)) = (win_handle.outer_position(), win_handle.scale_factor()) {
                let lp: LogicalPosition<f64> = pos.to_logical(scale);
                let _ = store_for_event.update_note(note_id, |rec| {
                    rec.x = Some(lp.x);
                    rec.y = Some(lp.y);
                });
            }
        }
        WindowEvent::Resized(_) => {
            if let (Ok(size), Ok(scale)) = (win_handle.inner_size(), win_handle.scale_factor()) {
                let ls: LogicalSize<f64> = size.to_logical(scale);
                let _ = store_for_event.update_note(note_id, |rec| {
                    if !rec.collapsed && ls.height > COLLAPSED_HEIGHT + 20.0 {
                        rec.width = ls.width;
                        rec.height = ls.height;
                        rec.expanded_height = ls.height;
                    } else if rec.collapsed {
                        rec.width = ls.width;
                    }
                });
            }
        }
        WindowEvent::CloseRequested { .. } => {
            let _ = store_for_event.update_note(note_id, |rec| {
                rec.dismissed = true;
            });
            let _ = tauri::Emitter::emit(&app_for_event, "notes-changed", &note_id);
        }
        _ => {}
    });

    Ok(())
}

pub fn close_sticky_window(app: &AppHandle, id: uuid::Uuid) {
    let label = window_label_for(id);
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.destroy();
    }
}
