//! Decoupled backend orchestrator bridging `veptron-ui`, `veptron-bag`, `veptron-transport`,
//! `veptron-perception`, and `veptron-storage` via `tokio::sync::watch<Arc<T>>` (drop-oldest).

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};
use veptron_bag::{BagStreamer, TopicKind};
use veptron_core::{
    AppCommand, DataSourceMode, GpsCoord, LidarSceneFrame, RawSensorPacket, RgbFrame, RouteState,
    SafetyStateMachine, StaleWatchdog, StreamHealth, TelemetrySnapshot,
};
use veptron_perception::{PerceptionConfig, RealtimePerceptionEngine};
use veptron_storage::{redact_url_secrets, AppConfig, CsvRecorder, RuntimeEnv};
use veptron_transport::{
    fetch_map_tile_blocking, fetch_weather_blocking, run_mjpeg_client, run_rosbridge_client,
    validate_native_ros1, MapTileKey, NativeRos1Config, RosConnectionStatus, RosPublishCommand,
    WeatherIconKind,
};
use veptron_ui::map_data::WeatherUiIcon;
use veptron_ui::{
    BagUiStatus, CsvRecorderUiStatus, MapTileCoord, MapTileFrame, PerceptionRuntimeInfo,
    TripDispatchStatus, WeatherUiInfo,
};

/// Snapshot of non-heavy backend state streamed to the UI via `watch`.
#[derive(Debug, Clone, Default)]
pub struct BackendStateSnapshot {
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
    pub trip_dispatch: TripDispatchStatus,
}

/// Non-blocking handles held by the `eframe` UI thread.
pub struct BackendHandle {
    pub cmd_tx: mpsc::Sender<AppCommand>,
    pub scene_rx: watch::Receiver<Option<Arc<LidarSceneFrame>>>,
    pub rgb_rx: watch::Receiver<Option<Arc<RgbFrame>>>,
    pub state_rx: watch::Receiver<BackendStateSnapshot>,
    pub weather_rx: watch::Receiver<WeatherUiInfo>,
    pub tile_req_tx: mpsc::Sender<MapTileCoord>,
    pub tile_resp_rx: mpsc::Receiver<MapTileFrame>,
    shutdown_tx: watch::Sender<bool>,
    worker_thread: Option<JoinHandle<()>>,
    tokio_rt: Option<tokio::runtime::Runtime>,
}

impl BackendHandle {
    /// Spawn the Tokio I/O runtime and dedicated Perception + Bag worker thread.
    pub fn spawn(config: &AppConfig, repaint_ctx: Option<egui::Context>) -> anyhow::Result<Self> {
        let tokio_rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("veptron-io")
            .enable_all()
            .build()?;

        let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>(64);
        let (scene_tx, scene_rx) = watch::channel::<Option<Arc<LidarSceneFrame>>>(None);
        let (rgb_tx, rgb_rx) = watch::channel::<Option<Arc<RgbFrame>>>(None);
        let (state_tx, state_rx) =
            watch::channel::<BackendStateSnapshot>(BackendStateSnapshot::default());
        let (weather_tx, weather_rx) = watch::channel::<WeatherUiInfo>(WeatherUiInfo::default());
        let (tile_req_tx, tile_req_rx) = mpsc::channel::<MapTileCoord>(64);
        let (tile_resp_tx, tile_resp_rx) = mpsc::channel::<MapTileFrame>(64);
        let weather_refresh = Arc::new(tokio::sync::Notify::new());
        let (shutdown_tx, shutdown_rx) = watch::channel::<bool>(false);

        let rt_handle = tokio_rt.handle().clone();
        let cfg_clone = config.clone();

        spawn_map_tile_worker(
            &rt_handle,
            tile_req_rx,
            tile_resp_tx,
            shutdown_tx.subscribe(),
            repaint_ctx.clone(),
        );
        spawn_weather_worker(
            &rt_handle,
            weather_tx,
            Arc::clone(&weather_refresh),
            shutdown_tx.subscribe(),
            repaint_ctx.clone(),
        );

        let worker_thread =
            thread::Builder::new().name("veptron-perception".to_owned()).spawn(move || {
                run_perception_worker(
                    cfg_clone,
                    rt_handle,
                    cmd_rx,
                    scene_tx,
                    rgb_tx,
                    state_tx,
                    weather_refresh,
                    shutdown_rx,
                    repaint_ctx,
                );
            })?;

        Ok(Self {
            cmd_tx,
            scene_rx,
            rgb_rx,
            state_rx,
            weather_rx,
            tile_req_tx,
            tile_resp_rx,
            shutdown_tx,
            worker_thread: Some(worker_thread),
            tokio_rt: Some(tokio_rt),
        })
    }

