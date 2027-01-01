//! `eframe::App` shell wiring `veptron-ui`, `veptron-render`, and `BackendHandle`.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::CreationContext;
use veptron_core::{AppCommand, StreamHealth};
use veptron_render::Lidar3dRenderer;
use veptron_storage::AppConfig;
use veptron_ui::{ActivePage, DashboardShell, DashboardUiState, DashboardViewData, ThemeMode};

use crate::runtime::BackendHandle;

/// Main VEPTRON desktop application implementing `eframe::App`.
pub struct VeptronApp {
    config: AppConfig,
    config_path: PathBuf,
    shell: DashboardShell,
    ui_state: DashboardUiState,
    backend: BackendHandle,
}

impl VeptronApp {
    /// Construct the application, register the `wgpu` 3D renderer, and start background workers.
    pub fn new(
        cc: &CreationContext<'_>,
        config: AppConfig,
        config_path: PathBuf,
    ) -> anyhow::Result<Self> {
        // Initialize persistent wgpu MSAA-4x 3D LiDAR renderer inside egui_wgpu CallbackResources
        if let Some(ref rs) = cc.wgpu_render_state {
            let glb_path = AppConfig::resolve_asset_path(&config.ego_glb_path);
            let renderer = Lidar3dRenderer::new(
                &rs.device,
                rs.target_format,
                glb_path.exists().then_some(glb_path.as_path()),
            );
            rs.renderer.write().callback_resources.insert(renderer);
        } else {
            tracing::warn!("wgpu_render_state unavailable; LiDAR 3D GPU viewport inactive");
        }

        let initial_theme = if config.theme_dark { ThemeMode::Dark } else { ThemeMode::Light };
        let shell = DashboardShell::init(&cc.egui_ctx, initial_theme);

        let mut ui_state = DashboardUiState {
            theme_mode: initial_theme,
            recorder_mode: config.recorder_mode,
            recorder_rate_hz: config.recorder_rate_hz,
            ..DashboardUiState::default()
        };
        ui_state.settings.source_mode = config.source_mode;
        ui_state.settings.ros_ws_url.clone_from(&config.ros_ws_url);
        ui_state.settings.camera_mjpeg_url.clone_from(&config.camera_mjpeg_url);
        ui_state.settings.use_native_ros1 = config.use_native_ros1;
        ui_state.settings.bag_path_input.clone_from(&config.last_bag_path);
        ui_state.settings.bag_loop = config.bag_loop;
        ui_state.settings.bag_speed = config.bag_speed;
        ui_state.settings.selected_profile = config.perception_profile;

        let backend = BackendHandle::spawn(&config, Some(cc.egui_ctx.clone()))?;

        // Auto-open last used rosbag metadata (does not auto-play until user clicks Play)
        if !config.last_bag_path.trim().is_empty()
            && std::path::Path::new(&config.last_bag_path).exists()
        {
            let _ =
                backend.cmd_tx.try_send(AppCommand::OpenBag { path: config.last_bag_path.clone() });
        }

        Ok(Self { config, config_path, shell, ui_state, backend })
    }

    fn persist_config(&mut self) {
        self.config.theme_dark = self.ui_state.theme_mode.is_dark();
        self.config.source_mode = self.ui_state.settings.source_mode;
        self.config.ros_ws_url.clone_from(&self.ui_state.settings.ros_ws_url);
        self.config.camera_mjpeg_url.clone_from(&self.ui_state.settings.camera_mjpeg_url);
        self.config.use_native_ros1 = self.ui_state.settings.use_native_ros1;
        self.config.last_bag_path.clone_from(&self.ui_state.settings.bag_path_input);
        self.config.bag_loop = self.ui_state.settings.bag_loop;
        self.config.bag_speed = self.ui_state.settings.bag_speed;
        self.config.perception_profile = self.ui_state.settings.selected_profile;
        self.config.recorder_mode = self.ui_state.recorder_mode;
        self.config.recorder_rate_hz = self.ui_state.recorder_rate_hz;

        if let Err(err) = self.config.save(&self.config_path) {
            tracing::warn!(error = %err, "failed to save application config");
        }
    }
}

impl eframe::App for VeptronApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Upload any newly fetched raster map tiles into bounded GPU LRU cache
        let mut incoming_tiles = Vec::new();
        while let Ok(tile) = self.backend.tile_resp_rx.try_recv() {
            incoming_tiles.push(tile);
        }
        if !incoming_tiles.is_empty() {
            self.ui_state.map.ingest_tiles(ui.ctx(), incoming_tiles);
        }

        // Only borrow heavy scene/RGB Arcs when their respective pages are active
        let scene = if self.ui_state.active_page == ActivePage::Lidar3d {
            self.backend.scene_rx.borrow().clone()
        } else {
            None
        };
        let rgb = if self.ui_state.active_page == ActivePage::Kamera {
            self.backend.rgb_rx.borrow().clone()
        } else {
            None
        };
        let snap = self.backend.state_rx.borrow().clone();
        let weather = self.backend.weather_rx.borrow().clone();

        let view = DashboardViewData {
            scene,
            rgb,
            telemetry: snap.telemetry,
            stream_health: snap.stream_health,
            source_mode: snap.source_mode,
            connected_topics: snap.connected_topics,
            bag: snap.bag,
            perception: snap.perception,
            recorder: snap.recorder,
            estop_latched: snap.estop_latched,
            route_state: snap.route_state,
            active_mission_name: snap.active_mission_name,
            active_mission_waypoints: snap.active_mission_waypoints,
            weather,
            local_time_hhmm: format_wib_hhmm(),
            trip_dispatch: snap.trip_dispatch,
        };

        let commands = self.shell.show(ui, &mut self.ui_state, &view);
        for cmd in commands {
            if let Err(err) = self.backend.cmd_tx.try_send(cmd) {
                tracing::warn!(error = %err, "backend command channel full");
            }
        }

        // Queue any newly visible slippy map tiles for background fetch
        for coord in self.ui_state.map.drain_tile_requests() {
            let _ = self.backend.tile_req_tx.try_send(coord);
        }

        // Adaptive repaint cadence (Jetson Rule 4.2): 60 FPS only when active stream or UI animation needs it;
        // calm 250 ms idle cadence on static/stopped views to minimize CPU/GPU & lock overhead.
        let active_stream = view.stream_health == StreamHealth::Live;
        let lidar_animating = self.ui_state.active_page == ActivePage::Lidar3d
            && (active_stream
                || self.ui_state.lidar_ui.target_camera.is_some()
                || ui.input(|i| i.pointer.any_down()));
        let needs_fast_repaint = lidar_animating
            || (active_stream && self.ui_state.active_page != ActivePage::Settings)
            || self.ui_state.map.toast.is_some();
        let interval =
            if needs_fast_repaint { Duration::from_millis(16) } else { Duration::from_millis(250) };
        ui.ctx().request_repaint_after(interval);
    }

    fn on_exit(&mut self) {
        self.persist_config();
        self.backend.shutdown();
    }
}

/// Format current local time (WIB UTC+7) in Flutter's `H.mm` style without external crates.
fn format_wib_hhmm() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let wib_secs = secs.saturating_add(7 * 3600);
    let day_secs = wib_secs % 86_400;
    let hh = day_secs / 3600;
    let mm = (day_secs % 3600) / 60;
    format!("{hh}.{mm:02}")
}
