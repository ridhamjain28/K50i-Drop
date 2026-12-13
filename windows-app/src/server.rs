use crate::models::{AuthContext, DropItem, UploadProgress};
use crate::state::{AppState, PairError, WsClientInfo};
use crate::storage::{
    allocate_unique_file, generate_token_hex, guess_mime_type, sanitize_relative_path,
};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Multipart, Path as AxumPath, Query, State};
use axum::http::header::{
    ACCEPT, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE,
    COOKIE, HOST, RANGE, SET_COOKIE, USER_AGENT,
};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs::File as TokioFile;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufWriter as TokioBufWriter};
use tokio::net::TcpListener;
use tokio_util::io::ReaderStream;

#[derive(Deserialize)]
pub struct PairRequest {
    pub pin: Option<String>,
    #[serde(rename = "pairToken")]
    pub pair_token: Option<String>,
    #[serde(rename = "deviceName")]
    pub device_name: Option<String>,
}

#[derive(Deserialize)]
pub struct PairQuery {
    pub t: Option<String>,
}

#[derive(Deserialize)]
pub struct TokenQuery {
    pub token: Option<String>,
}

#[derive(Deserialize)]
pub struct DownloadQuery {
    pub download: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteQuery {
    #[serde(rename = "deleteFile")]
    pub delete_file: Option<String>,
}

#[derive(Deserialize)]
pub struct TextRequest {
    pub text: Option<String>,
}

#[derive(Deserialize)]
pub struct LockRequest {
    pub locked: Option<bool>,
}

#[derive(Deserialize)]
pub struct InboxDirRequest {
    #[serde(rename = "inboxDir")]
    pub inbox_dir: Option<String>,
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let upload_router = Router::new()
        .route("/api/upload", post(handle_upload))
        .layer(DefaultBodyLimit::disable());

    Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/auth/status", get(handle_auth_status))
        .route("/api/pair", post(handle_pair_post))
        .route("/pair", get(handle_pair_get))
        .route("/api/items", get(handle_get_items))
        .route("/api/files/{id}", get(handle_get_file))
        .route("/api/text", post(handle_post_text))
        .route("/api/pc-clipboard", post(handle_pc_clipboard))
        .route("/api/items/{id}", delete(handle_delete_item))
        .route("/api/host/info", get(handle_host_info))
        .route("/api/host/lock", post(handle_host_lock))
        .route("/api/host/rotate-pin", post(handle_host_rotate_pin))
        .route("/api/host/devices/{id}", delete(handle_host_revoke_device))
        .route("/api/host/inbox-dir", post(handle_host_inbox_dir))
        .route("/api/host/open-inbox", post(handle_host_open_inbox))
        .route("/ws", get(handle_ws))
        .merge(upload_router)
        .with_state(state)
}

pub async fn start_server(
    state: Arc<AppState>,
    bind_addr: &str,
) -> std::io::Result<(u16, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(bind_addr).await?;
    let actual_port = listener.local_addr()?.port();
    state.set_port(actual_port);

    let router = build_router(state);
    let handle = tokio::spawn(async move {
        if let Err(err) = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        {
            eprintln!("k50i-drop server error: {}", err);
        }
    });

    Ok((actual_port, handle))
}

struct MaybeConnectInfo(Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeConnectInfo {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let addr = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0);
        Ok(Self(addr))
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: impl axum::http::header::AsHeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn extract_auth(
    state: &AppState,
    remote_addr: Option<SocketAddr>,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> AuthContext {
    let remote_ip = remote_addr
        .map(|a| a.ip())
        .unwrap_or_else(|| "127.0.0.1".parse().unwrap());
    let cookie = header_str(headers, COOKIE);
    let x_token = headers
        .get("x-device-token")
        .and_then(|v| v.to_str().ok());
    state.resolve_auth(remote_ip, cookie, x_token, query_token)
}

fn json_error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn build_device_cookie(token: &str) -> HeaderValue {
    let encoded = utf8_percent_encode(token, NON_ALPHANUMERIC).to_string();
    let val = format!(
        "k50i_device={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000",
        encoded
    );
    HeaderValue::from_str(&val).unwrap_or_else(|_| HeaderValue::from_static(""))
}

async fn handle_health() -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "app": "k50i-drop",
        "version": "2.0.0"
    }))
}

