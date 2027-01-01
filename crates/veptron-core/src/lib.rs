//! Pure domain models, coordinate math, validation, ring buffers, and safety state machines.
//!
//! This crate MUST remain free of UI, GPU, AI runtime, network, and OS process dependencies.

#![forbid(unsafe_code)]

pub mod csv_record;
pub mod error;
pub mod math;
pub mod ring_buffer;
pub mod safety;
pub mod types;

/// Maximum LiDAR points accepted per single scan (DoS / OOM protection).
pub const MAX_LIDAR_POINTS: usize = 150_000;
/// Maximum WebSocket frame size accepted (2 MiB).
pub const MAX_WS_FRAME_BYTES: usize = 2 * 1024 * 1024;
/// Maximum single MJPEG frame size accepted (2 MiB).
pub const MAX_JPEG_BYTES: usize = 2 * 1024 * 1024;
/// Stale-data watchdog timeout in seconds.
pub const STALE_TIMEOUT_SECS: f64 = 3.0;
/// Causal approximate-time sync tolerance in seconds (±50 ms).
pub const DEFAULT_SYNC_TOL_S: f64 = 0.05;

pub use csv_record::{format_csv_row, CSV_HEADER_19};
pub use error::CoreError;
pub use math::{
    gps_to_enu, haversine_meters, quaternion_to_rpy, wrap_pi, KinematicPathPredictor,
    MissionWaypointProjector, Se2Pose,
};
pub use ring_buffer::{RingBuffer, TelemetryHistory, TelemetryPoint};
pub use safety::{ControlMode, RouteState, SafetyStateMachine, StaleWatchdog, StreamHealth};
pub use types::{
    validate_http_url, validate_ws_url, AppCommand, CameraIntrinsics, DataSourceMode, DepthFrame,
    EncodedJpegFrame, GpsCoord, ImuSample, LidarClass, LidarPointGpu, LidarRawPoint, LidarScanRaw,
    LidarSceneFrame, ObjectClass, OdomPose, PathKind, PerceptionProfile, PerceptionTimingStats,
    RawSensorPacket, RecordingMode, RgbFrame, TelemetrySnapshot, TrackedObject3D,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    use std::time::{Duration, Instant};

    #[test]
    fn test_wrap_pi_and_quaternion_yaw() {
        assert!((wrap_pi(3.0 * PI) - PI).abs() < 1e-9);
        assert!((wrap_pi(-3.0 * PI) - PI).abs() < 1e-9);
        assert!((wrap_pi(f64::NAN)).abs() < 1e-9);

        // 90 deg yaw about +Z
        let half = PI / 4.0;
        let (r, p, y) = quaternion_to_rpy(0.0, 0.0, half.sin(), half.cos());
        assert!(r.abs() < 1e-9);
        assert!(p.abs() < 1e-9);
        assert!((y - PI / 2.0).abs() < 1e-9);
    }

    #[test]
    fn test_mission_waypoint_projector_causal_ego_frame() {
        let origin = GpsCoord { lat: -6.8820, lon: 107.6110 };
        // Point ~11.1 m due North of origin
        let north_pt = GpsCoord { lat: -6.8819, lon: 107.6110 };
        let proj = MissionWaypointProjector::default();

        // Facing North (yaw = +PI/2): point must lie straight ahead (+x > 10, |y| < 0.2)
        let ego_north = proj.project(origin, PI / 2.0, &[north_pt]);
        assert_eq!(ego_north.len(), 1);
        assert!(ego_north[0][0] > 10.0 && ego_north[0][0] < 12.5);
        assert!(ego_north[0][1].abs() < 0.2);

        // Facing East (yaw = 0): North point lies to the left (+y > 10, |x| < 0.2)
        let ego_east = proj.project(origin, 0.0, &[north_pt]);
        assert_eq!(ego_east.len(), 1);
        assert!(ego_east[0][0].abs() < 0.2);
        assert!(ego_east[0][1] > 10.0 && ego_east[0][1] < 12.5);
    }

    #[test]
    fn test_kinematic_path_predictor_curves_left_and_right() {
        let pred = KinematicPathPredictor::default();
        let straight = pred.predict(0.0, 10.0);
        assert!(straight.len() > 20);
        assert!(straight.last().is_some_and(|p| p[0] > 14.0 && p[1].abs() < 1e-3));

        let left = pred.predict(15.0, 10.0);
        assert!(left.last().is_some_and(|p| p[1] > 1.0));

        let right = pred.predict(-15.0, 10.0);
        assert!(right.last().is_some_and(|p| p[1] < -1.0));

        // NaN inputs fail safely without panic
        assert!(pred.predict(f64::NAN, 10.0).is_empty());
    }

    #[test]
    fn test_ring_buffer_constant_capacity() {
        let mut rb = RingBuffer::with_capacity(3);
        rb.push(1);
        rb.push(2);
        rb.push(3);
        rb.push(4);
        assert_eq!(rb.len(), 3);
        let collected: Vec<i32> = rb.iter().copied().collect();
        assert_eq!(collected, vec![2, 3, 4]);
    }

    #[test]
    fn test_safety_fsm_and_stale_watchdog() -> Result<(), CoreError> {
        let mut fsm = SafetyStateMachine::new();
        assert!(fsm.start_navigation().is_err());

        fsm.preview_route();
        fsm.start_navigation()?;
        assert_eq!(fsm.route_state(), RouteState::Navigating);
        assert_eq!(fsm.control_mode(), ControlMode::Autonomous);

        // Cancel while navigating requires confirmation
        assert!(fsm.cancel_navigation(false).is_err());
        fsm.cancel_navigation(true)?;
        assert_eq!(fsm.route_state(), RouteState::NoDestination);

        // One-click E-Stop latches and blocks Autonomous/Navigation
        fsm.preview_route();
        fsm.trigger_estop();
        assert!(fsm.is_estop_latched());
        assert!(fsm.start_navigation().is_err());
        assert!(fsm.set_control_mode(ControlMode::Autonomous).is_err());
        assert!(fsm.release_estop(false).is_err());
        fsm.release_estop(true)?;
        assert!(!fsm.is_estop_latched());

        // Stale watchdog 3.0s
        let mut wd = StaleWatchdog::default();
        let t0 = Instant::now();
        assert_eq!(wd.health(t0), StreamHealth::Disconnected);
        wd.mark_fresh(t0);
        assert_eq!(wd.health(t0 + Duration::from_secs(2)), StreamHealth::Live);
        assert_eq!(wd.health(t0 + Duration::from_secs(4)), StreamHealth::Stale);
        wd.set_paused(true);
        assert_eq!(wd.health(t0 + Duration::from_secs(10)), StreamHealth::Paused);
        Ok(())
    }

    #[test]
    fn test_csv_19_columns_and_url_validation() {
        let header_cols = CSV_HEADER_19.split(',').count();
        assert_eq!(header_cols, 19);

        let snap = TelemetrySnapshot {
            gps: Some(GpsCoord { lat: -6.8821, lon: 107.6112 }),
            speed_kmh: f64::NAN, // must sanitize to 0.000
            obstacle_position: "front,=bad".to_string(),
            ..TelemetrySnapshot::default()
        };
        let row = format_csv_row("2026-12-31 08:00:00.000", &snap, &[1.25, f32::NAN, 4.5]);
        assert_eq!(row.split(',').count(), 19);
        assert!(row.contains("frontbad"));
        assert!(row.contains("\"1.250;0.000;4.500\""));

        assert!(validate_ws_url("ws://192.168.1.100:9090").is_ok());
        assert!(validate_ws_url("http://192.168.1.100:9090").is_err());
        assert!(validate_http_url("http://127.0.0.1:8080/stream").is_ok());
        assert!(validate_http_url("file:///etc/passwd").is_err());
    }
}
