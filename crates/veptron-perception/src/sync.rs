//! Stage 1: 100% Causal Approximate-Time Sensor Synchronizer (±50 ms, anchored on 10 Hz LiDAR).
//!
//! Shared identically between `DirectBagSource` and `LiveRosSource`, keeping bounded ring
//! buffers in RAM with zero disk I/O.

use std::collections::VecDeque;
use std::sync::Arc;

use veptron_core::{
    haversine_meters, wrap_pi, CameraIntrinsics, DepthFrame, GpsCoord, LidarScanRaw, OdomPose,
    RawSensorPacket, RgbFrame, Se2Pose, TelemetrySnapshot, DEFAULT_SYNC_TOL_S,
};

const MAX_IMAGE_QUEUE: usize = 8;
const MAX_POSE_QUEUE: usize = 64;

/// Causally aligned sensor bundle anchored on a single LiDAR scan.
#[derive(Debug, Clone)]
pub struct SyncedFrameBundle {
    pub timestamp_s: f64,
    pub lidar: Arc<LidarScanRaw>,
    pub rgb: Option<Arc<RgbFrame>>,
    pub depth: Option<Arc<DepthFrame>>,
    pub ego_pose: Se2Pose,
    pub camera_info: Option<CameraIntrinsics>,
    pub telemetry: TelemetrySnapshot,
}

/// Causal sensor synchronizer & rolling telemetry aggregator.
#[derive(Debug)]
pub struct CausalSynchronizer {
    sync_tol_s: f64,
    rgb_buf: VecDeque<Arc<RgbFrame>>,
    depth_buf: VecDeque<Arc<DepthFrame>>,
    odom_buf: VecDeque<OdomPose>,
    camera_info: Option<CameraIntrinsics>,
    latest_lat: Option<(f64, f64)>,
    latest_lon: Option<(f64, f64)>,
    prev_gps: Option<GpsCoord>,
    telemetry: TelemetrySnapshot,
    dead_reckon_pose: Se2Pose,
    last_dr_t: Option<f64>,
    last_imu_t: Option<f64>,
    last_explicit_obstacle_t: Option<f64>,
    last_direct_steering_t: Option<f64>,
    last_direct_cte_t: Option<f64>,
    prev_yaw_sample: Option<(f64, f64)>,
    filtered_steering_deg: f64,
    filtered_cte_m: f64,
    odom_started: bool,
}

impl Default for CausalSynchronizer {
    fn default() -> Self {
        Self::new(DEFAULT_SYNC_TOL_S)
    }
}

impl CausalSynchronizer {
    #[must_use]
    pub fn new(sync_tol_s: f64) -> Self {
        Self {
            sync_tol_s: sync_tol_s.clamp(0.01, 0.5),
            rgb_buf: VecDeque::with_capacity(MAX_IMAGE_QUEUE),
            depth_buf: VecDeque::with_capacity(MAX_IMAGE_QUEUE),
            odom_buf: VecDeque::with_capacity(MAX_POSE_QUEUE),
            camera_info: None,
            latest_lat: None,
            latest_lon: None,
            prev_gps: None,
            telemetry: TelemetrySnapshot {
                battery_pct: 85.0,
                obstacle_position: "none".to_string(),
                ..TelemetrySnapshot::default()
            },
            dead_reckon_pose: Se2Pose::default(),
            last_dr_t: None,
            last_imu_t: None,
            last_explicit_obstacle_t: None,
            last_direct_steering_t: None,
            last_direct_cte_t: None,
            prev_yaw_sample: None,
            filtered_steering_deg: 0.0,
            filtered_cte_m: 0.0,
            odom_started: false,
        }
    }

    /// Reset buffers (e.g. on rosbag Stop, Seek, EOF, Disconnect, or Loop restart).
    pub fn reset(&mut self) {
        self.rgb_buf.clear();
        self.depth_buf.clear();
        self.odom_buf.clear();
        self.latest_lat = None;
        self.latest_lon = None;
        self.prev_gps = None;
        self.dead_reckon_pose = Se2Pose::default();
        self.last_dr_t = None;
        self.last_imu_t = None;
        self.last_explicit_obstacle_t = None;
        self.last_direct_steering_t = None;
        self.last_direct_cte_t = None;
        self.prev_yaw_sample = None;
        self.filtered_steering_deg = 0.0;
        self.filtered_cte_m = 0.0;
        self.odom_started = false;
        self.telemetry = veptron_core::TelemetrySnapshot {
            battery_pct: 85.0,
            obstacle_position: "none".to_string(),
            ..veptron_core::TelemetrySnapshot::default()
        };
    }