async fn handle_auth_status(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
) -> impl IntoResponse {
    let auth = extract_auth(&state, connect_info, &headers, None);
    let locked = state.config.read().map(|c| c.locked).unwrap_or(false);
    let device_json = if let Some(dev) = &auth.device {
        json!({ "id": dev.id, "name": dev.name })
    } else if auth.is_host {
        json!({ "id": "host", "name": "Windows PC (Host)" })
    } else {
        serde_json::Value::Null
    };

    Json(json!({
        "authenticated": auth.authenticated,
        "isHost": auth.is_host,
        "locked": locked,
        "device": device_json
    }))
}

async fn handle_pair_post(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<PairRequest>,
) -> Response {
    let ua = header_str(&headers, USER_AGENT);
    match state.pair_device(
        body.pin.as_deref(),
        body.pair_token.as_deref(),
        body.device_name.as_deref(),
        ua,
    ) {
        Ok((token, device)) => {
            let mut resp = (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "device": device,
                    "token": token
                })),
            )
                .into_response();
            resp.headers_mut()
                .insert(SET_COOKIE, build_device_cookie(&token));
            resp
        }
        Err(PairError::Locked(msg)) => json_error(StatusCode::FORBIDDEN, &msg),
        Err(PairError::InvalidCredentials(msg)) => json_error(StatusCode::UNAUTHORIZED, &msg),
        Err(PairError::Io(msg)) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

