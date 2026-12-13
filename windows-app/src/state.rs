use crate::models::{
    AuthContext, Config, DeviceRecord, DeviceSummary, DropItem, NetworkInterfaceInfo,
    PresenceEntry, PublicDevice, UploadProgress, WsEnvelope,
};
use crate::network::{get_network_interfaces, is_localhost_ip};
use crate::storage::{
    allocate_unique_file, detect_device_label, generate_pin, generate_token_hex, guess_mime_type,
    is_url, load_history, load_or_init_config, resolve_safe_inbox_file, sanitize_relative_path,
    save_config, save_history, MAX_HISTORY_ITEMS,
};
use chrono::{Local, Utc};
use image::{ImageFormat, RgbaImage};
use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct WsClientInfo {
    pub id: String,
    pub label: String,
    pub is_host: bool,
}

#[derive(Debug)]
pub enum PairError {
    Locked(String),
    InvalidCredentials(String),
    Io(String),
}

pub type RepaintCallback = Arc<dyn Fn() + Send + Sync>;

pub struct AppState {
    pub data_dir: PathBuf,
    port: AtomicU16,
    pub config: RwLock<Config>,
    pub history: RwLock<Vec<DropItem>>,
    pub ws_clients: RwLock<HashMap<String, WsClientInfo>>,
    desktop_host_online: AtomicBool,
    pub active_upload: RwLock<Option<UploadProgress>>,
    pub ws_tx: broadcast::Sender<String>,
    repaint_cb: RwLock<Option<RepaintCallback>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf, port: u16) -> io::Result<Arc<Self>> {
        let config = load_or_init_config(&data_dir)?;
        let history = load_history(&data_dir);
        let (ws_tx, _) = broadcast::channel(256);

        Ok(Arc::new(Self {
            data_dir,
            port: AtomicU16::new(port),
            config: RwLock::new(config),
            history: RwLock::new(history),
            ws_clients: RwLock::new(HashMap::new()),
            desktop_host_online: AtomicBool::new(false),
            active_upload: RwLock::new(None),
            ws_tx,
            repaint_cb: RwLock::new(None),
        }))
    }

    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::SeqCst);
    }

    pub fn port(&self) -> u16 {
        self.port.load(Ordering::SeqCst)
    }

    pub fn set_repaint_callback(&self, cb: RepaintCallback) {
        if let Ok(mut guard) = self.repaint_cb.write() {
            *guard = Some(cb);
        }
    }

    pub fn trigger_repaint(&self) {
        if let Ok(guard) = self.repaint_cb.read() {
            if let Some(cb) = guard.as_ref() {
                cb();
            }
        }
    }

    pub fn set_desktop_host_online(&self, online: bool) {
        self.desktop_host_online.store(online, Ordering::SeqCst);
        self.broadcast("presence", self.get_presence());
    }

    pub fn broadcast<T: Serialize>(&self, event_type: &str, payload: T) {
        let env = WsEnvelope {
            event_type: event_type.to_string(),
            payload,
        };
        if let Ok(json) = serde_json::to_string(&env) {
            let _ = self.ws_tx.send(json);
        }
    }

    pub fn get_presence(&self) -> Vec<PresenceEntry> {
        let mut by_id: HashMap<String, PresenceEntry> = HashMap::new();
        if self.desktop_host_online.load(Ordering::SeqCst) {
            by_id.insert(
                "host".to_string(),
                PresenceEntry {
                    id: "host".to_string(),
                    label: "Windows PC (Host)".to_string(),
                    is_host: true,
                },
            );
        }
        if let Ok(clients) = self.ws_clients.read() {
            for info in clients.values() {
                by_id.insert(
                    info.id.clone(),
                    PresenceEntry {
                        id: info.id.clone(),
                        label: info.label.clone(),
                        is_host: info.is_host,
                    },
                );
            }
        }
        let mut out: Vec<PresenceEntry> = by_id.into_values().collect();
        out.sort_by(|a, b| b.is_host.cmp(&a.is_host).then_with(|| a.label.cmp(&b.label)));
        out
    }

    pub fn register_ws_client(&self, conn_id: String, info: WsClientInfo) {
        if let Ok(mut clients) = self.ws_clients.write() {
            clients.insert(conn_id, info);
        }
        self.broadcast("presence", self.get_presence());
        self.trigger_repaint();
    }

    pub fn unregister_ws_client(&self, conn_id: &str) {
        if let Ok(mut clients) = self.ws_clients.write() {
            clients.remove(conn_id);
        }
        self.broadcast("presence", self.get_presence());
        self.trigger_repaint();
    }

    pub fn resolve_auth(
        &self,
        remote_ip: IpAddr,
        cookie_header: Option<&str>,
        header_token: Option<&str>,
        query_token: Option<&str>,
    ) -> AuthContext {
        let is_host = is_localhost_ip(remote_ip);
        let cookie_token = cookie_header.and_then(|hdr| parse_cookie_value(hdr, "k50i_device"));

        let candidate_tokens = [
            header_token.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            query_token.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            cookie_token,
        ];

        let mut matched_device: Option<DeviceRecord> = None;
        let mut matched_token: Option<String> = None;

        if let Ok(mut cfg) = self.config.write() {
            for cand in candidate_tokens.into_iter().flatten() {
                if let Some(dev) = cfg.devices.get_mut(&cand) {
                    dev.last_seen = Utc::now().to_rfc3339();
                    matched_device = Some(dev.clone());
                    matched_token = Some(cand);
                    break;
                }
            }
        }

        let authenticated = is_host || matched_device.is_some();
        AuthContext {
            authenticated,
            is_host,
            device: matched_device,
            token: matched_token,
        }
    }

    pub fn pair_device(
        &self,
        pin: Option<&str>,
        pair_token: Option<&str>,
        device_name: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<(String, PublicDevice), PairError> {
        let mut cfg = self
            .config
            .write()
            .map_err(|_| PairError::Io("Config lock poisoned".to_string()))?;

        if cfg.locked {
            return Err(PairError::Locked(
                "Pairing is currently locked from the PC host. Unlock it on your PC to pair."
                    .to_string(),
            ));
        }

        let pin_match = pin
            .map(str::trim)
            .is_some_and(|p| !p.is_empty() && p == cfg.pin);
        let token_match = pair_token
            .map(str::trim)
            .is_some_and(|t| !t.is_empty() && t == cfg.pair_token);

        if !pin_match && !token_match {
            return Err(PairError::InvalidCredentials(
                "Invalid PIN or pairing link".to_string(),
            ));
        }

        let new_token = generate_token_hex(24);
        let id = generate_token_hex(6);
        let name = detect_device_label(user_agent, device_name);
        let now = Utc::now().to_rfc3339();

        cfg.devices.insert(
            new_token.clone(),
            DeviceRecord {
                id: id.clone(),
                name: name.clone(),
                user_agent: user_agent.unwrap_or("").to_string(),
                paired_at: now.clone(),
                last_seen: now,
            },
        );
        save_config(&self.data_dir, &cfg).map_err(|e| PairError::Io(e.to_string()))?;
        drop(cfg);

        self.trigger_repaint();
        Ok((new_token, PublicDevice { id, name }))
    }

    pub fn set_locked(&self, locked: bool) -> Result<bool, String> {
        let mut cfg = self.config.write().map_err(|e| e.to_string())?;
        cfg.locked = locked;
        save_config(&self.data_dir, &cfg).map_err(|e| e.to_string())?;
        drop(cfg);
        self.trigger_repaint();
        Ok(locked)
    }

    pub fn rotate_pin(&self) -> Result<(String, String), String> {
        let mut cfg = self.config.write().map_err(|e| e.to_string())?;
        cfg.pin = generate_pin();
        cfg.pair_token = generate_token_hex(16);
        let out = (cfg.pin.clone(), cfg.pair_token.clone());
        save_config(&self.data_dir, &cfg).map_err(|e| e.to_string())?;
        drop(cfg);
        self.trigger_repaint();
        Ok(out)
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<bool, String> {
        let mut cfg = self.config.write().map_err(|e| e.to_string())?;
        let before = cfg.devices.len();
        cfg.devices.retain(|_, dev| dev.id != device_id);
        let removed = cfg.devices.len() != before;
        if removed {
            save_config(&self.data_dir, &cfg).map_err(|e| e.to_string())?;
        }
        drop(cfg);

        if removed {
            if let Ok(mut clients) = self.ws_clients.write() {
                clients.retain(|_, info| info.id != device_id);
            }
            self.broadcast("presence", self.get_presence());
            self.trigger_repaint();
        }
        Ok(removed)
    }

    pub fn set_inbox_dir(&self, next_dir: &str) -> Result<String, String> {
        let trimmed = next_dir.trim();
        if trimmed.is_empty() {
            return Err("inboxDir is required".to_string());
        }
        let path = PathBuf::from(trimmed);
        fs::create_dir_all(&path).map_err(|e| format!("Cannot use folder: {}", e))?;
        let canonical = fs::canonicalize(&path).unwrap_or(path);
        // Strip Windows verbatim prefix `\\?\` for clean user display while keeping exact path
        let display_str = strip_windows_verbatim(&canonical);

        let mut cfg = self.config.write().map_err(|e| e.to_string())?;
        cfg.inbox_dir = display_str.clone();
        save_config(&self.data_dir, &cfg).map_err(|e| e.to_string())?;
        drop(cfg);

        self.trigger_repaint();
        Ok(display_str)
    }

    pub fn inbox_dir(&self) -> PathBuf {
        self.config
            .read()
            .map(|c| PathBuf::from(&c.inbox_dir))
            .unwrap_or_else(|_| PathBuf::from("."))
    }

    pub fn host_snapshot(&self) -> HostSnapshot {
        let cfg = self.config.read().unwrap();
        let port = self.port();
        let interfaces = get_network_interfaces(port, &cfg.pair_token);
        let mut devices: Vec<DeviceSummary> = cfg
            .devices
            .values()
            .map(|d| DeviceSummary {
                id: d.id.clone(),
                name: d.name.clone(),
                paired_at: d.paired_at.clone(),
                last_seen: d.last_seen.clone(),
            })
            .collect();
        devices.sort_by(|a, b| b.paired_at.cmp(&a.paired_at));

        HostSnapshot {
            pin: cfg.pin.clone(),
            pair_token: cfg.pair_token.clone(),
            locked: cfg.locked,
            inbox_dir: cfg.inbox_dir.clone(),
            port,
            interfaces,
            devices,
        }
    }

    pub fn add_text_item(&self, text: &str, sender: &str) -> Result<DropItem, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Text cannot be empty".to_string());
        }
        let item = DropItem::Text {
            id: generate_token_hex(8),
            text: trimmed.to_string(),
            is_url: is_url(trimmed),
            sender: sender.to_string(),
            created_at: Utc::now().to_rfc3339(),
        };
        {
            let mut hist = self.history.write().map_err(|e| e.to_string())?;
            hist.insert(0, item.clone());
            hist.truncate(MAX_HISTORY_ITEMS);
            save_history(&self.data_dir, &hist).map_err(|e| e.to_string())?;
        }
        self.broadcast("item:added", &item);
        self.trigger_repaint();
        Ok(item)
    }

    pub fn register_uploaded_items(&self, items: Vec<DropItem>, upload_id: &str) -> Result<(), String> {
        if items.is_empty() {
            return Err("No valid files uploaded".to_string());
        }
        {
            let mut hist = self.history.write().map_err(|e| e.to_string())?;
            for item in &items {
                hist.insert(0, item.clone());
            }
            hist.truncate(MAX_HISTORY_ITEMS);
            save_history(&self.data_dir, &hist).map_err(|e| e.to_string())?;
        }
        if let Ok(mut active) = self.active_upload.write() {
            *active = None;
        }
        for item in &items {
            self.broadcast("item:added", item);
        }
        self.broadcast(
            "upload:done",
            serde_json::json!({
                "uploadId": upload_id,
                "count": items.len(),
            }),
        );
        self.trigger_repaint();
        Ok(())
    }

    pub fn set_upload_progress(&self, progress: Option<UploadProgress>) {
        let should_broadcast = progress.is_some();
        if let Ok(mut active) = self.active_upload.write() {
            *active = progress.clone();
        }
        if let Some(p) = progress {
            if should_broadcast {
                self.broadcast("upload:progress", p);
            }
        }
        self.trigger_repaint();
    }

    pub fn delete_item(&self, id: &str, delete_file: bool) -> Result<bool, String> {
        let removed = {
            let mut hist = self.history.write().map_err(|e| e.to_string())?;
            let Some(pos) = hist.iter().position(|item| item.id() == id) else {
                return Ok(false);
            };
            let item = hist.remove(pos);
            save_history(&self.data_dir, &hist).map_err(|e| e.to_string())?;
            item
        };

        if delete_file {
            if let DropItem::File { relative_path, .. } = &removed {
                let inbox = self.inbox_dir();
                if let Some(path) = resolve_safe_inbox_file(&inbox, relative_path) {
                    let _ = fs::remove_file(path);
                }
            }
        }

        self.broadcast("item:deleted", serde_json::json!({ "id": removed.id() }));
        self.trigger_repaint();
        Ok(true)
    }

    pub fn get_file_item(&self, id: &str) -> Option<(DropItem, PathBuf)> {
        let item = {
            let hist = self.history.read().ok()?;
            hist.iter().find(|i| i.id() == id && i.is_file())?.clone()
        };
        if let DropItem::File { relative_path, .. } = &item {
            let inbox = self.inbox_dir();
            let full = resolve_safe_inbox_file(&inbox, relative_path)?;
            Some((item, full))
        } else {
            None
        }
    }

    /// Streams local dropped/selected files and folders into `inboxDir` and adds them to the shared feed.
    pub fn ingest_local_paths(&self, paths: Vec<PathBuf>, sender: &str) -> Result<Vec<DropItem>, String> {
        let mut entries: Vec<(PathBuf, String)> = Vec::new();
        for p in paths {
            if p.is_file() {
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_string();
                entries.push((p, name));
            } else if p.is_dir() {
                let root_name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("folder")
                    .to_string();
                for entry in WalkDir::new(&p).into_iter().filter_map(Result::ok) {
                    if entry.file_type().is_file() {
                        let rel = entry
                            .path()
                            .strip_prefix(&p)
                            .unwrap_or(entry.path())
                            .to_string_lossy()
                            .replace('\\', "/");
                        let combined = if rel.is_empty() {
                            root_name.clone()
                        } else {
                            format!("{}/{}", root_name, rel)
                        };
                        entries.push((entry.path().to_path_buf(), combined));
                    }
                }
            }
        }

        if entries.is_empty() {
            return Err("No readable files selected".to_string());
        }

        let inbox = self.inbox_dir();
        let upload_id = generate_token_hex(6);
        let total_bytes: u64 = entries
            .iter()
            .filter_map(|(p, _)| fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let mut sent_bytes: u64 = 0;
        let mut last_emit = std::time::Instant::now();
        let mut created_items = Vec::with_capacity(entries.len());

        for (src_path, rel_hint) in entries {
            let segments = sanitize_relative_path(Some(&rel_hint), "file");
            let (target, dest_file) =
                allocate_unique_file(&inbox, &segments).map_err(|e| e.to_string())?;

            let mut reader = BufReader::with_capacity(64 * 1024, File::open(&src_path).map_err(|e| e.to_string())?);
            let mut writer = BufWriter::with_capacity(64 * 1024, dest_file);
            let mut buf = vec![0u8; 64 * 1024];
            let mut file_bytes: u64 = 0;

            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) => {
                        let _ = fs::remove_file(&target.full_path);
                        return Err(e.to_string());
                    }
                };
                if let Err(e) = writer.write_all(&buf[..n]) {
                    let _ = fs::remove_file(&target.full_path);
                    return Err(e.to_string());
                }
                file_bytes += n as u64;
                sent_bytes += n as u64;

                if last_emit.elapsed().as_millis() >= 100 {
                    last_emit = std::time::Instant::now();
                    self.set_upload_progress(Some(UploadProgress {
                        upload_id: upload_id.clone(),
                        file_name: target.file_name.clone(),
                        received_bytes: sent_bytes,
                        total_bytes: total_bytes.max(sent_bytes),
                        sender: sender.to_string(),
                    }));
                }
            }
            writer.flush().map_err(|e| e.to_string())?;

            let mime = guess_mime_type(&target.file_name, None);
            created_items.push(DropItem::File {
                id: generate_token_hex(8),
                file_name: target.file_name,
                relative_path: target.relative_path,
                mime_type: mime,
                size: file_bytes,
                sender: sender.to_string(),
                created_at: Utc::now().to_rfc3339(),
            });
        }

        self.register_uploaded_items(created_items.clone(), &upload_id)?;
        Ok(created_items)
    }

    /// Saves a clipboard RGBA screenshot as a PNG into `inboxDir` and broadcasts it.
    pub fn ingest_clipboard_image(
        &self,
        rgba_bytes: &[u8],
        width: usize,
        height: usize,
        sender: &str,
    ) -> Result<DropItem, String> {
        let img = RgbaImage::from_raw(width as u32, height as u32, rgba_bytes.to_vec())
            .ok_or_else(|| "Invalid clipboard image buffer".to_string())?;
        let filename = format!("screenshot_{}.png", Local::now().format("%Y%m%d_%H%M%S"));
        let segments = sanitize_relative_path(Some(&filename), "screenshot.png");
        let inbox = self.inbox_dir();
        let (target, dest_file) =
            allocate_unique_file(&inbox, &segments).map_err(|e| e.to_string())?;

        let mut writer = BufWriter::new(dest_file);
        if let Err(e) = img.write_to(&mut writer, ImageFormat::Png) {
            let _ = fs::remove_file(&target.full_path);
            return Err(format!("Failed to encode screenshot: {}", e));
        }
        writer.flush().map_err(|e| e.to_string())?;
        drop(writer);

        let size = fs::metadata(&target.full_path).map(|m| m.len()).unwrap_or(0);
        let item = DropItem::File {
            id: generate_token_hex(8),
            file_name: target.file_name,
            relative_path: target.relative_path,
            mime_type: "image/png".to_string(),
            size,
            sender: sender.to_string(),
            created_at: Utc::now().to_rfc3339(),
        };
        self.register_uploaded_items(vec![item.clone()], &generate_token_hex(6))?;
        Ok(item)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HostSnapshot {
    pub pin: String,
    #[serde(skip_serializing)]
    pub pair_token: String,
    pub locked: bool,
    #[serde(rename = "inboxDir")]
    pub inbox_dir: String,
    pub port: u16,
    pub interfaces: Vec<NetworkInterfaceInfo>,
    pub devices: Vec<DeviceSummary>,
}

pub fn parse_cookie_value(cookie_header: &str, name: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                let raw = v.trim();
                let decoded = percent_encoding::percent_decode_str(raw)
                    .decode_utf8_lossy()
                    .into_owned();
                if !decoded.is_empty() {
                    return Some(decoded);
                }
            }
        }
    }
    None
}

fn strip_windows_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}
