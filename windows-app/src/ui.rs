use crate::models::{DropItem, NetworkInterfaceInfo, UploadProgress};
use crate::server::{open_folder_in_explorer, open_path_or_url};
use crate::state::AppState;
use crate::storage::{generate_token_hex, resolve_safe_inbox_file};
use crate::system_hud::{
    apply_window_rect_clip, apply_window_region_clip, copy_text_to_clipboard, load_island_data,
    primary_monitor_bounds, primary_work_area, save_island_data, send_media_action,
    IslandPersistentData, IslandStyle, MediaAction, PomodoroMode, PomodoroState, RegionClipMode,
    SystemHudMonitor, TodoItem, VolumeHudEvent,
};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local};
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, TextureHandle, TextureOptions, Ui,
    Vec2, ViewportBuilder, ViewportClass, ViewportCommand, ViewportId,
};
use qrcode::{EcLevel, QrCode};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Strictly monochrome palette (#000000 / #0A0A0A / #141414 / #262626 / #FFFFFF / #8E8E93)
const BG_PURE: Color32 = Color32::from_rgb(0, 0, 0);
const BG_PANEL: Color32 = Color32::from_rgb(10, 10, 10);
const BG_CARD: Color32 = Color32::from_rgb(20, 20, 20);
const BG_ELEVATED: Color32 = Color32::from_rgb(26, 26, 26);
const BG_INPUT: Color32 = Color32::from_rgb(14, 14, 14);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 38, 38);
const BORDER_STRONG: Color32 = Color32::from_rgb(64, 64, 68);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(255, 255, 255);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 170);
const TEXT_MUTED: Color32 = Color32::from_rgb(142, 142, 147);
const CTA_BG: Color32 = Color32::from_rgb(255, 255, 255);
const CTA_FG: Color32 = Color32::from_rgb(0, 0, 0);
const DOT_ONLINE: Color32 = Color32::from_rgb(52, 199, 89);
const DANGER_BG: Color32 = Color32::from_rgb(30, 16, 16);
const DANGER_BORDER: Color32 = Color32::from_rgb(72, 32, 32);
const DANGER_FG: Color32 = Color32::from_rgb(255, 118, 118);

const EDGE_COLLAPSED_SIZE: Vec2 = Vec2::new(28.0, 168.0);
const EDGE_EXPANDED_SIZE: Vec2 = Vec2::new(260.0, 224.0);
const ISLAND_COLLAPSED_SIZE: Vec2 = Vec2::new(324.0, 34.0);
const ISLAND_EXPANDED_SIZE: Vec2 = Vec2::new(620.0, 356.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeedFilter {
    All,
    Files,
    Media,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IslandTab {
    Home,
    Phone,
    Stats,
    Clipboard,
    Timer,
    Notes,
}

#[derive(Clone)]
enum ThumbStatus {
    Loading,
    Ready(ColorImage),
    Failed,
}

struct ToastBanner {
    text: String,
    is_error: bool,
    expires_at: Instant,
}

struct EdgeBarState {
    is_uploading: bool,
    status_title: String,
    status_subtitle: String,
    status_kind: EdgeIconKind,
    reset_at: Option<Instant>,
    hover_leave_at: Option<Instant>,
    window_expanded: bool,
    last_clip: Option<(i32, i32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeIconKind {
    ArrowUp,
    Busy,
    Done,
    Error,
}

impl Default for EdgeBarState {
    fn default() -> Self {
        Self {
            is_uploading: false,
            status_title: "Drop to Send to K50i".to_string(),
            status_subtitle: "Release files or folders here".to_string(),
            status_kind: EdgeIconKind::ArrowUp,
            reset_at: None,
            hover_leave_at: None,
            window_expanded: false,
            last_clip: None,
        }
    }
}

struct IslandState {
    persistent: IslandPersistentData,
    pomodoro: PomodoroState,
    active_tab: IslandTab,
    pinned_open: bool,
    show_qr_code: bool,
    hover_leave_at: Option<Instant>,
    window_expanded: bool,
    last_style: IslandStyle,
    new_todo_text: String,
    volume_hud: Option<VolumeHudEvent>,
    qr_cache: Option<(String, TextureHandle)>,
    last_clip: Option<(i32, i32, i32, i32, u8)>,
}

struct SharedUiState {
    app: Arc<AppState>,
    hud: SystemHudMonitor,
    toast: Mutex<Option<ToastBanner>>,
    edge_bar: Mutex<EdgeBarState>,
    island: Mutex<IslandState>,
    thumb_raw: Mutex<HashMap<String, ThumbStatus>>,
    thumb_textures: Mutex<HashMap<String, TextureHandle>>,
    server_error: Mutex<Option<String>>,
}

impl SharedUiState {
    fn notify(&self, text: impl Into<String>, is_error: bool) {
        if let Ok(mut guard) = self.toast.lock() {
            *guard = Some(ToastBanner {
                text: text.into(),
                is_error,
                expires_at: Instant::now() + Duration::from_secs(3),
            });
        }
        self.app.trigger_repaint();
    }

    fn save_island(&self, data: &IslandPersistentData) {
        save_island_data(&self.app.data_dir, data);
    }

    fn spawn_ingest_paths(self: &Arc<Self>, paths: Vec<PathBuf>, from_edge_bar: bool) {
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        let first_name = paths[0]
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();

        if from_edge_bar {
            if let Ok(mut eb) = self.edge_bar.lock() {
                eb.is_uploading = true;
                eb.status_kind = EdgeIconKind::Busy;
                eb.status_title =
                    format!("Sending {} item{}...", count, if count == 1 { "" } else { "s" });
                eb.status_subtitle = first_name;
                eb.reset_at = None;
            }
        }

        let shared = Arc::clone(self);
        std::thread::spawn(move || {
            let result = shared.app.ingest_local_paths(paths, "Windows PC");
            match result {
                Ok(items) => {
                    let n = items.len();
                    shared.notify(
                        format!("Sent {} file{} to K50i Feed", n, if n == 1 { "" } else { "s" }),
                        false,
                    );
                    if from_edge_bar {
                        if let Ok(mut eb) = shared.edge_bar.lock() {
                            eb.is_uploading = false;
                            eb.status_kind = EdgeIconKind::Done;
                            eb.status_title = "Sent to Redmi K50i".to_string();
                            eb.status_subtitle =
                                format!("{} file{} synced", n, if n == 1 { "" } else { "s" });
                            eb.reset_at = Some(Instant::now() + Duration::from_millis(1600));
                        }
                    }
                }
                Err(err) => {
                    shared.notify(format!("Send failed: {}", err), true);
                    if from_edge_bar {
                        if let Ok(mut eb) = shared.edge_bar.lock() {
                            eb.is_uploading = false;
                            eb.status_kind = EdgeIconKind::Error;
                            eb.status_title = "Send failed".to_string();
                            eb.status_subtitle = err;
                            eb.reset_at = Some(Instant::now() + Duration::from_millis(2000));
                        }
                    }
                }
            }
            shared.app.trigger_repaint();
        });
    }
}

pub struct K50iDesktopApp {
    shared: Arc<SharedUiState>,
    selected_iface_idx: usize,
    cached_interfaces: Vec<NetworkInterfaceInfo>,
    last_iface_scan: Instant,
    qr_cache: Option<(String, TextureHandle)>,
    show_host_panel: bool,
    inbox_input: String,
    inbox_dirty: bool,
    quick_text: String,
    feed_filter: FeedFilter,
    confirm_delete_id: Option<String>,
    edge_viewport_id: ViewportId,
    island_viewport_id: ViewportId,
    theme_applied: bool,
}

impl K50iDesktopApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        app_state: Arc<AppState>,
        server_error: Option<String>,
    ) -> Self {
        apply_monochrome_theme(&cc.egui_ctx);

        let ctx_for_repaint = cc.egui_ctx.clone();
        let wake_cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            ctx_for_repaint.request_repaint();
        });
        app_state.set_repaint_callback(Arc::clone(&wake_cb));
        app_state.set_desktop_host_online(true);

        let persistent = load_island_data(&app_state.data_dir);
        let pomodoro = PomodoroState::new(persistent.focus_minutes, persistent.break_minutes);
        let snap = app_state.host_snapshot();
        let hud = SystemHudMonitor::start(Some(wake_cb));

        let shared = Arc::new(SharedUiState {
            app: app_state,
            hud,
            toast: Mutex::new(None),
            edge_bar: Mutex::new(EdgeBarState::default()),
            island: Mutex::new(IslandState {
                last_style: persistent.style,
                persistent,
                pomodoro,
                active_tab: IslandTab::Home,
                pinned_open: false,
                show_qr_code: false,
                hover_leave_at: None,
                window_expanded: false,
                new_todo_text: String::new(),
                volume_hud: None,
                qr_cache: None,
                last_clip: None,
            }),
            thumb_raw: Mutex::new(HashMap::new()),
            thumb_textures: Mutex::new(HashMap::new()),
            server_error: Mutex::new(server_error),
        });

        Self {
            shared,
            selected_iface_idx: 0,
            cached_interfaces: snap.interfaces,
            last_iface_scan: Instant::now(),
            qr_cache: None,
            show_host_panel: true,
            inbox_input: snap.inbox_dir,
            inbox_dirty: false,
            quick_text: String::new(),
            feed_filter: FeedFilter::All,
            confirm_delete_id: None,
            edge_viewport_id: ViewportId::from_hash_of("k50i_edge_drop_bar"),
            island_viewport_id: ViewportId::from_hash_of("k50i_dynamic_island"),
            theme_applied: true,
        }
    }

    fn refresh_interfaces(&mut self) {
        let snap = self.shared.app.host_snapshot();
        self.cached_interfaces = snap.interfaces;
        self.last_iface_scan = Instant::now();
        if self.selected_iface_idx >= self.cached_interfaces.len() {
            self.selected_iface_idx = 0;
        }
    }

    fn ensure_qr_texture(&mut self, ctx: &egui::Context, pair_url: &str) -> Option<TextureHandle> {
        if let Some((cached_url, tex)) = &self.qr_cache {
            if cached_url == pair_url {
                return Some(tex.clone());
            }
        }
        let tex = build_qr_texture(ctx, "k50i_qr_code", pair_url)?;
        self.qr_cache = Some((pair_url.to_string(), tex.clone()));
        Some(tex)
    }

    fn handle_paste_shortcut(&mut self, ctx: &egui::Context) {
        let paste_pressed = ctx.input(|i| {
            (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(Key::V)
        });
        if !paste_pressed {
            return;
        }
        let any_text_focused = ctx.memory(|m| m.focused().is_some());
        self.trigger_clipboard_paste(!any_text_focused);
    }

    fn trigger_clipboard_paste(&self, allow_text_fallback: bool) {
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let Ok(mut cb) = arboard::Clipboard::new() else {
                shared.notify("Clipboard unavailable", true);
                return;
            };
            if let Ok(img) = cb.get_image() {
                match shared.app.ingest_clipboard_image(
                    img.bytes.as_ref(),
                    img.width,
                    img.height,
                    "Windows PC",
                ) {
                    Ok(item) => {
                        shared.notify(
                            format!("Sent clipboard screenshot ({})", item.id()),
                            false,
                        );
                    }
                    Err(err) => shared.notify(err, true),
                }
                return;
            }
            if allow_text_fallback {
                if let Ok(text) = cb.get_text() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        match shared.app.add_text_item(trimmed, "Windows PC") {
                            Ok(_) => shared.notify("Sent clipboard text to K50i", false),
                            Err(err) => shared.notify(err, true),
                        }
                    }
                }
            }
        });
    }

    fn render_secondary_viewports(&self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();
        let work = primary_work_area(ppp);
        let mon = primary_monitor_bounds(ppp);

        let (edge_visible, edge_expanded) = {
            let eb = self.shared.edge_bar.lock().unwrap();
            let isl = self.shared.island.lock().unwrap();
            (isl.persistent.edge_bar_visible, eb.window_expanded)
        };
        let (island_visible, island_style, island_expanded) = {
            let isl = self.shared.island.lock().unwrap();
            (
                isl.persistent.island_visible,
                isl.persistent.style,
                isl.window_expanded,
            )
        };

        if edge_visible {
            let edge_size = if edge_expanded {
                EDGE_EXPANDED_SIZE
            } else {
                EDGE_COLLAPSED_SIZE
            };
            let init_pos = Pos2::new(
                work.right - edge_size.x,
                work.top + (work.height() - edge_size.y) * 0.5,
            );
            let builder = ViewportBuilder::default()
                .with_title("K50i Edge Drop")
                .with_decorations(false)
                .with_always_on_top()
                .with_transparent(true)
                .with_resizable(false)
                .with_taskbar(false)
                .with_inner_size(edge_size)
                .with_position(init_pos);

            let shared_edge = Arc::clone(&self.shared);
            ctx.show_viewport_deferred(self.edge_viewport_id, builder, move |ectx, class| {
                if class == ViewportClass::Deferred {
                    render_edge_drop_bar(ectx, &shared_edge);
                }
            });
        }

        if island_visible {
            let island_size = if island_expanded {
                ISLAND_EXPANDED_SIZE
            } else {
                ISLAND_COLLAPSED_SIZE
            };
            let top_y = match island_style {
                IslandStyle::Notch => mon.top,
                IslandStyle::Pill => mon.top + 10.0,
            };
            let init_pos = Pos2::new(
                mon.left + (mon.width() - island_size.x) * 0.5,
                top_y,
            );
            let builder = ViewportBuilder::default()
                .with_title("K50i Dynamic Island")
                .with_decorations(false)
                .with_always_on_top()
                .with_transparent(true)
                .with_resizable(false)
                .with_taskbar(false)
                .with_inner_size(island_size)
                .with_position(init_pos);

            let shared_island = Arc::clone(&self.shared);
            ctx.show_viewport_deferred(self.island_viewport_id, builder, move |ictx, class| {
                if class == ViewportClass::Deferred {
                    render_dynamic_island(ictx, &shared_island);
                }
            });
        }
    }
}