async fn handle_pair_get(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<PairQuery>,
) -> Response {
    let ua = header_str(&headers, USER_AGENT);
    let accept = header_str(&headers, ACCEPT).unwrap_or("");
    let prefers_html =
        accept.contains("text/html") && !accept.contains("application/json");

    match state.pair_device(None, query.t.as_deref(), None, ua) {
        Ok((token, device)) => {
            let mut resp = if prefers_html {
                let html = format!(
                    r#"<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>K50i Drop — Paired</title>
<style>body{{margin:0;background:#090d14;color:#f1f5f9;font-family:system-ui,sans-serif;display:grid;place-items:center;min-height:100vh;padding:24px}}
.card{{max-width:420px;background:#111826;border:1px solid rgba(16,185,129,.4);border-radius:18px;padding:24px;text-align:center}}
h1{{margin:0 0 8px;color:#34d399}}code{{display:block;background:#090d14;padding:10px;border-radius:10px;word-break:break-all;margin-top:12px;color:#67e8f9}}</style>
</head>
<body><div class="card"><h1>Paired!</h1><p>Device <strong>{}</strong> is paired with K50i Drop.</p>
<p>You can return to the K50i Drop Android app now.</p><code>{}</code></div></body></html>"#,
                    html_escape(&device.name),
                    html_escape(&token)
                );
                (StatusCode::OK, Html(html)).into_response()
            } else {
                (
                    StatusCode::OK,
                    Json(json!({
                        "ok": true,
                        "device": device,
                        "token": token,
                        "message": "Device paired successfully"
                    })),
                )
                    .into_response()
            };
            resp.headers_mut()
                .insert(SET_COOKIE, build_device_cookie(&token));
            resp
        }
        Err(PairError::Locked(msg)) => {
            if prefers_html {
                (StatusCode::FORBIDDEN, Html(format!("<h2>Pairing Locked</h2><p>{}</p>", html_escape(&msg)))).into_response()
            } else {
                json_error(StatusCode::FORBIDDEN, &msg)
            }
        }
        Err(PairError::InvalidCredentials(msg)) => {
            if prefers_html {
                (StatusCode::UNAUTHORIZED, Html(format!("<h2>Invalid Pairing Link</h2><p>{}</p>", html_escape(&msg)))).into_response()
            } else {
                json_error(StatusCode::UNAUTHORIZED, &msg)
            }
        }
        Err(PairError::Io(msg)) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

async fn handle_get_items(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Device not paired");
    }

    let items = state.history.read().map(|h| h.clone()).unwrap_or_default();
    let inbox_dir = state
        .config
        .read()
        .map(|c| c.inbox_dir.clone())
        .unwrap_or_default();
    let online_devices = state.get_presence();

    Json(json!({
        "items": items,
        "inboxDir": inbox_dir,
        "onlineDevices": online_devices
    }))
    .into_response()
}

async fn handle_post_text(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    Json(body): Json<TextRequest>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Device not paired");
    }

    let sender_name = if auth.is_host {
        "Windows PC".to_string()
    } else {
        auth.device
            .as_ref()
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Redmi K50i".to_string())
    };

    let raw_text = body.text.unwrap_or_default();
    match state.add_text_item(&raw_text, &sender_name) {
        Ok(item) => (StatusCode::CREATED, Json(json!({ "item": item }))).into_response(),
        Err(msg) => json_error(StatusCode::BAD_REQUEST, &msg),
    }
}

async fn handle_pc_clipboard(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    Json(body): Json<TextRequest>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Device not paired");
    }

    let text = body.text.unwrap_or_default();
    if text.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Text cannot be empty");
    }

    let res = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.set_text(text).map_err(|e| e.to_string())
    })
    .await;

    match res {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn handle_upload(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Device not paired");
    }

    let sender_name = if auth.is_host {
        "Windows PC".to_string()
    } else {
        auth.device
            .as_ref()
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Redmi K50i".to_string())
    };

    let upload_id = headers
        .get("x-upload-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| generate_token_hex(6));

    let total_bytes_header: u64 = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let inbox_dir = state.inbox_dir();
    let mut saved_items: Vec<DropItem> = Vec::new();
    let mut received_bytes: u64 = 0;
    let mut last_progress = std::time::Instant::now();

    loop {
        let next_res = multipart.next_field().await;
        let mut field = match next_res {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(err) => {
                state.set_upload_progress(None);
                return json_error(
                    StatusCode::BAD_REQUEST,
                    &format!("Invalid upload request: {}", err),
                );
            }
        };

        let Some(raw_filename) = field.file_name().map(str::to_string) else {
            // Non-file form field; drain and ignore
            continue;
        };

        let provided_mime = field.content_type().map(str::to_string);
        let segments = sanitize_relative_path(Some(&raw_filename), "unnamed");
        let inbox_clone = inbox_dir.clone();
        let alloc = tokio::task::spawn_blocking(move || allocate_unique_file(&inbox_clone, &segments)).await;

        let (target, std_file) = match alloc {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                state.set_upload_progress(None);
                return json_error(StatusCode::BAD_REQUEST, &format!("Destination error: {}", e));
            }
            Err(e) => {
                state.set_upload_progress(None);
                return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string());
            }
        };

        let tokio_file = TokioFile::from_std(std_file);
        let mut writer = TokioBufWriter::with_capacity(64 * 1024, tokio_file);
        let mut file_bytes: u64 = 0;

        loop {
            match field.chunk().await {
                Ok(Some(chunk)) => {
                    if let Err(err) = writer.write_all(&chunk).await {
                        drop(writer);
                        let _ = tokio::fs::remove_file(&target.full_path).await;
                        state.set_upload_progress(None);
                        return json_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            &format!("Write error: {}", err),
                        );
                    }
                    let chunk_len = chunk.len() as u64;
                    file_bytes += chunk_len;
                    received_bytes += chunk_len;

                    if last_progress.elapsed().as_millis() >= 150 {
                        last_progress = std::time::Instant::now();
                        state.set_upload_progress(Some(UploadProgress {
                            upload_id: upload_id.clone(),
                            file_name: target.file_name.clone(),
                            received_bytes,
                            total_bytes: total_bytes_header.max(received_bytes),
                            sender: sender_name.clone(),
                        }));
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    drop(writer);
                    let _ = tokio::fs::remove_file(&target.full_path).await;
                    state.set_upload_progress(None);
                    return json_error(
                        StatusCode::BAD_REQUEST,
                        &format!("Multipart stream error: {}", err),
                    );
                }
            }
        }

        if let Err(err) = writer.flush().await {
            drop(writer);
            let _ = tokio::fs::remove_file(&target.full_path).await;
            state.set_upload_progress(None);
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("Flush error: {}", err),
            );
        }
        drop(writer);

        let mime_type = guess_mime_type(&target.file_name, provided_mime.as_deref());
        saved_items.push(DropItem::File {
            id: generate_token_hex(8),
            file_name: target.file_name,
            relative_path: target.relative_path,
            mime_type,
            size: file_bytes,
            sender: sender_name.clone(),
            created_at: Utc::now().to_rfc3339(),
        });
    }

    if saved_items.is_empty() {
        state.set_upload_progress(None);
        return json_error(StatusCode::BAD_REQUEST, "No valid files uploaded");
    }

    if let Err(err) = state.register_uploaded_items(saved_items.clone(), &upload_id) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, &err);
    }

    (StatusCode::CREATED, Json(json!({ "items": saved_items }))).into_response()
}

