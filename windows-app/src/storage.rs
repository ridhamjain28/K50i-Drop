use crate::models::{Config, DropItem};
use rand::Rng;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};

pub const MAX_HISTORY_ITEMS: usize = 120;
const CONFIG_FILE_NAME: &str = ".k50i-config.json";
const HISTORY_FILE_NAME: &str = ".k50i-history.json";

#[derive(Debug, Clone)]
pub struct UniqueTarget {
    pub full_path: PathBuf,
    pub relative_path: String,
    pub file_name: String,
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(val) = std::env::var("K50I_DATA_DIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn default_inbox_dir() -> PathBuf {
    if let Ok(val) = std::env::var("K50I_INBOX_DIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home).join("Downloads").join("K50i-Drop");
    }
    PathBuf::from("Downloads").join("K50i-Drop")
}

pub fn generate_pin() -> String {
    let mut rng = rand::thread_rng();
    let num: u32 = rng.gen_range(100_000..=999_999);
    num.to_string()
}

pub fn generate_token_hex(num_bytes: usize) -> String {
    let mut rng = rand::thread_rng();
    let mut bytes = vec![0u8; num_bytes];
    rng.fill(&mut bytes[..]);
    let mut out = String::with_capacity(num_bytes * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn write_file_atomic(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("k50i"),
        generate_token_hex(4)
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, content.as_bytes())?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

pub fn load_or_init_config(data_dir: &Path) -> io::Result<Config> {
    fs::create_dir_all(data_dir)?;
    let cfg_path = data_dir.join(CONFIG_FILE_NAME);
    let mut loaded: Option<Config> = None;

    if cfg_path.exists() {
        if let Ok(raw) = fs::read_to_string(&cfg_path) {
            if let Ok(parsed) = serde_json::from_str::<Config>(&raw) {
                loaded = Some(parsed);
            }
        }
    }

    let mut dirty = false;
    let mut cfg = match loaded {
        Some(c) => c,
        None => {
            dirty = true;
            Config {
                pin: generate_pin(),
                pair_token: generate_token_hex(16),
                inbox_dir: default_inbox_dir().to_string_lossy().into_owned(),
                locked: false,
                devices: HashMap::new(),
            }
        }
    };

    if cfg.pin.trim().is_empty() {
        cfg.pin = generate_pin();
        dirty = true;
    }
    if cfg.pair_token.trim().is_empty() {
        cfg.pair_token = generate_token_hex(16);
        dirty = true;
    }
    if cfg.inbox_dir.trim().is_empty() {
        cfg.inbox_dir = default_inbox_dir().to_string_lossy().into_owned();
        dirty = true;
    }

    fs::create_dir_all(&cfg.inbox_dir)?;
    if dirty {
        save_config(data_dir, &cfg)?;
    }
    Ok(cfg)
}

pub fn save_config(data_dir: &Path, cfg: &Config) -> io::Result<()> {
    let cfg_path = data_dir.join(CONFIG_FILE_NAME);
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_file_atomic(&cfg_path, &json)
}

pub fn load_history(data_dir: &Path) -> Vec<DropItem> {
    let hist_path = data_dir.join(HISTORY_FILE_NAME);
    if !hist_path.exists() {
        return Vec::new();
    }
    fs::read_to_string(&hist_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<DropItem>>(&raw).ok())
        .map(|mut items| {
            items.truncate(MAX_HISTORY_ITEMS);
            items
        })
        .unwrap_or_default()
}

pub fn save_history(data_dir: &Path, items: &[DropItem]) -> io::Result<()> {
    let hist_path = data_dir.join(HISTORY_FILE_NAME);
    let capped = &items[..items.len().min(MAX_HISTORY_ITEMS)];
    let json = serde_json::to_string_pretty(capped)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_file_atomic(&hist_path, &json)
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn sanitize_segment(seg: &str) -> Option<String> {
    let trimmed = seg.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    let cleaned: String = trimmed
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\0'..='\x1f' => '_',
            _ => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return None;
    }
    let stem = cleaned.split('.').next().unwrap_or(&cleaned);
    if is_windows_reserved_stem(stem) {
        Some(format!("_{}", cleaned))
    } else {
        Some(cleaned)
    }
}

/// Sanitizes an incoming client file/relative path against traversal and invalid Windows chars.
pub fn sanitize_relative_path(rel_path: Option<&str>, fallback: &str) -> Vec<String> {
    let raw = rel_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback);
    let normalized = raw.replace('\\', "/");
    let segments: Vec<String> = normalized
        .split('/')
        .filter_map(sanitize_segment)
        .collect();
    if segments.is_empty() {
        vec!["file".to_string()]
    } else {
        segments
    }
}

/// Atomically creates a uniquely named destination file under `base_dir` while blocking path traversal.
pub fn allocate_unique_file(
    base_dir: &Path,
    segments: &[String],
) -> io::Result<(UniqueTarget, fs::File)> {
    if segments.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Empty path segments"));
    }
    fs::create_dir_all(base_dir)?;
    let resolved_base = fs::canonicalize(base_dir)?;

    let (dir_segments, filename) = segments.split_at(segments.len() - 1);
    let filename = &filename[0];

    let mut target_dir = resolved_base.clone();
    for seg in dir_segments {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(['/', '\\', ':', '\0']) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid directory segment"));
        }
        target_dir.push(seg);
    }

