//! Unified Real-Time In-Memory Perception Engine (Stages 1 -> 2 -> 3).
//!
//! Works identically on packets from `DirectBagSource` (Rosbag) and `LiveRosSource` (Live Vehicle)
//! with zero disk writes and graceful fallback to geometric-only mode when ONNX models are absent.

use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde::Deserialize;
use veptron_core::{
    wrap_pi, CameraIntrinsics, GpsCoord, KinematicPathPredictor, LidarPointGpu, LidarSceneFrame,
    MissionWaypointProjector, ObjectClass, PathKind, PerceptionProfile, PerceptionTimingStats,
    RawSensorPacket, RgbFrame, Se2Pose, TelemetrySnapshot,
};

use crate::centerpoint::{CenterPointBox, CenterPointEngine};
use crate::cp_worker::AsyncCenterPointWorker;
use crate::error::PerceptionError;
use crate::level::{LevelTransform, OnlineLeveler, SweepDensifier};
use crate::lidar_seg::FastLidarSegmenter;
use crate::lshape::{
    erode_mask_5x5, fit_l_shape_zhang2017, oriented_boxes_overlap,
    refine_box_with_constrained_lshape,
};
use crate::ort_env::ExecutionBackend;
use crate::sync::{CausalSynchronizer, SyncedFrameBundle};
use crate::tracker::{CausalTracker3D, FusedDet3D};
use crate::yolo::{bbox_iou_f64, Det2D, YoloSegEngine};

#[derive(Deserialize)]
struct RigExtrinsicsFile {
    #[serde(rename = "T_lidar_to_cam")]
    t_lidar_to_cam: [[f64; 4]; 4],
}

/// Configuration for `RealtimePerceptionEngine`.
#[derive(Debug, Clone)]
pub struct PerceptionConfig {
    pub rig_extrinsics_path: PathBuf,
    pub models_dir: PathBuf,
    pub profile: PerceptionProfile,
}

/// Status summary exposed to the `Settings` page.
#[derive(Debug, Clone)]
pub struct PerceptionRuntimeInfo {
    pub profile: PerceptionProfile,
    pub backend: ExecutionBackend,
    pub yolo_model: Option<String>,
    pub centerpoint_variant: Option<String>,
}

/// Stateful, single-pass, 100% causal perception engine.
#[derive(Debug)]
pub struct RealtimePerceptionEngine {
    sync: CausalSynchronizer,
    leveler: OnlineLeveler,
    densifier: SweepDensifier,
    segmenter: FastLidarSegmenter,
    tracker_3d: CausalTracker3D,
    yolo: Option<YoloSegEngine>,
    centerpoint: Option<AsyncCenterPointWorker>,
    t_lc: [[f64; 4]; 4],
    cam: CameraIntrinsics,
    profile: PerceptionProfile,
    backend: ExecutionBackend,
    models_dir: PathBuf,
    frame_idx: u64,
    cp_generation: u64,
    last_cp_infer_ms: f32,
    last_cp_pose: Se2Pose,
    last_cp_boxes: Vec<CenterPointBox>,
    mission_waypoints: Vec<GpsCoord>,
    reference_waypoints: Vec<GpsCoord>,
    waypoint_projector: MissionWaypointProjector,
    kinematic_predictor: KinematicPathPredictor,
    ema_fps: f32,
    last_frame_instant: Option<Instant>,
    // Reusable hot-path scratch buffers
    raw_xyz_buf: Vec<[f32; 3]>,
    ring_buf: Vec<u16>,
    gpu_pts_buf: Vec<LidarPointGpu>,
}

