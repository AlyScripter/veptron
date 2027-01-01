//! Interactive 3D Orbit & Chase Camera Controller (`BEV` and `3D` POV presets).
//!
//! World coordinate convention (ROS / VEPTRON leveled ego frame):
//! - `+X` forward
//! - `+Y` left
//! - `+Z` up (`z = 0` ground plane)

use std::f32::consts::PI;

use glam::{Mat4, Vec3, Vec4};

/// Rear cutoff behind ego car (meters) anchored flush to the very bottom edge of the BEV frame,
/// placing MEVI's rear bumper right above the bottom-center `Rosbag Live | Voice` capsule.
pub const MIN_REAR_CUTOFF_M: f32 = -2.0;

/// Camera point-of-view presets matching the VEPTRON LiDAR 3D toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LidarPovMode {
    #[default]
    Bev,
    Chase3d,
}

impl LidarPovMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bev => "BEV",
            Self::Chase3d => "3D",
        }
    }
}

/// Orbit camera with smooth drag/pan/zoom and screen projection for 3D object HUD badges.
#[derive(Debug, Clone, Copy)]
pub struct OrbitCamera {
    pub mode: LidarPovMode,
    /// Azimuth around +Z (`PI` places camera behind ego car looking toward `+X`).
    pub azimuth: f32,
    /// Elevation above ground plane in radians (`0.12..1.55`).
    pub elevation: f32,
    /// Distance from camera eye to target in meters (`4.0..90.0`).
    pub distance: f32,
    /// Look-at target in ego coordinates.
    pub target: Vec3,
    /// Vertical field of view in radians.
    pub fov_y_rad: f32,
    /// Whether `target.x` dynamically fits the `-5m` rear cutoff to the viewport bottom in BEV.
    pub auto_fit_rear: bool,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self::preset(LidarPovMode::Bev)
    }
}

impl OrbitCamera {
    /// Construct one of the canonical VEPTRON presets (`BEV` or `3D`).
    #[must_use]
    pub fn preset(mode: LidarPovMode) -> Self {
        match mode {
            LidarPovMode::Bev => Self {
                mode,
                azimuth: PI,
                elevation: 1.38,
                distance: 17.5,
                target: Vec3::new(5.85, 0.0, 0.0),
                fov_y_rad: 0.90,
                auto_fit_rear: true,
            },
            LidarPovMode::Chase3d => Self {
                mode,
                azimuth: PI,
                elevation: 0.56,
                distance: 18.5,
                target: Vec3::new(7.8, 0.0, 0.0),
                fov_y_rad: 0.90,
                auto_fit_rear: false,
            },
        }
    }

    /// Reset camera back to the active preset.
    pub fn reset(&mut self) {
        *self = Self::preset(self.mode);
    }

    /// Switch POV mode and reset to that mode's framing.
    pub fn set_mode(&mut self, mode: LidarPovMode) {
        *self = Self::preset(mode);
    }

    /// Apply left-drag orbit deltas in screen pixels (matching Flutter `0.008` rad/px).
    pub fn orbit_drag(&mut self, dx_px: f32, dy_px: f32) {
        self.azimuth -= dx_px * 0.008;
        self.elevation = (self.elevation + dy_px * 0.008).clamp(0.12, 1.50);
    }

    /// Apply right-drag pan deltas in screen pixels along the ground plane.
    pub fn pan_drag(&mut self, dx_px: f32, dy_px: f32) {
        self.auto_fit_rear = false;
        let scale = self.distance * 0.0018;
        let eye = self.eye_position();
        let fwd_xy =
            Vec3::new(self.target.x - eye.x, self.target.y - eye.y, 0.0).normalize_or_zero();
        let right_xy = Vec3::new(fwd_xy.y, -fwd_xy.x, 0.0);
        self.target -= right_xy * (dx_px * scale);
        self.target += fwd_xy * (dy_px * scale);
        self.target.x = self.target.x.clamp(-40.0, 60.0);
        self.target.y = self.target.y.clamp(-40.0, 40.0);
    }