    /// Borrow the latest scalar telemetry snapshot.
    #[must_use]
    pub const fn telemetry(&self) -> &TelemetrySnapshot {
        &self.telemetry
    }

    /// Update `nearest_obstacle_m` from LiDAR / 3D perception when no explicit
    /// `/obstacle_distance` or `/vehicle/nearest` topic is actively publishing.
    pub fn set_nearest_obstacle_fallback(&mut self, timestamp_s: f64, meters: f64) {
        if self.last_explicit_obstacle_t.is_none_or(|t| (timestamp_s - t).abs() > 2.0) {
            self.telemetry.nearest_obstacle_m =
                if meters.is_finite() { meters.max(0.0) } else { 0.0 };
        }
    }

    /// Update `steering_angle_deg` from Pure Pursuit / kinematic model when no direct
    /// `/steering_angle` topic has published within the last 2.0 s (matching Flutter `RosService`).
    pub fn set_derived_steering_fallback(&mut self, timestamp_s: f64, raw_deg: f64) {
        if !raw_deg.is_finite() {
            return;
        }
        if self.last_direct_steering_t.is_none_or(|t| (timestamp_s - t).abs() > 2.0) {
            let clamped = raw_deg.clamp(-35.0, 35.0);
            self.filtered_steering_deg = self.filtered_steering_deg * 0.70 + clamped * 0.30;
            self.telemetry.steering_angle_deg = self.filtered_steering_deg;
        }
    }

    /// Update `cte_m` from reference/mission waypoint geometry when no direct `/cte` topic
    /// has published within the last 2.0 s (matching Flutter `RosService._calculateDerivedSteeringAndCte`).
    pub fn set_derived_cte_fallback(&mut self, timestamp_s: f64, raw_cte_m: f64) {
        if !raw_cte_m.is_finite() {
            return;
        }
        if self.last_direct_cte_t.is_none_or(|t| (timestamp_s - t).abs() > 2.0) {
            let clamped = raw_cte_m.clamp(-5.0, 5.0);
            self.filtered_cte_m = self.filtered_cte_m * 0.70 + clamped * 0.30;
            self.telemetry.cte_m = self.filtered_cte_m;
        }
    }

    /// Borrow the latest RGB frame (for the `Kamera` page).
    #[must_use]
    pub fn latest_rgb(&self) -> Option<Arc<RgbFrame>> {
        self.rgb_buf.back().map(Arc::clone)
    }

