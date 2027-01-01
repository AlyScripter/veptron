//! View data contracts, bounded telemetry history, and UI-local dashboard state.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};
use veptron_core::{
    DataSourceMode, GpsCoord, LidarSceneFrame, PerceptionProfile, RecordingMode, RgbFrame,
    RingBuffer, RouteState, StreamHealth, TelemetrySnapshot,
};
use veptron_render::{LidarPovMode, LidarRenderOptions, OrbitCamera};

use crate::icons::LucideIcon;
use crate::map_data::{MapTileCoord, MapTileFrame, OfflineMapBundle, WeatherUiInfo};
use crate::theme::ThemeMode;

const MEVICAR_PNG: &[u8] = include_bytes!("../../../assets/images/mevicar.png");

/// Exactly 5 dashboard pages per approved scope (`Depth 3D` and `BEV` excluded).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ActivePage {
    #[default]
    Peta,
    Kamera,
    Lidar3d,
    Data,
    Settings,
}

impl ActivePage {
    pub const ALL: [Self; 5] =
        [Self::Peta, Self::Kamera, Self::Lidar3d, Self::Data, Self::Settings];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Peta => "Map",
            Self::Kamera => "Camera",
            Self::Lidar3d => "LiDAR 3D",
            Self::Data => "Data",
            Self::Settings => "Settings",
        }
    }

    #[must_use]
    pub const fn icon(self) -> LucideIcon {
        match self {
            Self::Peta => LucideIcon::Map,
            Self::Kamera => LucideIcon::Camera,
            Self::Lidar3d => LucideIcon::Radar,
            Self::Data => LucideIcon::Database,
            Self::Settings => LucideIcon::Settings,
        }
    }
}

/// Active chart tab inside the `Data` page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataTab {
    #[default]
    Trajectory,
    SteeringCte,
    ControlImu,
}

/// Live Rosbag playback metadata surfaced to `PlaybackBar` and `Settings`.
#[derive(Debug, Clone, Default)]
pub struct BagUiStatus {
    pub file_path: Option<String>,
    pub file_size_mb: f64,
    pub duration_s: f64,
    pub position_s: f64,
    pub lidar_frames: usize,
    pub rgb_frames: usize,
    pub is_playing: bool,
    pub is_paused: bool,
    pub loop_enabled: bool,
    pub speed: f64,
}