impl RealtimePerceptionEngine {
    /// Initialize the engine from `rig_extrinsics.json` and optional ONNX models directory.
    pub fn new(config: &PerceptionConfig) -> Result<Self, PerceptionError> {
        let t_lc = load_rig_extrinsics(&config.rig_extrinsics_path)?;
        let prior = LevelTransform::from_calib_prior(&t_lc, 1.5);
        let yolo = YoloSegEngine::try_load(&config.models_dir, config.profile)?;
        let centerpoint = CenterPointEngine::try_load(&config.models_dir, config.profile)?
            .map(AsyncCenterPointWorker::spawn);
        let backend = if yolo.is_some() || centerpoint.is_some() {
            #[cfg(feature = "ai-onnx")]
            {
                crate::ort_env::shared_ort_env()
                    .map(|(_, b)| b)
                    .unwrap_or(ExecutionBackend::CpuOnly)
            }
            #[cfg(not(feature = "ai-onnx"))]
            {
                ExecutionBackend::Disabled
            }
        } else {
            ExecutionBackend::Disabled
        };

        Ok(Self {
            sync: CausalSynchronizer::default(),
            leveler: OnlineLeveler::new(prior),
            densifier: SweepDensifier::new(5),
            segmenter: FastLidarSegmenter::default(),
            tracker_3d: CausalTracker3D::new(),
            yolo,
            centerpoint,
            t_lc,
            cam: CameraIntrinsics::default(),
            profile: config.profile,
            backend,
            models_dir: config.models_dir.clone(),
            frame_idx: 0,
            cp_generation: 0,
            last_cp_infer_ms: 0.0,
            last_cp_pose: Se2Pose::default(),
            last_cp_boxes: Vec::new(),
            mission_waypoints: Vec::new(),
            reference_waypoints: Vec::new(),
            waypoint_projector: MissionWaypointProjector::default(),
            kinematic_predictor: KinematicPathPredictor::default(),
            ema_fps: 0.0,
            last_frame_instant: None,
            raw_xyz_buf: Vec::with_capacity(65_536),
            ring_buf: Vec::with_capacity(65_536),
            gpu_pts_buf: Vec::with_capacity(65_536),
        })
    }

    /// Hot-switch AI model profile (e.g. from `Settings`).
    pub fn set_profile(&mut self, profile: PerceptionProfile) -> Result<(), PerceptionError> {
        if self.profile == profile {
            return Ok(());
        }
        self.profile = profile;
        self.yolo = YoloSegEngine::try_load(&self.models_dir, profile)?;
        // Drop old worker before loading new model so peak RAM stays minimal on Jetson 8 GB
        self.centerpoint = None;
        self.centerpoint = CenterPointEngine::try_load(&self.models_dir, profile)?
            .map(AsyncCenterPointWorker::spawn);
        self.cp_generation = self.cp_generation.wrapping_add(1);
        self.last_cp_infer_ms = 0.0;
        self.last_cp_boxes.clear();
        Ok(())
    }

    /// Update active global mission waypoints from the `Peta` page (pass empty vec to clear).
    pub fn set_mission_waypoints(&mut self, waypoints: Vec<GpsCoord>) {
        self.mission_waypoints = waypoints;
    }

    /// Set fallback campus reference waypoints used for causal CTE computation when
    /// neither `/cte` nor an active mission route is present.
    pub fn set_reference_waypoints(&mut self, waypoints: Vec<GpsCoord>) {
        self.reference_waypoints = waypoints;
    }

    /// Reset all temporal states (call on Rosbag Seek/Loop or Live Reconnect).
    pub fn reset_temporal(&mut self) {
        self.sync.reset();
        self.leveler.reset();
        self.densifier.clear();
        self.tracker_3d.reset();
        self.cp_generation = self.cp_generation.wrapping_add(1);
        self.last_cp_infer_ms = 0.0;
        self.last_cp_boxes.clear();
        self.frame_idx = 0;
        self.last_frame_instant = None;
    }

    #[must_use]
    pub fn runtime_info(&self) -> PerceptionRuntimeInfo {
        PerceptionRuntimeInfo {
            profile: self.profile,
            backend: self.backend,
            yolo_model: self.yolo.as_ref().map(|y| y.model_name().to_string()),
            centerpoint_variant: self.centerpoint.as_ref().map(|c| c.variant_label().to_string()),
        }
    }

    #[must_use]
    pub const fn telemetry(&self) -> &TelemetrySnapshot {
        self.sync.telemetry()
    }

    #[must_use]
    pub fn latest_rgb(&self) -> Option<Arc<RgbFrame>> {
        self.sync.latest_rgb()
    }

    /// Ingest one `RawSensorPacket`. Whenever a 10 Hz LiDAR scan arrives, runs Stages 1–3
    /// completely in memory and returns a GPU-ready `Arc<LidarSceneFrame>`.
    pub fn ingest_packet(
        &mut self,
        pkt: RawSensorPacket,
    ) -> Result<Option<Arc<LidarSceneFrame>>, PerceptionError> {
        let t_sync = Instant::now();
        let Some(bundle) = self.sync.push(pkt) else {
            return Ok(None);
        };
        let sync_ms = t_sync.elapsed().as_secs_f32() * 1000.0;
        let frame = self.process_bundle(&bundle, sync_ms)?;
        Ok(Some(Arc::new(frame)))
    }