impl eframe::App for K50iDesktopApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::TRANSPARENT.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shared.app.set_desktop_host_online(false);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            apply_monochrome_theme(ctx);
            self.theme_applied = true;
        }

        let finished_mode = {
            let mut island = self.shared.island.lock().unwrap();
            island.pomodoro.tick()
        };
        if let Some(mode) = finished_mode {
            let msg = match mode {
                PomodoroMode::Focus => "Focus session complete. Break ready.",
                PomodoroMode::Break => "Break complete. Ready for focus.",
            };
            self.shared.notify(msg, false);
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
            self.shared.spawn_ingest_paths(paths, false);
        }

        self.handle_paste_shortcut(ctx);

        if self.last_iface_scan.elapsed() > Duration::from_secs(10) {
            self.refresh_interfaces();
        }

        let snap = self.shared.app.host_snapshot();
        if !self.inbox_dirty && self.inbox_input != snap.inbox_dir {
            self.inbox_input = snap.inbox_dir.clone();
        }

        self.render_secondary_viewports(ctx);

        let keep_ticking = {
            let island = self.shared.island.lock().unwrap();
            island.pomodoro.running
        };
        if keep_ticking {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG_PURE).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                self.render_main_header(ui, &snap.port);
                ui.add_space(12.0);

                if let Ok(err_guard) = self.shared.server_error.lock() {
                    if let Some(err) = err_guard.as_ref() {
                        Frame::new()
                            .fill(DANGER_BG)
                            .stroke(Stroke::new(1.0_f32, DANGER_BORDER))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.colored_label(DANGER_FG, format!("Server warning: {}", err));
                            });
                        ui.add_space(10.0);
                    }
                }

                let avail_w = ui.available_width();
                let two_col = self.show_host_panel && avail_w >= 860.0;

                if two_col {
                    let total_h = ui.available_height();
                    let left_w = 400.0;
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(left_w, total_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("host_scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        self.render_host_panel(ctx, ui, &snap);
                                    });
                            },
                        );
                        ui.add_space(12.0);
                        let right_w = ui.available_width();
                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, total_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("feed_scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        self.render_transfer_and_feed(ctx, ui);
                                    });
                            },
                        );
                    });
                } else {
                    ScrollArea::vertical()
                        .id_salt("single_col_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.show_host_panel {
                                self.render_host_panel(ctx, ui, &snap);
                                ui.add_space(14.0);
                            }
                            self.render_transfer_and_feed(ctx, ui);
                        });
                }
            });

        self.render_toast_overlay(ctx);
    }
}

impl K50iDesktopApp {
    fn render_main_header(&mut self, ui: &mut Ui, port: &u16) {
        let presence = self.shared.app.get_presence();
        let remote_count = presence.iter().filter(|p| !p.is_host).count();

        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 6.0);
                paint_brand_badge(ui, 32.0);

                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("K50i Drop")
                            .size(16.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.horizontal(|ui| {
                        let dot_color = if remote_count > 0 {
                            DOT_ONLINE
                        } else {
                            TEXT_MUTED
                        };
                        paint_status_dot(ui, dot_color, 3.5);
                        ui.label(
                            RichText::new(format!("Listening on 0.0.0.0:{}", port))
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_btn(
                        ui,
                        if self.show_host_panel {
                            "Hide Setup"
                        } else {
                            "Setup & QR"
                        },
                    )
                    .clicked()
                    {
                        self.show_host_panel = !self.show_host_panel;
                    }

                    let (island_vis, island_style, edge_vis) = {
                        let isl = self.shared.island.lock().unwrap();
                        (
                            isl.persistent.island_visible,
                            isl.persistent.style,
                            isl.persistent.edge_bar_visible,
                        )
                    };

                    if secondary_btn(
                        ui,
                        if edge_vis { "Edge Bar: On" } else { "Edge Bar: Off" },
                    )
                    .clicked()
                    {
                        let mut isl = self.shared.island.lock().unwrap();
                        isl.persistent.edge_bar_visible = !isl.persistent.edge_bar_visible;
                        self.shared.save_island(&isl.persistent);
                    }

                    let style_lbl = match island_style {
                        IslandStyle::Notch => "Style: Notch",
                        IslandStyle::Pill => "Style: Pill",
                    };
                    if secondary_btn(ui, style_lbl).clicked() {
                        let mut isl = self.shared.island.lock().unwrap();
                        isl.persistent.style = match isl.persistent.style {
                            IslandStyle::Notch => IslandStyle::Pill,
                            IslandStyle::Pill => IslandStyle::Notch,
                        };
                        self.shared.save_island(&isl.persistent);
                    }

                    if secondary_btn(
                        ui,
                        if island_vis { "Island: On" } else { "Island: Off" },
                    )
                    .clicked()
                    {
                        let mut isl = self.shared.island.lock().unwrap();
                        isl.persistent.island_visible = !isl.persistent.island_visible;
                        self.shared.save_island(&isl.persistent);
                    }
                });
            });