impl BagUiStatus {
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.duration_s > 1e-3 {
            (self.position_s / self.duration_s).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

/// Runtime status of the real-time in-memory perception engine.
#[derive(Debug, Clone)]
pub struct PerceptionRuntimeInfo {
    pub profile: PerceptionProfile,
    pub active_ep: String,
    pub yolo_loaded: bool,
    pub centerpoint_loaded: bool,
    pub estimated_ram_mb: f32,
}

impl Default for PerceptionRuntimeInfo {
    fn default() -> Self {
        Self {
            profile: PerceptionProfile::Balanced,
            active_ep: "Geometric fallback".to_owned(),
            yolo_loaded: false,
            centerpoint_loaded: false,
            estimated_ram_mb: 0.0,
        }
    }
}

/// CSV recorder status shown in the `Data` page side panel.
#[derive(Debug, Clone, Default)]
pub struct CsvRecorderUiStatus {
    pub is_recording: bool,
    pub mode: RecordingMode,
    pub rate_hz: u32,
    pub rows_written: u64,
    pub elapsed_s: f64,
    pub output_path: String,
}

/// Async feedback from backend `TripService::startTrip` dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TripDispatchStatus {
    #[default]
    Idle,
    Sending {
        seq: u64,
        trip_name: String,
    },
    Started {
        seq: u64,
        trip_name: String,
    },
    Failed {
        seq: u64,
        reason: String,
    },
}

/// Read-only backend snapshot passed into `DashboardShell::show` every frame.
#[derive(Debug, Clone, Default)]
pub struct DashboardViewData {
    pub scene: Option<Arc<LidarSceneFrame>>,
    pub rgb: Option<Arc<RgbFrame>>,
    pub telemetry: TelemetrySnapshot,
    pub stream_health: StreamHealth,
    pub source_mode: DataSourceMode,
    pub connected_topics: usize,
    pub bag: BagUiStatus,
    pub perception: PerceptionRuntimeInfo,
    pub recorder: CsvRecorderUiStatus,
    pub estop_latched: bool,
    pub route_state: RouteState,
    pub active_mission_name: Option<String>,
    pub active_mission_waypoints: Vec<GpsCoord>,
    pub weather: WeatherUiInfo,
    pub local_time_hhmm: String,
    pub trip_dispatch: TripDispatchStatus,
}

/// Single telemetry sample retained inside the bounded `Data` chart ring buffer.
#[derive(Debug, Clone, Copy, Default)]
pub struct TelemetrySamplePoint {
    pub t_rel_s: f64,
    pub gps: Option<GpsCoord>,
    pub x_m: f64,
    pub y_m: f64,
    pub speed_kmh: f64,
    pub steering_deg: f64,
    pub cte_m: f64,
    pub heading_err_deg: f64,
    pub cbf_value: f64,
    pub roll_deg: f64,
    pub pitch_deg: f64,
    pub yaw_deg: f64,
}

/// Fixed-capacity telemetry history (600 samples, $O(1)$ memory).
#[derive(Debug, Clone)]
pub struct TelemetryHistory {
    samples: RingBuffer<TelemetrySamplePoint>,
    origin_ts: Option<f64>,
    last_ts: f64,
}

impl Default for TelemetryHistory {
    fn default() -> Self {
        Self::new(600)
    }
}

impl TelemetryHistory {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            samples: RingBuffer::with_capacity(capacity),
            origin_ts: None,
            last_ts: f64::NEG_INFINITY,
        }
    }

    /// Push a fresh telemetry snapshot if its timestamp advanced.
    pub fn record(&mut self, snap: &TelemetrySnapshot) {
        if !snap.timestamp_s.is_finite() || snap.timestamp_s <= self.last_ts + 1e-4 {
            return;
        }
        let t0 = *self.origin_ts.get_or_insert(snap.timestamp_s);
        let (x_m, y_m) = snap.odom.map_or((0.0, 0.0), |o| (o.x, o.y));
        self.samples.push(TelemetrySamplePoint {
            t_rel_s: (snap.timestamp_s - t0).max(0.0),
            gps: snap.gps.filter(|g| g.is_valid()),
            x_m,
            y_m,
            speed_kmh: snap.speed_kmh,
            steering_deg: snap.steering_angle_deg,
            cte_m: snap.cte_m,
            heading_err_deg: snap.heading_error_deg,
            cbf_value: snap.cbf_barrier_value,
            roll_deg: snap.imu.roll_deg,
            pitch_deg: snap.imu.pitch_deg,
            yaw_deg: snap.imu.yaw_deg,
        });
        self.last_ts = snap.timestamp_s;
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.origin_ts = None;
        self.last_ts = f64::NEG_INFINITY;
    }

    pub fn iter(&self) -> impl Iterator<Item = &TelemetrySamplePoint> {
        self.samples.iter()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

/// Toast notification severity matching Flutter `NotificationKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Animated in-app toast notification on the `Peta` page.
#[derive(Debug, Clone)]
pub struct MapToast {
    pub title: Option<String>,
    pub message: String,
    pub kind: ToastKind,
    pub created_at: Instant,
    pub duration: Duration,
}

const MAX_CACHED_MAP_TILES: usize = 128;

/// Interactive camera/pan/zoom, trip search, animation & tile cache state for `Peta`.
pub struct MapUiState {
    pub center: GpsCoord,
    pub target_center: GpsCoord,
    pub zoom: f64,
    pub target_zoom: f64,
    pub vehicle_heading_deg: f64,
    pub last_move_pos: Option<GpsCoord>,
    pub last_anim_instant: Option<Instant>,

    pub search_query: String,
    pub search_dropdown_open: bool,
    pub search_loading: bool,
    pub search_debounce_until: Option<Instant>,
    pub pending_confirm_trip: Option<usize>,
    pub confirm_cancel_nav: bool,
    pub waiting_trip_seq: Option<u64>,
    pub pending_trip_idx: Option<usize>,
    pub handled_trip_seq: u64,

    pub active_trip_name: String,
    pub active_trip_dest_label: String,
    pub active_trip_waypoints: Vec<GpsCoord>,
    pub active_trip_dest: Option<GpsCoord>,
    pub active_trip_dist_km: Option<f64>,
    pub active_trip_eta: Option<String>,
    pub local_route_state: RouteState,
    pub state_transition_at: Option<Instant>,
    pub arrival_notified: bool,

    pub toast: Option<MapToast>,
    pub map_bundle: OfflineMapBundle,

    pub car_sprite_tex: Option<TextureHandle>,
    pub tile_textures: HashMap<MapTileCoord, TextureHandle>,
    pub tile_lru: VecDeque<MapTileCoord>,
    pub requested_tiles: HashSet<MapTileCoord>,
    pub pending_tile_requests: Vec<MapTileCoord>,
}

impl std::fmt::Debug for MapUiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapUiState")
            .field("center", &self.center)
            .field("zoom", &self.zoom)
            .field("local_route_state", &self.local_route_state)
            .field("cached_tiles", &self.tile_textures.len())
            .finish()
    }
}

