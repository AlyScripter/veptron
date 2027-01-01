//! Pure coordinate mathematics: SE(2) poses, quaternion→RPY, GPS→ego waypoint projection,
//! and causal Ackermann kinematic path prediction.

use std::f64::consts::PI;

use crate::types::GpsCoord;

const EARTH_RADIUS_M: f64 = 6_371_000.0;

/// Planar vehicle pose `(x, y, yaw_rad)`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Se2Pose {
    pub x: f64,
    pub y: f64,
    pub yaw: f64,
}

/// Wrap angle in radians into `(-PI, PI]`.
#[must_use]
pub fn wrap_pi(mut angle: f64) -> f64 {
    if !angle.is_finite() {
        return 0.0;
    }
    while angle > PI {
        angle -= 2.0 * PI;
    }
    while angle <= -PI {
        angle += 2.0 * PI;
    }
    angle
}

/// Convert unit quaternion `(qx, qy, qz, qw)` to `(roll, pitch, yaw)` in radians.
#[must_use]
pub fn quaternion_to_rpy(qx: f64, qy: f64, qz: f64, qw: f64) -> (f64, f64, f64) {
    let sinr_cosp = 2.0 * (qw * qx + qy * qz);
    let cosr_cosp = 1.0 - 2.0 * (qx * qx + qy * qy);
    let roll = sinr_cosp.atan2(cosr_cosp);

    let sinp = (2.0 * (qw * qy - qz * qx)).clamp(-1.0, 1.0);
    let pitch = sinp.asin();

    let siny_cosp = 2.0 * (qw * qz + qx * qy);
    let cosy_cosp = 1.0 - 2.0 * (qy * qy + qz * qz);
    let yaw = siny_cosp.atan2(cosy_cosp);

    (roll, pitch, yaw)
}

/// Great-circle Haversine distance in meters between two WGS84 coordinates.
#[must_use]
pub fn haversine_meters(a: GpsCoord, b: GpsCoord) -> f64 {
    if !a.is_valid() || !b.is_valid() {
        return 0.0;
    }
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let dlat = (b.lat - a.lat).to_radians();
    let dlon = (b.lon - a.lon).to_radians();

    let h = (dlat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon * 0.5).sin().powi(2);
    2.0 * EARTH_RADIUS_M * h.clamp(0.0, 1.0).sqrt().asin()
}

/// Local tangent-plane East-North offset `(east_m, north_m)` of `target` relative to `origin`.
#[must_use]
pub fn gps_to_enu(origin: GpsCoord, target: GpsCoord) -> [f64; 2] {
    let dlat = (target.lat - origin.lat).to_radians();
    let dlon = (target.lon - origin.lon).to_radians();
    let cos_lat = origin.lat.to_radians().cos();
    let east = dlon * EARTH_RADIUS_M * cos_lat;
    let north = dlat * EARTH_RADIUS_M;
    [east, north]
}

/// Causal projector for active mission waypoints (`Peta` / `/waypoints_array`) into ego frame.
///
/// Ego frame convention: `+x` forward, `+y` left.
/// `ego_yaw_enu_rad` is vehicle heading in ENU (`0 = East`, `+PI/2 = North`).
#[derive(Debug, Clone, Copy)]
pub struct MissionWaypointProjector {
    pub max_horizon_m: f64,
    pub rear_cutoff_m: f64,
}

impl Default for MissionWaypointProjector {
    fn default() -> Self {
        Self { max_horizon_m: 30.0, rear_cutoff_m: -3.0 }
    }
}

impl MissionWaypointProjector {
    /// Project active global GPS mission points into the current ego frame.
    #[must_use]
    pub fn project(
        &self,
        ego_gps: GpsCoord,
        ego_yaw_enu_rad: f64,
        mission: &[GpsCoord],
    ) -> Vec<[f32; 2]> {
        if !ego_gps.is_valid() || !ego_yaw_enu_rad.is_finite() || mission.is_empty() {
            return Vec::new();
        }
        let cos_y = ego_yaw_enu_rad.cos();
        let sin_y = ego_yaw_enu_rad.sin();

        let mut out = Vec::with_capacity(mission.len().min(64));
        for &wp in mission {
            if !wp.is_valid() {
                continue;
            }
            let [east, north] = gps_to_enu(ego_gps, wp);
            // Rotate ENU into ego (+x forward along yaw, +y left)
            let x_ego = east * cos_y + north * sin_y;
            let y_ego = -east * sin_y + north * cos_y;
            let dist = x_ego.hypot(y_ego);
            if x_ego >= self.rear_cutoff_m && dist <= self.max_horizon_m {
                out.push([x_ego as f32, y_ego as f32]);
            }
        }
        out
    }
}

/// Causal kinematic path predictor (Ackermann bicycle model) used when no mission route is active.
#[derive(Debug, Clone, Copy)]
pub struct KinematicPathPredictor {
    pub wheelbase_m: f64,
    pub horizon_m: f64,
    pub step_m: f64,
    pub max_steer_deg: f64,
}

impl Default for KinematicPathPredictor {
    fn default() -> Self {
        Self { wheelbase_m: 2.2, horizon_m: 15.0, step_m: 0.5, max_steer_deg: 35.0 }
    }
}

impl KinematicPathPredictor {
    /// Predict a smooth ego-frame centerline `[x, y]` from current steering angle.
    ///
    /// Positive `steering_angle_deg` turns left (`+y` in ROS ego frame).
    #[must_use]
    pub fn predict(&self, steering_angle_deg: f64, speed_kmh: f64) -> Vec<[f32; 2]> {
        if !steering_angle_deg.is_finite() || !speed_kmh.is_finite() {
            return Vec::new();
        }
        let step = self.step_m.max(0.1);
        let horizon = if speed_kmh.abs() < 0.2 {
            // Keep a short calm 8 m forward guide when stationary
            8.0_f64.min(self.horizon_m)
        } else {
            self.horizon_m
        };
        let n_steps = (horizon / step).floor() as usize;
        let steer_rad =
            steering_angle_deg.clamp(-self.max_steer_deg, self.max_steer_deg).to_radians();
        let curvature = steer_rad.tan() / self.wheelbase_m.max(0.5);

        let mut pts = Vec::with_capacity(n_steps + 1);
        pts.push([0.0, 0.0]);
        if curvature.abs() < 1e-4 {
            for i in 1..=n_steps {
                pts.push([(i as f64 * step) as f32, 0.0]);
            }
        } else {
            let radius = 1.0 / curvature;
            for i in 1..=n_steps {
                let s = i as f64 * step;
                let theta = s * curvature;
                let x = radius * theta.sin();
                let y = radius * (1.0 - theta.cos());
                pts.push([x as f32, y as f32]);
            }
        }
        pts
    }
}