            if !presence.is_empty() {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Online").size(11.5).color(TEXT_MUTED));
                    for dev in &presence {
                        Frame::new()
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(16))
                            .inner_margin(Margin::symmetric(10, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    paint_status_dot(
                                        ui,
                                        if dev.is_host { TEXT_SECONDARY } else { DOT_ONLINE },
                                        3.0,
                                    );
                                    ui.label(
                                        RichText::new(&dev.label)
                                            .size(11.5)
                                            .color(TEXT_PRIMARY),
                                    );
                                });
                            });
                    }
                });
            }
        });
    }

    fn render_host_panel(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        snap: &crate::state::HostSnapshot,
    ) {
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Connect Redmi K50i")
                        .size(15.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if small_btn(ui, "Refresh").clicked() {
                        self.refresh_interfaces();
                        self.shared.notify("Refreshed network adapters", false);
                    }
                    Frame::new()
                        .fill(BG_ELEVATED)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(RichText::new("Host").size(11.0).color(TEXT_SECONDARY));
                        });
                });
            });

            ui.add_space(10.0);

            if self.cached_interfaces.is_empty() {
                ui.label(
                    RichText::new("No active Wi-Fi / LAN / Tailscale IPv4 interface detected.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (idx, iface) in self.cached_interfaces.iter().enumerate() {
                        let active = idx == self.selected_iface_idx;
                        let btn = egui::Button::new(
                            RichText::new(format!("{} ({})", iface.kind, iface.ip))
                                .size(11.5)
                                .strong()
                                .color(if active { CTA_FG } else { TEXT_SECONDARY }),
                        )
                        .fill(if active { CTA_BG } else { BG_ELEVATED })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if active { CTA_BG } else { BORDER_SUBTLE },
                        ))
                        .corner_radius(CornerRadius::same(8));
                        if ui.add(btn).clicked() {
                            self.selected_iface_idx = idx;
                        }
                    }
                });
            }

            ui.add_space(12.0);

            let (active_url, pair_url) =
                if let Some(iface) = self.cached_interfaces.get(self.selected_iface_idx) {
                    (
                        iface.url.clone(),
                        format!("{}/pair?t={}", iface.url, snap.pair_token),
                    )
                } else {
                    let u = format!("http://127.0.0.1:{}", snap.port);
                    let p = format!("{}/pair?t={}", u, snap.pair_token);
                    (u, p)
                };

            // Tight centered QR square (not full-width stretched)
            ui.vertical_centered(|ui| {
                if let Some(tex) = self.ensure_qr_texture(ctx, &pair_url) {
                    let pad = Frame::new()
                        .fill(Color32::WHITE)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(8));
                    ui.allocate_ui(Vec2::splat(184.0), |ui| {
                        pad.show(ui, |ui| {
                            ui.image((tex.id(), Vec2::splat(168.0)));
                        });
                    });
                }
            });

            ui.add_space(10.0);
            ui.label(
                RichText::new("Open or scan on Redmi K50i")
                    .size(12.0)
                    .color(TEXT_MUTED),
            );
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                Frame::new()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&active_url)
                                .monospace()
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        );
                    });
                if icon_pill_btn(ui, VectorIcon::Copy, "Copy URL", BtnTone::Secondary, true).clicked() {
                    if copy_text_to_clipboard(&active_url).is_ok() {
                        self.shared.notify("Server URL copied", false);
                    }
                }
            });

            ui.add_space(10.0);

            Frame::new()
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Pairing PIN").size(12.0).color(TEXT_MUTED));
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(&snap.pin)
                                .monospace()
                                .size(18.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if small_btn(ui, "New PIN").clicked() {
                                match self.shared.app.rotate_pin() {
                                    Ok((pin, _)) => {
                                        self.qr_cache = None;
                                        self.refresh_interfaces();
                                        self.shared.notify(format!("Rotated PIN: {}", pin), false);
                                    }
                                    Err(e) => self.shared.notify(e, true),
                                }
                            }
                            let lock_label = if snap.locked { "Unlock" } else { "Lock" };
                            let lock_btn = egui::Button::new(
                                RichText::new(lock_label)
                                    .size(11.5)
                                    .color(if snap.locked { CTA_FG } else { TEXT_PRIMARY }),
                            )
                            .fill(if snap.locked { CTA_BG } else { BG_ELEVATED })
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8));
                            if ui.add(lock_btn).clicked() {
                                let next = !snap.locked;
                                if let Ok(v) = self.shared.app.set_locked(next) {
                                    self.shared.notify(
                                        if v { "Pairing locked" } else { "Pairing unlocked" },
                                        false,
                                    );
                                }
                            }
                        });
                    });
                });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            ui.label(
                RichText::new("Auto-save received files to")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let edit = TextEdit::singleline(&mut self.inbox_input)
                    .desired_width((ui.available_width() - 185.0).max(110.0))
                    .font(FontId::monospace(11.5));
                if ui.add(edit).changed() {
                    self.inbox_dirty = true;
                }
                if small_btn(ui, "Browse").clicked() {
                    let shared = Arc::clone(&self.shared);
                    std::thread::spawn(move || {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            let s = folder.to_string_lossy().into_owned();
                            match shared.app.set_inbox_dir(&s) {
                                Ok(saved) => shared.notify(format!("Inbox: {}", saved), false),
                                Err(e) => shared.notify(e, true),
                            }
                        }
                    });
                    self.inbox_dirty = false;
                }
                if small_btn(ui, "Save").clicked() {
                    match self.shared.app.set_inbox_dir(&self.inbox_input) {
                        Ok(saved) => {
                            self.inbox_input = saved;
                            self.inbox_dirty = false;
                            self.shared.notify("Updated auto-save folder", false);
                        }
                        Err(e) => self.shared.notify(e, true),
                    }
                }
                if icon_pill_btn(ui, VectorIcon::OpenFolder, "Open", BtnTone::Primary, true).clicked() {
                    open_folder_in_explorer(&self.shared.app.inbox_dir());
                }
            });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Paired Devices ({})", snap.devices.len()))
                        .size(12.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                if snap.locked {
                    ui.label(RichText::new("• Locked").size(11.5).color(TEXT_MUTED));
                }
            });
            ui.add_space(6.0);

            if snap.devices.is_empty() {
                ui.label(
                    RichText::new("No phone paired yet. Scan the QR code or enter the PIN on Redmi K50i.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
            } else {
                for dev in &snap.devices {
                    Frame::new()
                        .fill(BG_PANEL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&dev.name)
                                            .size(13.0)
                                            .strong()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.label(
                                        RichText::new(format!("Paired {}", format_short_time(&dev.paired_at)))
                                            .size(11.0)
                                            .color(TEXT_MUTED),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if danger_small_btn(ui, "Revoke").clicked() {
                                        if self.shared.app.revoke_device(&dev.id).is_ok() {
                                            self.shared.notify(format!("Revoked {}", dev.name), false);
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(5.0);
                }
            }
        });
    }

    fn render_transfer_and_feed(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        card_frame().show(ui, |ui| {
            let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
            let dz_fill = if is_hovering_files { BG_ELEVATED } else { BG_PANEL };

            let resp = Frame::new()
                .fill(dz_fill)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 18))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        paint_upload_square(ui, 40.0, is_hovering_files);
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(if is_hovering_files {
                                "Release to send directly to Redmi K50i"
                            } else {
                                "Drop files, folders, or press Ctrl+V for screenshot/text"
                            })
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("Streams directly to disk and syncs live over WebSocket")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            let w = ui.available_width();
                            if w > 350.0 {
                                ui.add_space((w - 350.0) * 0.5);
                            }
                            if icon_pill_btn(ui, VectorIcon::Upload, "Send Files", BtnTone::Primary, false).clicked() {
                                let shared = Arc::clone(&self.shared);
                                std::thread::spawn(move || {
                                    if let Some(files) = rfd::FileDialog::new().pick_files() {
                                        shared.spawn_ingest_paths(files, false);
                                    }
                                });
                            }
                            if icon_pill_btn(ui, VectorIcon::OpenFolder, "Send Folder", BtnTone::Secondary, false).clicked() {
                                let shared = Arc::clone(&self.shared);
                                std::thread::spawn(move || {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        shared.spawn_ingest_paths(vec![folder], false);
                                    }
                                });
                            }
                            if icon_pill_btn(ui, VectorIcon::Clipboard, "Paste Clipboard", BtnTone::Secondary, false).clicked() {
                                self.trigger_clipboard_paste(true);
                            }
                        });
                    });
                });

            paint_dashed_rect(
                ui.painter(),
                resp.response.rect,
                Stroke::new(
                    if is_hovering_files { 1.5_f32 } else { 1.0_f32 },
                    if is_hovering_files {
                        TEXT_PRIMARY
                    } else {
                        BORDER_STRONG
                    },
                ),
                6.0,
                5.0,
            );

            let active_upload: Option<UploadProgress> = self
                .shared
                .app
                .active_upload
                .read()
                .ok()
                .and_then(|g| g.clone());
            if let Some(prog) = active_upload {
                ui.add_space(10.0);
                let pct = if prog.total_bytes > 0 {
                    (prog.received_bytes as f32 / prog.total_bytes as f32).clamp(0.0, 1.0)
                } else {
                    0.35
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Transferring {} ({})",
                            prog.file_name,
                            format_bytes(prog.received_bytes)
                        ))
                        .size(12.0)
                        .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0}%", pct * 100.0))
                                .size(12.0)
                                .monospace()
                                .color(TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(4.0);
                paint_progress_bar(ui, pct, 6.0);
            }

            ui.add_space(12.0);

            let text_edit_id = Id::new("main_quick_text");
            let ctrl_enter = ctx.input(|i| {
                (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(Key::Enter)
            });

            ui.horizontal(|ui| {
                let edit = TextEdit::multiline(&mut self.quick_text)
                    .id(text_edit_id)
                    .desired_rows(2)
                    .desired_width((ui.available_width() - 108.0).max(120.0))
                    .hint_text("Send quick text, OTP, or link... (Ctrl+Enter to send)");
                let resp = ui.add(edit);

                let should_send =
                    primary_btn(ui, "Send Text").clicked() || (ctrl_enter && resp.has_focus());
                if should_send {
                    let msg = self.quick_text.trim().to_string();
                    if !msg.is_empty() {
                        match self.shared.app.add_text_item(&msg, "Windows PC") {
                            Ok(_) => {
                                self.quick_text.clear();
                                self.shared.notify("Sent text to Shared Feed", false);
                            }
                            Err(e) => self.shared.notify(e, true),
                        }
                    }
                }
            });
        });

        ui.add_space(14.0);

        let items: Vec<DropItem> = self
            .shared
            .app
            .history
            .read()
            .map(|h| h.clone())
            .unwrap_or_default();

        let filtered: Vec<DropItem> = items
            .into_iter()
            .filter(|item| match self.feed_filter {
                FeedFilter::All => true,
                FeedFilter::Files => item.is_file(),
                FeedFilter::Media => item.is_media(),
                FeedFilter::Text => item.is_text(),
            })
            .collect();

        card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Shared Feed")
                        .size(15.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(format!("{} items", filtered.len()))
                        .size(12.0)
                        .color(TEXT_MUTED),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (filter, label) in [
                        (FeedFilter::Text, "Text"),
                        (FeedFilter::Media, "Media"),
                        (FeedFilter::Files, "Files"),
                        (FeedFilter::All, "All"),
                    ] {
                        let active = self.feed_filter == filter;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(11.5)
                                .strong()
                                .color(if active { CTA_FG } else { TEXT_MUTED }),
                        )
                        .fill(if active { CTA_BG } else { BG_PANEL })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if active { CTA_BG } else { BORDER_SUBTLE },
                        ))
                        .corner_radius(CornerRadius::same(14));
                        if ui.add(btn).clicked() {
                            self.feed_filter = filter;
                        }
                    }
                });
            });

            ui.add_space(10.0);

            if filtered.is_empty() {
                Frame::new()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 24))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(
                                    "Nothing here yet. Drop files, paste Ctrl+V, or share from Redmi K50i.",
                                )
                                .size(12.5)
                                .color(TEXT_MUTED),
                            );
                        });
                    });
                return;
            }

            let inbox_dir = self.shared.app.inbox_dir();
            for item in &filtered {
                self.render_feed_card(ctx, ui, item, &inbox_dir);
                ui.add_space(8.0);
            }
        });
    }

    fn render_feed_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        item: &DropItem,
        inbox_dir: &PathBuf,
    ) {
        Frame::new()
            .fill(BG_PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}  •  {}",
                            item.sender(),
                            format_short_time(item.created_at())
                        ))
                        .size(11.5)
                        .color(TEXT_MUTED),
                    );
                });
                ui.add_space(6.0);

                match item {
                    DropItem::Text {
                        id, text, is_url, ..
                    } => {
                        ui.label(
                            RichText::new(text)
                                .size(13.5)
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if icon_pill_btn(ui, VectorIcon::Copy, "Copy", BtnTone::Secondary, true).clicked() {
                                match copy_text_to_clipboard(text) {
                                    Ok(()) => {
                                        self.shared.hud.push_clipboard_entry(text);
                                        self.shared.notify("Copied to Windows clipboard", false);
                                    }
                                    Err(e) => self.shared.notify(e, true),
                                }
                            }
                            if *is_url
                                && icon_pill_btn(
                                    ui,
                                    VectorIcon::ExternalLink,
                                    "Open Link",
                                    BtnTone::Primary,
                                    true,
                                )
                                .clicked()
                            {
                                open_path_or_url(text);
                            }
                            if icon_pill_btn(ui, VectorIcon::Trash, "Remove", BtnTone::Secondary, true)
                                .clicked()
                            {
                                let _ = self.shared.app.delete_item(id, false);
                            }
                        });
                    }
                    DropItem::File {
                        id,
                        file_name,
                        relative_path,
                        mime_type,
                        size,
                        ..
                    } => {
                        let badge = file_badge_label(mime_type, file_name);
                        ui.horizontal(|ui| {
                            Frame::new()
                                .fill(BG_ELEVATED)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(7, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(badge)
                                            .size(10.5)
                                            .strong()
                                            .color(TEXT_SECONDARY),
                                    );
                                });
                            ui.label(
                                RichText::new(relative_path)
                                    .size(13.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_bytes(*size))
                                        .monospace()
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                            });
                        });

                        let disk_path = resolve_safe_inbox_file(inbox_dir, relative_path);

                        if item.is_image() {
                            if let Some(path) = &disk_path {
                                if let Some(tex) = self.ensure_thumbnail(ctx, id, path) {
                                    ui.add_space(6.0);
                                    let orig = tex.size_vec2();
                                    let max_w = ui.available_width().min(360.0);
                                    let scale = (max_w / orig.x.max(1.0))
                                        .min(200.0 / orig.y.max(1.0))
                                        .min(1.0);
                                    ui.image((tex.id(), orig * scale));
                                }
                            }
                        }

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if let Some(src_path) = disk_path {
                                if icon_pill_btn(ui, VectorIcon::ExternalLink, "Open", BtnTone::Primary, true)
                                    .clicked()
                                {
                                    open_path_or_url(&src_path.to_string_lossy());
                                }
                                if small_btn(ui, "Save As...").clicked() {
                                    let src = src_path.clone();
                                    let fname = file_name.clone();
                                    let shared = Arc::clone(&self.shared);
                                    std::thread::spawn(move || {
                                        if let Some(dest) =
                                            rfd::FileDialog::new().set_file_name(&fname).save_file()
                                        {
                                            match std::fs::copy(&src, &dest) {
                                                Ok(_) => shared.notify(
                                                    format!("Saved {}", dest.display()),
                                                    false,
                                                ),
                                                Err(e) => shared.notify(e.to_string(), true),
                                            }
                                        }
                                    });
                                }
                                if icon_pill_btn(ui, VectorIcon::Copy, "Copy Path", BtnTone::Secondary, true)
                                    .clicked()
                                {
                                    let p = src_path.to_string_lossy().into_owned();
                                    if copy_text_to_clipboard(&p).is_ok() {
                                        self.shared.notify("File path copied", false);
                                    }
                                }
                            } else {
                                ui.label(
                                    RichText::new("File missing from inbox folder")
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                            }

                            if small_btn(ui, "Remove").clicked() {
                                let _ = self.shared.app.delete_item(id, false);
                            }

                            if self.confirm_delete_id.as_deref() == Some(id.as_str()) {
                                if danger_small_btn(ui, "Confirm Delete").clicked() {
                                    let _ = self.shared.app.delete_item(id, true);
                                    self.confirm_delete_id = None;
                                }
                                if small_btn(ui, "Cancel").clicked() {
                                    self.confirm_delete_id = None;
                                }
                            } else if icon_pill_btn(
                                ui,
                                VectorIcon::Trash,
                                "Delete File",
                                BtnTone::Danger,
                                true,
                            )
                            .clicked()
                            {
                                self.confirm_delete_id = Some(id.clone());
                            }
                        });
                    }
                }
            });
    }

    fn ensure_thumbnail(
        &self,
        ctx: &egui::Context,
        item_id: &str,
        disk_path: &PathBuf,
    ) -> Option<TextureHandle> {
        if let Ok(textures) = self.shared.thumb_textures.lock() {
            if let Some(tex) = textures.get(item_id) {
                return Some(tex.clone());
            }
        }

        let status = {
            let mut raw = self.shared.thumb_raw.lock().unwrap();
            match raw.get(item_id) {
                Some(s) => s.clone(),
                None => {
                    raw.insert(item_id.to_string(), ThumbStatus::Loading);
                    let id_owned = item_id.to_string();
                    let path_owned = disk_path.clone();
                    let shared = Arc::clone(&self.shared);
                    std::thread::spawn(move || {
                        let decoded = decode_thumbnail(&path_owned);
                        if let Ok(mut map) = shared.thumb_raw.lock() {
                            match decoded {
                                Some(img) => map.insert(id_owned, ThumbStatus::Ready(img)),
                                None => map.insert(id_owned, ThumbStatus::Failed),
                            };
                        }
                        shared.app.trigger_repaint();
                    });
                    return None;
                }
            }
        };

        match status {
            ThumbStatus::Ready(img) => {
                let tex =
                    ctx.load_texture(format!("thumb_{}", item_id), img, TextureOptions::LINEAR);
                if let Ok(mut textures) = self.shared.thumb_textures.lock() {
                    textures.insert(item_id.to_string(), tex.clone());
                }
                Some(tex)
            }
            ThumbStatus::Loading | ThumbStatus::Failed => None,
        }
    }

    fn render_toast_overlay(&self, ctx: &egui::Context) {
        let active_toast = {
            let mut guard = self.shared.toast.lock().unwrap();
            if let Some(t) = guard.as_ref() {
                if Instant::now() >= t.expires_at {
                    *guard = None;
                    None
                } else {
                    Some((t.text.clone(), t.is_error))
                }
            } else {
                None
            }
        };

        if let Some((text, is_error)) = active_toast {
            egui::Area::new(Id::new("main_toast_area"))
                .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0))
                .interactable(false)
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(if is_error { DANGER_BG } else { BG_CARD })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_error { DANGER_BORDER } else { BORDER_STRONG },
                        ))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 9))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(text)
                                    .size(12.5)
                                    .color(if is_error { DANGER_FG } else { TEXT_PRIMARY }),
                            );
                        });
                });
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