async fn handle_get_file(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<DownloadQuery>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Device not paired");
    }

    let Some((item, full_path)) = state.get_file_item(&id) else {
        return json_error(StatusCode::NOT_FOUND, "File not found");
    };

    let (file_name, mime_type) = match item {
        DropItem::File {
            file_name,
            mime_type,
            ..
        } => (file_name, mime_type),
        _ => return json_error(StatusCode::NOT_FOUND, "File not found"),
    };

    let mut file = match TokioFile::open(&full_path).await {
        Ok(f) => f,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "File missing on disk"),
    };
    let meta = match file.metadata().await {
        Ok(m) => m,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "File missing on disk"),
    };
    let total_size = meta.len();

    let download_disposition = if query.download.as_deref() == Some("1") {
        let encoded = utf8_percent_encode(&file_name, NON_ALPHANUMERIC).to_string();
        Some(format!("attachment; filename*=UTF-8''{}", encoded))
    } else {
        None
    };

    if let Some(range_hdr) = header_str(&headers, RANGE) {
        if let Some((start, end)) = parse_byte_range(range_hdr, total_size) {
            if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
                return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Seek failed");
            }
            let len = end - start + 1;
            let stream = ReaderStream::new(file.take(len));
            let body = Body::from_stream(stream);
            let mut resp = Response::new(body);
            *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
            let h = resp.headers_mut();
            if let Ok(ct) = HeaderValue::from_str(&mime_type) {
                h.insert(CONTENT_TYPE, ct);
            }
            h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(cl) = HeaderValue::from_str(&len.to_string()) {
                h.insert(CONTENT_LENGTH, cl);
            }
            if let Ok(cr) = HeaderValue::from_str(&format!("bytes {}-{}/{}", start, end, total_size))
            {
                h.insert(CONTENT_RANGE, cr);
            }
            if let Some(disp) = download_disposition {
                if let Ok(hv) = HeaderValue::from_str(&disp) {
                    h.insert(CONTENT_DISPOSITION, hv);
                }
            }
            return resp;
        } else {
            let mut resp = json_error(StatusCode::RANGE_NOT_SATISFIABLE, "Range not satisfiable");
            if let Ok(cr) = HeaderValue::from_str(&format!("bytes */{}", total_size)) {
                resp.headers_mut().insert(CONTENT_RANGE, cr);
            }
            return resp;
        }
    }

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    let mut resp = Response::new(body);
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(&mime_type) {
        h.insert(CONTENT_TYPE, ct);
    }
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(cl) = HeaderValue::from_str(&total_size.to_string()) {
        h.insert(CONTENT_LENGTH, cl);
    }
    if let Some(disp) = download_disposition {
        if let Ok(hv) = HeaderValue::from_str(&disp) {
            h.insert(CONTENT_DISPOSITION, hv);
        }
    }
    resp
}

async fn handle_delete_item(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<DeleteQuery>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Device not paired");
    }

    let delete_file = query.delete_file.as_deref() == Some("1");
    match state.delete_item(&id, delete_file) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Item not found"),
        Err(msg) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

async fn handle_host_info(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.is_host {
        return json_error(StatusCode::FORBIDDEN, "Host-only action");
    }
    Json(state.host_snapshot()).into_response()
}

