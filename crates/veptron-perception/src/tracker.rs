//! 100% Causal SE(2) World-Frame Multi-Object 3D Tracker (`update_with_coast`).
//!
//! Replaces multi-pass offline tracking (`offline_passes.rs`) completely:
//! - Zero future lookahead (live-safe & rosbag-safe).
//! - Smooths yaw in world frame (`yaw_world = yaw_ego + odom_yaw`) so ego turns never perturb tracks.
//! - Resolves 180° nose ambiguity using world velocity vector or CenterPoint heading.

use std::f64::consts::PI;

use veptron_core::{wrap_pi, ObjectClass, Se2Pose, TrackedObject3D};

/// Pre-tracker fused 3D detection in leveled ego coordinates.
#[derive(Debug, Clone)]
pub struct FusedDet3D {
    pub cls: ObjectClass,
    pub score: f32,
    pub bbox2d: [f32; 4],
    pub cx: f64,
    pub cy: f64,
    pub cz: f64,
    pub l: f64,
    pub w: f64,
    pub h: f64,
    pub yaw: f64,
    pub yaw_has_heading: bool,
    pub yaw_strong: bool,
    pub is_lidar_ok: bool,
    pub is_camera_fused: bool,
    pub n_lidar_pts: usize,
}

#[derive(Debug, Clone)]
struct Track3D {
    id: i64,
    cls: ObjectClass,
    wx: f64,
    wy: f64,
    vx: f64,
    vy: f64,
    cz: f64,
    l: f64,
    w: f64,
    h: f64,
    yaw_world: f64,
    heading_locked: bool,
    yaw_confident: bool,
    hits: usize,
    age: usize,
    last_t: f64,
}

fn ema_yaw_mod_pi(prev: f64, meas: f64, alpha: f64, trust_sign: bool) -> f64 {
    let mut target = meas;
    if !trust_sign {
        let d = wrap_pi(target - prev);
        if d.abs() > PI * 0.5 {
            target = wrap_pi(target + PI);
        }
    }
    wrap_pi(prev + alpha * wrap_pi(target - prev))
}

/// Stateful causal 3D world-frame tracker.
#[derive(Debug, Default)]
pub struct CausalTracker3D {
    next_id: i64,
    tracks: Vec<Track3D>,
}

impl CausalTracker3D {
    #[must_use]
    pub const fn new() -> Self {
        Self { next_id: 1, tracks: Vec::new() }
    }

    pub fn reset(&mut self) {
        self.next_id = 1;
        self.tracks.clear();
    }

    /// Update tracks causally and coast confirmed 360° tracks across short dropout gaps.
    #[must_use]
    pub fn update_with_coast(
        &mut self,
        t: f64,
        ego: Se2Pose,
        dets: Vec<FusedDet3D>,
        coast_max_age: usize,
    ) -> Vec<TrackedObject3D> {
        let mut outputs = self.update(t, ego, dets);
        if coast_max_age == 0 {
            return outputs;
        }
        let (c_inv, s_inv) = ((-ego.yaw).cos(), (-ego.yaw).sin());
        for tr in &self.tracks {
            if tr.age == 0 || tr.age > coast_max_age || !tr.yaw_confident || tr.hits < 2 {
                continue;
            }
            let dt = (t - tr.last_t).clamp(0.0, 0.45);
            let wx = tr.wx + tr.vx * dt;
            let wy = tr.wy + tr.vy * dt;
            let dx = wx - ego.x;
            let dy = wy - ego.y;
            let cx = dx * c_inv - dy * s_inv;
            let cy = dx * s_inv + dy * c_inv;
            let dist = cx.hypot(cy);
            if !(1.8..=42.0).contains(&dist) {
                continue;
            }
            let dup_r = if tr.cls == ObjectClass::Person { 0.9 } else { 2.0 };
            if outputs.iter().any(|o| (f64::from(o.cx) - cx).hypot(f64::from(o.cy) - cy) < dup_r) {
                continue;
            }
            let yaw_ego = wrap_pi(tr.yaw_world - ego.yaw);
            outputs.push(TrackedObject3D {
                track_id: tr.id,
                class: tr.cls,
                score: 0.75,
                bbox2d: [0.0; 4],
                cx: cx as f32,
                cy: cy as f32,
                cz: tr.cz as f32,
                length: tr.l as f32,
                width: tr.w as f32,
                height: tr.h as f32,
                yaw_rad: yaw_ego as f32,
                distance_m: dist as f32,
                is_lidar_ok: true,
            });
        }
        outputs
    }

