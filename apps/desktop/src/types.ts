export type NoteContentType = "text" | "markdown" | "json" | "image" | "pdf";
export type NotePriority = "low" | "normal" | "high" | "urgent";
export type NoteColor = "yellow" | "mint" | "sky" | "violet" | "coral" | "slate";

export interface AttachmentMeta {
  filename: string;
  mime_type: string;
  size_bytes: number;
}

export interface NotePayload {
  id: string;
  agent: string;
  title: string;
  source: string;
  content_type: NoteContentType;
  priority: NotePriority;
  color: string;
  pinned: boolean;
  body: string | null;
  attachment: AttachmentMeta | null;
  created_at: string;
}

export interface NoteViewRecord {
  note: NotePayload;
  attachment_url: string | null;
  has_attachment: boolean;
  collapsed: boolean;
  dismissed: boolean;
}

export interface AppSettings {
  local_port: number;
  bind_lan: boolean;
  local_token: string;
  relay_ws_url: string;
  relay_token: string;
  dnd_mode: boolean;
  default_pinned: boolean;
}

export type RelayConnectionStatus =
  | { state: "disabled" }
  | { state: "connecting" }
  | { state: "connected"; url: string }
  | { state: "disconnected"; error: string };

export const VALID_COLORS: readonly NoteColor[] = [
  "yellow",
  "mint",
  "sky",
  "violet",
  "coral",
  "slate",
];

export function normalizeTheme(color?: string | null): NoteColor {
  const c = (color ?? "").trim().toLowerCase();
  return (VALID_COLORS as readonly string[]).includes(c) ? (c as NoteColor) : "yellow";
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatTimeShort(iso: string): string {
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return "";
  return dt.toLocaleTimeString("tr-TR", { hour: "2-digit", minute: "2-digit" });
}