    /// Ingest a single `RawSensorPacket`. Returns `Some(SyncedFrameBundle)` whenever a
    /// LiDAR scan arrives (the 10 Hz anchor).
    pub fn push(&mut self, pkt: RawSensorPacket) -> Option<SyncedFrameBundle> {
        match pkt {
            RawSensorPacket::Lidar(scan) => Some(self.build_bundle(scan)),
            RawSensorPacket::Rgb(frame) => {
                if self.rgb_buf.len() >= MAX_IMAGE_QUEUE {
                    let _ = self.rgb_buf.pop_front();
                }
                self.rgb_buf.push_back(frame);
                None
            }
            RawSensorPacket::Depth(frame) => {
                if self.depth_buf.len() >= MAX_IMAGE_QUEUE {
                    let _ = self.depth_buf.pop_front();
                }
                self.depth_buf.push_back(frame);
                None
            }
            RawSensorPacket::CameraInfo(info) => {
                self.camera_info = Some(info);
                None
            }
            RawSensorPacket::Imu(imu) => {
                self.telemetry.imu = imu;
                self.last_imu_t = Some(imu.timestamp_s);
                self.telemetry.timestamp_s = imu.timestamp_s;

                // Causal kinematic steering fallback from IMU yaw-rate + velocity when
                // no direct `/steering_angle` topic is active (e.g. Rosbag playback).
                let yaw_rad = imu.yaw_deg.to_radians();
                let mut wz = imu.angular_vel[2];
                if !wz.is_finite() || wz.abs() < 1e-5 {
                    if let Some((pt, pyaw)) = self.prev_yaw_sample {
                        let dt = imu.timestamp_s - pt;
                        if (0.005..=0.5).contains(&dt) {
                            wz = wrap_pi(yaw_rad - pyaw) / dt;
                        }
                    }
                }
                self.prev_yaw_sample = Some((imu.timestamp_s, yaw_rad));

                if self.last_direct_steering_t.is_none_or(|t| (imu.timestamp_s - t).abs() > 2.0) {
                    let v_ms = self.telemetry.speed_kmh / 3.6;
                    if v_ms > 0.3 && wz.is_finite() {
                        // Bicycle model (wheelbase = 1.6 m, MEVI sign: + right, - left)
                        let delta_rad = (1.6 * wz).atan2(v_ms.max(0.8));
                        let raw_deg = (-delta_rad.to_degrees()).clamp(-35.0, 35.0);
                        self.filtered_steering_deg =
                            self.filtered_steering_deg * 0.70 + raw_deg * 0.30;
                    } else {
                        self.filtered_steering_deg *= 0.85;
                    }
                    self.telemetry.steering_angle_deg = self.filtered_steering_deg;
                }
                None
            }
            RawSensorPacket::Odom(odom) => {
                self.ingest_odom(odom);
                None
            }
            RawSensorPacket::Latitude { timestamp_s, value } => {
                self.latest_lat = Some((timestamp_s, value));
                self.update_gps(timestamp_s);
                None
            }
            RawSensorPacket::Longitude { timestamp_s, value } => {
                self.latest_lon = Some((timestamp_s, value));
                self.update_gps(timestamp_s);
                None
            }
            RawSensorPacket::VelocityMs { timestamp_s, value } => {
                let speed_kmh = (value * 3.6).abs();
                self.telemetry.speed_kmh = if speed_kmh < 0.05 { 0.0 } else { speed_kmh };
                self.telemetry.timestamp_s = timestamp_s;
                self.advance_dead_reckoning(timestamp_s, value);
                None
            }
            RawSensorPacket::SteeringAngleDeg { timestamp_s, value } => {
                self.telemetry.steering_angle_deg = value;
                self.filtered_steering_deg = value;
                self.last_direct_steering_t = Some(timestamp_s);
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::CteMeters { timestamp_s, value } => {
                self.telemetry.cte_m = value;
                self.filtered_cte_m = value;
                self.last_direct_cte_t = Some(timestamp_s);
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::HeadingErrorDeg { timestamp_s, value } => {
                self.telemetry.heading_error_deg = value;
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::YawRad { timestamp_s, value } => {
                // Keep `/imu` quaternion orientation as primary source so secondary yaw topics
                // cannot alternate and cause zig-zag spikes in IMU Yaw telemetry.
                if self.last_imu_t.is_none_or(|t| (timestamp_s - t).abs() > 2.0) {
                    self.telemetry.imu.yaw_deg = wrap_pi(value).to_degrees();
                }
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::BatteryPct { timestamp_s, value } => {
                self.telemetry.battery_pct = value.clamp(0.0, 100.0);
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::CbfBarrier { timestamp_s, value } => {
                self.telemetry.cbf_barrier_value = value;
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::CbfActive { timestamp_s, active } => {
                self.telemetry.cbf_active = active;
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
            RawSensorPacket::ObstacleDistance { timestamp_s, meters } => {
                self.telemetry.nearest_obstacle_m = meters.max(0.0);
                self.last_explicit_obstacle_t = Some(timestamp_s);
                self.telemetry.timestamp_s = timestamp_s;
                None
            }
        }
    }

    fn ingest_odom(&mut self, odom: OdomPose) {
        // Drop initial uninitialized identity prefix while ZED visual odometry warms up
        if !self.odom_started {
            let is_identity =
                odom.x.abs() < 1e-6 && odom.y.abs() < 1e-6 && odom.yaw_rad.abs() < 1e-6;
            if is_identity {
                return;
            }
            self.odom_started = true;
        }
        if self.odom_buf.len() >= MAX_POSE_QUEUE {
            let _ = self.odom_buf.pop_front();
        }
        self.odom_buf.push_back(odom);
        self.telemetry.odom = Some(odom);
        self.telemetry.timestamp_s = odom.timestamp_s;
        self.dead_reckon_pose = Se2Pose { x: odom.x, y: odom.y, yaw: odom.yaw_rad };
        self.last_dr_t = Some(odom.timestamp_s);
    }

    fn advance_dead_reckoning(&mut self, t: f64, vel_ms: f64) {
        if let Some(prev_t) = self.last_dr_t {
            let dt = (t - prev_t).clamp(0.0, 0.5);
            if dt > 1e-4 {
                let yaw = self.telemetry.imu.yaw_deg.to_radians();
                self.dead_reckon_pose.x += vel_ms * yaw.cos() * dt;
                self.dead_reckon_pose.y += vel_ms * yaw.sin() * dt;
                self.dead_reckon_pose.yaw = wrap_pi(yaw);
            }
        }
        self.last_dr_t = Some(t);
    }

    fn update_gps(&mut self, timestamp_s: f64) {
        if let (Some((t_lat, lat)), Some((t_lon, lon))) = (self.latest_lat, self.latest_lon) {
            if (t_lat - t_lon).abs() <= 2.0 {
                let gps = GpsCoord { lat, lon };
                if gps.is_valid() {
                    if let Some(prev) = self.prev_gps {
                        let step = haversine_meters(prev, gps);
                        if step < 30.0 {
                            self.telemetry.distance_traveled_m += step;
                        }
                    }
                    self.prev_gps = Some(gps);
                    self.telemetry.gps = Some(gps);
                    self.telemetry.timestamp_s = timestamp_s;
                }
            }
        }
    }

    fn nearest_rgb(&self, anchor_t: f64) -> Option<Arc<RgbFrame>> {
        let mut best: Option<(f64, &Arc<RgbFrame>)> = None;
        for f in &self.rgb_buf {
            let dt = (f.timestamp_s - anchor_t).abs();
            if dt <= self.sync_tol_s && best.is_none_or(|(bdt, _)| dt < bdt) {
                best = Some((dt, f));
            }
        }
        best.map(|(_, f)| Arc::clone(f)).or_else(|| {
            self.rgb_buf.back().filter(|f| (anchor_t - f.timestamp_s).abs() <= 0.25).map(Arc::clone)
        })
    }

    fn nearest_depth(&self, anchor_t: f64) -> Option<Arc<DepthFrame>> {
        let mut best: Option<(f64, &Arc<DepthFrame>)> = None;
        for f in &self.depth_buf {
            let dt = (f.timestamp_s - anchor_t).abs();
            if dt <= self.sync_tol_s && best.is_none_or(|(bdt, _)| dt < bdt) {
                best = Some((dt, f));
            }
        }
        best.map(|(_, f)| Arc::clone(f)).or_else(|| {
            self.depth_buf
                .back()
                .filter(|f| (anchor_t - f.timestamp_s).abs() <= 0.25)
                .map(Arc::clone)
        })
    }

    fn causal_pose(&self, anchor_t: f64) -> Se2Pose {
        let mut best: Option<(f64, OdomPose)> = None;
        for &o in &self.odom_buf {
            let dt = (o.timestamp_s - anchor_t).abs();
            if dt <= 0.5 && best.is_none_or(|(bdt, _)| dt < bdt) {
                best = Some((dt, o));
            }
        }
        match best {
            Some((_, o)) => Se2Pose { x: o.x, y: o.y, yaw: o.yaw_rad },
            None => self.dead_reckon_pose,
        }
    }

    fn build_bundle(&mut self, lidar: Arc<LidarScanRaw>) -> SyncedFrameBundle {
        let t = lidar.timestamp_s;
        self.telemetry.timestamp_s = t;
        self.telemetry.lidar_point_count = lidar.points.len();

        let mut min_r = f64::INFINITY;
        let mut max_r = 0.0_f64;
        for p in &lidar.points {
            let r = f64::from(p.x).hypot(f64::from(p.y));
            if r > 0.3 {
                min_r = min_r.min(r);
                max_r = max_r.max(r);
            }
        }
        self.telemetry.lidar_min_m = if min_r.is_finite() { min_r } else { 0.0 };
        self.telemetry.lidar_max_m = max_r;

        SyncedFrameBundle {
            timestamp_s: t,
            lidar,
            rgb: self.nearest_rgb(t),
            depth: self.nearest_depth(t),
            ego_pose: self.causal_pose(t),
            camera_info: self.camera_info.clone(),
            telemetry: self.telemetry.clone(),
        }
    }
}
