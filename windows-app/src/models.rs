use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Persistent host configuration stored in `.k50i-config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub pin: String,
    #[serde(rename = "pairToken")]
    pub pair_token: String,
    #[serde(rename = "inboxDir")]
    pub inbox_dir: String,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub devices: HashMap<String, DeviceRecord>,
}

/// Paired device record persisted inside `Config.devices` keyed by bearer token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub id: String,
    pub name: String,
    #[serde(rename = "userAgent", default)]
    pub user_agent: String,
    #[serde(rename = "pairedAt", default)]
    pub paired_at: String,
    #[serde(rename = "lastSeen", default)]
    pub last_seen: String,
}

/// Public device identity exposed in auth status & pairing responses.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublicDevice {
    pub id: String,
    pub name: String,
}

/// Paired device metadata shown in host info.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: String,
    #[serde(rename = "pairedAt")]
    pub paired_at: String,
    #[serde(rename = "lastSeen")]
    pub last_seen: String,
}

/// Shared feed item persisted in `.k50i-history.json` and synced over WS.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind")]
pub enum DropItem {
    #[serde(rename = "file")]
    File {
        id: String,
        #[serde(rename = "fileName")]
        file_name: String,
        #[serde(rename = "relativePath")]
        relative_path: String,
        #[serde(rename = "mimeType")]
        mime_type: String,
        size: u64,
        sender: String,
        #[serde(rename = "createdAt")]
        created_at: String,
    },
    #[serde(rename = "text")]
    Text {
        id: String,
        text: String,
        #[serde(rename = "isUrl")]
        is_url: bool,
        sender: String,
        #[serde(rename = "createdAt")]
        created_at: String,
    },
}

impl DropItem {
    pub fn id(&self) -> &str {
        match self {
            DropItem::File { id, .. } | DropItem::Text { id, .. } => id,
        }
    }

    pub fn sender(&self) -> &str {
        match self {
            DropItem::File { sender, .. } | DropItem::Text { sender, .. } => sender,
        }
    }

    pub fn created_at(&self) -> &str {
        match self {
            DropItem::File { created_at, .. } | DropItem::Text { created_at, .. } => created_at,
        }
    }

    pub fn is_file(&self) -> bool {
        matches!(self, DropItem::File { .. })
    }

    pub fn is_text(&self) -> bool {
        matches!(self, DropItem::Text { .. })
    }

    pub fn is_media(&self) -> bool {
        match self {
            DropItem::File { mime_type, .. } => {
                let lower = mime_type.to_ascii_lowercase();
                lower.starts_with("image/") || lower.starts_with("video/")
            }
            DropItem::Text { .. } => false,
        }
    }

    pub fn is_image(&self) -> bool {
        match self {
            DropItem::File { mime_type, .. } => mime_type.to_ascii_lowercase().starts_with("image/"),
            DropItem::Text { .. } => false,
        }
    }
}

/// Active WebSocket/desktop presence entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceEntry {
    pub id: String,
    pub label: String,
    #[serde(rename = "isHost")]
    pub is_host: bool,
}

/// Real-time upload progress event broadcast over `/ws` and shown in the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadProgress {
    #[serde(rename = "uploadId")]
    pub upload_id: String,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(rename = "receivedBytes")]
    pub received_bytes: u64,
    #[serde(rename = "totalBytes")]
    pub total_bytes: u64,
    pub sender: String,
}

/// Real-time WebSocket envelope (`{"type": ..., "payload": ...}`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsEnvelope<T> {
    #[serde(rename = "type")]
    pub event_type: String,
    pub payload: T,
}

/// Local network interface entry shown in the PC Setup & QR panel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub ip: String,
    pub kind: String,
    pub priority: u8,
    pub url: String,
    #[serde(rename = "pairUrl")]
    pub pair_url: String,
}

/// Resolved request authentication context.
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub authenticated: bool,
    pub is_host: bool,
    pub device: Option<DeviceRecord>,
    pub token: Option<String>,
}