/// Renders the monochrome Right-Middle Edge Drop Bar secondary viewport.
fn render_edge_drop_bar(ctx: &egui::Context, shared: &Arc<SharedUiState>) {
    apply_monochrome_theme(ctx);

    let dropped = ctx.input(|i| i.raw.dropped_files.clone());
    if !dropped.is_empty() {
        let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
        shared.spawn_ingest_paths(paths, true);
    }

    let is_drag_hover = ctx.input(|i| !i.raw.hovered_files.is_empty());
    let is_pointer_hover = ctx.input(|i| i.pointer.hover_pos().is_some());

    let (want_expanded, should_repaint, active_prog, title, subtitle, kind, is_uploading) = {
        let mut eb = shared.edge_bar.lock().unwrap();
        if let Some(reset_at) = eb.reset_at {
            if Instant::now() >= reset_at {
                eb.reset_at = None;
                eb.status_kind = EdgeIconKind::ArrowUp;
                eb.status_title = "Drop to Send to K50i".to_string();
                eb.status_subtitle = "Release files or folders here".to_string();
            }
        }

        let active_interact =
            is_drag_hover || is_pointer_hover || eb.is_uploading || eb.reset_at.is_some();
        if active_interact {
            eb.hover_leave_at = None;
        } else if eb.window_expanded && eb.hover_leave_at.is_none() {
            eb.hover_leave_at = Some(Instant::now() + Duration::from_millis(260));
        }

        let grace_active = eb.hover_leave_at.is_some_and(|t| Instant::now() < t);
        let want = active_interact || grace_active;
        let prog = shared.app.active_upload.read().ok().and_then(|g| g.clone());
        (
            want,
            want || eb.reset_at.is_some() || eb.hover_leave_at.is_some(),
            prog,
            eb.status_title.clone(),
            eb.status_subtitle.clone(),
            eb.status_kind,
            eb.is_uploading,
        )
    };

    let anim_t = ctx.animate_bool_with_time(Id::new("edge_bar_expand_anim"), want_expanded, 0.16);
    let target_window_expanded = want_expanded || anim_t > 0.02;

    let ppp = ctx.pixels_per_point();
    {
        let mut eb = shared.edge_bar.lock().unwrap();
        let size = if target_window_expanded {
            EDGE_EXPANDED_SIZE
        } else {
            EDGE_COLLAPSED_SIZE
        };
        if eb.window_expanded != target_window_expanded {
            eb.window_expanded = target_window_expanded;
            let work = primary_work_area(ppp);
            let pos = Pos2::new(
                work.right - size.x,
                work.top + (work.height() - size.y) * 0.5,
            );
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            eb.last_clip = None;
        }
        let phys_w = (size.x * ppp).round() as i32;
        let phys_h = (size.y * ppp).round() as i32;
        let radius_px = if target_window_expanded {
            (18.0 * ppp).round() as i32
        } else {
            (14.0 * ppp).round() as i32
        };
        if eb.last_clip != Some((phys_w, phys_h)) {
            apply_window_region_clip(
                "K50i Edge Drop",
                phys_w,
                phys_h,
                RegionClipMode::LeftRoundedOnly(radius_px),
            );
            eb.last_clip = Some((phys_w, phys_h));
        }
    }

    if should_repaint || (anim_t > 0.0 && anim_t < 1.0) {
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    let has_phone = shared.app.get_presence().iter().any(|p| !p.is_host);

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            if !target_window_expanded || anim_t < 0.12 {
                let pill_rect = Rect::from_min_max(
                    Pos2::new(rect.left() + 1.0, rect.top() + 1.0),
                    Pos2::new(rect.right(), rect.bottom() - 1.0),
                );
                let rounding = CornerRadius {
                    nw: 14,
                    ne: 0,
                    sw: 14,
                    se: 0,
                };
                let fill = if is_drag_hover { BG_ELEVATED } else { BG_CARD };
                let border = if is_drag_hover {
                    TEXT_PRIMARY
                } else {
                    BORDER_SUBTLE
                };
                ui.painter().rect_filled(pill_rect, rounding, fill);
                ui.painter().rect_stroke(
                    pill_rect,
                    rounding,
                    Stroke::new(1.0_f32, border),
                    egui::StrokeKind::Inside,
                );

                // Clean white grip line + tiny connection dot
                let grip_rect = Rect::from_center_size(pill_rect.center(), Vec2::new(3.5, 42.0));
                ui.painter().rect_filled(grip_rect, CornerRadius::same(2), TEXT_PRIMARY);

                let dot_col = if has_phone { DOT_ONLINE } else { TEXT_MUTED };
                ui.painter().circle_filled(
                    Pos2::new(pill_rect.center().x, pill_rect.top() + 16.0),
                    3.0,
                    dot_col,
                );
                return;
            }

            let card_rect = rect;
            let rounding = CornerRadius {
                nw: 18,
                ne: 0,
                sw: 18,
                se: 0,
            };
            let bg = if is_drag_hover { BG_CARD } else { BG_PURE };
            let border = if is_drag_hover {
                TEXT_PRIMARY
            } else {
                BORDER_SUBTLE
            };

            ui.painter().rect_filled(card_rect, rounding, bg);
            ui.painter().rect_stroke(
                card_rect,
                rounding,
                Stroke::new(1.0_f32, border),
                egui::StrokeKind::Inside,
            );

            let content_rect = card_rect.shrink2(Vec2::new(18.0, 16.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(6.0);
                    paint_edge_icon(ui, 42.0, kind, is_drag_hover);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(&title)
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(RichText::new(&subtitle).size(11.5).color(TEXT_MUTED));

                    if is_uploading {
                        ui.add_space(8.0);
                        let pct = active_prog
                            .as_ref()
                            .and_then(|p| {
                                if p.total_bytes > 0 {
                                    Some((p.received_bytes as f32 / p.total_bytes as f32).clamp(0.05, 1.0))
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0.45);
                        paint_progress_bar(ui, pct, 5.0);
                    }

                    ui.add_space(12.0);
                    if secondary_btn(ui, "Open Dashboard").clicked() {
                        ctx.send_viewport_cmd_to(
                            ViewportId::ROOT,
                            ViewportCommand::Minimized(false),
                        );
                        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                    }
                });
            });
        });
}