impl MapUiState {
    /// Show an animated top-center toast notification (auto-dismissed after `secs`).
    pub fn show_toast(
        &mut self,
        title: Option<&str>,
        message: impl Into<String>,
        kind: ToastKind,
        secs: u64,
    ) {
        self.toast = Some(MapToast {
            title: title.map(ToOwned::to_owned),
            message: message.into(),
            kind,
            created_at: Instant::now(),
            duration: Duration::from_secs(secs),
        });
    }

    /// Smoothly glide the map camera to `center` and `zoom`.
    pub fn animate_to(&mut self, center: GpsCoord, zoom: f64) {
        self.target_center = center;
        self.target_zoom = zoom.clamp(12.0, 19.5);
    }

    /// Fit camera smoothly around all active waypoints.
    pub fn fit_to_waypoints(&mut self, wps: &[GpsCoord]) {
        if wps.is_empty() {
            self.animate_to(self.map_bundle.default_center(), 17.5);
            return;
        }
        let mut min_lat = f64::INFINITY;
        let mut max_lat = f64::NEG_INFINITY;
        let mut min_lon = f64::INFINITY;
        let mut max_lon = f64::NEG_INFINITY;
        for w in wps {
            min_lat = min_lat.min(w.lat);
            max_lat = max_lat.max(w.lat);
            min_lon = min_lon.min(w.lon);
            max_lon = max_lon.max(w.lon);
        }
        let center = GpsCoord { lat: 0.5 * (min_lat + max_lat), lon: 0.5 * (min_lon + max_lon) };
        let max_diff = (max_lat - min_lat).max(max_lon - min_lon);
        let zoom = if max_diff < 0.0008 {
            18.6
        } else if max_diff < 0.0016 {
            17.8
        } else if max_diff < 0.0035 {
            17.0
        } else if max_diff < 0.008 {
            16.2
        } else {
            15.2
        };
        self.animate_to(center, zoom);
    }

    /// Upload freshly decoded raster tiles into bounded GPU LRU cache (`<= 128` tiles).
    pub fn ingest_tiles(&mut self, ctx: &egui::Context, tiles: Vec<MapTileFrame>) {
        for tile in tiles {
            if tile.width == 0
                || tile.height == 0
                || tile.rgba.len() != (tile.width as usize) * (tile.height as usize) * 4
            {
                continue;
            }
            let img = ColorImage::from_rgba_unmultiplied(
                [tile.width as usize, tile.height as usize],
                &tile.rgba,
            );
            let name = format!(
                "veptron_tile_{}_{}_{}_{}",
                if tile.coord.dark { "d" } else { "l" },
                tile.coord.z,
                tile.coord.x,
                tile.coord.y
            );
            let handle = ctx.load_texture(name, img, TextureOptions::LINEAR);
            if self.tile_textures.insert(tile.coord, handle).is_none() {
                self.tile_lru.push_back(tile.coord);
            }
            while self.tile_lru.len() > MAX_CACHED_MAP_TILES {
                if let Some(oldest) = self.tile_lru.pop_front() {
                    self.tile_textures.remove(&oldest);
                    self.requested_tiles.remove(&oldest);
                }
            }
        }
    }

