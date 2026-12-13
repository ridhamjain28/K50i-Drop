use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use sysinfo::{Networks, System};

const ISLAND_FILE_NAME: &str = ".k50i-island.json";
const MAX_CLIPBOARD_HISTORY: usize = 25;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum IslandStyle {
    #[default]
    Notch,
    Pill,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IslandPersistentData {
    #[serde(default)]
    pub style: IslandStyle,
    #[serde(default = "default_true")]
    pub island_visible: bool,
    #[serde(default = "default_true")]
    pub edge_bar_visible: bool,
    #[serde(default)]
    pub quick_note: String,
    #[serde(default)]
    pub todos: Vec<TodoItem>,
    #[serde(default = "default_focus_mins")]
    pub focus_minutes: u32,
    #[serde(default = "default_break_mins")]
    pub break_minutes: u32,
}

fn default_true() -> bool {
    true
}
fn default_focus_mins() -> u32 {
    25
}
fn default_break_mins() -> u32 {
    5
}

impl Default for IslandPersistentData {
    fn default() -> Self {
        Self {
            style: IslandStyle::Notch,
            island_visible: true,
            edge_bar_visible: true,
            quick_note: String::new(),
            todos: Vec::new(),
            focus_minutes: 25,
            break_minutes: 5,
        }
    }
}

pub fn load_island_data(data_dir: &Path) -> IslandPersistentData {
    let path = data_dir.join(ISLAND_FILE_NAME);
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<IslandPersistentData>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_island_data(data_dir: &Path, data: &IslandPersistentData) {
    let path: PathBuf = data_dir.join(ISLAND_FILE_NAME);
    if let Ok(json) = serde_json::to_string_pretty(data) {
        let _ = fs::write(path, json);
    }
}

#[derive(Debug, Clone, Default)]
pub struct SystemMetrics {
    pub cpu_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: f32,
    pub net_rx_kbps: f64,
    pub net_tx_kbps: f64,
}

#[derive(Debug, Clone)]
pub struct ClipboardEntry {
    pub text: String,
    pub captured_at: DateTime<Local>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroMode {
    Focus,
    Break,
}

#[derive(Debug, Clone)]
pub struct PomodoroState {
    pub mode: PomodoroMode,
    pub running: bool,
    pub remaining_secs: u32,
    pub focus_secs: u32,
    pub break_secs: u32,
    pub completed_sessions: u32,
    last_tick: Option<Instant>,
}

impl PomodoroState {
    pub fn new(focus_minutes: u32, break_minutes: u32) -> Self {
        let focus_secs = focus_minutes.max(1) * 60;
        let break_secs = break_minutes.max(1) * 60;
        Self {
            mode: PomodoroMode::Focus,
            running: false,
            remaining_secs: focus_secs,
            focus_secs,
            break_secs,
            completed_sessions: 0,
            last_tick: None,
        }
    }

    pub fn toggle_run(&mut self) {
        self.running = !self.running;
        self.last_tick = if self.running { Some(Instant::now()) } else { None };
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.last_tick = None;
        self.remaining_secs = match self.mode {
            PomodoroMode::Focus => self.focus_secs,
            PomodoroMode::Break => self.break_secs,
        };
    }

    pub fn switch_mode(&mut self, mode: PomodoroMode) {
        self.mode = mode;
        self.reset();
    }

    /// Advances timer; returns `Some(finished_mode)` if a countdown just reached zero.
    pub fn tick(&mut self) -> Option<PomodoroMode> {
        if !self.running {
            self.last_tick = None;
            return None;
        }
        let now = Instant::now();
        let Some(prev) = self.last_tick else {
            self.last_tick = Some(now);
            return None;
        };
        let elapsed = now.duration_since(prev).as_secs() as u32;
        if elapsed == 0 {
            return None;
        }
        self.last_tick = Some(prev + Duration::from_secs(u64::from(elapsed)));
        if elapsed >= self.remaining_secs {
            let finished = self.mode;
            if finished == PomodoroMode::Focus {
                self.completed_sessions += 1;
                self.mode = PomodoroMode::Break;
                self.remaining_secs = self.break_secs;
            } else {
                self.mode = PomodoroMode::Focus;
                self.remaining_secs = self.focus_secs;
            }
            self.running = false;
            self.last_tick = None;
            Some(finished)
        } else {
            self.remaining_secs -= elapsed;
            None
        }
    }

    pub fn formatted_remaining(&self) -> String {
        let m = self.remaining_secs / 60;
        let s = self.remaining_secs % 60;
        format!("{:02}:{:02}", m, s)
    }

    pub fn progress_fraction(&self) -> f32 {
        let total = match self.mode {
            PomodoroMode::Focus => self.focus_secs,
            PomodoroMode::Break => self.break_secs,
        }
        .max(1);
        1.0 - (self.remaining_secs as f32 / total as f32)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MediaAction {
    PlayPause,
    NextTrack,
    PrevTrack,
    VolumeUp,
    VolumeDown,
    VolumeMute,
}

#[derive(Debug, Clone)]
pub struct VolumeHudEvent {
    pub label: String,
    pub until: Instant,
}

pub struct SystemHudMonitor {
    pub metrics: Arc<RwLock<SystemMetrics>>,
    pub clipboard_history: Arc<Mutex<Vec<ClipboardEntry>>>,
}

impl SystemHudMonitor {
    pub fn start(wake_cb: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let metrics = Arc::new(RwLock::new(SystemMetrics::default()));
        let clipboard_history = Arc::new(Mutex::new(Vec::<ClipboardEntry>::new()));

        let metrics_bg = Arc::clone(&metrics);
        let wake_sys = wake_cb.clone();
        std::thread::Builder::new()
            .name("k50i-sysinfo".to_string())
            .spawn(move || {
                let mut sys = System::new_all();
                let mut networks = Networks::new_with_refreshed_list();
                let mut last_net = Instant::now();

                loop {
                    std::thread::sleep(Duration::from_millis(1100));
                    sys.refresh_cpu_usage();
                    sys.refresh_memory();
                    networks.refresh(true);

                    let elapsed = last_net.elapsed().as_secs_f64().max(0.2);
                    last_net = Instant::now();

                    let mut rx_bytes: u64 = 0;
                    let mut tx_bytes: u64 = 0;
                    for (_name, data) in &networks {
                        rx_bytes = rx_bytes.saturating_add(data.received());
                        tx_bytes = tx_bytes.saturating_add(data.transmitted());
                    }

                    let total_mem = sys.total_memory() as f64;
                    let used_mem = sys.used_memory() as f64;
                    let gib = 1024.0 * 1024.0 * 1024.0;
                    let ram_pct = if total_mem > 0.0 {
                        ((used_mem / total_mem) * 100.0) as f32
                    } else {
                        0.0
                    };

                    if let Ok(mut guard) = metrics_bg.write() {
                        *guard = SystemMetrics {
                            cpu_percent: sys.global_cpu_usage(),
                            ram_used_gb: (used_mem / gib) as f32,
                            ram_total_gb: (total_mem / gib) as f32,
                            ram_percent: ram_pct,
                            net_rx_kbps: (rx_bytes as f64 / 1024.0) / elapsed,
                            net_tx_kbps: (tx_bytes as f64 / 1024.0) / elapsed,
                        };
                    }
                    if let Some(cb) = &wake_sys {
                        cb();
                    }
                }
            })
            .ok();

        let clip_bg = Arc::clone(&clipboard_history);
        let wake_clip = wake_cb;
        std::thread::Builder::new()
            .name("k50i-clipboard".to_string())
            .spawn(move || {
                let mut clipboard = arboard::Clipboard::new().ok();
                let mut last_seen = String::new();
                loop {
                    std::thread::sleep(Duration::from_millis(850));
                    let Some(cb) = clipboard.as_mut() else {
                        clipboard = arboard::Clipboard::new().ok();
                        continue;
                    };
                    if let Ok(text) = cb.get_text() {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() && trimmed != last_seen {
                            last_seen = trimmed.to_string();
                            let entry = ClipboardEntry {
                                text: last_seen.clone(),
                                captured_at: Local::now(),
                            };
                            if let Ok(mut list) = clip_bg.lock() {
                                list.retain(|e| e.text != last_seen);
                                list.insert(0, entry);
                                list.truncate(MAX_CLIPBOARD_HISTORY);
                            }
                            if let Some(cb) = &wake_clip {
                                cb();
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            metrics,
            clipboard_history,
        }
    }

    pub fn push_clipboard_entry(&self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Ok(mut list) = self.clipboard_history.lock() {
            list.retain(|e| e.text != trimmed);
            list.insert(
                0,
                ClipboardEntry {
                    text: trimmed.to_string(),
                    captured_at: Local::now(),
                },
            );
            list.truncate(MAX_CLIPBOARD_HISTORY);
        }
    }
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text.to_string()).map_err(|e| e.to_string())
}

pub fn send_media_action(action: MediaAction) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_VOLUME_DOWN,
            VK_VOLUME_MUTE, VK_VOLUME_UP,
        };

        let vk = match action {
            MediaAction::PlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaAction::NextTrack => VK_MEDIA_NEXT_TRACK,
            MediaAction::PrevTrack => VK_MEDIA_PREV_TRACK,
            MediaAction::VolumeUp => VK_VOLUME_UP,
            MediaAction::VolumeDown => VK_VOLUME_DOWN,
            MediaAction::VolumeMute => VK_VOLUME_MUTE,
        };

        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: 0,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];

        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = action;
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ScreenBounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl ScreenBounds {
    pub fn width(self) -> f32 {
        (self.right - self.left).max(320.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(240.0)
    }
}

/// Returns primary monitor usable work area (excluding taskbar) in egui logical points.
pub fn primary_work_area(pixels_per_point: f32) -> ScreenBounds {
    let ppp = pixels_per_point.max(0.5);
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETWORKAREA,
        };
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                &mut rect as *mut RECT as *mut core::ffi::c_void,
                0,
            )
        };
        if ok != 0 {
            return ScreenBounds {
                left: rect.left as f32 / ppp,
                top: rect.top as f32 / ppp,
                right: rect.right as f32 / ppp,
                bottom: rect.bottom as f32 / ppp,
            };
        }
    }
    ScreenBounds {
        left: 0.0,
        top: 0.0,
        right: 1920.0 / ppp,
        bottom: 1040.0 / ppp,
    }
}

/// Returns full primary monitor bounds (including top edge y=0 for Notch style) in logical points.
pub fn primary_monitor_bounds(pixels_per_point: f32) -> ScreenBounds {
    let ppp = pixels_per_point.max(0.5);
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
        };
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        if w > 0 && h > 0 {
            return ScreenBounds {
                left: 0.0,
                top: 0.0,
                right: w as f32 / ppp,
                bottom: h as f32 / ppp,
            };
        }
    }
    primary_work_area(ppp)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionClipMode {
    TopNotch(i32),
    AllCorners(i32),
    LeftRoundedOnly(i32),
}

/// Applies a crisp Win32 `SetWindowRgn` clip to a borderless window owned by this process
/// so pixels outside rounded corners are genuinely transparent with zero black edges.
pub fn apply_window_region_clip(title: &str, width_px: i32, height_px: i32, mode: RegionClipMode) {
    apply_window_rect_clip(title, 0, 0, width_px, height_px, mode);
}

/// Applies a Win32 `SetWindowRgn` rounded clip to an arbitrary sub-rectangle `(x1, y1, x2, y2)`
/// in physical pixels relative to the window's top-left corner.
pub fn apply_window_rect_clip(
    title: &str,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    mode: RegionClipMode,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
        use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
        };

        struct SearchCtx {
            pid: u32,
            target: Vec<u16>,
            found: HWND,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam as *mut SearchCtx);
            let mut wp: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut wp);
            if wp != ctx.pid {
                return 1;
            }
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len > 0 && &buf[..len as usize] == ctx.target.as_slice() {
                ctx.found = hwnd;
                return 0;
            }
            1
        }

        let target_utf16: Vec<u16> = title.encode_utf16().collect();
        let mut ctx = SearchCtx {
            pid: unsafe { GetCurrentProcessId() },
            target: target_utf16,
            found: core::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(Some(enum_proc), &mut ctx as *mut SearchCtx as LPARAM);
        }
        if ctx.found.is_null() {
            return;
        }

        let left = x1;
        let top = y1;
        let right = x2.max(left + 2);
        let bottom = y2.max(top + 2);
        let rgn = unsafe {
            match mode {
                RegionClipMode::TopNotch(r) => {
                    let d = r * 2;
                    CreateRoundRectRgn(left, top - r, right + 1, bottom + 1, d, d)
                }
                RegionClipMode::AllCorners(r) => {
                    let d = r * 2;
                    CreateRoundRectRgn(left, top, right + 1, bottom + 1, d, d)
                }
                RegionClipMode::LeftRoundedOnly(r) => {
                    let d = r * 2;
                    CreateRoundRectRgn(left, top, right + r + 1, bottom + 1, d, d)
                }
            }
        };
        if !rgn.is_null() {
            unsafe {
                SetWindowRgn(ctx.found, rgn, 1);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, x1, y1, x2, y2, mode);
    }
}