/// Renders the monochrome Top-Center Dynamic Island / Notch viewport.
fn render_dynamic_island(ctx: &egui::Context, shared: &Arc<SharedUiState>) {
    apply_monochrome_theme(ctx);

    let dropped = ctx.input(|i| i.raw.dropped_files.clone());
    if !dropped.is_empty() {
        let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
        shared.spawn_ingest_paths(paths, false);
    }

    let is_drag_hover = ctx.input(|i| !i.raw.hovered_files.is_empty());
    let is_pointer_hover = ctx.input(|i| i.pointer.hover_pos().is_some());
    let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
    let any_text_focused = ctx.memory(|m| m.focused().is_some());

    if scroll_y.abs() > 0.5 {
        let mut isl = shared.island.lock().unwrap();
        if scroll_y > 0.0 {
            send_media_action(MediaAction::VolumeUp);
            isl.volume_hud = Some(VolumeHudEvent {
                label: "Vol +".to_string(),
                until: Instant::now() + Duration::from_millis(1400),
            });
        } else {
            send_media_action(MediaAction::VolumeDown);
            isl.volume_hud = Some(VolumeHudEvent {
                label: "Vol -".to_string(),
                until: Instant::now() + Duration::from_millis(1400),
            });
        }
    }

    let (want_expanded, style, finished_pomo) = {
        let mut isl = shared.island.lock().unwrap();
        let finished = isl.pomodoro.tick();
        if is_drag_hover {
            isl.active_tab = IslandTab::Phone;
        }
        if let Some(vh) = &isl.volume_hud {
            if Instant::now() >= vh.until {
                isl.volume_hud = None;
            }
        }

        let active_interact =
            is_drag_hover || is_pointer_hover || isl.pinned_open || any_text_focused;
        if active_interact {
            isl.hover_leave_at = None;
        } else if isl.window_expanded && isl.hover_leave_at.is_none() {
            isl.hover_leave_at = Some(Instant::now() + Duration::from_millis(360));
        }

        let grace = isl.hover_leave_at.is_some_and(|t| Instant::now() < t);
        let want = active_interact || grace;
        (want, isl.persistent.style, finished)
    };

    if let Some(mode) = finished_pomo {
        shared.notify(
            match mode {
                PomodoroMode::Focus => "Pomodoro Focus done. Break ready.",
                PomodoroMode::Break => "Break done. Ready to Focus.",
            },
            false,
        );
    }

    let anim_t = ctx.animate_bool_with_time(Id::new("island_expand_anim"), want_expanded, 0.18);
    let ease = 1.0 - (1.0 - anim_t).powi(3);
    let target_window_expanded = want_expanded || anim_t > 0.02;

    let ppp = ctx.pixels_per_point();
    {
        let mut isl = shared.island.lock().unwrap();
        let win_size = if target_window_expanded {
            ISLAND_EXPANDED_SIZE
        } else {
            ISLAND_COLLAPSED_SIZE
        };
        let style_changed = isl.last_style != style;
        if isl.window_expanded != target_window_expanded || style_changed {
            isl.window_expanded = target_window_expanded;
            isl.last_style = style;

            let mon = primary_monitor_bounds(ppp);
            let top_y = match style {
                IslandStyle::Notch => mon.top,
                IslandStyle::Pill => mon.top + 10.0,
            };
            let pos = Pos2::new(mon.left + (mon.width() - win_size.x) * 0.5, top_y);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(win_size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            isl.last_clip = None;
        }
    }

    ctx.request_repaint_after(if anim_t > 0.0 && anim_t < 1.0 {
        Duration::from_millis(16)
    } else {
        Duration::from_millis(500)
    });

    let presence = shared.app.get_presence();
    let remote_online = presence.iter().filter(|p| !p.is_host).count();
    let active_upload = shared.app.active_upload.read().ok().and_then(|g| g.clone());
    let metrics = shared.hud.metrics.read().map(|m| m.clone()).unwrap_or_default();
    let now_short = Local::now().format("%H:%M").to_string();

    let rounding = match style {
        IslandStyle::Notch => CornerRadius {
            nw: 0,
            ne: 0,
            sw: 20,
            se: 20,
        },
        IslandStyle::Pill => CornerRadius::same(20),
    };

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
        .show(ctx, |ui| {
            let full_rect = ui.max_rect();
            let (cur_w, cur_h) = if target_window_expanded {
                (
                    egui::lerp(ISLAND_COLLAPSED_SIZE.x..=ISLAND_EXPANDED_SIZE.x, ease),
                    egui::lerp(ISLAND_COLLAPSED_SIZE.y..=ISLAND_EXPANDED_SIZE.y, ease),
                )
            } else {
                (full_rect.width(), full_rect.height())
            };
            let rect = Rect::from_min_size(
                Pos2::new((full_rect.center().x - cur_w * 0.5).max(0.0), full_rect.top()),
                Vec2::new(cur_w.min(full_rect.width()), cur_h.min(full_rect.height())),
            );

            // Sync Win32 rounded region to animating rect
            {
                let mut isl = shared.island.lock().unwrap();
                let x1 = (rect.left() * ppp).round() as i32;
                let y1 = (rect.top() * ppp).round() as i32;
                let x2 = (rect.right() * ppp).round() as i32;
                let y2 = (rect.bottom() * ppp).round() as i32;
                let style_tag = match style {
                    IslandStyle::Notch => 1,
                    IslandStyle::Pill => 2,
                };
                let clip_key = (x1, y1, x2, y2, style_tag);
                if isl.last_clip != Some(clip_key) {
                    let r_px = (20.0 * ppp).round() as i32;
                    let mode = match style {
                        IslandStyle::Notch => RegionClipMode::TopNotch(r_px),
                        IslandStyle::Pill => RegionClipMode::AllCorners(r_px),
                    };
                    apply_window_rect_clip("K50i Dynamic Island", x1, y1, x2, y2, mode);
                    isl.last_clip = Some(clip_key);
                }
            }

            let border_col = if is_drag_hover {
                TEXT_PRIMARY
            } else {
                BORDER_SUBTLE
            };

            ui.painter().rect_filled(rect, rounding, BG_PURE);
            ui.painter().rect_stroke(
                rect,
                rounding,
                Stroke::new(1.0_f32, border_col),
                egui::StrokeKind::Inside,
            );

            // Top micro bar (visible in both collapsed and expanded states)
            let header_rect = Rect::from_min_size(
                rect.min,
                Vec2::new(rect.width(), ISLAND_COLLAPSED_SIZE.y),
            )
            .shrink2(Vec2::new(14.0, 4.0));

            let (pomo_running, pomo_str, vol_label) = {
                let isl = shared.island.lock().unwrap();
                (
                    isl.pomodoro.running,
                    isl.pomodoro.formatted_remaining(),
                    isl.volume_hud.as_ref().map(|v| v.label.clone()),
                )
            };

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    paint_status_dot(
                        ui,
                        if remote_online > 0 { DOT_ONLINE } else { TEXT_MUTED },
                        3.2,
                    );

                    let left_label = if let Some(v) = vol_label {
                        v
                    } else if let Some(prog) = &active_upload {
                        let pct = if prog.total_bytes > 0 {
                            (prog.received_bytes * 100 / prog.total_bytes).min(100)
                        } else {
                            50
                        };
                        format!("{}% {}", pct, truncate_str(&prog.file_name, 14))
                    } else if pomo_running {
                        format!("Focus {}", pomo_str)
                    } else if remote_online > 0 {
                        "K50i Connected".to_string()
                    } else {
                        "K50i Ready".to_string()
                    };
                    ui.label(RichText::new(left_label).size(12.0).color(TEXT_PRIMARY));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut isl = shared.island.lock().unwrap();
                        if !target_window_expanded {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("v").size(10.5).color(TEXT_MUTED),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                isl.pinned_open = true;
                            }
                            ui.label(
                                RichText::new(&now_short)
                                    .monospace()
                                    .size(12.0)
                                    .strong()
                                    .color(TEXT_SECONDARY),
                            );
                        } else {
                            if icon_pill_btn(
                                ui,
                                VectorIcon::ExternalLink,
                                "App",
                                BtnTone::Subtle,
                                true,
                            )
                            .clicked()
                            {
                                ctx.send_viewport_cmd_to(
                                    ViewportId::ROOT,
                                    ViewportCommand::Minimized(false),
                                );
                                ctx.send_viewport_cmd_to(
                                    ViewportId::ROOT,
                                    ViewportCommand::Visible(true),
                                );
                                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(if isl.pinned_open { "Unpin" } else { "Pin" })
                                            .size(11.0)
                                            .color(if isl.pinned_open {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_MUTED
                                            }),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                isl.pinned_open = !isl.pinned_open;
                            }
                        }
                    });
                });
            });

            if !target_window_expanded || ease < 0.72 {
                return;
            }

            let content_alpha = ((ease - 0.72) / 0.28).clamp(0.0, 1.0);
            let _ = content_alpha;

            // Content area (leaves 50px at bottom for segmented vector dock pill)
            let dock_h = 40.0;
            let body_rect = Rect::from_min_max(
                Pos2::new(rect.left() + 14.0, rect.top() + ISLAND_COLLAPSED_SIZE.y + 4.0),
                Pos2::new(rect.right() - 14.0, rect.bottom() - dock_h - 14.0),
            );

            let active_tab = shared.island.lock().unwrap().active_tab;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(body_rect), |ui| match active_tab {
                IslandTab::Home => render_island_home_view(ui, shared, active_upload.as_ref()),
                IslandTab::Phone => render_island_phone_view(ctx, ui, shared, is_drag_hover),
                IslandTab::Stats => render_island_stats_view(ui, &metrics),
                IslandTab::Clipboard => render_island_clipboard_view(ui, shared),
                IslandTab::Timer => render_island_timer_view(ui, shared),
                IslandTab::Notes => render_island_notes_view(ui, shared),
            });

            // Bottom Segmented Vector Icon Dock Pill (icon-only inactive, [icon + label] active + style toggle)
            let dock_w = 376.0_f32.min(rect.width() - 24.0);
            let dock_rect = Rect::from_min_size(
                Pos2::new(rect.center().x - dock_w * 0.5, rect.bottom() - dock_h - 8.0),
                Vec2::new(dock_w, dock_h - 2.0),
            );
            ui.painter().rect_filled(dock_rect, CornerRadius::same(19), BG_CARD);
            ui.painter().rect_stroke(
                dock_rect,
                CornerRadius::same(19),
                Stroke::new(1.0_f32, BORDER_SUBTLE),
                egui::StrokeKind::Inside,
            );

            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(dock_rect.shrink2(Vec2::new(8.0, 5.0))),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let mut isl = shared.island.lock().unwrap();
                        let tabs = [
                            (IslandTab::Home, VectorIcon::Home, "Home"),
                            (IslandTab::Phone, VectorIcon::Phone, "Phone"),
                            (IslandTab::Stats, VectorIcon::Stats, "Stats"),
                            (IslandTab::Clipboard, VectorIcon::Clipboard, "Clipboard"),
                            (IslandTab::Timer, VectorIcon::Timer, "Timer"),
                            (IslandTab::Notes, VectorIcon::Notes, "Notes"),
                        ];
                        for (tab, icon, label) in tabs {
                            let active = isl.active_tab == tab;
                            let resp = if active {
                                dock_active_pill(ui, icon, label)
                            } else {
                                dock_icon_btn(ui, icon, label)
                            };
                            if resp.clicked() {
                                isl.active_tab = tab;
                                isl.pinned_open = true;
                            }
                        }

                        // Subtle divider + Notch/Pill style toggle icon
                        let (div_rect, _) = ui.allocate_exact_size(Vec2::new(4.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(div_rect.center().x, div_rect.top() + 2.0),
                                Pos2::new(div_rect.center().x, div_rect.bottom() - 2.0),
                            ],
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                        );

                        let style_icon = match isl.persistent.style {
                            IslandStyle::Notch => VectorIcon::StyleNotch,
                            IslandStyle::Pill => VectorIcon::StylePill,
                        };
                        let style_tip = match isl.persistent.style {
                            IslandStyle::Notch => "Style: Top Notch (click for Floating Pill)",
                            IslandStyle::Pill => "Style: Floating Pill (click for Top Notch)",
                        };
                        if dock_icon_btn(ui, style_icon, style_tip).clicked() {
                            isl.persistent.style = match isl.persistent.style {
                                IslandStyle::Notch => IslandStyle::Pill,
                                IslandStyle::Pill => IslandStyle::Notch,
                            };
                            shared.save_island(&isl.persistent);
                        }
                    });
                },
            );
        });
}

fn render_island_home_view(
    ui: &mut Ui,
    shared: &Arc<SharedUiState>,
    active_upload: Option<&UploadProgress>,
) {
    let now = Local::now();
    let time_big = now.format("%H:%M").to_string();
    let date_sub = now.format("%a, %b %d").to_string();
    let day_hdr = format!(
        "{} / {:02}",
        now.format("%a").to_string().to_ascii_uppercase(),
        now.day()
    );
    let today_day = now.day();

    ui.columns(3, |cols| {
        // Left: Media Card with Artwork/Icon Frame + Vector Prev/Play-Pause/Next
        Frame::new()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(12))
            .show(&mut cols[0], |ui| {
                ui.set_min_height(216.0);
                ui.horizontal(|ui| {
                    let (art_rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter()
                        .rect_filled(art_rect, CornerRadius::same(9), BG_ELEVATED);
                    ui.painter().rect_stroke(
                        art_rect,
                        CornerRadius::same(9),
                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                        egui::StrokeKind::Inside,
                    );
                    draw_vector_icon(ui.painter(), art_rect.center(), 16.0, VectorIcon::Music, TEXT_PRIMARY);

                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Now Playing")
                                .size(13.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("Scroll notch for vol")
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });

                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if icon_only_btn(ui, VectorIcon::MediaPrev, "Previous Track", BtnTone::Secondary)
                        .clicked()
                    {
                        send_media_action(MediaAction::PrevTrack);
                    }
                    if icon_only_btn(
                        ui,
                        VectorIcon::MediaPlayPause,
                        "Play / Pause",
                        BtnTone::Primary,
                    )
                    .clicked()
                    {
                        send_media_action(MediaAction::PlayPause);
                    }
                    if icon_only_btn(ui, VectorIcon::MediaNext, "Next Track", BtnTone::Secondary)
                        .clicked()
                    {
                        send_media_action(MediaAction::NextTrack);
                    }
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if icon_only_btn(ui, VectorIcon::VolDown, "Volume Down", BtnTone::Secondary)
                        .clicked()
                    {
                        send_media_action(MediaAction::VolumeDown);
                    }
                    if icon_only_btn(ui, VectorIcon::VolMute, "Mute", BtnTone::Secondary).clicked() {
                        send_media_action(MediaAction::VolumeMute);
                    }
                    if icon_only_btn(ui, VectorIcon::VolUp, "Volume Up", BtnTone::Secondary)
                        .clicked()
                    {
                        send_media_action(MediaAction::VolumeUp);
                    }
                });
            });

        // Center: Large Clock + Date + Quick-Launch Icon Row
        Frame::new()
            .fill(BG_PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(12))
            .show(&mut cols[1], |ui| {
                ui.set_min_height(216.0);
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(&time_big)
                            .size(42.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(RichText::new(&date_sub).size(12.5).color(TEXT_MUTED));
                    ui.add_space(14.0);

                    // Quick-launch vector icon row: Open Inbox | Paste Clipboard | Pair Phone
                    ui.horizontal(|ui| {
                        let w = ui.available_width();
                        if w > 116.0 {
                            ui.add_space((w - 116.0) * 0.5);
                        }
                        if icon_only_btn(
                            ui,
                            VectorIcon::OpenFolder,
                            "Open Inbox Folder",
                            BtnTone::Secondary,
                        )
                        .clicked()
                        {
                            open_folder_in_explorer(&shared.app.inbox_dir());
                        }
                        if icon_only_btn(
                            ui,
                            VectorIcon::Clipboard,
                            "Paste Clipboard to K50i",
                            BtnTone::Secondary,
                        )
                        .clicked()
                        {
                            let s = Arc::clone(shared);
                            std::thread::spawn(move || {
                                if let Ok(mut cb) = arboard::Clipboard::new() {
                                    if let Ok(img) = cb.get_image() {
                                        let _ = s.app.ingest_clipboard_image(
                                            img.bytes.as_ref(),
                                            img.width,
                                            img.height,
                                            "Windows PC",
                                        );
                                        s.notify("Sent screenshot to K50i", false);
                                    } else if let Ok(txt) = cb.get_text() {
                                        if s.app.add_text_item(&txt, "Windows PC").is_ok() {
                                            s.notify("Sent clipboard text to K50i", false);
                                        }
                                    }
                                }
                            });
                        }
                        if icon_only_btn(
                            ui,
                            VectorIcon::Phone,
                            "Pair & Drop to Phone",
                            BtnTone::Secondary,
                        )
                        .clicked()
                        {
                            let mut isl = shared.island.lock().unwrap();
                            isl.active_tab = IslandTab::Phone;
                            isl.pinned_open = true;
                        }
                    });

                    ui.add_space(14.0);

                    if let Some(prog) = active_upload {
                        let pct = if prog.total_bytes > 0 {
                            (prog.received_bytes as f32 / prog.total_bytes as f32).clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        ui.label(
                            RichText::new(format!("Syncing {}", truncate_str(&prog.file_name, 16)))
                                .size(11.0)
                                .color(TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        paint_progress_bar(ui, pct, 4.0);
                    } else {
                        let isl = shared.island.lock().unwrap();
                        if isl.pomodoro.running {
                            Frame::new()
                                .fill(BG_CARD)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Focus {}",
                                            isl.pomodoro.formatted_remaining()
                                        ))
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                    );
                                });
                        } else {
                            ui.label(
                                RichText::new("Drop files on notch anytime")
                                    .size(10.5)
                                    .color(TEXT_MUTED),
                            );
                        }
                    }
                });
            });

        // Right: Calendar Card (`DAY / DD` + 7-day strip with crisp white circle highlight)
        Frame::new()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(12))
            .show(&mut cols[2], |ui| {
                ui.set_min_height(216.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&day_hdr)
                            .size(12.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(now.format("%b %Y").to_string())
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(16.0);

                let start = now - ChronoDuration::days(3);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.columns(7, |day_cols| {
                        for i in 0..7 {
                            let d = start + ChronoDuration::days(i as i64);
                            let is_today = d.day() == today_day;
                            let weekday = d.format("%a").to_string();
                            let short_w: String = weekday.chars().take(1).collect();
                            day_cols[i].vertical_centered(|ui| {
                                ui.label(RichText::new(short_w).size(9.5).color(TEXT_MUTED));
                                ui.add_space(6.0);
                                let (c_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(21.0), Sense::hover());
                                if is_today {
                                    ui.painter().circle_filled(c_rect.center(), 10.5, CTA_BG);
                                }
                                ui.painter().text(
                                    c_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    format!("{}", d.day()),
                                    FontId::proportional(10.5),
                                    if is_today { CTA_FG } else { TEXT_SECONDARY },
                                );
                            });
                        }
                    });
                });

                ui.add_space(22.0);
                let recent_count = shared.app.history.read().map(|h| h.len()).unwrap_or(0);
                ui.label(
                    RichText::new(format!("{} shared items in feed", recent_count))
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
    });
}

