//! 19-column CSV sensor record schema (compatible with legacy VEPTRON recordings).

use std::fmt::Write as _;

use crate::types::TelemetrySnapshot;

/// Exact 19-column CSV header matching `DataRecorderService`.
pub const CSV_HEADER_19: &str = "timestamp,latitude,longitude,speed_kmh,steering_angle_deg,\
imu_yaw_deg,imu_pitch_deg,imu_roll_deg,accel_x,accel_y,accel_z,\
nearest_obstacle_m,cte_m,heading_error_deg,\
lidar_min_m,lidar_max_m,lidar_point_count,obstacle_position,lidar_ranges";

/// Sanitize a float for CSV output (non-finite values become `0.0`).
#[inline]
fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// Sanitize obstacle position string against CSV formula/delimiter injection.
fn sanitize_csv_token(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    if clean.is_empty() {
        "none".to_string()
    } else {
        clean
    }
}

/// Format one `TelemetrySnapshot` + optional downsampled LiDAR ranges into a 19-column CSV row.
#[must_use]
pub fn format_csv_row(
    timestamp_iso: &str,
    snap: &TelemetrySnapshot,
    lidar_ranges_m: &[f32],
) -> String {
    let (lat, lon) =
        snap.gps.map_or((0.0, 0.0), |g| (finite_or_zero(g.lat), finite_or_zero(g.lon)));
    let mut ranges_str = String::with_capacity(lidar_ranges_m.len().saturating_mul(6));
    for (idx, &r) in lidar_ranges_m.iter().enumerate() {
        if idx > 0 {
            ranges_str.push(';');
        }
        let val = if r.is_finite() { r } else { 0.0 };
        let _ = write!(ranges_str, "{val:.3}");
    }

    let obs_pos = sanitize_csv_token(&snap.obstacle_position);
    format!(
        "{},{:.7},{:.7},{:.3},{:.3},{:.3},{:.3},{:.3},{:.4},{:.4},{:.4},{:.3},{:.4},{:.3},{:.3},{:.3},{},{},\"{}\"",
        timestamp_iso,
        lat,
        lon,
        finite_or_zero(snap.speed_kmh),
        finite_or_zero(snap.steering_angle_deg),
        finite_or_zero(snap.imu.yaw_deg),
        finite_or_zero(snap.imu.pitch_deg),
        finite_or_zero(snap.imu.roll_deg),
        finite_or_zero(snap.imu.linear_accel[0]),
        finite_or_zero(snap.imu.linear_accel[1]),
        finite_or_zero(snap.imu.linear_accel[2]),
        finite_or_zero(snap.nearest_obstacle_m),
        finite_or_zero(snap.cte_m),
        finite_or_zero(snap.heading_error_deg),
        finite_or_zero(snap.lidar_min_m),
        finite_or_zero(snap.lidar_max_m),
        snap.lidar_point_count,
        obs_pos,
        ranges_str,
    )
}