async fn handle_host_lock(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    Json(body): Json<LockRequest>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.is_host {
        return json_error(StatusCode::FORBIDDEN, "Host-only action");
    }
    match state.set_locked(body.locked.unwrap_or(false)) {
        Ok(locked) => Json(json!({ "locked": locked })).into_response(),
        Err(msg) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

async fn handle_host_rotate_pin(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.is_host {
        return json_error(StatusCode::FORBIDDEN, "Host-only action");
    }
    match state.rotate_pin() {
        Ok((pin, _)) => Json(json!({ "pin": pin })).into_response(),
        Err(msg) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

async fn handle_host_revoke_device(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.is_host {
        return json_error(StatusCode::FORBIDDEN, "Host-only action");
    }
    match state.revoke_device(&id) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(msg) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

async fn handle_host_inbox_dir(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    Json(body): Json<InboxDirRequest>,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.is_host {
        return json_error(StatusCode::FORBIDDEN, "Host-only action");
    }
    let dir = body.inbox_dir.unwrap_or_default();
    match state.set_inbox_dir(&dir) {
        Ok(inbox_dir) => Json(json!({ "inboxDir": inbox_dir })).into_response(),
        Err(msg) => json_error(StatusCode::BAD_REQUEST, &msg),
    }
}

async fn handle_host_open_inbox(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, None);
    if !auth.is_host {
        return json_error(StatusCode::FORBIDDEN, "Host-only action");
    }
    let inbox = state.inbox_dir();
    open_folder_in_explorer(&inbox);
    Json(json!({
        "ok": true,
        "inboxDir": inbox.to_string_lossy()
    }))
    .into_response()
}

pub fn open_folder_in_explorer(dir: &PathBuf) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
}

pub fn open_path_or_url(target: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn();
    }
}

async fn handle_ws(
    State(state): State<Arc<AppState>>,
    MaybeConnectInfo(connect_info): MaybeConnectInfo,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let auth = extract_auth(&state, connect_info, &headers, query.token.as_deref());
    if !auth.authenticated {
        return json_error(StatusCode::UNAUTHORIZED, "Unauthorized");
    }

    let _host_hdr = header_str(&headers, HOST);
    ws.on_upgrade(move |socket| handle_ws_socket(state, auth, socket))
}

async fn handle_ws_socket(state: Arc<AppState>, auth: AuthContext, socket: WebSocket) {
    let conn_id = generate_token_hex(8);
    let (client_id, label) = if auth.is_host {
        ("host".to_string(), "Windows PC (Host)".to_string())
    } else if let Some(dev) = &auth.device {
        (dev.id.clone(), dev.name.clone())
    } else {
        ("device".to_string(), "Paired Device".to_string())
    };

    let mut rx = state.ws_tx.subscribe();
    state.register_ws_client(
        conn_id.clone(),
        WsClientInfo {
            id: client_id,
            label,
            is_host: auth.is_host,
        },
    );

    let (mut sender, mut receiver) = socket.split();

    let initial_presence = serde_json::to_string(&json!({
        "type": "presence",
        "payload": state.get_presence()
    }))
    .unwrap_or_default();

    if sender.send(Message::Text(initial_presence.into())).await.is_err() {
        state.unregister_ws_client(&conn_id);
        return;
    }

    let send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    if sender.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        if matches!(msg, Message::Close(_)) {
            break;
        }
    }

    send_task.abort();
    state.unregister_ws_client(&conn_id);
}

fn parse_byte_range(header: &str, total_size: u64) -> Option<(u64, u64)> {
    if total_size == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    // Support single range (first range before comma if any)
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;

    if start_s.is_empty() {
        // Suffix range: bytes=-N
        let suffix_len: u64 = end_s.parse().ok()?;
        if suffix_len == 0 {
            return None;
        }
        let start = total_size.saturating_sub(suffix_len);
        Some((start, total_size - 1))
    } else {
        let start: u64 = start_s.parse().ok()?;
        if start >= total_size {
            return None;
        }
        let end = if end_s.is_empty() {
            total_size - 1
        } else {
            let parsed_end: u64 = end_s.parse().ok()?;
            if parsed_end < start {
                return None;
            }
            parsed_end.min(total_size - 1)
        };
        Some((start, end))
    }
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_byte_range("bytes=0-4", 100), Some((0, 4)));
        assert_eq!(parse_byte_range("bytes=50-", 100), Some((50, 99)));
        assert_eq!(parse_byte_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_byte_range("bytes=0-500", 100), Some((0, 99)));
        assert_eq!(parse_byte_range("bytes=100-", 100), None);
        assert_eq!(parse_byte_range("bytes=20-10", 100), None);
    }
}