fn render_island_phone_view(
    ctx: &egui::Context,
    ui: &mut Ui,
    shared: &Arc<SharedUiState>,
    is_drag_hover: bool,
) {
    let snap = shared.app.host_snapshot();
    let pair_url = snap
        .interfaces
        .first()
        .map(|i| format!("{}/pair?t={}", i.url, snap.pair_token))
        .unwrap_or_else(|| format!("http://127.0.0.1:{}/pair?t={}", snap.port, snap.pair_token));
    let display_url = snap
        .interfaces
        .first()
        .map(|i| i.url.clone())
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", snap.port));

    ui.columns(2, |cols| {
        // Left: Dashed QR frame + "Show code" pill
        let left_resp = Frame::new()
            .fill(BG_PANEL)
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(12))
            .show(&mut cols[0], |ui| {
                ui.set_min_height(216.0);
                ui.vertical_centered(|ui| {
                    let show_code = shared.island.lock().unwrap().show_qr_code;
                    if show_code {
                        let tex_opt = {
                            let mut isl = shared.island.lock().unwrap();
                            if let Some((u, t)) = &isl.qr_cache {
                                if u == &pair_url {
                                    Some(t.clone())
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                            .or_else(|| {
                                let t = build_qr_texture(ctx, "k50i_island_qr", &pair_url)?;
                                isl.qr_cache = Some((pair_url.clone(), t.clone()));
                                Some(t)
                            })
                        };
                        if let Some(tex) = tex_opt {
                            Frame::new()
                                .fill(Color32::WHITE)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.image((tex.id(), Vec2::splat(110.0)));
                                });
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("PIN: {}", snap.pin))
                                .monospace()
                                .size(12.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                    } else {
                        ui.add_space(26.0);
                        ui.label(
                            RichText::new("Redmi K50i Pairing")
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("PIN {}", snap.pin))
                                .monospace()
                                .size(18.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(&display_url)
                                .monospace()
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(16.0);
                    }

                    ui.horizontal(|ui| {
                        let w = ui.available_width();
                        if w > 186.0 {
                            ui.add_space((w - 186.0) * 0.5);
                        }
                        let mut isl = shared.island.lock().unwrap();
                        let label = if isl.show_qr_code {
                            "Hide code"
                        } else {
                            "Show code"
                        };
                        if icon_pill_btn(ui, VectorIcon::QrCode, label, BtnTone::Secondary, true)
                            .clicked()
                        {
                            isl.show_qr_code = !isl.show_qr_code;
                            isl.pinned_open = true;
                        }
                        if icon_pill_btn(ui, VectorIcon::Copy, "Copy", BtnTone::Secondary, true)
                            .clicked()
                        {
                            let _ = copy_text_to_clipboard(&display_url);
                            shared.notify("URL copied", false);
                        }
                    });
                });
            });
        paint_dashed_rect(
            cols[0].painter(),
            left_resp.response.rect,
            Stroke::new(1.0_f32, BORDER_STRONG),
            6.0,
            4.0,
        );

        // Right: Dashed drop zone + "+ Add files" pill + recent drops
        let right_resp = Frame::new()
            .fill(if is_drag_hover { BG_ELEVATED } else { BG_PANEL })
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(12))
            .show(&mut cols[1], |ui| {
                ui.set_min_height(216.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Drop files on the notch or pick below")
                            .size(12.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(6.0);
                    if icon_pill_btn(ui, VectorIcon::Upload, "+ Add files", BtnTone::Primary, true)
                        .clicked()
                    {
                        let s = Arc::clone(shared);
                        std::thread::spawn(move || {
                            if let Some(files) = rfd::FileDialog::new().pick_files() {
                                s.spawn_ingest_paths(files, false);
                            }
                        });
                    }
                });

                ui.add_space(8.0);
                let items: Vec<DropItem> = shared
                    .app
                    .history
                    .read()
                    .map(|h| h.iter().take(4).cloned().collect())
                    .unwrap_or_default();
                let inbox = shared.app.inbox_dir();

                ScrollArea::vertical()
                    .id_salt("island_phone_drops")
                    .max_height(132.0)
                    .show(ui, |ui| {
                        for item in &items {
                            ui.horizontal(|ui| match item {
                                DropItem::Text { text, is_url, .. } => {
                                    ui.label(
                                        RichText::new(truncate_str(text, 22))
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if *is_url
                                            && icon_only_btn(
                                                ui,
                                                VectorIcon::ExternalLink,
                                                "Open Link",
                                                BtnTone::Subtle,
                                            )
                                            .clicked()
                                        {
                                            open_path_or_url(text);
                                        }
                                        if icon_only_btn(
                                            ui,
                                            VectorIcon::Copy,
                                            "Copy Text",
                                            BtnTone::Subtle,
                                        )
                                        .clicked()
                                        {
                                            let _ = copy_text_to_clipboard(text);
                                            shared.notify("Copied text", false);
                                        }
                                    });
                                }
                                DropItem::File {
                                    file_name,
                                    relative_path,
                                    ..
                                } => {
                                    ui.label(
                                        RichText::new(truncate_str(file_name, 20))
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if let Some(p) =
                                            resolve_safe_inbox_file(&inbox, relative_path)
                                        {
                                            if icon_only_btn(
                                                ui,
                                                VectorIcon::ExternalLink,
                                                "Open File",
                                                BtnTone::Subtle,
                                            )
                                            .clicked()
                                            {
                                                open_path_or_url(&p.to_string_lossy());
                                            }
                                            if icon_only_btn(
                                                ui,
                                                VectorIcon::Copy,
                                                "Copy Path",
                                                BtnTone::Subtle,
                                            )
                                            .clicked()
                                            {
                                                let _ = copy_text_to_clipboard(&p.to_string_lossy());
                                                shared.notify("Copied path", false);
                                            }
                                        }
                                    });
                                }
                            });
                            ui.add_space(3.0);
                        }
                    });
            });
        paint_dashed_rect(
            cols[1].painter(),
            right_resp.response.rect,
            Stroke::new(
                if is_drag_hover { 1.5_f32 } else { 1.0_f32 },
                if is_drag_hover {
                    TEXT_PRIMARY
                } else {
                    BORDER_STRONG
                },
            ),
            6.0,
            4.0,
        );
    });
}

fn render_island_stats_view(ui: &mut Ui, metrics: &crate::system_hud::SystemMetrics) {
    ui.add_space(10.0);
    ui.columns(3, |cols| {
        metric_box(
            &mut cols[0],
            "CPU",
            &format!("{:.1}%", metrics.cpu_percent),
            (metrics.cpu_percent / 100.0).clamp(0.0, 1.0),
        );
        metric_box(
            &mut cols[1],
            "Memory",
            &format!("{:.1} / {:.0} GB", metrics.ram_used_gb, metrics.ram_total_gb),
            (metrics.ram_percent / 100.0).clamp(0.0, 1.0),
        );
        metric_box(
            &mut cols[2],
            "Network",
            &format!(
                "Rx {:.0}  Tx {:.0} KB/s",
                metrics.net_rx_kbps, metrics.net_tx_kbps
            ),
            ((metrics.net_rx_kbps + metrics.net_tx_kbps) / 2048.0).clamp(0.0, 1.0) as f32,
        );
    });
    ui.add_space(12.0);
    ui.label(
        RichText::new("Live hardware telemetry sampled continuously in the background.")
            .size(11.5)
            .color(TEXT_MUTED),
    );
}

fn render_island_clipboard_view(ui: &mut Ui, shared: &Arc<SharedUiState>) {
    let entries = shared
        .hud
        .clipboard_history
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default();

    ScrollArea::vertical()
        .id_salt("island_clip_scroll")
        .max_height(220.0)
        .show(ui, |ui| {
            if entries.is_empty() {
                ui.label(
                    RichText::new("Copy any text on Windows and it will appear here.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                return;
            }
            for entry in &entries {
                Frame::new()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(truncate_str(&entry.text.replace('\n', " "), 42))
                                        .size(12.0)
                                        .color(TEXT_PRIMARY),
                                );
                                ui.label(
                                    RichText::new(entry.captured_at.format("%H:%M:%S").to_string())
                                        .size(10.5)
                                        .color(TEXT_MUTED),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_pill_btn(
                                    ui,
                                    VectorIcon::Upload,
                                    "Send to K50i",
                                    BtnTone::Primary,
                                    true,
                                )
                                .clicked()
                                {
                                    if shared.app.add_text_item(&entry.text, "Windows PC").is_ok() {
                                        shared.notify("Clipboard sent to K50i", false);
                                    }
                                }
                                if icon_pill_btn(
                                    ui,
                                    VectorIcon::Copy,
                                    "Copy",
                                    BtnTone::Secondary,
                                    true,
                                )
                                .clicked()
                                {
                                    let _ = copy_text_to_clipboard(&entry.text);
                                    shared.notify("Copied back to clipboard", false);
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
}

fn render_island_timer_view(ui: &mut Ui, shared: &Arc<SharedUiState>) {
    let mut isl = shared.island.lock().unwrap();
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                let mode_str = match isl.pomodoro.mode {
                    PomodoroMode::Focus => "FOCUS SESSION",
                    PomodoroMode::Break => "SHORT BREAK",
                };
                ui.label(RichText::new(mode_str).size(11.0).color(TEXT_MUTED));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(isl.pomodoro.formatted_remaining())
                        .monospace()
                        .size(40.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(10.0);
                paint_progress_bar(ui, isl.pomodoro.progress_fraction(), 5.0);
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let w = ui.available_width();
                    if w > 280.0 {
                        ui.add_space((w - 280.0) * 0.5);
                    }
                    if primary_small_btn(
                        ui,
                        if isl.pomodoro.running { "Pause" } else { "Start" },
                    )
                    .clicked()
                    {
                        isl.pomodoro.toggle_run();
                    }
                    if small_btn(ui, "Focus 25m").clicked() {
                        isl.pomodoro.switch_mode(PomodoroMode::Focus);
                    }
                    if small_btn(ui, "Break 5m").clicked() {
                        isl.pomodoro.switch_mode(PomodoroMode::Break);
                    }
                    if small_btn(ui, "Reset").clicked() {
                        isl.pomodoro.reset();
                    }
                });
            });
        });
}

fn render_island_notes_view(ui: &mut Ui, shared: &Arc<SharedUiState>) {
    let mut isl = shared.island.lock().unwrap();
    ui.columns(2, |cols| {
        cols[0].label(RichText::new("Scratchpad").size(11.5).color(TEXT_MUTED));
        let edit = TextEdit::multiline(&mut isl.persistent.quick_note)
            .desired_rows(7)
            .desired_width(cols[0].available_width())
            .hint_text("Type quick notes (auto-saved)...");
        if cols[0].add(edit).changed() {
            shared.save_island(&isl.persistent);
        }

        cols[1].label(RichText::new("Mini To-Do").size(11.5).color(TEXT_MUTED));
        cols[1].horizontal(|ui| {
            let todo_edit = TextEdit::singleline(&mut isl.new_todo_text)
                .desired_width((ui.available_width() - 48.0).max(80.0))
                .hint_text("Add task...");
            let enter = ui.add(todo_edit).lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (small_btn(ui, "+").clicked() || enter) && !isl.new_todo_text.trim().is_empty() {
                let text = isl.new_todo_text.trim().to_string();
                isl.persistent.todos.push(TodoItem {
                    id: generate_token_hex(4),
                    text,
                    done: false,
                });
                isl.new_todo_text.clear();
                shared.save_island(&isl.persistent);
            }
        });

        let mut remove_idx = None;
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt("island_todo_scroll")
            .max_height(165.0)
            .show(&mut cols[1], |ui| {
                for (idx, todo) in isl.persistent.todos.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut todo.done, "").changed() {
                            changed = true;
                        }
                        let lbl = RichText::new(&todo.text).size(12.0).color(if todo.done {
                            TEXT_MUTED
                        } else {
                            TEXT_PRIMARY
                        });
                        ui.label(if todo.done { lbl.strikethrough() } else { lbl });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("x").size(11.0).color(TEXT_MUTED))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                        });
                    });
                }
            });
        if let Some(idx) = remove_idx {
            isl.persistent.todos.remove(idx);
            changed = true;
        }
        if changed {
            shared.save_island(&isl.persistent);
        }
    });
}