    /// Apply smooth exponential zoom from scroll delta (`> 0` zooms in, clamped `4..150m`).
    pub fn zoom_scroll(&mut self, scroll_y: f32) {
        let factor = (-scroll_y * 0.0018).exp();
        self.distance = (self.distance * factor).clamp(4.0, 150.0);
    }

    /// Smoothly interpolate camera parameters toward `goal` by `alpha` (`0..1`).
    /// Returns `true` while still visibly moving.
    pub fn damp_toward(&mut self, goal: &Self, alpha: f32) -> bool {
        let a = alpha.clamp(0.0, 1.0);
        let d_az = goal.azimuth - self.azimuth;
        let d_el = goal.elevation - self.elevation;
        let d_dist = goal.distance - self.distance;
        let d_tgt = goal.target - self.target;
        if d_az.abs() < 1e-4 && d_el.abs() < 1e-4 && d_dist.abs() < 1e-3 && d_tgt.length() < 1e-3 {
            *self = *goal;
            return false;
        }
        self.azimuth += d_az * a;
        self.elevation += d_el * a;
        self.distance += d_dist * a;
        self.target += d_tgt * a;
        self.mode = goal.mode;
        self.auto_fit_rear = goal.auto_fit_rear;
        true
    }

    /// Compute effective target (applying dynamic rear-cutoff bottom fit in BEV mode).
    #[must_use]
    pub fn effective_target(&self) -> Vec3 {
        if !self.auto_fit_rear || self.mode != LidarPovMode::Bev {
            return self.target;
        }
        // Pin x = MIN_REAR_CUTOFF_M flush to the bottom frame border (0.998) so the ring
        // cutoff line sits at the frame edge instead of cutting behind bottom HUD widgets.
        let beta = (self.fov_y_rad * 0.5).tan() * 0.998;
        let safe_el = self.elevation.clamp(0.25, 1.50);
        let denom = safe_el.sin() + beta * safe_el.cos();
        let tx = if denom.abs() > 1e-4 {
            MIN_REAR_CUTOFF_M + (beta * self.distance) / denom
        } else {
            8.0
        };
        Vec3::new(tx, self.target.y, self.target.z)
    }

    /// World-space camera eye position.
    #[must_use]
    pub fn eye_position(&self) -> Vec3 {
        let tgt = self.effective_target();
        let cos_el = self.elevation.cos();
        let sin_el = self.elevation.sin();
        let offset = Vec3::new(
            self.distance * cos_el * self.azimuth.cos(),
            self.distance * cos_el * self.azimuth.sin(),
            self.distance * sin_el,
        );
        tgt + offset
    }

    /// Right-handed view-projection matrix for `wgpu` (`Z` in `0..1`).
    #[must_use]
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let safe_aspect = if aspect.is_finite() && aspect > 0.05 { aspect } else { 16.0 / 9.0 };
        let eye = self.eye_position();
        let target = self.effective_target();
        let view = glam::camera::rh::view::look_at_mat4(eye, target, Vec3::Z);
        let proj =
            glam::camera::rh::proj::directx::perspective(self.fov_y_rad, safe_aspect, 0.25, 220.0);
        proj * view
    }

    /// Project a 3D ego-frame point into 2D viewport coordinates `[px_x, px_y]`.
    #[must_use]
    pub fn project_to_viewport(
        &self,
        world_pt: Vec3,
        viewport_origin: [f32; 2],
        viewport_size: [f32; 2],
    ) -> Option<[f32; 2]> {
        if viewport_size[0] <= 1.0 || viewport_size[1] <= 1.0 {
            return None;
        }
        let vp = self.view_proj(viewport_size[0] / viewport_size[1]);
        let clip: Vec4 = vp * world_pt.extend(1.0);
        if clip.w <= 0.1 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if !(-1.1..=1.1).contains(&ndc.x)
            || !(-1.1..=1.1).contains(&ndc.y)
            || !(0.0..=1.0).contains(&ndc.z)
        {
            return None;
        }
        let sx = viewport_origin[0] + (ndc.x * 0.5 + 0.5) * viewport_size[0];
        let sy = viewport_origin[1] + (0.5 - ndc.y * 0.5) * viewport_size[1];
        Some([sx, sy])
    }
}
