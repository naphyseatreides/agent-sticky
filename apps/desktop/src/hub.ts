import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./styles.css";
import {
  formatTimeShort,
  type AppSettings,
  type NoteViewRecord,
  type RelayConnectionStatus,
} from "./types.ts";

let allNotes: NoteViewRecord[] = [];

function renderRelayStatus(status: RelayConnectionStatus): void {
  const el = document.getElementById("relay-status");
  if (!el) return;
  el.classList.remove("status-ok", "status-warn", "status-idle");
  if (status.state === "connected") {
    el.classList.add("status-ok");
    el.textContent = "Cloud Relay: Bağlı";
    el.title = status.url;
  } else if (status.state === "connecting") {
    el.classList.add("status-warn");
    el.textContent = "Cloud Relay: Bağlanıyor…";
  } else if (status.state === "disconnected") {
    el.classList.add("status-warn");
    el.textContent = "Cloud Relay: Yeniden bağlanıyor";
    el.title = status.error;
  } else {
    el.classList.add("status-idle");
    el.textContent = "Cloud Relay: Devre Dışı";
  }
}

function renderLocalStatus(port: number): void {
  const el = document.getElementById("local-status");
  if (!el) return;
  el.classList.add("status-ok");
  el.textContent = `Yerel API: http://127.0.0.1:${port}`;
}

function renderHistoryList(): void {
  const list = document.getElementById("history-list");
  const empty = document.getElementById("history-empty");
  const query =
    (document.getElementById("history-search") as HTMLInputElement | null)?.value
      .trim()
      .toLowerCase() ?? "";
  if (!list || !empty) return;

  const filtered = allNotes.filter((rec) => {
    if (!query) return true;
    const hay = `${rec.note.agent} ${rec.note.title} ${rec.note.content_type} ${rec.note.source}`.toLowerCase();
    return hay.includes(query);
  });

  list.replaceChildren();
  empty.hidden = filtered.length > 0;

  for (const rec of filtered) {
    const li = document.createElement("li");
    li.className = "history-item";

    const meta = document.createElement("div");
    meta.className = "history-item-meta";

    const title = document.createElement("span");
    title.className = "history-item-title";
    const srcIcon = rec.note.source === "cloud" ? "☁️" : "💻";
    title.textContent = `${srcIcon} ${rec.note.title}`;

    const sub = document.createElement("span");
    sub.className = "history-item-sub";
    const stateLabel = rec.dismissed ? "Arşivde" : "Ekranda";
    sub.textContent = `${rec.note.agent} • ${rec.note.content_type.toUpperCase()} • ${stateLabel} • ${formatTimeShort(rec.note.created_at)}`;

    meta.append(title, sub);

    const actions = document.createElement("div");
    actions.className = "history-item-actions";

    const reopenBtn = document.createElement("button");
    reopenBtn.type = "button";
    reopenBtn.className = "btn btn-sm btn-primary";
    reopenBtn.textContent = rec.dismissed ? "Ekrana Yapıştır" : "Öne Getir";
    reopenBtn.addEventListener("click", () => {
      void invoke("reopen_note", { id: rec.note.id }).then(() => refreshNotes());
    });

    const openBtn = document.createElement("button");
    openBtn.type = "button";
    openBtn.className = "btn btn-sm btn-secondary";
    openBtn.textContent = "Dışarıda Aç";
    openBtn.addEventListener("click", () => {
      void invoke("open_note_external", { id: rec.note.id });
    });

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "btn btn-sm btn-danger";
    delBtn.textContent = "Sil";
    delBtn.addEventListener("click", () => {
      void invoke("delete_note", { id: rec.note.id }).then(() => refreshNotes());
    });

    actions.append(reopenBtn, openBtn, delBtn);
    li.append(meta, actions);
    list.appendChild(li);
  }
}

async function refreshNotes(): Promise<void> {
  allNotes = await invoke<NoteViewRecord[]>("list_notes");
  renderHistoryList();
}

async function loadSettings(): Promise<void> {
  const settings = await invoke<AppSettings>("get_settings");
  (document.getElementById("relay-ws-url") as HTMLInputElement).value = settings.relay_ws_url;
  (document.getElementById("relay-token") as HTMLInputElement).value = settings.relay_token;
  (document.getElementById("local-port") as HTMLInputElement).value = String(settings.local_port);
  (document.getElementById("local-token") as HTMLInputElement).value = settings.local_token;
  (document.getElementById("default-pinned") as HTMLInputElement).checked = settings.default_pinned;
  (document.getElementById("dnd-checkbox") as HTMLInputElement).checked = settings.dnd_mode;
  renderLocalStatus(settings.local_port);
}

async function init(): Promise<void> {
  await loadSettings();
  const relayStatus = await invoke<RelayConnectionStatus>("get_relay_status");
  renderRelayStatus(relayStatus);
  await refreshNotes();

  document.getElementById("demo-json-btn")?.addEventListener("click", () => {
    void invoke("send_sample_note", { kind: "json" }).then(() => refreshNotes());
  });
  document.getElementById("demo-pdf-btn")?.addEventListener("click", () => {
    void invoke("send_sample_note", { kind: "pdf" }).then(() => refreshNotes());
  });
  document.getElementById("demo-image-btn")?.addEventListener("click", () => {
    void invoke("send_sample_note", { kind: "image" }).then(() => refreshNotes());
  });

  document.getElementById("show-all-btn")?.addEventListener("click", () => {
    void invoke("bring_all_notes_front").then(() => refreshNotes());
  });
  document.getElementById("dismiss-all-btn")?.addEventListener("click", () => {
    void invoke("dismiss_all_notes").then(() => refreshNotes());
  });

  document.getElementById("history-search")?.addEventListener("input", () => {
    renderHistoryList();
  });

  document.getElementById("dnd-checkbox")?.addEventListener("change", async (e) => {
    const enabled = (e.target as HTMLInputElement).checked;
    await invoke("set_dnd_mode", { enabled });
  });

  document.getElementById("quit-app-btn")?.addEventListener("click", () => {
    void invoke("quit_app");
  });

  document.getElementById("settings-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const feedback = document.getElementById("settings-feedback");
    const portVal = Number((document.getElementById("local-port") as HTMLInputElement).value) || 17420;
    const settings: AppSettings = {
      local_port: portVal,
      bind_lan: false,
      local_token: (document.getElementById("local-token") as HTMLInputElement).value.trim(),
      relay_ws_url: (document.getElementById("relay-ws-url") as HTMLInputElement).value.trim(),
      relay_token: (document.getElementById("relay-token") as HTMLInputElement).value.trim(),
      dnd_mode: (document.getElementById("dnd-checkbox") as HTMLInputElement).checked,
      default_pinned: (document.getElementById("default-pinned") as HTMLInputElement).checked,
    };
    await invoke("save_settings", { settings });
    renderLocalStatus(settings.local_port);
    if (feedback) {
      feedback.textContent = "Ayarlar kaydedildi ve Cloud Relay yeniden başlatıldı.";
      window.setTimeout(() => {
        feedback.textContent = "";
      }, 3000);
    }
  });

  await listen("notes-changed", () => {
    void refreshNotes();
  });
  await listen<RelayConnectionStatus>("relay-status", (event) => {
    renderRelayStatus(event.payload);
  });
  await listen<boolean>("dnd-changed", (event) => {
    (document.getElementById("dnd-checkbox") as HTMLInputElement).checked = event.payload;
  });
}

void init();