fn metric_box(ui: &mut Ui, title: &str, value: &str, frac: f32) {
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_height(130.0);
            ui.label(RichText::new(title).size(11.5).color(TEXT_MUTED));
            ui.add_space(10.0);
            ui.label(
                RichText::new(value)
                    .size(16.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(16.0);
            paint_progress_bar(ui, frac, 5.0);
        });
}

fn build_qr_texture(ctx: &egui::Context, id: &str, url: &str) -> Option<TextureHandle> {
    let code = QrCode::with_error_correction_level(url.as_bytes(), EcLevel::M).ok()?;
    let width = code.width();
    let quiet = 2usize;
    let total = width + quiet * 2;
    let scale = 6usize;
    let px_size = total * scale;
    let mut pixels = vec![Color32::WHITE; px_size * px_size];

    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                for sy in 0..scale {
                    for sx in 0..scale {
                        let px = (x + quiet) * scale + sx;
                        let py = (y + quiet) * scale + sy;
                        pixels[py * px_size + px] = Color32::BLACK;
                    }
                }
            }
        }
    }

    let img = ColorImage {
        size: [px_size, px_size],
        pixels,
    };
    Some(ctx.load_texture(id, img, TextureOptions::NEAREST))
}

fn apply_monochrome_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_CARD;
    visuals.panel_fill = BG_PURE;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_PANEL;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 38, 40);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.bg_fill = Color32::from_rgb(48, 48, 52);
    visuals.selection.bg_fill = Color32::from_rgb(56, 56, 60);
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    ctx.set_visuals(visuals);
}

fn card_frame() -> Frame {
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
}

fn primary_btn(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.5).strong().color(CTA_FG))
            .fill(CTA_BG)
            .corner_radius(CornerRadius::same(9))
            .min_size(Vec2::new(88.0, 32.0)),
    )
}

fn secondary_btn(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.0).color(TEXT_PRIMARY))
            .fill(BG_ELEVATED)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(9))
            .min_size(Vec2::new(72.0, 30.0)),
    )
}

fn primary_small_btn(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(11.5).strong().color(CTA_FG))
            .fill(CTA_BG)
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(50.0, 25.0)),
    )
}

fn small_btn(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(11.5).color(TEXT_PRIMARY))
            .fill(BG_ELEVATED)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(46.0, 25.0)),
    )
}

fn danger_small_btn(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(11.5).color(DANGER_FG))
            .fill(DANGER_BG)
            .stroke(Stroke::new(1.0_f32, DANGER_BORDER))
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(48.0, 25.0)),
    )
}

fn paint_brand_badge(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), CTA_BG);
    let c = rect.center();
    let s = size * 0.24;
    let stroke = Stroke::new(2.0_f32, CTA_FG);
    ui.painter()
        .line_segment([Pos2::new(c.x, c.y + s), Pos2::new(c.x, c.y - s)], stroke);
    ui.painter().line_segment(
        [Pos2::new(c.x - s * 0.72, c.y - s * 0.15), Pos2::new(c.x, c.y - s)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x + s * 0.72, c.y - s * 0.15), Pos2::new(c.x, c.y - s)],
        stroke,
    );
}

fn paint_upload_square(ui: &mut Ui, size: f32, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(10),
        if active { CTA_BG } else { BG_ELEVATED },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, if active { CTA_BG } else { BORDER_SUBTLE }),
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    let s = size * 0.22;
    let stroke = Stroke::new(2.0_f32, if active { CTA_FG } else { TEXT_PRIMARY });
    ui.painter()
        .line_segment([Pos2::new(c.x, c.y + s), Pos2::new(c.x, c.y - s)], stroke);
    ui.painter().line_segment(
        [Pos2::new(c.x - s * 0.72, c.y - s * 0.15), Pos2::new(c.x, c.y - s)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x + s * 0.72, c.y - s * 0.15), Pos2::new(c.x, c.y - s)],
        stroke,
    );
}

fn paint_edge_icon(ui: &mut Ui, size: f32, kind: EdgeIconKind, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size * 0.5, CTA_BG);
    let c = rect.center();
    let s = size * 0.22;
    let stroke = Stroke::new(2.2_f32, CTA_FG);
    match kind {
        EdgeIconKind::ArrowUp => {
            ui.painter()
                .line_segment([Pos2::new(c.x, c.y + s), Pos2::new(c.x, c.y - s)], stroke);
            ui.painter().line_segment(
                [Pos2::new(c.x - s * 0.75, c.y - s * 0.12), Pos2::new(c.x, c.y - s)],
                stroke,
            );
            ui.painter().line_segment(
                [Pos2::new(c.x + s * 0.75, c.y - s * 0.12), Pos2::new(c.x, c.y - s)],
                stroke,
            );
        }
        EdgeIconKind::Done => {
            ui.painter().line_segment(
                [Pos2::new(c.x - s * 0.75, c.y + s * 0.05), Pos2::new(c.x - s * 0.15, c.y + s * 0.65)],
                stroke,
            );
            ui.painter().line_segment(
                [Pos2::new(c.x - s * 0.15, c.y + s * 0.65), Pos2::new(c.x + s * 0.85, c.y - s * 0.55)],
                stroke,
            );
        }
        EdgeIconKind::Busy => {
            ui.painter().text(
                c,
                egui::Align2::CENTER_CENTER,
                "...",
                FontId::proportional(14.0),
                CTA_FG,
            );
        }
        EdgeIconKind::Error => {
            ui.painter().text(
                c,
                egui::Align2::CENTER_CENTER,
                "!",
                FontId::proportional(16.0),
                CTA_FG,
            );
        }
    }
    let _ = active;
}

fn paint_dashed_rect(
    painter: &egui::Painter,
    rect: Rect,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let segments = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    for (start, end) in segments {
        let delta = end - start;
        let len = delta.length();
        if len < 1.0 {
            continue;
        }
        let dir = delta / len;
        let mut t = 0.0;
        while t < len {
            let t_end = (t + dash).min(len);
            painter.line_segment([start + dir * t, start + dir * t_end], stroke);
            t += dash + gap;
        }
    }
}

fn paint_status_dot(ui: &mut Ui, color: Color32, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.5), Sense::hover());
    ui.painter().circle_filled(rect.center(), radius, color);
}

fn paint_progress_bar(ui: &mut Ui, fraction: f32, height: f32) {
    let frac = fraction.clamp(0.0, 1.0);
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let r = CornerRadius::same((height * 0.5).ceil() as u8);
    ui.painter().rect_filled(rect, r, BORDER_SUBTLE);
    if frac > 0.0 {
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
        ui.painter().rect_filled(fill_rect, r, CTA_BG);
    }
}

fn decode_thumbnail(path: &PathBuf) -> Option<ColorImage> {
    let img = image::open(path).ok()?;
    let thumb = img.thumbnail(420, 260);
    let rgba = thumb.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn file_badge_label(mime_type: &str, file_name: &str) -> &'static str {
    let mime = mime_type.to_ascii_lowercase();
    let name = file_name.to_ascii_lowercase();
    if mime.starts_with("image/") {
        "IMG"
    } else if mime.starts_with("video/") {
        "VID"
    } else if mime.starts_with("audio/") {
        "AUD"
    } else if name.ends_with(".apk") {
        "APK"
    } else if name.ends_with(".pdf") {
        "PDF"
    } else if name.ends_with(".zip") || name.ends_with(".rar") || name.ends_with(".7z") {
        "ZIP"
    } else {
        "FILE"
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{} B", bytes);
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut val = bytes as f64 / 1024.0;
    let mut idx = 0;
    while val >= 1024.0 && idx < units.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    format!("{:.1} {}", val, units[idx])
}

fn format_short_time(iso: &str) -> String {
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        return dt.with_timezone(&Local).format("%H:%M").to_string();
    }
    iso.get(11..16).unwrap_or("").to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VectorIcon {
    Home,
    Phone,
    Stats,
    Clipboard,
    Timer,
    Notes,
    StyleNotch,
    StylePill,
    Music,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    VolDown,
    VolMute,
    VolUp,
    Upload,
    Copy,
    OpenFolder,
    ExternalLink,
    Trash,
    QrCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BtnTone {
    Primary,
    Secondary,
    Subtle,
    Danger,
}

fn tone_colors(tone: BtnTone) -> (Color32, Color32, Stroke) {
    match tone {
        BtnTone::Primary => (CTA_BG, CTA_FG, Stroke::NONE),
        BtnTone::Secondary => (BG_ELEVATED, TEXT_PRIMARY, Stroke::new(1.0_f32, BORDER_SUBTLE)),
        BtnTone::Subtle => (BG_CARD, TEXT_SECONDARY, Stroke::new(1.0_f32, BORDER_SUBTLE)),
        BtnTone::Danger => (DANGER_BG, DANGER_FG, Stroke::new(1.0_f32, DANGER_BORDER)),
    }
}

fn icon_pill_btn(
    ui: &mut Ui,
    icon: VectorIcon,
    label: &str,
    tone: BtnTone,
    compact: bool,
) -> egui::Response {
    let (fill, fg, stroke) = tone_colors(tone);
    let font_size = if compact { 11.5 } else { 12.5 };
    let icon_sz = if compact { 12.5 } else { 14.0 };
    let height = if compact { 25.0 } else { 31.0 };
    let pad_x = if compact { 9.0 } else { 11.0 };

    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(font_size),
        fg,
    );
    let desired = Vec2::new(pad_x * 2.0 + icon_sz + 6.0 + galley.size().x, height);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.hovered() && tone != BtnTone::Primary {
        Color32::from_rgb(38, 38, 42)
    } else {
        fill
    };
    let rounding = CornerRadius::same(if compact { 7 } else { 9 });
    ui.painter().rect_filled(rect, rounding, bg);
    if stroke != Stroke::NONE {
        ui.painter()
            .rect_stroke(rect, rounding, stroke, egui::StrokeKind::Inside);
    }

    let icon_center = Pos2::new(rect.left() + pad_x + icon_sz * 0.5, rect.center().y);
    draw_vector_icon(ui.painter(), icon_center, icon_sz, icon, fg);

    let text_pos = Pos2::new(
        rect.left() + pad_x + icon_sz + 6.0,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, fg);
    resp
}

fn icon_only_btn(
    ui: &mut Ui,
    icon: VectorIcon,
    tooltip: &str,
    tone: BtnTone,
) -> egui::Response {
    let (fill, fg, stroke) = tone_colors(tone);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 26.0), Sense::click());
    let bg = if resp.hovered() && tone != BtnTone::Primary {
        Color32::from_rgb(38, 38, 42)
    } else {
        fill
    };
    let rounding = CornerRadius::same(8);
    ui.painter().rect_filled(rect, rounding, bg);
    if stroke != Stroke::NONE {
        ui.painter()
            .rect_stroke(rect, rounding, stroke, egui::StrokeKind::Inside);
    }
    draw_vector_icon(ui.painter(), rect.center(), 13.0, icon, fg);
    resp.on_hover_text(tooltip)
}

fn dock_active_pill(ui: &mut Ui, icon: VectorIcon, label: &str) -> egui::Response {
    let font_size = 11.0;
    let icon_sz = 12.5;
    let pad_x = 10.0;
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(font_size),
        CTA_FG,
    );
    let desired = Vec2::new((pad_x * 2.0 + icon_sz + 5.0 + galley.size().x).max(76.0), 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(13), CTA_BG);
    let icon_center = Pos2::new(rect.left() + pad_x + icon_sz * 0.5, rect.center().y);
    draw_vector_icon(ui.painter(), icon_center, icon_sz, icon, CTA_FG);
    let text_pos = Pos2::new(
        rect.left() + pad_x + icon_sz + 5.0,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, CTA_FG);
    resp
}

fn dock_icon_btn(ui: &mut Ui, icon: VectorIcon, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(34.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(13), BG_ELEVATED);
    }
    let col = if resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    draw_vector_icon(ui.painter(), rect.center(), 13.5, icon, col);
    resp.on_hover_text(tooltip)
}