    fs::create_dir_all(&target_dir)?;
    let canonical_target_dir = fs::canonicalize(&target_dir)?;
    if !canonical_target_dir.starts_with(&resolved_base) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Invalid destination path",
        ));
    }

    let path_obj = Path::new(filename);
    let ext = path_obj
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e))
        .unwrap_or_default();
    let stem = path_obj
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("file");

    let mut counter: u32 = 0;
    loop {
        let candidate_name = if counter == 0 {
            filename.clone()
        } else {
            format!("{} ({}){}", stem, counter, ext)
        };
        let candidate_path = canonical_target_dir.join(&candidate_name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate_path)
        {
            Ok(file) => {
                let rel = candidate_path
                    .strip_prefix(&resolved_base)
                    .map_err(|_| io::Error::new(io::ErrorKind::PermissionDenied, "Path escape"))?;
                let rel_str = rel
                    .components()
                    .filter_map(|c| match c {
                        Component::Normal(s) => s.to_str(),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                return Ok((
                    UniqueTarget {
                        full_path: candidate_path,
                        relative_path: rel_str,
                        file_name: candidate_name,
                    },
                    file,
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                counter = counter.saturating_add(1);
                if counter > 100_000 {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "Too many colliding files",
                    ));
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// Safely resolves a stored `relativePath` inside `base_dir` for reading or deletion.
pub fn resolve_safe_inbox_file(base_dir: &Path, relative_path: &str) -> Option<PathBuf> {
    let resolved_base = fs::canonicalize(base_dir).ok()?;
    let normalized = relative_path.replace('\\', "/");
    let mut full = resolved_base.clone();
    for seg in normalized.split('/') {
        let trimmed = seg.trim();
        if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.contains(':') {
            return None;
        }
        full.push(trimmed);
    }
    let canonical = fs::canonicalize(&full).ok()?;
    if canonical != resolved_base && canonical.starts_with(&resolved_base) && canonical.is_file() {
        Some(canonical)
    } else {
        None
    }
}

pub fn guess_mime_type(file_name: &str, provided: Option<&str>) -> String {
    if let Some(p) = provided {
        let trimmed = p.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("application/octet-stream") {
            return trimmed.to_string();
        }
    }
    mime_guess::from_path(file_name)
        .first_or_octet_stream()
        .essence_str()
        .to_string()
}

pub fn detect_device_label(user_agent: Option<&str>, explicit_name: Option<&str>) -> String {
    if let Some(explicit) = explicit_name {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(48).collect();
        }
    }
    let ua = user_agent.unwrap_or("").to_ascii_lowercase();
    if ua.contains("22041216i") || ua.contains("redmi") || ua.contains("k50i") {
        return "Redmi K50i".to_string();
    }
    if ua.contains("android") {
        return "Android Phone".to_string();
    }
    if ua.contains("iphone") || ua.contains("ipad") {
        return "iOS Device".to_string();
    }
    if ua.contains("windows") {
        return "Windows PC".to_string();
    }
    if ua.contains("macintosh") {
        return "Mac".to_string();
    }
    "Paired Device".to_string()
}

pub fn is_url(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    (lower.starts_with("http://") && trimmed.len() > 7)
        || (lower.starts_with("https://") && trimmed.len() > 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_traversal_and_invalid_chars() {
        assert_eq!(
            sanitize_relative_path(Some("../../nested/hello.txt"), "unnamed"),
            vec!["nested", "hello.txt"]
        );
        assert_eq!(
            sanitize_relative_path(Some("..\\..\\secret\\a:b*.txt"), "unnamed"),
            vec!["secret", "a_b_.txt"]
        );
        assert_eq!(
            sanitize_relative_path(Some("../../.."), "fallback.bin"),
            vec!["file"]
        );
        assert_eq!(
            sanitize_relative_path(Some("CON.txt"), "unnamed"),
            vec!["_CON.txt"]
        );
    }

    #[test]
    fn url_detection_matches_protocol() {
        assert!(is_url("https://github.com/ridhamjain28/K50i-Drop"));
        assert!(is_url("HTTP://10.10.0.1:3456/pair?t=abc"));
        assert!(!is_url("https://example.com two words"));
        assert!(!is_url("hello world"));
        assert!(!is_url("https://"));
    }

    #[test]
    fn unique_file_allocation_avoids_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let segs = sanitize_relative_path(Some("nested/photo.jpg"), "unnamed");
        let (t1, _) = allocate_unique_file(dir.path(), &segs).unwrap();
        let (t2, _) = allocate_unique_file(dir.path(), &segs).unwrap();
        assert_eq!(t1.file_name, "photo.jpg");
        assert_eq!(t1.relative_path, "nested/photo.jpg");
        assert_eq!(t2.file_name, "photo (1).jpg");
        assert_eq!(t2.relative_path, "nested/photo (1).jpg");
    }
}
