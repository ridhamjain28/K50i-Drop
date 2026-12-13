use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use k50i_drop::server::{build_router, start_server};
use k50i_drop::state::AppState;
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tower::ServiceExt;

fn setup_temp_state() -> (tempfile::TempDir, PathBuf, Arc<AppState>) {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let inbox_dir = dir.path().join("inbox");
    fs::create_dir_all(&data_dir).unwrap();
    fs::create_dir_all(&inbox_dir).unwrap();

    // Seed config with inboxDir pointing to temp inbox so tests never touch user Downloads
    let init_cfg = json!({
        "pin": "424242",
        "pairToken": "seed_pair_token_abcdef",
        "inboxDir": inbox_dir.to_string_lossy(),
        "locked": false,
        "devices": {}
    });
    fs::write(
        data_dir.join(".k50i-config.json"),
        serde_json::to_string_pretty(&init_cfg).unwrap(),
    )
    .unwrap();

    let state = AppState::new(data_dir, 0).unwrap();
    (dir, inbox_dir, state)
}

#[tokio::test]
async fn test_auth_enforcement_remote_vs_localhost_and_pairing() {
    let (_tmp, _inbox, state) = setup_temp_state();
    let router = build_router(Arc::clone(&state));
    let remote_addr: SocketAddr = "192.168.1.55:51234".parse().unwrap();

    // 1. Health endpoint public
    let mut req = Request::builder()
        .uri("/api/health")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["app"], "k50i-drop");
    assert_eq!(body["version"], "2.0.0");

    // 2. Remote auth status -> unauthenticated
    let mut req = Request::builder()
        .uri("/api/auth/status")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    let status_json: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status_json["authenticated"], false);
    assert_eq!(status_json["isHost"], false);

    // 3. Remote /api/items without token -> 401
    let mut req = Request::builder()
        .uri("/api/items")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // 4. Localhost /api/auth/status -> authenticated host
    let local_addr: SocketAddr = "127.0.0.1:50001".parse().unwrap();
    let mut req = Request::builder()
        .uri("/api/auth/status")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(local_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    let local_status: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(local_status["authenticated"], true);
    assert_eq!(local_status["isHost"], true);

    // 5. Wrong PIN fails (401), right PIN pairs + sets cookie (200)
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/pair")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"pin":"000000"}"#))
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let mut req = Request::builder()
        .method("POST")
        .uri("/api/pair")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"pin":"424242","deviceName":"Redmi K50i"}"#))
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let set_cookie = res
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("k50i_device="));
    let pair_body: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let token = pair_body["token"].as_str().unwrap().to_string();
    let device_id = pair_body["device"]["id"].as_str().unwrap().to_string();
    assert_eq!(pair_body["device"]["name"], "Redmi K50i");

    // 6. Remote request with x-device-token works for /api/items, forbidden for /api/host/info
    let mut req = Request::builder()
        .uri("/api/items")
        .header("x-device-token", &token)
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let mut req = Request::builder()
        .uri("/api/host/info")
        .header("x-device-token", &token)
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 7. Remote request with k50i_device cookie works
    let mut req = Request::builder()
        .uri("/api/auth/status")
        .header("cookie", format!("k50i_device={}", token))
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    let cookie_status: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(cookie_status["authenticated"], true);
    assert_eq!(cookie_status["isHost"], false);

    // 8. GET /pair?t=<pairToken> pairs when unlocked, fails 403 when locked
    let mut req = Request::builder()
        .uri("/pair?t=seed_pair_token_abcdef")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().get("set-cookie").is_some());

    state.set_locked(true).unwrap();
    let mut req = Request::builder()
        .uri("/pair?t=seed_pair_token_abcdef")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 9. Revoking device invalidates token
    assert!(state.revoke_device(&device_id).unwrap());
    let mut req = Request::builder()
        .uri("/api/items")
        .header("x-device-token", &token)
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_streaming_upload_path_traversal_unique_naming_range_and_ws_sync() {
    let (_tmp, inbox_dir, state) = setup_temp_state();
    let data_dir = state.data_dir.clone();
    let (port, handle) = start_server(Arc::clone(&state), "127.0.0.1:0")
        .await
        .unwrap();
    let base_url = format!("http://127.0.0.1:{}", port);

    let client = reqwest::Client::new();

    // Pair over real HTTP
    let pair_resp: Value = client
        .post(format!("{}/api/pair", base_url))
        .json(&json!({ "pin": "424242", "deviceName": "Xiaomi 22041216I" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = pair_resp["token"].as_str().unwrap().to_string();

    // Connect WebSocket using ?token= query param
    let ws_url = format!("ws://127.0.0.1:{}/ws?token={}", port, token);
    let (mut ws_stream, _) = tokio_tungstenite::connect_async(ws_url).await.unwrap();

    // First frame must be presence
    let first_msg = tokio::time::timeout(Duration::from_secs(3), ws_stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let first_json: Value = serde_json::from_str(first_msg.to_text().unwrap()).unwrap();
    assert_eq!(first_json["type"], "presence");

    // Also verify WS connection via x-device-token header
    let mut hdr_req = format!("ws://127.0.0.1:{}/ws", port)
        .into_client_request()
        .unwrap();
    hdr_req
        .headers_mut()
        .insert("x-device-token", token.parse().unwrap());
    let (mut ws_hdr, _) = tokio_tungstenite::connect_async(hdr_req).await.unwrap();
    let _ = ws_hdr.next().await;
    drop(ws_hdr);

    // Test POST /api/text -> WS item:added
    let text_res = client
        .post(format!("{}/api/text", base_url))
        .header("x-device-token", &token)
        .json(&json!({ "text": "https://github.com/ridhamjain28/K50i-Drop" }))
        .send()
        .await
        .unwrap();
    assert_eq!(text_res.status(), reqwest::StatusCode::CREATED);
    let text_body: Value = text_res.json().await.unwrap();
    assert_eq!(text_body["item"]["kind"], "text");
    assert_eq!(text_body["item"]["isUrl"], true);

    let mut saw_text_ws = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(WsMsg::Text(raw)))) =
            tokio::time::timeout(Duration::from_millis(500), ws_stream.next()).await
        {
            let v: Value = serde_json::from_str(&raw).unwrap();
            if v["type"] == "item:added" && v["payload"]["kind"] == "text" {
                assert_eq!(v["payload"]["text"], "https://github.com/ridhamjain28/K50i-Drop");
                saw_text_ws = true;
                break;
            }
        }
    }
    assert!(saw_text_ws, "Expected WS item:added for text");

    // Test streaming upload (>2.5 MB) + path traversal protection
    let big_payload = vec![b'K'; 2_600_000];
    let part = reqwest::multipart::Part::bytes(big_payload.clone())
        .file_name("../../nested/hello.txt")
        .mime_str("text/plain")
        .unwrap();
    let form = reqwest::multipart::Form::new().part("files", part);
    let up_res = client
        .post(format!("{}/api/upload", base_url))
        .header("x-device-token", &token)
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(up_res.status(), reqwest::StatusCode::CREATED);
    let up_json: Value = up_res.json().await.unwrap();
    let uploaded = &up_json["items"][0];
    let file_id = uploaded["id"].as_str().unwrap().to_string();
    assert_eq!(uploaded["fileName"], "hello.txt");
    assert_eq!(uploaded["size"], 2_600_000);

    // Ensure saved strictly inside inbox_dir (traversal neutralized)
    let saved_rel = uploaded["relativePath"].as_str().unwrap();
    let saved_path = inbox_dir.join(saved_rel);
    assert!(fs::canonicalize(&saved_path)
        .unwrap()
        .starts_with(fs::canonicalize(&inbox_dir).unwrap()));
    assert_eq!(fs::read(&saved_path).unwrap().len(), 2_600_000);

    // Second upload of same name must create unique copy `hello (1).txt`
    let part2 = reqwest::multipart::Part::bytes(b"second-copy".to_vec())
        .file_name(saved_rel.to_string())
        .mime_str("text/plain")
        .unwrap();
    let form2 = reqwest::multipart::Form::new().part("files", part2);
    let up2_res = client
        .post(format!("{}/api/upload", base_url))
        .header("x-device-token", &token)
        .multipart(form2)
        .send()
        .await
        .unwrap();
    assert_eq!(up2_res.status(), reqwest::StatusCode::CREATED);
    let up2_json: Value = up2_res.json().await.unwrap();
    assert_eq!(up2_json["items"][0]["fileName"], "hello (1).txt");

    // Range request on GET /api/files/:id
    let range_res = client
        .get(format!("{}/api/files/{}", base_url, file_id))
        .header("x-device-token", &token)
        .header("Range", "bytes=0-4")
        .send()
        .await
        .unwrap();
    assert_eq!(range_res.status(), reqwest::StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        range_res.headers().get("content-range").unwrap(),
        "bytes 0-4/2600000"
    );
    assert_eq!(range_res.bytes().await.unwrap().as_ref(), b"KKKKK");

    // Full download with ?download=1
    let dl_res = client
        .get(format!("{}/api/files/{}?download=1", base_url, file_id))
        .header("x-device-token", &token)
        .send()
        .await
        .unwrap();
    assert_eq!(dl_res.status(), reqwest::StatusCode::OK);
    assert!(dl_res
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("attachment"));
    assert_eq!(dl_res.bytes().await.unwrap().len(), 2_600_000);

    // DELETE /api/items/:id?deleteFile=1 removes from history and disk and emits WS item:deleted
    let del_res = client
        .delete(format!("{}/api/items/{}?deleteFile=1", base_url, file_id))
        .header("x-device-token", &token)
        .send()
        .await
        .unwrap();
    assert_eq!(del_res.status(), reqwest::StatusCode::OK);
    assert!(!saved_path.exists());

    let mut saw_upload_done = false;
    let mut saw_item_deleted = false;
    let deadline2 = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline2 && !(saw_upload_done && saw_item_deleted) {
        if let Ok(Some(Ok(WsMsg::Text(raw)))) =
            tokio::time::timeout(Duration::from_millis(400), ws_stream.next()).await
        {
            let v: Value = serde_json::from_str(&raw).unwrap();
            if v["type"] == "upload:done" {
                saw_upload_done = true;
            } else if v["type"] == "item:deleted" && v["payload"]["id"] == file_id {
                saw_item_deleted = true;
            }
        }
    }
    assert!(saw_upload_done, "Expected WS upload:done event");
    assert!(saw_item_deleted, "Expected WS item:deleted event");

    // Verify WS also accepts k50i_device cookie auth
    let mut cookie_ws_req = format!("ws://127.0.0.1:{}/ws", port)
        .into_client_request()
        .unwrap();
    cookie_ws_req
        .headers_mut()
        .insert("cookie", format!("k50i_device={}", token).parse().unwrap());
    let (mut ws_cookie, _) = tokio_tungstenite::connect_async(cookie_ws_req).await.unwrap();
    let cookie_first = ws_cookie.next().await.unwrap().unwrap();
    assert!(cookie_first.to_text().unwrap().contains("presence"));

    // Verify persistence across AppState reload
    let reloaded = AppState::new(data_dir, 0).unwrap();
    let hist = reloaded.history.read().unwrap();
    assert_eq!(hist.len(), 2); // hello (1).txt + text item
    assert!(!reloaded.config.read().unwrap().devices.is_empty());

    handle.abort();
}

#[tokio::test]
async fn test_node_schema_compat_folder_ingest_and_pc_clipboard_validation() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let inbox_dir = dir.path().join("inbox");
    let src_folder = dir.path().join("my_album");
    fs::create_dir_all(&data_dir).unwrap();
    fs::create_dir_all(&inbox_dir).unwrap();
    fs::create_dir_all(src_folder.join("sub")).unwrap();
    fs::write(src_folder.join("sub").join("note.txt"), b"inside subfolder").unwrap();

    // Seed exact Node server.js schema
    fs::write(
        data_dir.join(".k50i-config.json"),
        serde_json::to_string_pretty(&json!({
            "pin": "630358",
            "pairToken": "47cce937199590af76fe1a5f3ea568f5",
            "inboxDir": inbox_dir.to_string_lossy(),
            "locked": false,
            "devices": {
                "existing_tok_123": {
                    "id": "cc2cc996cfa7",
                    "name": "Xiaomi 22041216I",
                    "userAgent": "Dalvik/2.1.0",
                    "pairedAt": "2026-12-13T14:09:50.890Z",
                    "lastSeen": "2026-12-13T14:09:50.890Z"
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        data_dir.join(".k50i-history.json"),
        serde_json::to_string_pretty(&json!([
            {
                "id": "801150ef757d5133",
                "kind": "text",
                "text": "https://github.com/ridhamjain28/K50i-Drop",
                "isUrl": true,
                "sender": "Windows PC",
                "createdAt": "2026-12-13T14:04:44.848Z"
            }
        ]))
        .unwrap(),
    )
    .unwrap();

    let state = AppState::new(data_dir, 0).unwrap();
    assert_eq!(state.history.read().unwrap().len(), 1);

    // Local folder ingest preserves `my_album/sub/note.txt`
    let items = state.ingest_local_paths(vec![src_folder], "Windows PC").unwrap();
    assert_eq!(items.len(), 1);
    match &items[0] {
        k50i_drop::models::DropItem::File {
            file_name,
            relative_path,
            ..
        } => {
            assert_eq!(file_name, "note.txt");
            assert_eq!(relative_path, "my_album/sub/note.txt");
        }
        _ => panic!("Expected file item"),
    }

    // Clipboard RGBA screenshot ingest creates PNG item
    let rgba = vec![255u8; 4 * 4 * 4];
    let shot = state
        .ingest_clipboard_image(&rgba, 4, 4, "Windows PC")
        .unwrap();
    match shot {
        k50i_drop::models::DropItem::File {
            file_name,
            mime_type,
            size,
            ..
        } => {
            assert!(file_name.starts_with("screenshot_"));
            assert!(file_name.ends_with(".png"));
            assert_eq!(mime_type, "image/png");
            assert!(size > 0);
        }
        _ => panic!("Expected screenshot file item"),
    }

    // Existing Node device token authenticates immediately & empty pc-clipboard returns 400
    let router = build_router(Arc::clone(&state));
    let remote_addr: SocketAddr = "10.10.0.42:55555".parse().unwrap();

    let mut req = Request::builder()
        .method("POST")
        .uri("/api/pc-clipboard")
        .header("content-type", "application/json")
        .header("x-device-token", "existing_tok_123")
        .body(Body::from(r#"{"text":""}"#))
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(remote_addr));
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let mut unauth_req = Request::builder()
        .method("POST")
        .uri("/api/pc-clipboard")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"text":"hi"}"#))
        .unwrap();
    unauth_req.extensions_mut().insert(ConnectInfo(remote_addr));
    let unauth_res = router.oneshot(unauth_req).await.unwrap();
    assert_eq!(unauth_res.status(), StatusCode::UNAUTHORIZED);
}