    /// Trigger graceful shutdown of background tasks and join the worker thread.
    pub fn shutdown(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.worker_thread.take() {
            let _ = handle.join();
        }
        if let Some(rt) = self.tokio_rt.take() {
            rt.shutdown_timeout(Duration::from_millis(400));
        }
    }
}

impl Drop for BackendHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct LiveTransportHandles {
    stop_tx: watch::Sender<bool>,
    publish_tx: mpsc::Sender<RosPublishCommand>,
    status_rx: watch::Receiver<RosConnectionStatus>,
    packet_rx: mpsc::Receiver<RawSensorPacket>,
}

impl LiveTransportHandles {
    fn stop(self) {
        let _ = self.stop_tx.send(true);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_perception_worker(
    config: AppConfig,
    rt: tokio::runtime::Handle,
    mut cmd_rx: mpsc::Receiver<AppCommand>,
    scene_tx: watch::Sender<Option<Arc<LidarSceneFrame>>>,
    rgb_tx: watch::Sender<Option<Arc<RgbFrame>>>,
    state_tx: watch::Sender<BackendStateSnapshot>,
    weather_refresh: Arc<tokio::sync::Notify>,
    shutdown_rx: watch::Receiver<bool>,
    repaint_ctx: Option<egui::Context>,
) {
    let perc_cfg = PerceptionConfig {
        rig_extrinsics_path: AppConfig::resolve_asset_path(&config.rig_extrinsics_path),
        models_dir: AppConfig::resolve_asset_path(&config.models_dir),
        profile: config.perception_profile,
    };

    let mut engine = match RealtimePerceptionEngine::new(&perc_cfg) {
        Ok(eng) => eng,
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize RealtimePerceptionEngine");
            return;
        }
    };
    let default_map = veptron_ui::OfflineMapBundle::load_default();
    if let Some(trip) = default_map.predefined_trips.first() {
        engine.set_reference_waypoints(trip.waypoints.clone());
    }

    let mut streamer: Option<BagStreamer> = None;
    let mut live: Option<LiveTransportHandles> = None;
    let mut safety = SafetyStateMachine::new();
    let mut watchdog = StaleWatchdog::default();
    let mut recorder: Option<CsvRecorder> = None;

    let mut snapshot = BackendStateSnapshot {
        source_mode: config.source_mode,
        bag: BagUiStatus {
            loop_enabled: config.bag_loop,
            speed: config.bag_speed,
            ..BagUiStatus::default()
        },
        perception: map_perception_info(&engine),
        ..BackendStateSnapshot::default()
    };

    let mut bag_wall_anchor: Option<(Instant, f64)> = None;
    let mut last_state_push = Instant::now();
    let mut trip_seq = 0_u64;
    let (trip_res_tx, mut trip_res_rx) = mpsc::channel::<TripDispatchStatus>(8);
    let _ = state_tx.send(snapshot.clone());

    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        // 0. Drain async trip dispatch completions
        while let Ok(res) = trip_res_rx.try_recv() {
            snapshot.trip_dispatch = res;
            let _ = state_tx.send(snapshot.clone());
            if let Some(ref ctx) = repaint_ctx {
                ctx.request_repaint();
            }
        }

        // 1. Process all pending UI commands without blocking
        while let Ok(cmd) = cmd_rx.try_recv() {
            handle_command(
                cmd,
                &config,
                &rt,
                &mut engine,
                &mut streamer,
                &mut live,
                &mut safety,
                &mut watchdog,
                &mut recorder,
                &mut snapshot,
                &mut bag_wall_anchor,
                &scene_tx,
                &rgb_tx,
                &state_tx,
                &mut trip_seq,
                &trip_res_tx,
                &weather_refresh,
            );
        }

        // 2. Sync live connection status
        if let Some(ref l) = live {
            let st = l.status_rx.borrow().clone();
            snapshot.connected_topics = if st.connected { st.subscribed_topics } else { 0 };
        } else {
            snapshot.connected_topics = 0;
        }

        // 3. Ingest packets from active source into the SINGLE causal RealtimePerceptionEngine
        let mut emitted_frame = false;
        let mut idle_sleep = Duration::from_millis(12);

        match snapshot.source_mode {
            DataSourceMode::DirectRosbag => {
                if snapshot.bag.is_playing && !snapshot.bag.is_paused {
                    if let Some(ref mut bag) = streamer {
                        idle_sleep = Duration::from_millis(2);
                        // Process a bounded batch per tick to maintain responsive UI commands
                        for _ in 0..24 {
                            match bag.next_packet() {
                                Ok(Some((bag_ts, pkt))) => {
                                    // Real-time pacing according to bag.speed
                                    let (anchor_wall, anchor_bag) =
                                        *bag_wall_anchor.get_or_insert((Instant::now(), bag_ts));
                                    let bag_dt = (bag_ts - anchor_bag).max(0.0);
                                    let target_wall = Duration::from_secs_f64(
                                        bag_dt / bag.settings.speed.max(0.25),
                                    );
                                    let elapsed = anchor_wall.elapsed();
                                    if target_wall > elapsed + Duration::from_millis(2) {
                                        let wait =
                                            (target_wall - elapsed).min(Duration::from_millis(25));
                                        thread::sleep(wait);
                                    }

                                    let got_frame = feed_packet(
                                        pkt,
                                        &mut engine,
                                        &mut watchdog,
                                        &scene_tx,
                                        &rgb_tx,
                                    );
                                    snapshot.bag.position_s =
                                        (bag_ts - bag.metadata().start_time_s).max(0.0);
                                    if got_frame {
                                        emitted_frame = true;
                                        break;
                                    }
                                }
                                Ok(None) => {
                                    // End of non-looping bag: clear all visualization & telemetry state
                                    snapshot.bag.is_playing = false;
                                    snapshot.bag.is_paused = false;
                                    snapshot.bag.position_s = 0.0;
                                    bag.reset();
                                    engine.reset_temporal();
                                    watchdog.reset();
                                    bag_wall_anchor = None;
                                    let _ = scene_tx.send(None);
                                    let _ = rgb_tx.send(None);
                                    break;
                                }
                                Err(err) => {
                                    tracing::warn!(error = %err, "rosbag packet read error");
                                    snapshot.bag.is_playing = false;
                                    snapshot.bag.is_paused = false;
                                    engine.reset_temporal();
                                    watchdog.reset();
                                    bag_wall_anchor = None;
                                    let _ = scene_tx.send(None);
                                    let _ = rgb_tx.send(None);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            DataSourceMode::LiveVehicle => {
                if let Some(ref mut l) = live {
                    idle_sleep = Duration::from_millis(4);
                    let mut processed = 0usize;
                    while processed < 32 {
                        match l.packet_rx.try_recv() {
                            Ok(pkt) => {
                                processed += 1;
                                if feed_packet(pkt, &mut engine, &mut watchdog, &scene_tx, &rgb_tx)
                                {
                                    emitted_frame = true;
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        }

        // 4. Evaluate 3.0s StaleWatchdog & clear stale 3D/RGB/telemetry state automatically (Safety Rule 5.4)
        let health = watchdog.health(Instant::now());
        if health == StreamHealth::Stale {
            if scene_tx.borrow().is_some() {
                let _ = scene_tx.send(None);
            }
            if rgb_tx.borrow().is_some() {
                let _ = rgb_tx.send(None);
            }
            engine.reset_temporal();
        }
        snapshot.stream_health = health;
        snapshot.telemetry = engine.telemetry().clone();
        snapshot.estop_latched = safety.is_estop_latched();
        snapshot.route_state = safety.route_state();

        // 5. Optional CSV Recording (only writes to disk when actively recording)
        if let Some(ref mut rec) = recorder {
            let ranges = extract_downsampled_ranges(scene_tx.borrow().as_deref());
            match rt.block_on(rec.maybe_record(&snapshot.telemetry, &ranges)) {
                Ok(_) => {
                    snapshot.recorder.is_recording = true;
                    snapshot.recorder.rows_written = rec.rows_written();
                    snapshot.recorder.elapsed_s = rec.elapsed_s();
                    snapshot.recorder.output_path = rec.path().display().to_string();
                }
                Err(err) => {
                    tracing::warn!(error = %err, "CSV record write failed");
                }
            }
        }

        // 6. Publish UI state snapshot (on new frame or every 80ms)
        if emitted_frame || last_state_push.elapsed() >= Duration::from_millis(80) {
            snapshot.perception.estimated_ram_mb = estimate_process_ram_mb();
            let _ = state_tx.send(snapshot.clone());
            last_state_push = Instant::now();
            if let Some(ref ctx) = repaint_ctx {
                ctx.request_repaint();
            }
        }

        if !emitted_frame {
            thread::sleep(idle_sleep);
        }
    }

    // Clean teardown
    if let Some(l) = live.take() {
        l.stop();
    }
    if let Some(rec) = recorder.take() {
        let _ = rt.block_on(rec.finish());
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_command(
    cmd: AppCommand,
    config: &AppConfig,
    rt: &tokio::runtime::Handle,
    engine: &mut RealtimePerceptionEngine,
    streamer: &mut Option<BagStreamer>,
    live: &mut Option<LiveTransportHandles>,
    safety: &mut SafetyStateMachine,
    watchdog: &mut StaleWatchdog,
    recorder: &mut Option<CsvRecorder>,
    snapshot: &mut BackendStateSnapshot,
    bag_wall_anchor: &mut Option<(Instant, f64)>,
    scene_tx: &watch::Sender<Option<Arc<LidarSceneFrame>>>,
    rgb_tx: &watch::Sender<Option<Arc<RgbFrame>>>,
    state_tx: &watch::Sender<BackendStateSnapshot>,
    trip_seq: &mut u64,
    trip_res_tx: &mpsc::Sender<TripDispatchStatus>,
    weather_refresh: &Arc<tokio::sync::Notify>,
) {
    match cmd {
        AppCommand::OpenBag { path } => {
            if let Some(l) = live.take() {
                l.stop();
            }
            snapshot.source_mode = DataSourceMode::DirectRosbag;
            match BagStreamer::open(&path) {
                Ok(mut bag) => {
                    bag.settings.looping = snapshot.bag.loop_enabled;
                    bag.set_speed(snapshot.bag.speed);
                    let m = bag.metadata();
                    snapshot.bag.file_path = Some(path);
                    snapshot.bag.file_size_mb = m.file_size_bytes as f64 / (1024.0 * 1024.0);
                    snapshot.bag.duration_s = m.duration_s;
                    snapshot.bag.position_s = 0.0;
                    snapshot.bag.lidar_frames = m
                        .topics
                        .iter()
                        .filter(|t| TopicKind::from_topic(&t.topic) == Some(TopicKind::Lidar))
                        .map(|t| t.message_count as usize)
                        .sum();
                    snapshot.bag.rgb_frames = m
                        .topics
                        .iter()
                        .filter(|t| TopicKind::from_topic(&t.topic) == Some(TopicKind::Rgb))
                        .map(|t| t.message_count as usize)
                        .sum();
                    snapshot.bag.is_playing = false;
                    snapshot.bag.is_paused = false;
                    *streamer = Some(bag);
                    engine.reset_temporal();
                    watchdog.reset();
                    *bag_wall_anchor = None;
                    let _ = scene_tx.send(None);
                    let _ = rgb_tx.send(None);
                }
                Err(err) => {
                    tracing::warn!(error = %err, "failed to open rosbag");
                }
            }
        }
        AppCommand::BagPlay => {
            snapshot.source_mode = DataSourceMode::DirectRosbag;
            if streamer.is_some() {
                snapshot.bag.is_playing = true;
                snapshot.bag.is_paused = false;
                watchdog.set_paused(false);
                *bag_wall_anchor = None;
            }
        }
        AppCommand::BagPause => {
            snapshot.bag.is_paused = true;
            watchdog.set_paused(true);
            *bag_wall_anchor = None;
        }
        AppCommand::BagStop => {
            snapshot.bag.is_playing = false;
            snapshot.bag.is_paused = false;
            snapshot.bag.position_s = 0.0;
            if let Some(ref mut bag) = streamer {
                bag.reset();
            }
            engine.reset_temporal();
            watchdog.reset();
            *bag_wall_anchor = None;
            let _ = scene_tx.send(None);
            let _ = rgb_tx.send(None);
        }
        AppCommand::BagSeekFraction(frac) => {
            if let Some(ref mut bag) = streamer {
                bag.seek_fraction(frac);
                snapshot.bag.position_s =
                    (bag.current_time_s() - bag.metadata().start_time_s).max(0.0);
                engine.reset_temporal();
                *bag_wall_anchor = None;
            }
        }
        AppCommand::BagSetSpeed(spd) => {
            let clamped = spd.clamp(0.25, 4.0);
            snapshot.bag.speed = clamped;
            if let Some(ref mut bag) = streamer {
                bag.set_speed(clamped);
            }
            *bag_wall_anchor = None;
        }
        AppCommand::BagSetLoop(looping) => {
            snapshot.bag.loop_enabled = looping;
            if let Some(ref mut bag) = streamer {
                bag.settings.looping = looping;
            }
        }
        AppCommand::ConnectLive { ros_ws_url, camera_mjpeg_url, use_native_ros1 } => {
            if let Some(l) = live.take() {
                l.stop();
            }
            snapshot.source_mode = DataSourceMode::LiveVehicle;
            snapshot.bag.is_playing = false;
            if use_native_ros1 {
                if let Err(err) = validate_native_ros1(&NativeRos1Config::default()) {
                    tracing::info!(reason = %err, "using rosbridge WebSocket transport");
                }
            }
            tracing::info!(
                ws = %redact_url_secrets(&ros_ws_url),
                cam = %redact_url_secrets(&camera_mjpeg_url),
                "connecting live vehicle transport"
            );
            let (stop_tx, stop_rx_ws) = watch::channel(false);
            let stop_rx_cam = stop_tx.subscribe();
            let (packet_tx, packet_rx) = mpsc::channel::<RawSensorPacket>(128);
            let (publish_tx, publish_rx) = mpsc::channel::<RosPublishCommand>(32);
            let (status_tx, status_rx) = watch::channel(RosConnectionStatus::default());

            let pkt_tx_cam = packet_tx.clone();
            rt.spawn(run_rosbridge_client(
                ros_ws_url, packet_tx, publish_rx, status_tx, stop_rx_ws,
            ));
            rt.spawn(run_mjpeg_client(camera_mjpeg_url, pkt_tx_cam, stop_rx_cam));

            *live = Some(LiveTransportHandles { stop_tx, publish_tx, status_rx, packet_rx });
            engine.reset_temporal();
            watchdog.reset();
            let _ = scene_tx.send(None);
            let _ = rgb_tx.send(None);
        }
        AppCommand::Disconnect => {
            if let Some(l) = live.take() {
                l.stop();
            }
            engine.reset_temporal();
            watchdog.reset();
            let _ = scene_tx.send(None);
            let _ = rgb_tx.send(None);
        }
        AppCommand::SetPerceptionProfile(profile) => {
            if let Err(err) = engine.set_profile(profile) {
                tracing::warn!(error = %err, "failed to switch perception profile");
            }
            snapshot.perception = map_perception_info(engine);
        }
        AppCommand::SetMissionRoute { name, waypoints } => {
            engine.set_mission_waypoints(waypoints.clone());
            snapshot.active_mission_name = Some(name);
            snapshot.active_mission_waypoints = waypoints.clone();
            safety.preview_route();
            if let Some(ref l) = live {
                let _ = l.publish_tx.try_send(RosPublishCommand::WaypointsArray(waypoints));
            }
        }
        AppCommand::StartTrip { trip_name, description, destination, waypoints } => {
            *trip_seq = trip_seq.saturating_add(1);
            let seq = *trip_seq;
            snapshot.trip_dispatch =
                TripDispatchStatus::Sending { seq, trip_name: trip_name.clone() };
            let _ = state_tx.send(snapshot.clone());

            let ros_connected = live.as_ref().is_some_and(|l| l.status_rx.borrow().connected);
            let bag_playing = snapshot.bag.is_playing && !snapshot.bag.is_paused;

            if ros_connected {
                engine.set_mission_waypoints(waypoints.clone());
                snapshot.active_mission_name = Some(trip_name.clone());
                snapshot.active_mission_waypoints = waypoints.clone();
                safety.preview_route();
                let _ = safety.start_navigation();

                if let Some(ref l) = live {
                    let pub_tx = l.publish_tx.clone();
                    let res_tx = trip_res_tx.clone();
                    rt.spawn(async move {
                        let _ =
                            pub_tx.send(RosPublishCommand::WaypointsArray(waypoints.clone())).await;
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        let _ = pub_tx
                            .send(RosPublishCommand::TripData {
                                name: trip_name.clone(),
                                description,
                                waypoints,
                            })
                            .await;
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        let _ = pub_tx
                            .send(RosPublishCommand::DestinationCoordinate(destination))
                            .await;
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        let _ = pub_tx
                            .send(RosPublishCommand::NavigationCommand("start".to_owned()))
                            .await;
                        let _ = res_tx.send(TripDispatchStatus::Started { seq, trip_name }).await;
                    });
                }
            } else if bag_playing {
                engine.set_mission_waypoints(waypoints.clone());
                snapshot.active_mission_name = Some(trip_name.clone());
                snapshot.active_mission_waypoints = waypoints;
                safety.preview_route();
                let _ = safety.start_navigation();
                let res_tx = trip_res_tx.clone();
                rt.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let _ = res_tx.send(TripDispatchStatus::Started { seq, trip_name }).await;
                });
            } else {
                let res_tx = trip_res_tx.clone();
                rt.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(450)).await;
                    let _ = res_tx
                        .send(TripDispatchStatus::Failed {
                            seq,
                            reason: "Failed to start trip. Make sure the system is active."
                                .to_owned(),
                        })
                        .await;
                });
            }
        }
        AppCommand::StartNavigation => {
            if let Err(err) = safety.start_navigation() {
                tracing::warn!(error = %err, "navigation start blocked by safety interlock");
            } else if let Some(ref l) = live {
                let _ =
                    l.publish_tx.try_send(RosPublishCommand::NavigationCommand("START".to_owned()));
                let _ =
                    l.publish_tx.try_send(RosPublishCommand::ControlMode("AUTONOMOUS".to_owned()));
            }
        }
        AppCommand::CancelNavigation => {
            if let Err(err) = safety.cancel_navigation(true) {
                tracing::warn!(error = %err, "navigation cancel failed");
            } else {
                engine.set_mission_waypoints(Vec::new());
                snapshot.active_mission_waypoints.clear();
                if let Some(ref l) = live {
                    let _ = l
                        .publish_tx
                        .try_send(RosPublishCommand::NavigationCommand("stop".to_owned()));
                    let _ =
                        l.publish_tx.try_send(RosPublishCommand::ControlMode("MANUAL".to_owned()));
                }
            }
        }
        AppCommand::RefreshWeather => {
            weather_refresh.notify_one();
        }
        AppCommand::TriggerEmergencyStop => {
            safety.trigger_estop();
            if let Some(ref l) = live {
                let _ = l.publish_tx.try_send(RosPublishCommand::EmergencyStop(true));
                let _ = l.publish_tx.try_send(RosPublishCommand::ControlMode("MANUAL".to_owned()));
            }
            tracing::warn!("EMERGENCY STOP latched by operator");
        }
        AppCommand::ReleaseEmergencyStop => {
            if let Ok(()) = safety.release_estop(true) {
                if let Some(ref l) = live {
                    let _ = l.publish_tx.try_send(RosPublishCommand::EmergencyStop(false));
                }
                tracing::info!("Emergency stop released by operator");
            }
        }
        AppCommand::StartCsvRecording { mode, rate_hz } => {
            if recorder.is_none() {
                let dir = PathBuf::from(&config.recordings_dir);
                match rt.block_on(CsvRecorder::start(&dir, mode, rate_hz)) {
                    Ok(rec) => {
                        snapshot.recorder = CsvRecorderUiStatus {
                            is_recording: true,
                            mode: rec.mode(),
                            rate_hz: rec.rate_hz(),
                            rows_written: 0,
                            elapsed_s: 0.0,
                            output_path: rec.path().display().to_string(),
                        };
                        *recorder = Some(rec);
                    }
                    Err(err) => tracing::warn!(error = %err, "failed to start CSV recorder"),
                }
            }
        }
        AppCommand::StopCsvRecording => {
            if let Some(rec) = recorder.take() {
                match rt.block_on(rec.finish()) {
                    Ok((path, rows)) => {
                        tracing::info!(path = %path.display(), rows, "CSV recording saved");
                    }
                    Err(err) => tracing::warn!(error = %err, "failed to flush CSV recorder"),
                }
                snapshot.recorder.is_recording = false;
            }
        }
    }
}

fn feed_packet(
    pkt: RawSensorPacket,
    engine: &mut RealtimePerceptionEngine,
    watchdog: &mut StaleWatchdog,
    scene_tx: &watch::Sender<Option<Arc<LidarSceneFrame>>>,
    rgb_tx: &watch::Sender<Option<Arc<RgbFrame>>>,
) -> bool {
    if let RawSensorPacket::Rgb(ref img) = pkt {
        let _ = rgb_tx.send(Some(Arc::clone(img)));
    }
    match engine.ingest_packet(pkt) {
        Ok(Some(scene)) => {
            watchdog.mark_fresh(Instant::now());
            if let Some(rgb) = engine.latest_rgb() {
                let _ = rgb_tx.send(Some(rgb));
            }
            let _ = scene_tx.send(Some(scene));
            true
        }
        Ok(None) => false,
        Err(err) => {
            tracing::warn!(error = %err, "perception frame error");
            false
        }
    }
}

fn map_perception_info(engine: &RealtimePerceptionEngine) -> PerceptionRuntimeInfo {
    let info = engine.runtime_info();
    PerceptionRuntimeInfo {
        profile: info.profile,
        active_ep: info.backend.label().to_owned(),
        yolo_loaded: info.yolo_model.is_some(),
        centerpoint_loaded: info.centerpoint_variant.is_some(),
        estimated_ram_mb: estimate_process_ram_mb(),
    }
}

fn extract_downsampled_ranges(scene: Option<&LidarSceneFrame>) -> Vec<f32> {
    let Some(sc) = scene else {
        return Vec::new();
    };
    let step = (sc.points.len() / 36).max(1);
    sc.points
        .iter()
        .step_by(step)
        .take(36)
        .map(|p| (p.pos[0] * p.pos[0] + p.pos[1] * p.pos[1]).sqrt())
        .collect()
}

fn spawn_map_tile_worker(
    rt: &tokio::runtime::Handle,
    mut req_rx: mpsc::Receiver<MapTileCoord>,
    resp_tx: mpsc::Sender<MapTileFrame>,
    mut shutdown_rx: watch::Receiver<bool>,
    repaint_ctx: Option<egui::Context>,
) {
    let cache_root = PathBuf::from("cache").join("tiles");
    let sem = Arc::new(tokio::sync::Semaphore::new(4));
    rt.spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                maybe_coord = req_rx.recv() => {
                    let Some(coord) = maybe_coord else { break };
                    let Ok(permit) = Arc::clone(&sem).acquire_owned().await else { break };
                    let tx = resp_tx.clone();
                    let cache = cache_root.clone();
                    let ctx = repaint_ctx.clone();
                    tokio::task::spawn_blocking(move || {
                        let _permit = permit;
                        let key = MapTileKey { z: coord.z, x: coord.x, y: coord.y, dark: coord.dark };
                        if let Ok(decoded) = fetch_map_tile_blocking(key, Some(cache.as_path())) {
                            let frame = MapTileFrame {
                                coord,
                                width: decoded.width,
                                height: decoded.height,
                                rgba: decoded.rgba,
                            };
                            if tx.try_send(frame).is_ok() {
                                if let Some(ref c) = ctx {
                                    c.request_repaint();
                                }
                            }
                        }
                    });
                }
            }
        }
    });
}

fn spawn_weather_worker(
    rt: &tokio::runtime::Handle,
    weather_tx: watch::Sender<WeatherUiInfo>,
    refresh_notify: Arc<tokio::sync::Notify>,
    mut shutdown_rx: watch::Receiver<bool>,
    repaint_ctx: Option<egui::Context>,
) {
    let api_key = RuntimeEnv::load_optional(".env").get("WEATHER_API_KEY").unwrap_or_default();
    if api_key.trim().is_empty() || api_key.contains("your_weather_api_key") {
        let _ = weather_tx.send(WeatherUiInfo {
            has_error: true,
            condition: "Offline".to_owned(),
            ..WeatherUiInfo::default()
        });
        return;
    }
    rt.spawn(async move {
        loop {
            if *shutdown_rx.borrow() {
                break;
            }
            let _ = weather_tx.send(WeatherUiInfo { is_loading: true, ..WeatherUiInfo::default() });
            if let Some(ref c) = repaint_ctx {
                c.request_repaint();
            }

            let key = api_key.clone();
            match tokio::task::spawn_blocking(move || {
                fetch_weather_blocking(&key, "Bandung,Indonesia")
            })
            .await
            {
                Ok(Ok(snap)) => {
                    let icon = match snap.icon_kind {
                        WeatherIconKind::Clear => WeatherUiIcon::Clear,
                        WeatherIconKind::Cloudy => WeatherUiIcon::Cloudy,
                        WeatherIconKind::Rain => WeatherUiIcon::Rain,
                        WeatherIconKind::Storm => WeatherUiIcon::Storm,
                        WeatherIconKind::Fog => WeatherUiIcon::Fog,
                    };
                    let _ = weather_tx.send(WeatherUiInfo {
                        temp_c: snap.temp_c,
                        condition: snap.condition,
                        icon,
                        is_loading: false,
                        has_error: !snap.is_live,
                        is_live: snap.is_live,
                    });
                }
                _ => {
                    let _ = weather_tx.send(WeatherUiInfo {
                        is_loading: false,
                        has_error: true,
                        ..WeatherUiInfo::default()
                    });
                }
            }
            if let Some(ref c) = repaint_ctx {
                c.request_repaint();
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(600)) => {}
                _ = refresh_notify.notified() => {}
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
        }
    });
}

fn estimate_process_ram_mb() -> f32 {
    // Lightweight Linux /proc/self/statm reader on Jetson; conservative estimate elsewhere
    #[cfg(target_os = "linux")]
    {
        if let Ok(statm) = std::fs::read_to_string("/proc/self/statm") {
            if let Some(rss_pages) =
                statm.split_whitespace().nth(1).and_then(|s| s.parse::<u64>().ok())
            {
                return (rss_pages * 4096) as f32 / (1024.0 * 1024.0);
            }
        }
    }
    0.0
}
