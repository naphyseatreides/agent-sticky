import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./styles.css";
import { renderImageViewer } from "./renderers/image-viewer.ts";
import { renderJsonViewer } from "./renderers/json-viewer.ts";
import { renderPdfViewer } from "./renderers/pdf-viewer.ts";
import { renderTextViewer } from "./renderers/text-viewer.ts";
import { formatTimeShort, normalizeTheme, type NoteViewRecord } from "./types.ts";

let currentRecord: NoteViewRecord | null = null;
let toastTimer: number | undefined;

function showToast(msg: string): void {
  const el = document.getElementById("note-toast");
  if (!el) return;
  el.textContent = msg;
  el.hidden = false;
  if (toastTimer) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    el.hidden = true;
  }, 1800);
}

function applyTheme(color: string): void {
  document.body.dataset.theme = normalizeTheme(color);
}

function applyCollapsed(collapsed: boolean): void {
  document.body.classList.toggle("is-collapsed", collapsed);
  const btn = document.getElementById("collapse-btn");
  if (btn) {
    btn.setAttribute("aria-pressed", String(collapsed));
    btn.textContent = collapsed ? "▢" : "—";
  }
}

function applyPinned(pinned: boolean): void {
  const btn = document.getElementById("pin-btn");
  if (btn) {
    btn.setAttribute("aria-pressed", String(pinned));
    btn.title = pinned ? "Her zaman üstte (Sabit)" : "Sabitlemeyi aç";
  }
}

async function copyCurrentContent(): Promise<void> {
  if (!currentRecord) return;
  const text =
    currentRecord.note.body ??
    currentRecord.note.attachment?.filename ??
    currentRecord.note.title;
  try {
    await navigator.clipboard.writeText(text);
    showToast("Panoya kopyalandı");
  } catch {
    showToast("Kopyalama başarısız");
  }
}

async function renderRecord(rec: NoteViewRecord): Promise<void> {
  currentRecord = rec;
  const { note } = rec;

  document.title = note.title;
  applyTheme(note.color);
  applyPinned(note.pinned);
  applyCollapsed(rec.collapsed);

  const priorityDot = document.getElementById("priority-dot");
  if (priorityDot) priorityDot.dataset.priority = note.priority;

  const sourceIcon = document.getElementById("note-source-icon");
  if (sourceIcon) sourceIcon.textContent = note.source === "cloud" ? "☁️" : "💻";

  const agentBadge = document.getElementById("note-agent");
  if (agentBadge) agentBadge.textContent = note.agent;

  const typePill = document.getElementById("note-type-pill");
  if (typePill) typePill.textContent = note.content_type.toUpperCase();

  const titleEl = document.getElementById("note-title");
  if (titleEl) titleEl.textContent = note.title;

  const timeEl = document.getElementById("note-time");
  if (timeEl) timeEl.textContent = formatTimeShort(note.created_at);

  const openBtn = document.getElementById("open-btn") as HTMLButtonElement | null;
  if (openBtn) {
    openBtn.disabled = !rec.has_attachment && !note.body;
  }

  const viewer = document.getElementById("note-viewer");
  if (!viewer) return;

  const openExternal = () => {
    void invoke("open_note_external", { id: note.id }).catch((err) => {
      showToast(`Açılamadı: ${String(err)}`);
    });
  };

  if (note.content_type === "pdf" && rec.attachment_url && note.attachment) {
    await renderPdfViewer(viewer, rec.attachment_url, note.attachment.filename, openExternal);
  } else if (note.content_type === "image" && rec.attachment_url && note.attachment) {
    renderImageViewer(
      viewer,
      rec.attachment_url,
      note.attachment.filename,
      note.attachment.size_bytes,
      openExternal,
    );
  } else if (note.content_type === "json") {
    renderJsonViewer(viewer, note.body ?? "{}", (text) => {
      void navigator.clipboard
        .writeText(text)
        .then(() => showToast("JSON kopyalandı"))
        .catch(() => showToast("Kopyalanamadı"));
    });
  } else {
    await renderTextViewer(viewer, note.body ?? "", note.content_type === "markdown");
  }
}