    /// Drain queued tile coordinates that need background HTTP fetch.
    pub fn drain_tile_requests(&mut self) -> Vec<MapTileCoord> {
        std::mem::take(&mut self.pending_tile_requests)
    }

    /// Ensure the top-down MEVI vehicle sprite (`assets/images/mevicar.png`) is uploaded once.
    pub fn ensure_car_sprite(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if self.car_sprite_tex.is_none() {
            if let Ok(img) = image::load_from_memory(MEVICAR_PNG) {
                let rgba = img.to_rgba8();
                let ci = ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                self.car_sprite_tex =
                    Some(ctx.load_texture("veptron_mevicar_sprite", ci, TextureOptions::LINEAR));
            }
        }
        self.car_sprite_tex.as_ref().map(TextureHandle::id)
    }

    /// Reset active/preview trip back to idle state (`Tentukan destinasi Anda`).
    pub fn clear_trip(&mut self) {
        self.active_trip_name.clear();
        self.active_trip_dest_label.clear();
        self.active_trip_waypoints.clear();
        self.active_trip_dest = None;
        self.active_trip_dist_km = None;
        self.active_trip_eta = None;
        self.local_route_state = RouteState::NoDestination;
        self.state_transition_at = None;
        self.arrival_notified = false;
    }
}

impl Default for MapUiState {
    fn default() -> Self {
        let bundle = OfflineMapBundle::load_default();
        let center = bundle.default_center();
        Self {
            center,
            target_center: center,
            zoom: 18.8,
            target_zoom: 18.8,
            vehicle_heading_deg: 189.0,
            last_move_pos: None,
            last_anim_instant: None,
            search_query: String::new(),
            search_dropdown_open: false,
            search_loading: false,
            search_debounce_until: None,
            pending_confirm_trip: None,
            confirm_cancel_nav: false,
            waiting_trip_seq: None,
            pending_trip_idx: None,
            handled_trip_seq: 0,
            active_trip_name: String::new(),
            active_trip_dest_label: String::new(),
            active_trip_waypoints: Vec::new(),
            active_trip_dest: None,
            active_trip_dist_km: None,
            active_trip_eta: None,
            local_route_state: RouteState::NoDestination,
            state_transition_at: None,
            arrival_notified: false,
            toast: None,
            map_bundle: bundle,
            car_sprite_tex: None,
            tile_textures: HashMap::new(),
            tile_lru: VecDeque::new(),
            requested_tiles: HashSet::new(),
            pending_tile_requests: Vec::new(),
        }
    }
}

/// Editable form fields on the `Settings` page.
#[derive(Debug, Clone)]
pub struct SettingsFormState {
    pub source_mode: DataSourceMode,
    pub ros_ws_url: String,
    pub camera_mjpeg_url: String,
    pub live_jetson_ip: String,
    pub live_camera_ip: String,
    pub ips_synced_from_urls: bool,
    pub use_native_ros1: bool,
    pub bag_path_input: String,
    pub bag_speed: f64,
    pub bag_loop: bool,
    pub selected_profile: PerceptionProfile,
}

impl Default for SettingsFormState {
    fn default() -> Self {
        Self {
            source_mode: DataSourceMode::DirectRosbag,
            ros_ws_url: "ws://127.0.0.1:9090".to_owned(),
            camera_mjpeg_url:
                "http://127.0.0.1:8080/stream?topic=/zed2i/zed_node/left/image_rect_color"
                    .to_owned(),
            live_jetson_ip: "127.0.0.1".to_owned(),
            live_camera_ip: "127.0.0.1".to_owned(),
            ips_synced_from_urls: false,
            use_native_ros1: false,
            bag_path_input: String::new(),
            bag_speed: 1.0,
            bag_loop: true,
            selected_profile: PerceptionProfile::Balanced,
        }
    }
}