    /// Process a causally synchronized bundle through Leveling, AI Fusion, Tracking & Fast LiDAR Seg.
    pub fn process_bundle(
        &mut self,
        bundle: &SyncedFrameBundle,
        sync_ms: f32,
    ) -> Result<LidarSceneFrame, PerceptionError> {
        let t_total = Instant::now();
        if let Some(ref ci) = bundle.camera_info {
            if ci.width > 0 && ci.height > 0 && ci.k[0][0] > 1.0 {
                self.cam = ci.clone();
            }
        }

        // 1. Unpack raw LiDAR points + online ground-plane leveling
        let n_pts = bundle.lidar.points.len();
        self.raw_xyz_buf.clear();
        self.ring_buf.clear();
        self.raw_xyz_buf.reserve(n_pts);
        self.ring_buf.reserve(n_pts);
        for p in &bundle.lidar.points {
            self.raw_xyz_buf.push([p.x, p.y, p.z]);
            self.ring_buf.push(p.ring);
        }

        let level_tf = self.leveler.update_from_scan(&self.raw_xyz_buf);
        let mut pts_lvl = Vec::with_capacity(n_pts);
        for p in &self.raw_xyz_buf {
            let pl = level_tf.to_leveled([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
            pts_lvl.push([pl[0] as f32, pl[1] as f32, pl[2] as f32]);
        }

        // 2. Push into causal 5-sweep densifier
        self.densifier.push(bundle.timestamp_s, bundle.ego_pose, pts_lvl.clone());
        let pts_5sw = self.densifier.collect_in_current(5);
        let pts_3sw = self.densifier.collect_in_current(3);

        // 3. Branch A: Asynchronous 1-slot CenterPoint 360° (strided keyframe + SE(2) odom propagation @ 10 Hz)
        let stride = self.profile.centerpoint_stride();
        let run_cp = stride > 0 && self.frame_idx.is_multiple_of(stride as u64);
        let mut cp_boxes = if let Some(ref cp_worker) = self.centerpoint {
            // Pull newest completed background result matching current temporal generation
            if let Some(res) = cp_worker.poll_latest(self.cp_generation) {
                self.last_cp_pose = res.ego_pose;
                self.last_cp_boxes = res.boxes;
                self.last_cp_infer_ms = res.infer_ms;
            }
            // Submit new keyframe non-blockingly only on stride ticks (preserves Jetson thermal budget)
            if run_cp {
                cp_worker.try_submit(self.cp_generation, bundle.ego_pose, pts_5sw, 0.34);
            }
            propagate_cp_boxes(&self.last_cp_boxes, self.last_cp_pose, bundle.ego_pose)
        } else {
            Vec::new()
        };
        let cp_ms = self.last_cp_infer_ms;

        // Constrained Zhang-2017 refinement on 4-wheel CenterPoint boxes
        for b in &mut cp_boxes {
            if matches!(b.class, ObjectClass::Car | ObjectClass::Truck | ObjectClass::Bus) {
                if let Some((rx, ry, ryaw, _)) =
                    refine_box_with_constrained_lshape(b.x, b.y, b.l, b.w, b.yaw, &pts_3sw)
                {
                    b.x = rx;
                    b.y = ry;
                    b.yaw = ryaw;
                }
            }
        }

        // 4. Branch B: In-memory YOLO11-seg on RGB frame (zero disk)
        let t_yolo = Instant::now();
        let dets_2d: Vec<Det2D> = match (&mut self.yolo, &bundle.rgb) {
            (Some(yolo), Some(rgb)) => yolo.detect(rgb).unwrap_or_default(),
            _ => Vec::new(),
        };
        let yolo_ms = t_yolo.elapsed().as_secs_f32() * 1000.0;

        // 5. Camera-Guided L-Shape Fitting + Late Fusion + CausalTracker3D
        let t_fuse = Instant::now();
        let cam_dets =
            self.build_camera_lshape_dets(&dets_2d, &pts_3sw, bundle.depth.as_deref(), &level_tf);
        let fused = self.late_fuse_camera_and_centerpoint(cam_dets, &cp_boxes, &level_tf);
        let tracked =
            self.tracker_3d.update_with_coast(bundle.timestamp_s, bundle.ego_pose, fused, 3);
        let fusion_ms = t_fuse.elapsed().as_secs_f32() * 1000.0;

        // 6. Stage 3: Fast Geometric 6-Class LiDAR Segmentation + GPU Vertex Packing
        let t_seg = Instant::now();
        self.segmenter.segment_and_pack(&pts_lvl, &self.ring_buf, &tracked, &mut self.gpu_pts_buf);
        let lidar_seg_ms = t_seg.elapsed().as_secs_f32() * 1000.0;

        // 6b. Compute fallback nearest obstacle distance from leveled non-ground LiDAR + 3D objects
        // (matching Flutter's DataUtils.findNearestObstacle fallback when `/obstacle_distance` is absent)
        let mut nearest_m = f64::INFINITY;
        for p in &pts_lvl {
            let x = f64::from(p[0]);
            let y = f64::from(p[1]);
            let z = f64::from(p[2]);
            if (0.25..=2.40).contains(&z) && (x.abs() > 0.95 || y.abs() > 0.65) {
                let r = x.hypot(y);
                if (0.60..=30.0).contains(&r) && r < nearest_m {
                    nearest_m = r;
                }
            }
        }
        for obj in &tracked {
            let d = f64::from(obj.distance_m);
            if d.is_finite() && d > 0.0 && d < nearest_m {
                nearest_m = d;
            }
        }
        self.sync.set_nearest_obstacle_fallback(
            bundle.timestamp_s,
            if nearest_m.is_finite() { nearest_m } else { 0.0 },
        );

        // 7. Causal path ribbon (Mission waypoints if active, else Ackermann kinematic path)
        let (path_ego, path_kind) = self.compute_causal_path(&bundle.telemetry);

        // 7b. Derived Pure Pursuit steering & Cross Track Error fallback
        // (matching Flutter `RosService._calculateDerivedSteeringAndCte` when direct topics are absent)
        if path_kind == PathKind::MissionRoute && path_ego.len() >= 2 {
            if let Some(raw_steer_deg) = compute_pure_pursuit_steering_deg(&path_ego) {
                self.sync.set_derived_steering_fallback(bundle.timestamp_s, raw_steer_deg);
            }
        }
        let cte_ref: &[GpsCoord] = if self.mission_waypoints.len() >= 2 {
            &self.mission_waypoints
        } else {
            &self.reference_waypoints
        };
        if let Some(gps) = bundle.telemetry.gps.filter(|g| g.is_valid()) {
            if let Some(raw_cte_m) = compute_signed_cte_from_gps(gps, cte_ref) {
                self.sync.set_derived_cte_fallback(bundle.timestamp_s, raw_cte_m);
            }
        }

        let now = Instant::now();
        if let Some(prev) = self.last_frame_instant {
            let dt = now.saturating_duration_since(prev).as_secs_f32();
            if dt > 1e-4 {
                let inst_fps = (1.0 / dt).clamp(0.0, 120.0);
                self.ema_fps = if self.ema_fps <= 0.1 {
                    inst_fps
                } else {
                    0.8 * self.ema_fps + 0.2 * inst_fps
                };
            }
        }
        self.last_frame_instant = Some(now);

        let total_ms = t_total.elapsed().as_secs_f32() * 1000.0;
        let idx = self.frame_idx;
        self.frame_idx += 1;

        Ok(LidarSceneFrame {
            frame_idx: idx,
            timestamp_s: bundle.timestamp_s,
            points: self.gpu_pts_buf.clone(),
            objects: tracked,
            path_ego,
            path_kind,
            stats: PerceptionTimingStats {
                sync_ms,
                yolo_ms,
                centerpoint_ms: cp_ms,
                fusion_ms,
                lidar_seg_ms,
                total_ms,
                fps: self.ema_fps,
                point_count: self.gpu_pts_buf.len(),
                object_count: 0, // updated below
            },
        })
        .map(|mut fr| {
            fr.stats.object_count = fr.objects.len();
            fr
        })
    }

    fn compute_causal_path(&self, telemetry: &TelemetrySnapshot) -> (Vec<[f32; 2]>, PathKind) {
        if !self.mission_waypoints.is_empty() {
            if let Some(gps) = telemetry.gps {
                let yaw_enu = telemetry.imu.yaw_deg.to_radians();
                let proj = self.waypoint_projector.project(gps, yaw_enu, &self.mission_waypoints);
                if proj.len() >= 2 {
                    return (proj, PathKind::MissionRoute);
                }
            }
        }
        let kin =
            self.kinematic_predictor.predict(telemetry.steering_angle_deg, telemetry.speed_kmh);
        if kin.len() >= 2 {
            (kin, PathKind::PredictedKinematic)
        } else {
            (Vec::new(), PathKind::None)
        }
    }

    fn build_camera_lshape_dets(
        &self,
        dets_2d: &[Det2D],
        pts_3sw: &[[f32; 4]],
        depth: Option<&veptron_core::DepthFrame>,
        level_tf: &LevelTransform,
    ) -> Vec<FusedDet3D> {
        if dets_2d.is_empty() {
            return Vec::new();
        }
        let img_w = self.cam.width as usize;
        let img_h = self.cam.height as usize;
        if img_w == 0 || img_h == 0 {
            return Vec::new();
        }

        // Project non-ground 3-sweep points into camera image coordinates once
        let mut ng_lvl = Vec::with_capacity(4096);
        let mut ng_uv = Vec::with_capacity(4096);
        for p in pts_3sw {
            let z_h = f64::from(p[2]);
            if !(0.28..=2.25).contains(&z_h) {
                continue;
            }
            let pl = [f64::from(p[0]), f64::from(p[1]), z_h];
            let pr = level_tf.to_raw(pl);
            let cz = self.t_lc[2][0] * pr[0]
                + self.t_lc[2][1] * pr[1]
                + self.t_lc[2][2] * pr[2]
                + self.t_lc[2][3];
            if !(1.2..=45.0).contains(&cz) {
                continue;
            }
            let cx = self.t_lc[0][0] * pr[0]
                + self.t_lc[0][1] * pr[1]
                + self.t_lc[0][2] * pr[2]
                + self.t_lc[0][3];
            let cy = self.t_lc[1][0] * pr[0]
                + self.t_lc[1][1] * pr[1]
                + self.t_lc[1][2] * pr[2]
                + self.t_lc[1][3];
            let u = ((self.cam.k[0][0] * cx + self.cam.k[0][2] * cz) / cz).round() as isize;
            let v = ((self.cam.k[1][1] * cy + self.cam.k[1][2] * cz) / cz).round() as isize;
            if u >= 0 && u < img_w as isize && v >= 0 && v < img_h as isize {
                ng_lvl.push(pl);
                ng_uv.push((u as usize, v as usize));
            }
        }

        let mut cam_dets = Vec::with_capacity(dets_2d.len());
        let fx = self.cam.k[0][0].max(1.0);
        let fy = self.cam.k[1][1].max(1.0);

        for det in dets_2d {
            if det.mask.len() != img_w * img_h {
                continue;
            }
            let m_er = erode_mask_5x5(&det.mask, img_h, img_w);

            // Optional median depth hint from ZED depth image
            let z_hint = depth.and_then(|df| {
                let dw = df.width as usize;
                let dh = df.height as usize;
                if dw == 0 || dh == 0 {
                    return None;
                }
                let mut d_vals = Vec::with_capacity(64);
                let step_v = (dh / 90).max(1);
                let step_u = (dw / 160).max(1);
                for dv in (0..dh).step_by(step_v) {
                    let mv = (dv * img_h / dh).min(img_h - 1);
                    for du in (0..dw).step_by(step_u) {
                        let mu = (du * img_w / dw).min(img_w - 1);
                        if m_er[mv * img_w + mu] != 0 {
                            let d = f64::from(df.depth_m[dv * dw + du]);
                            if d.is_finite() && (1.0..=38.0).contains(&d) {
                                d_vals.push(d);
                            }
                        }
                    }
                }
                if d_vals.len() >= 8 {
                    d_vals.sort_by(f64::total_cmp);
                    d_vals.get(d_vals.len() / 2).copied()
                } else {
                    None
                }
            });

            let mut mask_pts = Vec::new();
            for (i, &(u, v)) in ng_uv.iter().enumerate() {
                if m_er[v * img_w + u] != 0 {
                    mask_pts.push(ng_lvl[i]);
                }
            }

            if let Some(ls) = fit_l_shape_zhang2017(&mask_pts, det.class_name, z_hint) {
                let dist = ls.cx.hypot(ls.cy);
                let bw_px = (det.bbox2d[2] - det.bbox2d[0]).max(1.0);
                let bh_px = (det.bbox2d[3] - det.bbox2d[1]).max(1.0);
                let h_proj = (bh_px * dist) / fy;
                let w_proj = (bw_px * dist) / fx;
                let phys_ok = match det.class {
                    ObjectClass::Person => {
                        (1.5..=26.0).contains(&dist)
                            && (1.15..=2.35).contains(&h_proj)
                            && w_proj <= 1.35
                    }
                    ObjectClass::Car => {
                        (1.8..=42.0).contains(&dist)
                            && (0.85..=3.60).contains(&h_proj)
                            && w_proj >= 0.95
                    }
                    ObjectClass::Truck | ObjectClass::Bus => {
                        (2.2..=46.0).contains(&dist)
                            && (1.40..=4.60).contains(&h_proj)
                            && w_proj >= 1.30
                    }
                    ObjectClass::Motorcycle | ObjectClass::Bicycle => {
                        (1.5..=30.0).contains(&dist) && (0.75..=2.20).contains(&h_proj)
                    }
                    ObjectClass::Obstacle => (1.5..=35.0).contains(&dist),
                };
                if phys_ok {
                    cam_dets.push(FusedDet3D {
                        cls: det.class,
                        score: det.conf,
                        bbox2d: [
                            det.bbox2d[0] as f32,
                            det.bbox2d[1] as f32,
                            det.bbox2d[2] as f32,
                            det.bbox2d[3] as f32,
                        ],
                        cx: ls.cx,
                        cy: ls.cy,
                        cz: ls.cz,
                        l: ls.l,
                        w: ls.w,
                        h: ls.h,
                        yaw: ls.yaw,
                        yaw_has_heading: false,
                        yaw_strong: ls.has_strong_l,
                        is_lidar_ok: true,
                        is_camera_fused: false,
                        n_lidar_pts: ls.n_points,
                    });
                }
            }
        }
        cam_dets
    }

    fn late_fuse_camera_and_centerpoint(
        &self,
        cam_dets: Vec<FusedDet3D>,
        cp_boxes: &[CenterPointBox],
        level_tf: &LevelTransform,
    ) -> Vec<FusedDet3D> {
        let img_w = f64::from(self.cam.width.max(1));
        let img_h = f64::from(self.cam.height.max(1));

        let cp_proj2d: Vec<Option<[f64; 4]>> = cp_boxes
            .iter()
            .map(|cp| {
                let corners = level_tf.box_corners_raw(
                    [cp.x, cp.y, (0.5 * cp.h).max(cp.z.clamp(0.4, 2.2))],
                    [cp.l, cp.w, cp.h],
                    cp.yaw,
                );
                let (mut u0, mut v0) = (f64::INFINITY, f64::INFINITY);
                let (mut u1, mut v1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
                let mut valid = 0usize;
                for p in &corners {
                    let cz = self.t_lc[2][0] * p[0]
                        + self.t_lc[2][1] * p[1]
                        + self.t_lc[2][2] * p[2]
                        + self.t_lc[2][3];
                    if cz <= 1.0 {
                        continue;
                    }
                    let cx = self.t_lc[0][0] * p[0]
                        + self.t_lc[0][1] * p[1]
                        + self.t_lc[0][2] * p[2]
                        + self.t_lc[0][3];
                    let cy = self.t_lc[1][0] * p[0]
                        + self.t_lc[1][1] * p[1]
                        + self.t_lc[1][2] * p[2]
                        + self.t_lc[1][3];
                    u0 = u0.min((self.cam.k[0][0] * cx + self.cam.k[0][2] * cz) / cz);
                    v0 = v0.min((self.cam.k[1][1] * cy + self.cam.k[1][2] * cz) / cz);
                    u1 = u1.max((self.cam.k[0][0] * cx + self.cam.k[0][2] * cz) / cz);
                    v1 = v1.max((self.cam.k[1][1] * cy + self.cam.k[1][2] * cz) / cz);
                    valid += 1;
                }
                if valid >= 4 {
                    let cu0 = u0.clamp(0.0, img_w);
                    let cv0 = v0.clamp(0.0, img_h);
                    let cu1 = u1.clamp(0.0, img_w);
                    let cv1 = v1.clamp(0.0, img_h);
                    if cu1 > cu0 + 6.0 && cv1 > cv0 + 6.0 {
                        return Some([cu0, cv0, cu1, cv1]);
                    }
                }
                None
            })
            .collect();

        let mut fused = Vec::with_capacity(cam_dets.len() + cp_boxes.len());
        let mut cp_used = vec![false; cp_boxes.len()];

        for mut cd in cam_dets {
            let match_r = if cd.cls == ObjectClass::Person { 1.5 } else { 3.2 };
            let r_cd = cd.cx.hypot(cd.cy);
            let cd_bb = [
                f64::from(cd.bbox2d[0]),
                f64::from(cd.bbox2d[1]),
                f64::from(cd.bbox2d[2]),
                f64::from(cd.bbox2d[3]),
            ];
            let mut best_ci: Option<usize> = None;
            let mut best_cost = f64::INFINITY;
            for (ci, cp) in cp_boxes.iter().enumerate() {
                if cp_used[ci] {
                    continue;
                }
                let is_4w = |c: ObjectClass| {
                    matches!(c, ObjectClass::Car | ObjectClass::Truck | ObjectClass::Bus)
                };
                let cls_compat = cp.class == cd.cls
                    || (cp.class == ObjectClass::Bicycle && cd.cls == ObjectClass::Motorcycle)
                    || (is_4w(cp.class) && is_4w(cd.cls));
                if !cls_compat {
                    continue;
                }
                let d = (cp.x - cd.cx).hypot(cp.y - cd.cy);
                let sat_hit = cd.cls != ObjectClass::Person
                    && oriented_boxes_overlap(
                        cd.cx, cd.cy, cd.l, cd.w, cd.yaw, cp.x, cp.y, cp.l, cp.w, cp.yaw, -0.25,
                    );
                let iou2d = cp_proj2d[ci].map_or(0.0, |pb| bbox_iou_f64(cd_bb, pb));
                let proj_hit = iou2d >= 0.22 && (cp.x.hypot(cp.y) - r_cd).abs() < 6.5;

                if d < match_r || sat_hit || proj_hit {
                    let cost = d - 2.0 * iou2d;
                    if cost < best_cost {
                        best_cost = cost;
                        best_ci = Some(ci);
                    }
                }
            }

            if let Some(ci) = best_ci {
                cp_used[ci] = true;
                let cp = &cp_boxes[ci];
                if cp.score >= 0.36 || !cd.yaw_strong {
                    cd.cx = cp.x;
                    cd.cy = cp.y;
                    cd.cz = (0.5 * cp.h).max(cp.z.clamp(0.4, 3.2));
                    let (l_lo, l_hi, w_lo, w_hi, h_hi) = match cd.cls {
                        ObjectClass::Bus => (6.5, 13.0, 2.0, 2.8, 3.6),
                        ObjectClass::Truck => (4.5, 9.5, 1.85, 2.7, 3.4),
                        ObjectClass::Car => (3.6, 5.6, 1.6, 2.35, 2.5),
                        _ => (0.5, 3.0, 0.4, 1.3, 2.2),
                    };
                    cd.l = cp.l.clamp(l_lo, l_hi);
                    cd.w = cp.w.clamp(w_lo, w_hi);
                    cd.h = cp.h.clamp(1.1, h_hi);
                    cd.yaw = cp.yaw;
                } else if wrap_pi(cp.yaw - cd.yaw).abs() > PI * 0.5 {
                    cd.yaw = wrap_pi(cd.yaw + PI);
                }
                cd.score = cd.score.max(cp.score);
                cd.yaw_has_heading = true;
                cd.yaw_strong = true;
                cd.is_lidar_ok = true;
                cd.is_camera_fused = true;
                fused.push(cd);
            } else {
                if matches!(cd.cls, ObjectClass::Car | ObjectClass::Truck | ObjectClass::Bus)
                    && !cd.yaw_strong
                    && cd.n_lidar_pts < 14
                    && cd.score < 0.65
                {
                    continue;
                }
                fused.push(cd);
            }
        }

        // Keep high-confidence 360° CenterPoint vehicles outside camera blind/rear regions
        for (ci, cp) in cp_boxes.iter().enumerate() {
            if cp_used[ci]
                || !matches!(cp.class, ObjectClass::Car | ObjectClass::Truck | ObjectClass::Bus)
            {
                continue;
            }
            let dist = cp.x.hypot(cp.y);
            let min_score = if cp.x > 2.0 && cp.y.abs() < cp.x * 0.75 {
                0.56 // stricter threshold in camera FOV when YOLO didn't confirm
            } else {
                0.42 // 360° side/rear coverage
            };
            if cp.score >= min_score && (2.0..=38.0).contains(&dist) {
                fused.push(FusedDet3D {
                    cls: cp.class,
                    score: cp.score,
                    bbox2d: [0.0; 4],
                    cx: cp.x,
                    cy: cp.y,
                    cz: (0.5 * cp.h).max(cp.z.clamp(0.4, 3.0)),
                    l: cp.l.clamp(3.6, 12.5),
                    w: cp.w.clamp(1.6, 2.8),
                    h: cp.h.clamp(1.2, 3.5),
                    yaw: cp.yaw,
                    yaw_has_heading: true,
                    yaw_strong: true,
                    is_lidar_ok: true,
                    is_camera_fused: false,
                    n_lidar_pts: 20,
                });
            }
        }
        fused
    }
}

fn compute_pure_pursuit_steering_deg(path_ego: &[[f32; 2]]) -> Option<f64> {
    if path_ego.len() < 2 {
        return None;
    }
    const LOOKAHEAD_M: f64 = 4.0;
    const WHEELBASE_M: f64 = 1.6;

    let mut target = *path_ego.last()?;
    for &pt in path_ego {
        let d = f64::from(pt[0]).hypot(f64::from(pt[1]));
        if d >= LOOKAHEAD_M {
            target = pt;
            break;
        }
    }
    let tx = f64::from(target[0]);
    let ty = f64::from(target[1]);
    let dist = tx.hypot(ty);
    if dist < 1e-3 {
        return None;
    }
    let alpha = ty.atan2(tx);
    let delta_rad = (2.0 * WHEELBASE_M * alpha.sin()).atan2(dist.max(1.5));
    Some((-delta_rad.to_degrees()).clamp(-35.0, 35.0))
}

fn compute_signed_cte_from_gps(gps: GpsCoord, waypoints: &[GpsCoord]) -> Option<f64> {
    if waypoints.len() < 2 {
        return None;
    }
    // Project waypoints to local ENU meters centered at the vehicle's current GPS (0, 0)
    let m_per_lat = 111_320.0_f64;
    let m_per_lon = 111_320.0_f64 * gps.lat.to_radians().cos();

    let mut best_dist_sq = f64::INFINITY;
    let mut best_signed_cte = 0.0_f64;

    for win in waypoints.windows(2) {
        let p0x = (win[0].lon - gps.lon) * m_per_lon;
        let p0y = (win[0].lat - gps.lat) * m_per_lat;
        let p1x = (win[1].lon - gps.lon) * m_per_lon;
        let p1y = (win[1].lat - gps.lat) * m_per_lat;

        let dx = p1x - p0x;
        let dy = p1y - p0y;
        let seg_len_sq = dx * dx + dy * dy;
        if seg_len_sq < 1e-6 {
            continue;
        }
        // Closest point parameter t on segment [p0, p1] to origin (0, 0)
        let t = (-(p0x * dx + p0y * dy) / seg_len_sq).clamp(0.0, 1.0);
        let cx = p0x + t * dx;
        let cy = p0y + t * dy;
        let dist_sq = cx * cx + cy * cy;
        if dist_sq < best_dist_sq {
            best_dist_sq = dist_sq;
            let seg_len = seg_len_sq.sqrt();
            // Signed lateral distance from vehicle (0, 0) to segment line (exact Flutter formula)
            best_signed_cte = (p0x * p1y - p0y * p1x) / seg_len;
        }
    }

    if best_dist_sq.is_finite() && best_dist_sq < 400.0 {
        Some(best_signed_cte)
    } else {
        None
    }
}

fn propagate_cp_boxes(
    prev_boxes: &[CenterPointBox],
    prev_pose: Se2Pose,
    cur_pose: Se2Pose,
) -> Vec<CenterPointBox> {
    let (c0, s0) = (prev_pose.yaw.cos(), prev_pose.yaw.sin());
    let (c1, s1) = ((-cur_pose.yaw).cos(), (-cur_pose.yaw).sin());
    prev_boxes
        .iter()
        .map(|b| {
            let wx = prev_pose.x + b.x * c0 - b.y * s0;
            let wy = prev_pose.y + b.x * s0 + b.y * c0;
            let dx = wx - cur_pose.x;
            let dy = wy - cur_pose.y;
            let mut nb = b.clone();
            nb.x = dx * c1 - dy * s1;
            nb.y = dx * s1 + dy * c1;
            nb.yaw = wrap_pi(b.yaw + prev_pose.yaw - cur_pose.yaw);
            nb
        })
        .collect()
}

fn load_rig_extrinsics(path: &Path) -> Result<[[f64; 4]; 4], PerceptionError> {
    if !path.exists() {
        tracing::warn!(
            path = %path.display(),
            "rig_extrinsics.json missing; using identity fallback"
        );
        return Ok([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
    }
    let raw: RigExtrinsicsFile = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    for row in &raw.t_lidar_to_cam {
        for &val in row {
            if !val.is_finite() {
                return Err(PerceptionError::Calibration(
                    "non-finite entry in T_lidar_to_cam".to_string(),
                ));
            }
        }
    }
    Ok(raw.t_lidar_to_cam)
}
