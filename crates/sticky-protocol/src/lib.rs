use base64::{engine::general_purpose::STANDARD as BASE64_STD, Engine as _};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub const VALID_COLORS: &[&str] = &["yellow", "mint", "sky", "violet", "coral", "slate"];
const HASHABLE_COLORS: &[&str] = &["yellow", "mint", "sky", "violet", "slate"];

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("failed to decode base64 attachment: {0}")]
    Base64Decode(#[from] base64::DecodeError),
    #[error("invalid JSON payload: {0}")]
    InvalidJson(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteContentType {
    Text,
    Markdown,
    Json,
    Image,
    Pdf,
}

impl NoteContentType {
    pub fn parse_lenient(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "text" | "txt" | "plain" => Some(Self::Text),
            "markdown" | "md" => Some(Self::Markdown),
            "json" => Some(Self::Json),
            "image" | "img" | "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => Some(Self::Image),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    pub fn detect(
        filename: Option<&str>,
        mime: Option<&str>,
        body: Option<&str>,
        explicit_json: bool,
    ) -> Self {
        if explicit_json {
            return Self::Json;
        }

        if let Some(m) = mime {
            let m_lower = m.trim().to_ascii_lowercase();
            if m_lower == "application/pdf" {
                return Self::Pdf;
            }
            if m_lower.starts_with("image/") {
                return Self::Image;
            }
            if m_lower == "application/json" || m_lower.ends_with("+json") {
                return Self::Json;
            }
            if m_lower == "text/markdown" {
                return Self::Markdown;
            }
        }

        if let Some(name) = filename {
            let lower = name.trim().to_ascii_lowercase();
            if lower.ends_with(".pdf") {
                return Self::Pdf;
            }
            if lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".webp")
                || lower.ends_with(".gif")
                || lower.ends_with(".svg")
            {
                return Self::Image;
            }
            if lower.ends_with(".json") {
                return Self::Json;
            }
            if lower.ends_with(".md") || lower.ends_with(".markdown") {
                return Self::Markdown;
            }
        }

        if let Some(text) = body {
            let trimmed = text.trim();
            if ((trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && trimmed.ends_with(']')))
                && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
            {
                return Self::Json;
            }
        }

        Self::Text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotePriority {
    Low,
    #[default]
    Normal,
    High,
    Urgent,
}

impl NotePriority {
    pub fn parse_lenient(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Self::Low,
            "high" => Self::High,
            "urgent" | "critical" => Self::Urgent,
            _ => Self::Normal,
        }
    }
}

pub fn infer_mime_type(filename: &str) -> &'static str {
    let lower = filename.trim().to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
        "text/markdown"
    } else {
        "application/octet-stream"
    }
}

pub fn resolve_color(explicit: Option<&str>, agent: &str, priority: &NotePriority) -> String {
    if let Some(c) = explicit {
        let normalized = c.trim().to_ascii_lowercase();
        if VALID_COLORS.contains(&normalized.as_str()) {
            return normalized;
        }
    }

    if *priority == NotePriority::Urgent {
        return "coral".to_string();
    }

    // Deterministic FNV-1a hash on agent name so each agent consistently gets the same sticky color
    let mut hash: u32 = 2_166_136_261;
    for byte in agent.trim().to_ascii_lowercase().bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    let idx = (hash as usize) % HASHABLE_COLORS.len();
    HASHABLE_COLORS[idx].to_string()
}

