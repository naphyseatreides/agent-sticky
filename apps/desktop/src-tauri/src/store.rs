use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sticky_protocol::{sanitize_filename, NoteContentType, NotePayload};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub local_port: u16,
    pub bind_lan: bool,
    pub local_token: String,
    pub relay_ws_url: String,
    pub relay_token: String,
    pub dnd_mode: bool,
    pub default_pinned: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            local_port: 17420,
            bind_lan: false,
            local_token: String::new(),
            relay_ws_url: String::new(),
            relay_token: String::new(),
            dnd_mode: false,
            default_pinned: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteRecord {
    pub note: NotePayload,
    pub attachment_path: Option<PathBuf>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: f64,
    pub height: f64,
    pub expanded_height: f64,
    pub collapsed: bool,
    pub dismissed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AttachmentMeta {
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteViewPayload {
    pub id: Uuid,
    pub agent: String,
    pub title: String,
    pub source: String,
    pub content_type: NoteContentType,
    pub priority: sticky_protocol::NotePriority,
    pub color: String,
    pub pinned: bool,
    pub body: Option<String>,
    pub attachment: Option<AttachmentMeta>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteViewRecord {
    pub note: NoteViewPayload,
    pub attachment_url: Option<String>,
    pub has_attachment: bool,
    pub collapsed: bool,
    pub dismissed: bool,
}

impl NoteRecord {
    pub fn to_view(&self, local_port: u16, session_key: &str) -> NoteViewRecord {
        let has_attachment = self
            .attachment_path
            .as_ref()
            .map(|p| p.exists())
            .unwrap_or(false);
        let attachment_url = if has_attachment {
            Some(format!(
                "http://127.0.0.1:{local_port}/api/v1/notes/{}/attachment?k={session_key}",
                self.note.id
            ))
        } else {
            None
        };

        NoteViewRecord {
            note: NoteViewPayload {
                id: self.note.id,
                agent: self.note.agent.clone(),
                title: self.note.title.clone(),
                source: self.note.source.clone(),
                content_type: self.note.content_type,
                priority: self.note.priority,
                color: self.note.color.clone(),
                pinned: self.note.pinned,
                body: self.note.body.clone(),
                attachment: self.note.attachment.as_ref().map(|a| AttachmentMeta {
                    filename: a.filename.clone(),
                    mime_type: a.mime_type.clone(),
                    size_bytes: a.size_bytes,
                }),
                created_at: self.note.created_at,
            },
            attachment_url,
            has_attachment,
            collapsed: self.collapsed,
            dismissed: self.dismissed,
        }
    }
}

pub struct AppStore {
    data_dir: PathBuf,
    settings_path: PathBuf,
    notes_dir: PathBuf,
    settings: Mutex<AppSettings>,
    notes: Mutex<BTreeMap<Uuid, NoteRecord>>,
}

impl AppStore {
    pub fn open(data_dir: impl AsRef<Path>) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        let notes_dir = data_dir.join("notes");
        std::fs::create_dir_all(&notes_dir)
            .with_context(|| format!("failed to create notes dir {}", notes_dir.display()))?;

        let settings_path = data_dir.join("settings.json");
        let settings = if settings_path.exists() {
            std::fs::read_to_string(&settings_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<AppSettings>(&raw).ok())
                .unwrap_or_default()
        } else {
            AppSettings::default()
        };

        let mut notes = BTreeMap::new();
        if let Ok(entries) = std::fs::read_dir(&notes_dir) {
            for entry in entries.flatten() {
                let record_path = entry.path().join("record.json");
                if !record_path.exists() {
                    continue;
                }
                if let Some(rec) = std::fs::read_to_string(&record_path)
                    .ok()
                    .and_then(|raw| serde_json::from_str::<NoteRecord>(&raw).ok())
                {
                    notes.insert(rec.note.id, rec);
                }
            }
        }

        Ok(Self {
            data_dir,
            settings_path,
            notes_dir,
            settings: Mutex::new(settings),
            notes: Mutex::new(notes),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn get_settings(&self) -> AppSettings {
        self.settings.lock().expect("settings lock").clone()
    }

    pub fn save_settings(&self, settings: AppSettings) -> Result<()> {
        let serialized = serde_json::to_vec_pretty(&settings)?;
        let tmp = self.settings_path.with_extension("json.tmp");
        std::fs::write(&tmp, serialized)?;
        std::fs::rename(&tmp, &self.settings_path)?;
        *self.settings.lock().expect("settings lock") = settings;
        Ok(())
    }

    pub fn insert_note(&self, mut payload: NotePayload) -> Result<(NoteRecord, bool)> {
        {
            let guard = self.notes.lock().expect("notes lock");
            if let Some(existing) = guard.get(&payload.id) {
                return Ok((existing.clone(), false));
            }
        }

        let note_dir = self.notes_dir.join(payload.id.to_string());
        std::fs::create_dir_all(&note_dir)?;

        let mut attachment_path = None;
        if let Some(att) = payload.attachment.as_mut() {
            if !att.data_base64.trim().is_empty() {
                let bytes = att.decode_bytes()?;
                let safe_name = sanitize_filename(&att.filename);
                att.filename = safe_name.clone();
                att.size_bytes = bytes.len();
                let file_path = note_dir.join(&safe_name);
                std::fs::write(&file_path, bytes)?;
                // Strip base64 from disk record & memory to keep RAM usage tiny
                att.data_base64.clear();
                attachment_path = Some(file_path);
            }
        }

        let (default_w, default_h) = match payload.content_type {
            NoteContentType::Pdf => (420.0, 520.0),
            NoteContentType::Image => (400.0, 400.0),
            NoteContentType::Json => (390.0, 430.0),
            NoteContentType::Markdown => (360.0, 340.0),
            NoteContentType::Text => (340.0, 270.0),
        };

        let record = NoteRecord {
            note: payload,
            attachment_path,
            x: None,
            y: None,
            width: default_w,
            height: default_h,
            expanded_height: default_h,
            collapsed: false,
            dismissed: false,
        };

        self.write_record(&record)?;
        let id = record.note.id;
        self.notes.lock().expect("notes lock").insert(id, record.clone());
        Ok((record, true))
    }

    pub fn get_note(&self, id: Uuid) -> Option<NoteRecord> {
        self.notes.lock().expect("notes lock").get(&id).cloned()
    }

    pub fn list_notes(&self) -> Vec<NoteRecord> {
        let mut items: Vec<NoteRecord> = self
            .notes
            .lock()
            .expect("notes lock")
            .values()
            .cloned()
            .collect();
        items.sort_by(|a, b| b.note.created_at.cmp(&a.note.created_at));
        items
    }

    pub fn active_count(&self) -> usize {
        self.notes
            .lock()
            .expect("notes lock")
            .values()
            .filter(|r| !r.dismissed)
            .count()
    }

    pub fn update_note<F>(&self, id: Uuid, f: F) -> Result<Option<NoteRecord>>
    where
        F: FnOnce(&mut NoteRecord),
    {
        let updated = {
            let mut guard = self.notes.lock().expect("notes lock");
            let Some(rec) = guard.get_mut(&id) else {
                return Ok(None);
            };
            f(rec);
            rec.clone()
        };
        self.write_record(&updated)?;
        Ok(Some(updated))
    }

    pub fn delete_note(&self, id: Uuid) -> Result<()> {
        self.notes.lock().expect("notes lock").remove(&id);
        let note_dir = self.notes_dir.join(id.to_string());
        if note_dir.exists() {
            std::fs::remove_dir_all(&note_dir)?;
        }
        Ok(())
    }

    fn write_record(&self, record: &NoteRecord) -> Result<()> {
        let note_dir = self.notes_dir.join(record.note.id.to_string());
        std::fs::create_dir_all(&note_dir)?;
        let path = note_dir.join("record.json");
        let tmp = path.with_extension("json.tmp");
        let serialized = serde_json::to_vec(record)?;
        std::fs::write(&tmp, serialized)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}
