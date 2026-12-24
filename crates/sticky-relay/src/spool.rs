use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use sticky_protocol::NotePayload;
use uuid::Uuid;

struct SpoolInner {
    entries: BTreeMap<(i64, Uuid), (PathBuf, NotePayload)>,
}

pub struct SpoolStore {
    queue_dir: PathBuf,
    max_queue: usize,
    inner: Mutex<SpoolInner>,
}

impl SpoolStore {
    pub fn open(data_dir: impl AsRef<Path>, max_queue: usize) -> Result<Self> {
        let queue_dir = data_dir.as_ref().join("queue");
        std::fs::create_dir_all(&queue_dir)
            .with_context(|| format!("failed to create spool dir {}", queue_dir.display()))?;

        let mut entries = BTreeMap::new();
        for entry in std::fs::read_dir(&queue_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            match std::fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<NotePayload>(&raw).ok())
            {
                Some(note) => {
                    let key = (note.created_at.timestamp_millis(), note.id);
                    entries.insert(key, (path, note));
                }
                None => {
                    tracing::warn!("ignoring corrupt spool file {}", path.display());
                }
            }
        }

        let store = Self {
            queue_dir,
            max_queue: max_queue.max(1),
            inner: Mutex::new(SpoolInner { entries }),
        };
        store.enforce_limit()?;
        Ok(store)
    }

    pub fn enqueue(&self, note: NotePayload) -> Result<()> {
        let ts = note.created_at.timestamp_millis();
        let file_name = format!("{:020}_{}.json", ts.max(0), note.id);
        let final_path = self.queue_dir.join(file_name);
        let tmp_path = final_path.with_extension("json.tmp");

        let serialized = serde_json::to_vec(&note)?;
        std::fs::write(&tmp_path, serialized)
            .with_context(|| format!("failed to write temp spool file {}", tmp_path.display()))?;
        std::fs::rename(&tmp_path, &final_path)
            .with_context(|| format!("failed to commit spool file {}", final_path.display()))?;

        {
            let mut inner = self.inner.lock().expect("spool lock poisoned");
            inner.entries.insert((ts, note.id), (final_path, note));
        }
        self.enforce_limit()
    }

    pub fn list_pending(&self) -> Vec<NotePayload> {
        let inner = self.inner.lock().expect("spool lock poisoned");
        inner.entries.values().map(|(_, n)| n.clone()).collect()
    }

    pub fn pending_count(&self) -> usize {
        let inner = self.inner.lock().expect("spool lock poisoned");
        inner.entries.len()
    }

    pub fn ack(&self, id: Uuid) -> Result<bool> {
        let removed_path = {
            let mut inner = self.inner.lock().expect("spool lock poisoned");
            let key = inner
                .entries
                .keys()
                .find(|(_, entry_id)| *entry_id == id)
                .copied();
            key.and_then(|k| inner.entries.remove(&k)).map(|(p, _)| p)
        };

        if let Some(path) = removed_path {
            if path.exists() {
                std::fs::remove_file(&path)
                    .with_context(|| format!("failed to remove acked spool {}", path.display()))?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn enforce_limit(&self) -> Result<()> {
        let mut evicted_paths = Vec::new();
        {
            let mut inner = self.inner.lock().expect("spool lock poisoned");
            while inner.entries.len() > self.max_queue {
                if let Some((_, (path, _))) = inner.entries.pop_first() {
                    evicted_paths.push(path);
                }
            }
        }
        for path in evicted_paths {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }
}