async function init(): Promise<void> {
  const appWindow = getCurrentWindow();
  const params = new URLSearchParams(window.location.search);
  const labelId = appWindow.label.startsWith("note-")
    ? appWindow.label.slice("note-".length)
    : "";
  const noteId = params.get("id") || labelId;
  if (!noteId) {
    const titleEl = document.getElementById("note-title");
    if (titleEl) titleEl.textContent = "Geçersiz not kimliği";
    return;
  }

  // Prevent Windows WebView2 drag-region hit-testing from swallowing toolbar button clicks
  document.querySelector(".note-actions")?.addEventListener("mousedown", (e) => {
    e.stopPropagation();
  });

  const dismissNow = async () => {
    try {
      await invoke("dismiss_note", { id: noteId });
    } catch {
      await appWindow.destroy();
    }
  };

  // Close immediately on button click or Escape (when not typing in a search input)
  document.getElementById("close-btn")?.addEventListener("click", (e) => {
    e.stopPropagation();
    void dismissNow();
  });
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !(e.target instanceof HTMLInputElement)) {
      void dismissNow();
    }
  });

  try {
    const rec = await invoke<NoteViewRecord>("get_note", { id: noteId });
    await renderRecord(rec);
  } catch (err) {
    const titleEl = document.getElementById("note-title");
    if (titleEl) titleEl.textContent = `Not yüklenemedi: ${String(err)}`;
  }

  // Pin toggle
  document.getElementById("pin-btn")?.addEventListener("click", async () => {
    if (!currentRecord) return;
    const nextPinned = !currentRecord.note.pinned;
    currentRecord.note.pinned = nextPinned;
    applyPinned(nextPinned);
    await invoke("set_note_pinned", { id: noteId, pinned: nextPinned });
    showToast(nextPinned ? "Ekrana sabitlendi" : "Sabitleme kaldırıldı");
  });

  // Theme swatches inside native Popover API menu
  const popover = document.getElementById("theme-popover") as (HTMLElement & {
    hidePopover?: () => void;
  }) | null;
  document.querySelectorAll<HTMLButtonElement>(".swatch").forEach((swatch) => {
    swatch.addEventListener("click", async () => {
      const color = swatch.dataset.color ?? "yellow";
      if (currentRecord) currentRecord.note.color = color;
      applyTheme(color);
      popover?.hidePopover?.();
      await invoke("set_note_color", { id: noteId, color });
    });
  });

  // Copy
  document.getElementById("copy-btn")?.addEventListener("click", () => {
    void copyCurrentContent();
  });

  // Open externally in default Windows 11 app
  document.getElementById("open-btn")?.addEventListener("click", () => {
    void invoke("open_note_external", { id: noteId }).catch((err) => {
      showToast(`Açılamadı: ${String(err)}`);
    });
  });

  // Roll up / collapse to header bar
  document.getElementById("collapse-btn")?.addEventListener("click", async () => {
    const nextCollapsed = await invoke<boolean>("toggle_note_collapsed", { id: noteId });
    if (currentRecord) currentRecord.collapsed = nextCollapsed;
    applyCollapsed(nextCollapsed);
  });

  // Native borderless resize grip
  document.getElementById("resize-grip")?.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    void appWindow.startResizeDragging("SouthEast");
  });

  // Stay synced if updated from Control Hub or tray menu
  await listen<{ id: string }>("note-updated", async (event) => {
    if (event.payload.id === noteId) {
      const updated = await invoke<NoteViewRecord>("get_note", { id: noteId });
      applyTheme(updated.note.color);
      applyPinned(updated.note.pinned);
      applyCollapsed(updated.collapsed);
      currentRecord = updated;
    }
  });
}

void init();
