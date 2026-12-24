# AgentSticky

Cloud VM'lerde ve yerel bilgisayarda çalışan otonom agent'ların rutin görev çıktılarını (**PDF**, **parsed JSON**, **görsel**, **Markdown/metin**) Telegram kanalı yerine doğrudan **Windows 11 masaüstüne çerçevesiz, sürüklenebilir, renk kodlu ve "Her Zaman Üstte" (Pin) destekli yapışkan notlar (Sticky Notes)** olarak anlık düşüren açık kaynak araç.

## Mimari

- **`apps/desktop` (Windows 11 — Rust + Tauri v2 + WebView2):** Sistem tepsisinde çalışan, `127.0.0.1:17420` yerel HTTP API'si dinleyen ve Cloud VM relay servisine dışarıdan kalıcı WebSocket ile bağlanan (port açma / CGNAT sorunu olmayan) masaüstü uygulaması.
- **`crates/sticky-relay` (Cloud VM — Rust `axum` + Disk Spool):** Agent çıktılarını alıp Windows 11 istemcisine anlık ileten, bilgisayar kapalıyken çıktıları disk kuyruğunda tutup açıldığı anda `ACK` el sıkışmasıyla kayıpsız teslim eden hafif aracı servis.
- **`crates/sticky-cli` (`stickypush`):** Windows ve Linux agent'larından tek satırla dosya/JSON/pipe gönderimi.
- **`clients/python/agent_sticky.py`:** Harici pip paketi gerektirmeyen (saf Python standart kütüphanesi) istemci SDK.

## 1. Windows 11 Kurulumu (Hazır `.exe` / `.msi`)

1. [GitHub Releases](https://github.com/naphyseatreides/agent-sticky/releases) sayfasından `AgentSticky_0.1.0_x64-setup.exe` (veya `.msi` / portable `.exe`) dosyasını indirip kurun.
2. Sistem tepsisindeki (sağ alt) **AgentSticky** ikonuna tıklayarak Kontrol Panelini açın.
3. Harici bir script yazmadan önce **"Örnek Parsed JSON Gönder"**, **"Örnek PDF Raporu Gönder"** ve **"Örnek Görsel / Grafik Gönder"** butonlarıyla yapışkan notları hemen test edin.

## 2. Cloud VM `sticky-relay` Kurulumu (Port Açmadan Bağlantı)

### Seçenek A — Hazır Linux Binary (En Hızlı)
Releases sayfasından `sticky-relay-linux-x64` dosyasını indirip Cloud VM'inizde çalıştırın:

```bash
chmod +x sticky-relay-linux-x64
STICKY_TOKEN="GUCLU_BIR_SIFRE" ./sticky-relay-linux-x64 --bind 0.0.0.0:17421
```

### Seçenek B — Docker Compose
```bash
cd deploy
echo "STICKY_TOKEN=GUCLU_BIR_SIFRE" > .env
docker compose up -d
```

Ardından Windows 11'deki AgentSticky Kontrol Paneli'ne:
- **Cloud VM WebSocket Relay URL:** `wss://alanadiniz.com/api/v1/ws` (veya `ws://VM_IP:17421/api/v1/ws`)
- **Cloud Relay Token:** `GUCLU_BIR_SIFRE`

girip **Kaydet ve Yeniden Bağlan** butonuna tıklayın.

## 3. Agent'lardan Çıktı Gönderme

### Python (Sıfır Bağımlılık)
```python
from agent_sticky import StickyClient

# Yerel PC için http://127.0.0.1:17420, Cloud VM için http://RELAY_ADRESI:17421
client = StickyClient(url="http://127.0.0.1:17420", agent="research-agent")
client.send_json({"processed": 128, "alerts": ["Fiyat düşüşü"]}, title="Rutin Tarama")
client.send_file("/tmp/chart.png", title="Saatlik Grafik")
client.send_file("/tmp/summary.pdf", title="Özet PDF", priority="urgent")
```

### `stickypush` CLI
```bash
# PDF gönder
stickypush --url http://127.0.0.1:17420 --agent cloud-scraper --title "İhale Raporu" --priority high --file rapor.pdf

# Pipe ile parsed JSON gönder
python parse_task.py | stickypush --url http://127.0.0.1:17420 --agent local-etl --title "Parsed Çıktı" --json
```

### `curl`
```bash
curl -X POST http://127.0.0.1:17420/api/v1/notes \
  -H "Content-Type: application/json" \
  -d '{"agent":"cron-bot","title":"Merhaba","body":"{\"ok\":true}","content_type":"json","priority":"normal"}'
```

## Sticky Note Özellikleri

- Çerçevesiz, sürüklenebilir, sağ-alt tutamaçla boyutlandırılabilir pencereler
- **Her Zaman Üstte (`📌` Pin)** açma/kapama
- **6 renk teması** (agent adına göre otomatik atanır, `urgent` notlar mercan rengiyle gelir, `🎨` menüsünden değiştirilebilir)
- **Başlığa daralt (`—`)** ile ekranı kaplamadan park etme
- **PDF.js tuval önizleme** (sayfa gezgini, yakınlaştırma, tek tıkla varsayılan PDF okuyucuda açma)
- **Katlanabilir JSON ağacı** (`<details>/<summary>`, canlı anahtar/değer filtreleme, tek tıkla kopyalama)
- **Satır içi görsel önizleme** (tıklayıp büyütme, kaydetme/dışarıda açma)
- **Rahatsız Etme modu** (sessiz biriktirme ve arşivden tekrar ekrana yapıştırma)

## Lisans

MIT
