use futures_util::{SinkExt, StreamExt};
use reqwest::multipart::{Form, Part};
use sticky_protocol::{NoteContentType, WsClientMessage, WsServerMessage};
use sticky_relay::{build_router, RelayConfig};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

async fn spawn_relay(token: &str) -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let router = build_router(RelayConfig {
        agent_token: Some(token.to_string()),
        client_token: Some(token.to_string()),
        data_dir: dir.path().to_path_buf(),
        max_queue: 20,
        max_body_mb: 10,
    })
    .expect("router build");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (addr.to_string(), dir)
}

#[tokio::test]
async fn queues_offline_delivers_live_multipart_and_clears_on_ack() {
    let token = "test-secret";
    let (host, _dir) = spawn_relay(token).await;
    let http = reqwest::Client::new();

    // 1. Unauthorized call must be rejected
    let unauth = http
        .post(format!("http://{host}/api/v1/notes"))
        .json(&serde_json::json!({"title": "no auth"}))
        .send()
        .await
        .expect("unauth request");
    assert_eq!(unauth.status().as_u16(), 401);

    // 2. Push a JSON note while Windows desktop is offline
    let r1 = http
        .post(format!("http://{host}/api/v1/notes"))
        .bearer_auth(token)
        .json(&serde_json::json!({
            "agent": "vm-scraper",
            "title": "Offline JSON Output",
            "body": "{\"count\":42,\"ok\":true}"
        }))
        .send()
        .await
        .expect("offline push");
    assert_eq!(r1.status().as_u16(), 201);
    let r1_json: serde_json::Value = r1.json().await.expect("r1 json");
    assert_eq!(r1_json["delivered_live"], false);

    // 3. Connect WebSocket client and confirm Hello + queued JSON note arrive
    let ws_url = format!("ws://{host}/api/v1/ws?token={token}");
    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("ws connect");
    let (mut write, mut read) = ws_stream.split();

    let hello_raw = read.next().await.expect("hello frame").expect("ws ok");
    let hello: WsServerMessage = serde_json::from_str(hello_raw.to_text().unwrap()).unwrap();
    match hello {
        WsServerMessage::Hello { queued_count, .. } => assert_eq!(queued_count, 1),
        other => panic!("expected Hello, got {other:?}"),
    }

    let note1_raw = read.next().await.expect("note1 frame").expect("ws ok");
    let note1_msg: WsServerMessage = serde_json::from_str(note1_raw.to_text().unwrap()).unwrap();
    let note1_id = match note1_msg {
        WsServerMessage::Note { payload } => {
            assert_eq!(payload.agent, "vm-scraper");
            assert_eq!(payload.content_type, NoteContentType::Json);
            payload.id
        }
        other => panic!("expected Note, got {other:?}"),
    };

    // 4. Upload a multipart PDF while client is connected
    let pdf_bytes = b"%PDF-1.4\n1 0 obj <<>> endobj\n%%EOF\n".to_vec();
    let form = Form::new()
        .text("agent", "vm-reporter")
        .text("title", "Daily PDF")
        .text("priority", "high")
        .part(
            "file",
            Part::bytes(pdf_bytes.clone())
                .file_name("report.pdf")
                .mime_str("application/pdf")
                .unwrap(),
        );
    let r2 = http
        .post(format!("http://{host}/api/v1/notes"))
        .bearer_auth(token)
        .multipart(form)
        .send()
        .await
        .expect("pdf push");
    assert_eq!(r2.status().as_u16(), 201);
    let r2_json: serde_json::Value = r2.json().await.expect("r2 json");
    assert_eq!(r2_json["delivered_live"], true);

    let note2_raw = read.next().await.expect("note2 frame").expect("ws ok");
    let note2_msg: WsServerMessage = serde_json::from_str(note2_raw.to_text().unwrap()).unwrap();
    let note2_id = match note2_msg {
        WsServerMessage::Note { payload } => {
            assert_eq!(payload.content_type, NoteContentType::Pdf);
            let att = payload.attachment.expect("pdf attachment");
            assert_eq!(att.filename, "report.pdf");
            assert_eq!(att.decode_bytes().unwrap(), pdf_bytes);
            payload.id
        }
        other => panic!("expected Note, got {other:?}"),
    };

    // 5. Acknowledge both notes and verify spool is empty upon reconnect
    for id in [note1_id, note2_id] {
        let ack = serde_json::to_string(&WsClientMessage::Ack { id }).unwrap();
        write.send(Message::Text(ack.into())).await.unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let _ = write.send(Message::Close(None)).await;

    let (ws_stream2, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("ws reconnect");
    let (_, mut read2) = ws_stream2.split();
    let hello2_raw = read2.next().await.expect("hello2").expect("ws ok");
    let hello2: WsServerMessage = serde_json::from_str(hello2_raw.to_text().unwrap()).unwrap();
    match hello2 {
        WsServerMessage::Hello { queued_count, .. } => assert_eq!(queued_count, 0),
        other => panic!("expected empty Hello, got {other:?}"),
    }
}