pub fn sanitize_filename(name: &str) -> String {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment.bin")
        .trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "attachment.bin".to_string()
    } else {
        cleaned
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentData {
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: usize,
    #[serde(default)]
    pub data_base64: String,
}

impl AttachmentData {
    pub fn from_bytes(
        filename: impl Into<String>,
        mime_type: impl Into<String>,
        bytes: &[u8],
    ) -> Self {
        Self {
            filename: sanitize_filename(&filename.into()),
            mime_type: mime_type.into(),
            size_bytes: bytes.len(),
            data_base64: BASE64_STD.encode(bytes),
        }
    }

    pub fn decode_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        Ok(BASE64_STD.decode(self.data_base64.trim())?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotePayload {
    pub id: Uuid,
    pub agent: String,
    pub title: String,
    pub source: String,
    pub content_type: NoteContentType,
    pub priority: NotePriority,
    pub color: String,
    pub pinned: bool,
    pub body: Option<String>,
    pub attachment: Option<AttachmentData>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CreateNoteRequest {
    pub id: Option<Uuid>,
    pub agent: Option<String>,
    pub title: Option<String>,
    pub source: Option<String>,
    pub content_type: Option<NoteContentType>,
    pub priority: Option<NotePriority>,
    pub color: Option<String>,
    pub pinned: Option<bool>,
    pub body: Option<String>,
    pub attachment: Option<AttachmentData>,
    pub created_at: Option<DateTime<Utc>>,
}

impl CreateNoteRequest {
    pub fn into_payload(self, default_source: &str) -> NotePayload {
        let agent = self
            .agent
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "agent".to_string());

        let attachment_name = self.attachment.as_ref().map(|a| a.filename.as_str());
        let attachment_mime = self.attachment.as_ref().map(|a| a.mime_type.as_str());

        let content_type = self.content_type.unwrap_or_else(|| {
            NoteContentType::detect(attachment_name, attachment_mime, self.body.as_deref(), false)
        });

        let title = self
            .title
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| attachment_name.map(ToString::to_string))
            .unwrap_or_else(|| format!("{} çıktısı", agent));

        let priority = self.priority.unwrap_or_default();
        let color = resolve_color(self.color.as_deref(), &agent, &priority);
        let source = self
            .source
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_source.to_string());

        NotePayload {
            id: self.id.unwrap_or_else(Uuid::new_v4),
            agent,
            title,
            source,
            content_type,
            priority,
            color,
            pinned: self.pinned.unwrap_or(true),
            body: self.body,
            attachment: self.attachment,
            created_at: self.created_at.unwrap_or_else(Utc::now),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMessage {
    Hello {
        relay_version: String,
        queued_count: usize,
    },
    Note {
        payload: NotePayload,
    },
    Pong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    Ack { id: Uuid },
    Ping,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_content_types_accurately() {
        assert_eq!(
            NoteContentType::detect(Some("rapor.pdf"), None, None, false),
            NoteContentType::Pdf
        );
        assert_eq!(
            NoteContentType::detect(Some("chart.WEBP"), None, None, false),
            NoteContentType::Image
        );
        assert_eq!(
            NoteContentType::detect(None, None, Some(r#"{"status":"ok","items":[1,2]}"#), false),
            NoteContentType::Json
        );
        assert_eq!(
            NoteContentType::detect(Some("summary.md"), None, Some("# Hello"), false),
            NoteContentType::Markdown
        );
        assert_eq!(
            NoteContentType::detect(None, None, Some("Plain agent log line"), false),
            NoteContentType::Text
        );
    }

    #[test]
    fn resolves_colors_deterministically_and_honors_urgent_and_explicit() {
        let c1 = resolve_color(None, "cloud-scraper-01", &NotePriority::Normal);
        let c2 = resolve_color(None, "cloud-scraper-01", &NotePriority::High);
        assert_eq!(c1, c2);
        assert!(VALID_COLORS.contains(&c1.as_str()));

        let urgent = resolve_color(None, "cloud-scraper-01", &NotePriority::Urgent);
        assert_eq!(urgent, "coral");

        let explicit = resolve_color(Some("MINT"), "cloud-scraper-01", &NotePriority::Urgent);
        assert_eq!(explicit, "mint");
    }

    #[test]
    fn round_trips_attachment_bytes() {
        let sample = b"%PDF-1.4 sample binary bytes \x00\xff\xfe";
        let att = AttachmentData::from_bytes("../../evil/test file.pdf", "application/pdf", sample);
        assert_eq!(att.filename, "test_file.pdf");
        assert_eq!(att.size_bytes, sample.len());
        let decoded = att.decode_bytes().expect("decode should succeed");
        assert_eq!(decoded, sample);
    }
}
