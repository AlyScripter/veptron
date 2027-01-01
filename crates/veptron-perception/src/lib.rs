//! 100% causal, single-pass, zero-disk, in-memory perception engine.
//!
//! Stages:
//! 1. `CausalSynchronizer` (±50 ms approximate-time sync anchored on 10 Hz LiDAR)
//! 2. Hybrid 3D object detection (`CenterPoint` strided + in-memory `YOLO11-seg` + Zhang-2017 L-Shape + `CausalTracker3D`)
//! 3. `FastLidarSegmenter` (6 semantic classes + online `LevelTransform` + direct GPU vertex packing)

#![forbid(unsafe_code)]

pub mod centerpoint;
mod cp_worker;
pub mod engine;
pub mod error;
pub mod level;
pub mod lidar_seg;
pub mod lshape;
pub mod ort_env;
pub mod sync;
pub mod tracker;
pub mod yolo;

pub use engine::{PerceptionConfig, PerceptionRuntimeInfo, RealtimePerceptionEngine};
pub use error::PerceptionError;
pub use level::{LevelTransform, OnlineLeveler, SweepDensifier};
pub use lidar_seg::FastLidarSegmenter;
pub use ort_env::ExecutionBackend;
pub use sync::{CausalSynchronizer, SyncedFrameBundle};
pub use tracker::{CausalTracker3D, FusedDet3D};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use veptron_core::{LidarClass, ObjectClass, PathKind, PerceptionProfile, RgbFrame, Se2Pose};

    #[test]
    fn test_yolo_in_memory_letterbox_zero_disk() {
        let rgb =
            RgbFrame { timestamp_s: 1.0, width: 128, height: 72, rgb8: vec![255u8; 128 * 72 * 3] };
        let mut dst = vec![0.0f32; 3 * yolo::YOLO_IN_H * yolo::YOLO_IN_W];
        let (scale, pad_x, pad_y) = yolo::letterbox_rgb8_into(&rgb, &mut dst);
        assert!(scale > 1.0);
        assert_eq!(pad_x, 0);
        assert!(pad_y <= 16);
        // Center pixel must be normalized white (~1.0)
        let center = (yolo::YOLO_IN_H / 2) * yolo::YOLO_IN_W + (yolo::YOLO_IN_W / 2);
        assert!((dst[center] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn test_fast_lidar_segmenter_and_tracker_causal() {
        let mut seg = FastLidarSegmenter::default();
        // Ground road points around z = 0 + vertical wall points + car cluster
        let mut pts = Vec::new();
        let mut rings = Vec::new();
        for i in 0..100 {
            let x = 3.0 + (i as f32) * 0.15;
            pts.push([x, 0.0, 0.02]);
            rings.push(2);
        }
        // Car cluster around (10, 0, 0.8)
        for dx in [-1.0_f32, 0.0, 1.0] {
            for dy in [-0.5_f32, 0.5] {
                pts.push([10.0 + dx, dy, 0.8]);
                rings.push(8);
            }
        }

        let mut tracker = CausalTracker3D::new();
        let det = FusedDet3D {
            cls: ObjectClass::Car,
            score: 0.92,
            bbox2d: [0.0; 4],
            cx: 10.0,
            cy: 0.0,
            cz: 0.8,
            l: 4.2,
            w: 1.8,
            h: 1.5,
            yaw: 0.0,
            yaw_has_heading: true,
            yaw_strong: true,
            is_lidar_ok: true,
            is_camera_fused: true,
            n_lidar_pts: 24,
        };
        let tracked = tracker.update_with_coast(1.0, Se2Pose::default(), vec![det], 3);
        assert_eq!(tracked.len(), 1);
        assert_eq!(tracked[0].track_id, 1);

        let mut gpu_pts = Vec::new();
        seg.segment_and_pack(&pts, &rings, &tracked, &mut gpu_pts);
        assert!(!gpu_pts.is_empty());
        assert!(gpu_pts
            .iter()
            .all(|p| p.pos[0].is_finite() && p.pos[1].is_finite() && p.pos[2].is_finite()));
        assert!(gpu_pts.iter().any(|p| p.class_id == LidarClass::Road as u32));
        assert!(gpu_pts.iter().any(|p| p.class_id == LidarClass::Vehicle as u32));

        // Frame 2 with temporary dropout -> confirmed track with hits>=2 coasts cleanly
        let det2 = FusedDet3D {
            cls: ObjectClass::Car,
            score: 0.90,
            bbox2d: [0.0; 4],
            cx: 10.2,
            cy: 0.0,
            cz: 0.8,
            l: 4.2,
            w: 1.8,
            h: 1.5,
            yaw: 0.0,
            yaw_has_heading: true,
            yaw_strong: true,
            is_lidar_ok: true,
            is_camera_fused: true,
            n_lidar_pts: 20,
        };
        let _ = tracker.update_with_coast(1.1, Se2Pose::default(), vec![det2], 3);
        let coasted = tracker.update_with_coast(1.2, Se2Pose::default(), Vec::new(), 3);
        assert_eq!(coasted.len(), 1);
        assert_eq!(coasted[0].track_id, 1);
    }

    #[test]
    fn test_end_to_end_real_rosbag_in_memory_perception() -> Result<(), Box<dyn std::error::Error>>
    {
        let bag_path = Path::new(
            r"D:\KULIAH SMT 7\MAGANG\dashboard-veptron\pipeline\rosbags\Rosbag_Rute_02.bag",
        );
        if !bag_path.exists() {
            return Ok(());
        }
        let rig_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("config")
            .join("rig_extrinsics.json");
        let models_dir = PathBuf::from(r"D:\KULIAH SMT 7\MAGANG\dashboard-veptron\pipeline\models");

        // Run Balanced profile (or geometric fallback if models aren't present)
        let cfg = PerceptionConfig {
            rig_extrinsics_path: rig_path,
            models_dir,
            profile: PerceptionProfile::Balanced,
        };
        let mut engine = RealtimePerceptionEngine::new(&cfg)?;
        let info = engine.runtime_info();
        eprintln!(
            "[Benchmark] profile={:?} backend={:?} yolo={:?} cp={:?}",
            info.profile, info.backend, info.yolo_model, info.centerpoint_variant
        );
        let mut streamer = veptron_bag::BagStreamer::open(bag_path)?;
        streamer.settings.looping = false;
        // Seek into active driving segment where LiDAR, RGB, Depth, and vehicles are all present
        streamer.seek_fraction(0.30);

        let mut processed = 0usize;
        let mut total_ms_sum = 0.0f32;
        let mut max_objs = 0usize;
        while let Some((_ts, pkt)) = streamer.next_packet()? {
            if let Some(scene) = engine.ingest_packet(pkt)? {
                assert!(!scene.points.is_empty());
                assert!(matches!(
                    scene.path_kind,
                    PathKind::PredictedKinematic | PathKind::MissionRoute
                ));
                max_objs = max_objs.max(scene.objects.len());
                eprintln!(
                    "[Frame {}] total={:.2}ms (sync={:.2} yolo={:.2} cp={:.2} fuse={:.2} seg={:.2}) pts={} objs={}",
                    scene.frame_idx,
                    scene.stats.total_ms,
                    scene.stats.sync_ms,
                    scene.stats.yolo_ms,
                    scene.stats.centerpoint_ms,
                    scene.stats.fusion_ms,
                    scene.stats.lidar_seg_ms,
                    scene.stats.point_count,
                    scene.stats.object_count
                );
                total_ms_sum += scene.stats.total_ms;
                processed += 1;
                if processed >= 9 {
                    break;
                }
            }
        }
        assert!(processed >= 9);
        let avg_ms = total_ms_sum / processed as f32;
        eprintln!("[Benchmark Summary] avg_total={avg_ms:.2}ms max_objs={max_objs}");
        assert!(avg_ms.is_finite() && avg_ms > 0.0);
        Ok(())
    }

    #[test]
    fn test_o1_looped_rosbag_soak_zero_disk_if_present() -> Result<(), Box<dyn std::error::Error>> {
        let bag_path = Path::new(
            r"D:\KULIAH SMT 7\MAGANG\dashboard-veptron\pipeline\rosbags\Rosbag_Rute_02.bag",
        );
        if !bag_path.exists() {
            return Ok(());
        }
        let rig_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("config")
            .join("rig_extrinsics.json");
        // Verify zero disk files are ever created in a clean temp working directory
        let scratch = std::env::temp_dir().join("veptron_soak_zero_disk_check");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch)?;

        let cfg = PerceptionConfig {
            rig_extrinsics_path: rig_path,
            models_dir: scratch.clone(),
            profile: PerceptionProfile::UltraLite,
        };
        let mut engine = RealtimePerceptionEngine::new(&cfg)?;
        let mut streamer = veptron_bag::BagStreamer::open(bag_path)?;
        streamer.settings.looping = true;
        streamer.seek_fraction(0.85);

        let mut frames = 0usize;
        let mut max_pts = 0usize;
        let mut sum_ms = 0.0f32;
        while let Some((_ts, pkt)) = streamer.next_packet()? {
            if let Some(scene) = engine.ingest_packet(pkt)? {
                max_pts = max_pts.max(scene.points.len());
                assert!(scene.points.len() <= veptron_core::MAX_LIDAR_POINTS);
                assert!(scene
                    .points
                    .iter()
                    .all(|p| p.pos[0].is_finite() && p.pos[1].is_finite() && p.pos[2].is_finite()));
                sum_ms += scene.stats.total_ms;
                frames += 1;
                if frames == 15 {
                    // Simulate mid-drive loop/seek reset and verify clean recovery
                    streamer.seek_fraction(0.10);
                    engine.reset_temporal();
                }
                if frames >= 30 {
                    break;
                }
            }
        }
        assert_eq!(frames, 30);
        // Zero intermediate files created in scratch directory
        let entries = std::fs::read_dir(&scratch)?.count();
        assert_eq!(entries, 0, "perception must never write intermediate cache files to disk");
        let _ = std::fs::remove_dir_all(&scratch);

        eprintln!(
            "[Soak O(1)] 30 frames (with seek+reset), max_pts={max_pts}, avg_geo_ms={:.2} ms, disk_writes=0",
            sum_ms / frames as f32
        );
        Ok(())
    }
}