/// Discovered local USB UVC camera entry (for `LocalUvcWidget` parity).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbCameraDevice {
    pub id: String,
    pub label: String,
}

/// UI-local state for the `Kamera` page matching Flutter's `CameraPage`,
/// `ZedCameraStreamWidget`, and `LocalUvcWidget`.
#[derive(Debug, Clone)]
pub struct CameraUiState {
    pub use_ros_stream: bool,
    pub crop_left: bool,
    pub prefer_zed: bool,
    pub usb_devices: Vec<UsbCameraDevice>,
    pub selected_usb_device: Option<String>,
    pub usb_dropdown_open: bool,
    pub usb_initializing_until: Option<Instant>,
    pub usb_error: Option<String>,
    pub ros_connecting_until: Option<Instant>,
    pub ros_error: Option<String>,
    pub fps: u32,
    pub fps_frame_count: u32,
    pub fps_window_start: Instant,
    pub video_fade_started_at: Option<Instant>,
}

impl Default for CameraUiState {
    fn default() -> Self {
        let mut state = Self {
            use_ros_stream: true,
            crop_left: true,
            prefer_zed: true,
            usb_devices: Vec::new(),
            selected_usb_device: None,
            usb_dropdown_open: false,
            usb_initializing_until: None,
            usb_error: None,
            ros_connecting_until: None,
            ros_error: None,
            fps: 0,
            fps_frame_count: 0,
            fps_window_start: Instant::now(),
            video_fade_started_at: None,
        };
        state.refresh_usb_devices();
        state
    }
}

impl CameraUiState {
    /// Safely enumerate local V4L2 video devices on Linux (Jetson Xavier NX); no-op on Windows.
    pub fn refresh_usb_devices(&mut self) {
        #[cfg(target_os = "linux")]
        let devices = {
            let mut list = Vec::new();
            if let Ok(entries) = std::fs::read_dir("/sys/class/video4linux") {
                for entry in entries.flatten() {
                    let id = entry.file_name().to_string_lossy().into_owned();
                    let name_path = entry.path().join("name");
                    let label = std::fs::read_to_string(name_path)
                        .map(|s| s.trim().to_owned())
                        .unwrap_or_default();
                    let display = if label.is_empty() { format!("Camera ({id})") } else { label };
                    list.push(UsbCameraDevice { id, label: display });
                }
            }
            list.sort_by(|a, b| a.id.cmp(&b.id));
            list
        };
        #[cfg(not(target_os = "linux"))]
        let devices: Vec<UsbCameraDevice> = Vec::new();
        self.usb_devices = devices;
        if let Some(ref sel) = self.selected_usb_device {
            if !self.usb_devices.iter().any(|d| &d.id == sel) {
                self.selected_usb_device = None;
            }
        }
        if self.selected_usb_device.is_none() {
            self.selected_usb_device = self.pick_best_usb_device();
        }
    }

    /// Pick a Stereolabs ZED UVC device if present.
    #[must_use]
    pub fn pick_zed_device(&self) -> Option<String> {
        self.usb_devices
            .iter()
            .find(|d| {
                let l = d.label.to_lowercase();
                let id = d.id.to_lowercase();
                l.contains("zed")
                    || l.contains("stereolabs")
                    || l.contains("svo")
                    || l.contains("sl zed")
                    || id.contains("zed")
            })
            .map(|d| d.id.clone())
    }

    #[must_use]
    pub fn pick_best_usb_device(&self) -> Option<String> {
        if self.prefer_zed {
            if let Some(zed) = self.pick_zed_device() {
                return Some(zed);
            }
        }
        self.usb_devices.last().map(|d| d.id.clone())
    }