fn draw_vector_icon(
    painter: &egui::Painter,
    c: Pos2,
    size: f32,
    icon: VectorIcon,
    color: Color32,
) {
    let r = size * 0.5;
    let s = Stroke::new(1.4_f32, color);
    match icon {
        VectorIcon::Home => {
            // House roof + base + door
            let peak = Pos2::new(c.x, c.y - r * 0.85);
            let left_eave = Pos2::new(c.x - r * 0.9, c.y - r * 0.05);
            let right_eave = Pos2::new(c.x + r * 0.9, c.y - r * 0.05);
            painter.line_segment([left_eave, peak], s);
            painter.line_segment([peak, right_eave], s);
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.65, c.y - r * 0.15),
                Pos2::new(c.x + r * 0.65, c.y + r * 0.82),
            );
            painter.line_segment([body.left_top(), body.left_bottom()], s);
            painter.line_segment([body.left_bottom(), body.right_bottom()], s);
            painter.line_segment([body.right_bottom(), body.right_top()], s);
            painter.line_segment(
                [Pos2::new(c.x, c.y + r * 0.25), Pos2::new(c.x, c.y + r * 0.82)],
                s,
            );
        }
        VectorIcon::Phone => {
            let body = Rect::from_center_size(c, Vec2::new(r * 1.15, r * 1.75));
            painter.rect_stroke(body, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.25, body.bottom() - 2.2),
                    Pos2::new(c.x + r * 0.25, body.bottom() - 2.2),
                ],
                s,
            );
        }
        VectorIcon::Stats => {
            // Activity pulse waveform
            let pts = [
                Pos2::new(c.x - r * 0.95, c.y + r * 0.1),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.1),
                Pos2::new(c.x - r * 0.15, c.y - r * 0.72),
                Pos2::new(c.x + r * 0.22, c.y + r * 0.72),
                Pos2::new(c.x + r * 0.5, c.y - r * 0.15),
                Pos2::new(c.x + r * 0.95, c.y - r * 0.15),
            ];
            for pair in pts.windows(2) {
                painter.line_segment([pair[0], pair[1]], s);
            }
        }
        VectorIcon::Clipboard => {
            let board = Rect::from_min_max(
                Pos2::new(c.x - r * 0.68, c.y - r * 0.62),
                Pos2::new(c.x + r * 0.68, c.y + r * 0.88),
            );
            painter.rect_stroke(board, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            let clip = Rect::from_center_size(
                Pos2::new(c.x, board.top()),
                Vec2::new(r * 0.65, r * 0.36),
            );
            painter.rect_filled(clip, CornerRadius::same(1), color);
        }
        VectorIcon::Timer => {
            let center = Pos2::new(c.x, c.y + r * 0.1);
            painter.circle_stroke(center, r * 0.72, s);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.28, c.y - r * 0.86), Pos2::new(c.x + r * 0.28, c.y - r * 0.86)],
                s,
            );
            painter.line_segment(
                [center, Pos2::new(center.x, center.y - r * 0.42)],
                s,
            );
            painter.line_segment(
                [center, Pos2::new(center.x + r * 0.34, center.y + r * 0.18)],
                s,
            );
        }
        VectorIcon::Notes => {
            let doc = Rect::from_center_size(c, Vec2::new(r * 1.35, r * 1.65));
            painter.rect_stroke(doc, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    Pos2::new(doc.left() + 2.5, c.y - r * 0.25),
                    Pos2::new(doc.right() - 2.5, c.y - r * 0.25),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(doc.left() + 2.5, c.y + r * 0.22),
                    Pos2::new(doc.right() - 4.0, c.y + r * 0.22),
                ],
                s,
            );
        }
        VectorIcon::StyleNotch => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 1.7, r * 1.15));
            painter.rect_stroke(
                box_r,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 4,
                    se: 4,
                },
                s,
                egui::StrokeKind::Inside,
            );
        }
        VectorIcon::StylePill => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 1.7, r * 1.05));
            painter.rect_stroke(box_r, CornerRadius::same(5), s, egui::StrokeKind::Inside);
        }
        VectorIcon::Music => {
            let stem_x1 = c.x - r * 0.22;
            let stem_x2 = c.x + r * 0.52;
            painter.line_segment(
                [Pos2::new(stem_x1, c.y - r * 0.65), Pos2::new(stem_x2, c.y - r * 0.82)],
                Stroke::new(2.0_f32, color),
            );
            painter.line_segment(
                [Pos2::new(stem_x1, c.y - r * 0.65), Pos2::new(stem_x1, c.y + r * 0.45)],
                s,
            );
            painter.line_segment(
                [Pos2::new(stem_x2, c.y - r * 0.82), Pos2::new(stem_x2, c.y + r * 0.30)],
                s,
            );
            painter.circle_filled(Pos2::new(stem_x1 - r * 0.22, c.y + r * 0.48), r * 0.26, color);
            painter.circle_filled(Pos2::new(stem_x2 - r * 0.22, c.y + r * 0.32), r * 0.26, color);
        }
        VectorIcon::MediaPrev => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.65, c.y - r * 0.6), Pos2::new(c.x - r * 0.65, c.y + r * 0.6)],
                Stroke::new(1.8_f32, color),
            );
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - r * 0.42, c.y),
                    Pos2::new(c.x + r * 0.62, c.y - r * 0.6),
                    Pos2::new(c.x + r * 0.62, c.y + r * 0.6),
                ],
                color,
                Stroke::NONE,
            ));
        }
        VectorIcon::MediaPlayPause => {
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - r * 0.72, c.y - r * 0.58),
                    Pos2::new(c.x - r * 0.72, c.y + r * 0.58),
                    Pos2::new(c.x + r * 0.08, c.y),
                ],
                color,
                Stroke::NONE,
            ));
            painter.line_segment(
                [Pos2::new(c.x + r * 0.34, c.y - r * 0.52), Pos2::new(c.x + r * 0.34, c.y + r * 0.52)],
                Stroke::new(1.8_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.70, c.y - r * 0.52), Pos2::new(c.x + r * 0.70, c.y + r * 0.52)],
                Stroke::new(1.8_f32, color),
            );
        }
        VectorIcon::MediaNext => {
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - r * 0.62, c.y - r * 0.6),
                    Pos2::new(c.x - r * 0.62, c.y + r * 0.6),
                    Pos2::new(c.x + r * 0.42, c.y),
                ],
                color,
                Stroke::NONE,
            ));
            painter.line_segment(
                [Pos2::new(c.x + r * 0.65, c.y - r * 0.6), Pos2::new(c.x + r * 0.65, c.y + r * 0.6)],
                Stroke::new(1.8_f32, color),
            );
        }
        VectorIcon::VolDown | VectorIcon::VolUp | VectorIcon::VolMute => {
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - r * 0.85, c.y - r * 0.28),
                    Pos2::new(c.x - r * 0.45, c.y - r * 0.28),
                    Pos2::new(c.x - r * 0.05, c.y - r * 0.68),
                    Pos2::new(c.x - r * 0.05, c.y + r * 0.68),
                    Pos2::new(c.x - r * 0.45, c.y + r * 0.28),
                    Pos2::new(c.x - r * 0.85, c.y + r * 0.28),
                ],
                color,
                Stroke::NONE,
            ));
            match icon {
                VectorIcon::VolDown => {
                    painter.line_segment(
                        [Pos2::new(c.x + r * 0.28, c.y), Pos2::new(c.x + r * 0.78, c.y)],
                        s,
                    );
                }
                VectorIcon::VolUp => {
                    painter.line_segment(
                        [Pos2::new(c.x + r * 0.25, c.y), Pos2::new(c.x + r * 0.82, c.y)],
                        s,
                    );
                    painter.line_segment(
                        [Pos2::new(c.x + r * 0.54, c.y - r * 0.28), Pos2::new(c.x + r * 0.54, c.y + r * 0.28)],
                        s,
                    );
                }
                VectorIcon::VolMute => {
                    painter.line_segment(
                        [Pos2::new(c.x + r * 0.25, c.y - r * 0.3), Pos2::new(c.x + r * 0.78, c.y + r * 0.3)],
                        s,
                    );
                    painter.line_segment(
                        [Pos2::new(c.x + r * 0.78, c.y - r * 0.3), Pos2::new(c.x + r * 0.25, c.y + r * 0.3)],
                        s,
                    );
                }
                _ => {}
            }
        }
        VectorIcon::Upload => {
            painter.line_segment(
                [Pos2::new(c.x, c.y + r * 0.35), Pos2::new(c.x, c.y - r * 0.75)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.45, c.y - r * 0.25), Pos2::new(c.x, c.y - r * 0.75)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.45, c.y - r * 0.25), Pos2::new(c.x, c.y - r * 0.75)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.75, c.y + r * 0.45), Pos2::new(c.x - r * 0.75, c.y + r * 0.78)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.75, c.y + r * 0.78), Pos2::new(c.x + r * 0.75, c.y + r * 0.78)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.75, c.y + r * 0.78), Pos2::new(c.x + r * 0.75, c.y + r * 0.45)],
                s,
            );
        }
        VectorIcon::Copy => {
            let back = Rect::from_min_max(
                Pos2::new(c.x - r * 0.72, c.y - r * 0.75),
                Pos2::new(c.x + r * 0.32, c.y + r * 0.32),
            );
            painter.rect_stroke(back, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            let front = Rect::from_min_max(
                Pos2::new(c.x - r * 0.28, c.y - r * 0.28),
                Pos2::new(c.x + r * 0.75, c.y + r * 0.78),
            );
            painter.rect_stroke(front, CornerRadius::same(2), s, egui::StrokeKind::Inside);
        }
        VectorIcon::OpenFolder => {
            let box_r = Rect::from_min_max(
                Pos2::new(c.x - r * 0.82, c.y - r * 0.32),
                Pos2::new(c.x + r * 0.82, c.y + r * 0.72),
            );
            painter.rect_stroke(box_r, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.82, c.y - r * 0.32), Pos2::new(c.x - r * 0.65, c.y - r * 0.65)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.65, c.y - r * 0.65), Pos2::new(c.x - r * 0.05, c.y - r * 0.65)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.05, c.y - r * 0.65), Pos2::new(c.x + r * 0.12, c.y - r * 0.32)],
                s,
            );
        }
        VectorIcon::ExternalLink => {
            let box_r = Rect::from_min_max(
                Pos2::new(c.x - r * 0.72, c.y - r * 0.32),
                Pos2::new(c.x + r * 0.38, c.y + r * 0.75),
            );
            painter.line_segment([box_r.left_top(), box_r.left_bottom()], s);
            painter.line_segment([box_r.left_bottom(), box_r.right_bottom()], s);
            painter.line_segment([box_r.right_bottom(), Pos2::new(box_r.right(), c.y + r * 0.12)], s);
            painter.line_segment([box_r.left_top(), Pos2::new(c.x - r * 0.1, box_r.top())], s);
            let tip = Pos2::new(c.x + r * 0.75, c.y - r * 0.72);
            painter.line_segment([Pos2::new(c.x - r * 0.08, c.y + r * 0.08), tip], s);
            painter.line_segment([Pos2::new(tip.x - r * 0.45, tip.y), tip], s);
            painter.line_segment([Pos2::new(tip.x, tip.y + r * 0.45), tip], s);
        }
        VectorIcon::Trash => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.75, c.y - r * 0.48), Pos2::new(c.x + r * 0.75, c.y - r * 0.48)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.25, c.y - r * 0.75), Pos2::new(c.x + r * 0.25, c.y - r * 0.75)],
                s,
            );
            let bin = Rect::from_min_max(
                Pos2::new(c.x - r * 0.55, c.y - r * 0.48),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.75),
            );
            painter.rect_stroke(bin, CornerRadius::same(1), s, egui::StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.18, c.y - r * 0.15), Pos2::new(c.x - r * 0.18, c.y + r * 0.45)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.18, c.y - r * 0.15), Pos2::new(c.x + r * 0.18, c.y + r * 0.45)],
                s,
            );
        }
        VectorIcon::QrCode => {
            let tl = Rect::from_min_max(Pos2::new(c.x - r * 0.75, c.y - r * 0.75), Pos2::new(c.x - r * 0.15, c.y - r * 0.15));
            let tr = Rect::from_min_max(Pos2::new(c.x + r * 0.15, c.y - r * 0.75), Pos2::new(c.x + r * 0.75, c.y - r * 0.15));
            let bl = Rect::from_min_max(Pos2::new(c.x - r * 0.75, c.y + r * 0.15), Pos2::new(c.x - r * 0.15, c.y + r * 0.75));
            painter.rect_stroke(tl, CornerRadius::ZERO, s, egui::StrokeKind::Inside);
            painter.rect_stroke(tr, CornerRadius::ZERO, s, egui::StrokeKind::Inside);
            painter.rect_stroke(bl, CornerRadius::ZERO, s, egui::StrokeKind::Inside);
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(c.x + r * 0.25, c.y + r * 0.25), Pos2::new(c.x + r * 0.75, c.y + r * 0.75)),
                CornerRadius::ZERO,
                color,
            );
        }
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let prefix: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{}...", prefix)
    }
}