    fn update(&mut self, t: f64, ego: Se2Pose, dets: Vec<FusedDet3D>) -> Vec<TrackedObject3D> {
        let (ce, se) = (ego.yaw.cos(), ego.yaw.sin());
        let det_world: Vec<(f64, f64, f64)> = dets
            .iter()
            .map(|d| {
                let wx = ego.x + d.cx * ce - d.cy * se;
                let wy = ego.y + d.cx * se + d.cy * ce;
                let yw = wrap_pi(d.yaw + ego.yaw);
                (wx, wy, yw)
            })
            .collect();

        for tr in &mut self.tracks {
            tr.age += 1;
        }

        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (ti, tr) in self.tracks.iter().enumerate() {
            let dt = (t - tr.last_t).clamp(0.0, 0.5);
            let px = tr.wx + tr.vx * dt;
            let py = tr.wy + tr.vy * dt;
            let max_d = if tr.cls == ObjectClass::Person { 1.8 } else { 3.2 };
            for (di, d) in dets.iter().enumerate() {
                if d.cls != tr.cls {
                    continue;
                }
                let dist = (det_world[di].0 - px).hypot(det_world[di].1 - py);
                if dist <= max_d {
                    pairs.push((dist, ti, di));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut used_t = vec![false; self.tracks.len()];
        let mut used_d = vec![false; dets.len()];
        let mut outputs = Vec::with_capacity(dets.len());

        for &(_, ti, di) in &pairs {
            if used_t[ti] || used_d[di] {
                continue;
            }
            used_t[ti] = true;
            used_d[di] = true;

            let tr = &mut self.tracks[ti];
            let d = &dets[di];
            let (wx, wy, yw_meas) = det_world[di];
            let dt = (t - tr.last_t).max(0.02);

            let ivx = ((wx - tr.wx) / dt).clamp(-20.0, 20.0);
            let ivy = ((wy - tr.wy) / dt).clamp(-20.0, 20.0);
            tr.vx = 0.70 * tr.vx + 0.30 * ivx;
            tr.vy = 0.70 * tr.vy + 0.30 * ivy;
            tr.wx = 0.25 * tr.wx + 0.75 * wx;
            tr.wy = 0.25 * tr.wy + 0.75 * wy;
            tr.cz = 0.35 * tr.cz + 0.65 * d.cz;
            tr.l = 0.65 * tr.l + 0.35 * d.l;
            tr.w = 0.65 * tr.w + 0.35 * d.w;
            tr.h = 0.65 * tr.h + 0.35 * d.h;
            tr.hits += 1;
            tr.age = 0;
            tr.last_t = t;

            let alpha_yaw = if d.yaw_has_heading {
                0.42
            } else if d.yaw_strong {
                0.35
            } else if tr.yaw_confident {
                0.05
            } else {
                0.22
            };
            tr.yaw_world = ema_yaw_mod_pi(
                tr.yaw_world,
                yw_meas,
                alpha_yaw,
                d.yaw_has_heading && !tr.heading_locked,
            );
            if d.yaw_strong {
                tr.yaw_confident = true;
            }
            if d.yaw_has_heading {
                tr.heading_locked = true;
            }

            let speed = tr.vx.hypot(tr.vy);
            if tr.hits >= 4 && speed > 1.1 && tr.cls != ObjectClass::Person {
                let vel_yaw = tr.vy.atan2(tr.vx);
                if wrap_pi(vel_yaw - tr.yaw_world).abs() > PI * 0.55 {
                    tr.yaw_world = wrap_pi(tr.yaw_world + PI);
                    tr.heading_locked = true;
                }
            }

            let yaw_ego = wrap_pi(tr.yaw_world - ego.yaw);
            outputs.push(TrackedObject3D {
                track_id: tr.id,
                class: tr.cls,
                score: d.score,
                bbox2d: d.bbox2d,
                cx: d.cx as f32,
                cy: d.cy as f32,
                cz: tr.cz as f32,
                length: tr.l as f32,
                width: tr.w as f32,
                height: tr.h as f32,
                yaw_rad: yaw_ego as f32,
                distance_m: d.cx.hypot(d.cy) as f32,
                is_lidar_ok: d.is_lidar_ok,
            });
        }

        for (di, d) in dets.into_iter().enumerate() {
            if used_d[di] {
                continue;
            }
            let (wx, wy, yw) = det_world[di];
            let id = self.next_id;
            self.next_id += 1;
            let strong_first = d.is_camera_fused || (d.score >= 0.84 && d.n_lidar_pts >= 10);
            self.tracks.push(Track3D {
                id,
                cls: d.cls,
                wx,
                wy,
                vx: 0.0,
                vy: 0.0,
                cz: d.cz,
                l: d.l,
                w: d.w,
                h: d.h,
                yaw_world: yw,
                heading_locked: d.yaw_has_heading,
                yaw_confident: d.yaw_strong,
                hits: 1,
                age: 0,
                last_t: t,
            });
            if strong_first {
                outputs.push(TrackedObject3D {
                    track_id: id,
                    class: d.cls,
                    score: d.score,
                    bbox2d: d.bbox2d,
                    cx: d.cx as f32,
                    cy: d.cy as f32,
                    cz: d.cz as f32,
                    length: d.l as f32,
                    width: d.w as f32,
                    height: d.h as f32,
                    yaw_rad: d.yaw as f32,
                    distance_m: d.cx.hypot(d.cy) as f32,
                    is_lidar_ok: d.is_lidar_ok,
                });
            }
        }

        self.tracks.retain(|tr| tr.age <= 6);
        outputs
    }
}