    /// Update the rolling 1-second FPS counter on each newly received RGB frame.
    pub fn note_frame_received(&mut self) {
        self.fps_frame_count = self.fps_frame_count.saturating_add(1);
        let elapsed_ms = self.fps_window_start.elapsed().as_millis();
        if elapsed_ms >= 1000 {
            self.fps = ((u128::from(self.fps_frame_count) * 1000) / elapsed_ms.max(1)) as u32;
            self.fps_frame_count = 0;
            self.fps_window_start = Instant::now();
        }
        if self.video_fade_started_at.is_none() {
            self.video_fade_started_at = Some(Instant::now());
        }
        self.ros_connecting_until = None;
        self.ros_error = None;
    }

    /// Reset FPS counters when stream disconnects or becomes stale.
    pub fn reset_stream_stats(&mut self) {
        self.fps = 0;
        self.fps_frame_count = 0;
        self.fps_window_start = Instant::now();
        self.video_fade_started_at = None;
    }
}

/// UI-local state for the `LiDAR 3D BEV` page (smooth POV animation, voice toggle, ego yaw).
#[derive(Debug, Clone, Default)]
pub struct LidarUiState {
    pub target_camera: Option<OrbitCamera>,
    pub last_anim_at: Option<Instant>,
    pub voice_muted: bool,
    pub smoothed_ego_yaw_rad: f32,
}

/// UI-local state for the `Data` page matching Flutter's `DataPage`, `DataPageHeader`,
/// `ROSTrajectoryWidget`, and `_RecordingOptionsDialog`.
#[derive(Debug, Clone)]
pub struct DataUiState {
    pub use_map_view: bool,
    pub traj_zoom: f32,
    pub traj_pan: egui::Vec2,
    pub show_rec_settings_modal: bool,
    pub draft_rec_mode: RecordingMode,
    pub draft_rec_interval_ms: u32,
}

impl Default for DataUiState {
    fn default() -> Self {
        Self {
            use_map_view: false,
            traj_zoom: 1.0,
            traj_pan: egui::Vec2::ZERO,
            show_rec_settings_modal: false,
            draft_rec_mode: RecordingMode::Manual,
            draft_rec_interval_ms: 100,
        }
    }
}

/// Persistent UI-local state owned by the frontend shell.
pub struct DashboardUiState {
    pub active_page: ActivePage,
    pub theme_mode: ThemeMode,
    pub theme_toggle_anim_at: Option<Instant>,
    pub camera: OrbitCamera,
    pub lidar_ui: LidarUiState,
    pub camera_ui: CameraUiState,
    pub data_ui: DataUiState,
    pub render_opts: LidarRenderOptions,
    pub show_yolo_2d_overlay: bool,
    pub data_tab: DataTab,
    pub recorder_mode: RecordingMode,
    pub recorder_rate_hz: u32,
    pub map: MapUiState,
    pub settings: SettingsFormState,
    pub history: TelemetryHistory,
    pub show_about_modal: bool,
    pub rgb_texture: Option<TextureHandle>,
    pub last_uploaded_rgb_ts: f64,
}

impl std::fmt::Debug for DashboardUiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DashboardUiState")
            .field("active_page", &self.active_page)
            .field("theme_mode", &self.theme_mode)
            .field("data_tab", &self.data_tab)
            .field("history_len", &self.history.len())
            .finish()
    }
}

impl Default for DashboardUiState {
    fn default() -> Self {
        Self {
            active_page: ActivePage::Peta,
            theme_mode: ThemeMode::Light,
            theme_toggle_anim_at: None,
            camera: OrbitCamera::preset(LidarPovMode::Bev),
            lidar_ui: LidarUiState::default(),
            camera_ui: CameraUiState::default(),
            data_ui: DataUiState::default(),
            render_opts: LidarRenderOptions::default(),
            show_yolo_2d_overlay: false,
            data_tab: DataTab::Trajectory,
            recorder_mode: RecordingMode::Manual,
            recorder_rate_hz: 10,
            map: MapUiState::default(),
            settings: SettingsFormState::default(),
            history: TelemetryHistory::default(),
            show_about_modal: false,
            rgb_texture: None,
            last_uploaded_rgb_ts: f64::NEG_INFINITY,
        }
    }
}
