//! Causal online ground-plane rigid leveling (`LevelTransform`) and 5-sweep point cloud densifier.
//!
//! Replaces non-causal 24-frame batch leveling from legacy Fase 5 with an extrinsic prior
//! followed by causal 5-frame bootstrap + slow EMA refinement.

use std::collections::VecDeque;

use veptron_core::Se2Pose;

/// Orthonormal 3x3 rigid leveling transform: `p_lvl = R * p_raw + [0, 0, z_offset]`.
#[derive(Debug, Clone, Copy)]
pub struct LevelTransform {
    pub r: [[f64; 3]; 3],
    pub z_offset: f64,
}

impl Default for LevelTransform {
    fn default() -> Self {
        Self { r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], z_offset: 1.5 }
    }
}

impl LevelTransform {
    /// Build initial leveling prior from `T_lidar_to_cam` extrinsic matrix.
    #[must_use]
    pub fn from_calib_prior(t_lc: &[[f64; 4]; 4], default_h: f64) -> Self {
        let mut up = [-t_lc[1][0], -t_lc[1][1], -t_lc[1][2]];
        let n = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2]).sqrt().max(1e-9);
        up = [up[0] / n, up[1] / n, up[2] / n];
        if up[2] < 0.80 {
            up = [0.0, 0.0, 1.0];
        }
        Self::from_up_and_z(up, default_h)
    }

    #[must_use]
    pub fn from_up_and_z(up_in: [f64; 3], z_offset: f64) -> Self {
        let ln =
            (up_in[0] * up_in[0] + up_in[1] * up_in[1] + up_in[2] * up_in[2]).sqrt().max(1e-12);
        let z_ax = [up_in[0] / ln, up_in[1] / ln, up_in[2] / ln];
        let x_raw = [1.0 - z_ax[0] * z_ax[0], -z_ax[0] * z_ax[1], -z_ax[0] * z_ax[2]];
        let lx =
            (x_raw[0] * x_raw[0] + x_raw[1] * x_raw[1] + x_raw[2] * x_raw[2]).sqrt().max(1e-12);
        let x_ax = [x_raw[0] / lx, x_raw[1] / lx, x_raw[2] / lx];
        let y_ax = [
            z_ax[1] * x_ax[2] - z_ax[2] * x_ax[1],
            z_ax[2] * x_ax[0] - z_ax[0] * x_ax[2],
            z_ax[0] * x_ax[1] - z_ax[1] * x_ax[0],
        ];
        Self { r: [x_ax, y_ax, z_ax], z_offset }
    }

    #[inline]
    #[must_use]
    pub fn to_leveled(&self, p: [f64; 3]) -> [f64; 3] {
        [
            self.r[0][0] * p[0] + self.r[0][1] * p[1] + self.r[0][2] * p[2],
            self.r[1][0] * p[0] + self.r[1][1] * p[1] + self.r[1][2] * p[2],
            self.r[2][0] * p[0] + self.r[2][1] * p[1] + self.r[2][2] * p[2] + self.z_offset,
        ]
    }

    #[inline]
    #[must_use]
    pub fn to_raw(&self, p_lvl: [f64; 3]) -> [f64; 3] {
        let zc = p_lvl[2] - self.z_offset;
        [
            self.r[0][0] * p_lvl[0] + self.r[1][0] * p_lvl[1] + self.r[2][0] * zc,
            self.r[0][1] * p_lvl[0] + self.r[1][1] * p_lvl[1] + self.r[2][1] * zc,
            self.r[0][2] * p_lvl[0] + self.r[1][2] * p_lvl[1] + self.r[2][2] * zc,
        ]
    }

    /// Build 8 corners of a 3D box in raw LiDAR coordinates (bottom `[0..4]`, top `[4..8]`).
    #[must_use]
    pub fn box_corners_raw(&self, center: [f64; 3], dims: [f64; 3], yaw_lvl: f64) -> [[f64; 3]; 8] {
        let [cx, cy, cz] = center;
        let [l, w, h] = dims;
        let (hl, hw, hh) = (l * 0.5, w * 0.5, h * 0.5);
        let (c, s) = (yaw_lvl.cos(), yaw_lvl.sin());
        let signs = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
        let mut out = [[0.0; 3]; 8];
        for (i, &(sx, sy)) in signs.iter().enumerate() {
            let lx = cx + sx * hl * c - sy * hw * s;
            let ly = cy + sx * hl * s + sy * hw * c;
            out[i] = self.to_raw([lx, ly, cz - hh]);
            out[i + 4] = self.to_raw([lx, ly, cz + hh]);
        }
        out
    }
}

/// Causal online ground-plane leveler (bootstrap 5 scans + slow EMA, bounded ≤ 8° from prior).
#[derive(Debug, Clone)]
pub struct OnlineLeveler {
    prior: LevelTransform,
    current: LevelTransform,
    updates: usize,
    gnd_scratch: Vec<[f64; 3]>,
    inlier_scratch: Vec<[f64; 3]>,
    z_scratch: Vec<f64>,
}

impl OnlineLeveler {
    #[must_use]
    pub fn new(prior: LevelTransform) -> Self {
        Self {
            prior,
            current: prior,
            updates: 0,
            gnd_scratch: Vec::with_capacity(2048),
            inlier_scratch: Vec::with_capacity(2048),
            z_scratch: Vec::with_capacity(2048),
        }
    }

    #[must_use]
    pub const fn current(&self) -> LevelTransform {
        self.current
    }

    pub fn reset(&mut self) {
        self.current = self.prior;
        self.updates = 0;
    }

    /// Causally refine ground-plane leveling from the current raw LiDAR scan.
    pub fn update_from_scan(&mut self, raw_xyz: &[[f32; 3]]) -> LevelTransform {
        // After 5-frame bootstrap, refine only every 5th scan with gentle EMA
        if self.updates >= 5 && !self.updates.is_multiple_of(5) {
            self.updates += 1;
            return self.current;
        }
        self.gnd_scratch.clear();
        for p in raw_xyz {
            let pt = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
            let pl = self.prior.to_leveled(pt);
            if pl[0] > 3.5 && pl[0] < 24.0 && pl[1].abs() < 6.5 && pl[2].abs() < 0.55 {
                self.gnd_scratch.push(pt);
            }
        }
        if self.gnd_scratch.len() < 80 {
            self.updates += 1;
            return self.current;
        }

        let Some((u1, z1)) = fit_plane_ls(&self.gnd_scratch, &mut self.z_scratch) else {
            self.updates += 1;
            return self.current;
        };

        self.inlier_scratch.clear();
        for &p in &self.gnd_scratch {
            if (u1[0] * p[0] + u1[1] * p[1] + u1[2] * p[2] + z1).abs() < 0.14 {
                self.inlier_scratch.push(p);
            }
        }
        let (uf, zf) = if self.inlier_scratch.len() >= 60 {
            fit_plane_ls(&self.inlier_scratch, &mut self.z_scratch).unwrap_or((u1, z1))
        } else {
            (u1, z1)
        };

        // Guard: stay within ~8° of extrinsic prior and plausible sensor height [0.6..3.5 m]
        let dot_prior =
            uf[0] * self.prior.r[2][0] + uf[1] * self.prior.r[2][1] + uf[2] * self.prior.r[2][2];
        if dot_prior >= 0.990 && (0.6..=3.5).contains(&zf) {
            if self.updates == 0 {
                self.current = LevelTransform::from_up_and_z(uf, zf);
            } else {
                let alpha = if self.updates < 5 { 0.35 } else { 0.08 };
                let prev_u = self.current.r[2];
                let sm_u = [
                    (1.0 - alpha) * prev_u[0] + alpha * uf[0],
                    (1.0 - alpha) * prev_u[1] + alpha * uf[1],
                    (1.0 - alpha) * prev_u[2] + alpha * uf[2],
                ];
                let sm_z = (1.0 - alpha) * self.current.z_offset + alpha * zf;
                self.current = LevelTransform::from_up_and_z(sm_u, sm_z);
            }
        }
        self.updates += 1;
        self.current
    }
}

fn fit_plane_ls(pts: &[[f64; 3]], z_scratch: &mut Vec<f64>) -> Option<([f64; 3], f64)> {
    let (mut sxx, mut sxy, mut sx) = (0.0, 0.0, 0.0);
    let (mut syy, mut sy) = (0.0, 0.0);
    let (mut szx, mut szy, mut sz) = (0.0, 0.0, 0.0);
    for p in pts {
        sxx += p[0] * p[0];
        sxy += p[0] * p[1];
        sx += p[0];
        syy += p[1] * p[1];
        sy += p[1];
        szx += p[2] * p[0];
        szy += p[2] * p[1];
        sz += p[2];
    }
    let n = pts.len() as f64;
    let sol = solve_3x3([[sxx, sxy, sx], [sxy, syy, sy], [sx, sy, n]], [szx, szy, sz])?;
    let up = [-sol[0], -sol[1], 1.0];
    let ln = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2]).sqrt();
    if ln < 1e-9 || up[2] / ln < 0.85 {
        return None;
    }
    let u = [up[0] / ln, up[1] / ln, up[2] / ln];
    z_scratch.clear();
    for p in pts {
        z_scratch.push(u[0] * p[0] + u[1] * p[1] + u[2] * p[2]);
    }
    z_scratch.sort_by(f64::total_cmp);
    let med = *z_scratch.get(z_scratch.len() / 2)?;
    Some((u, -med))
}

fn solve_3x3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let mut m = [[0.0f64; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = a[i][j];
        }
        m[i][3] = b[i];
    }
    for col in 0..3 {
        let mut piv = col;
        for row in (col + 1)..3 {
            if m[row][col].abs() > m[piv][col].abs() {
                piv = row;
            }
        }
        if m[piv][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, piv);
        let div = m[col][col];
        for cell in &mut m[col][col..4] {
            *cell /= div;
        }
        for row in 0..3 {
            if row != col {
                let f = m[row][col];
                for j in col..4 {
                    m[row][j] -= f * m[col][j];
                }
            }
        }
    }
    Some([m[0][3], m[1][3], m[2][3]])
}

#[derive(Debug)]
struct SweepEntry {
    t: f64,
    pose: Se2Pose,
    pts_lvl: Vec<[f32; 3]>,
}

/// Causal multi-sweep LiDAR densifier (Autoware `pointcloud_densification` pattern).
#[derive(Debug)]
pub struct SweepDensifier {
    max_sweeps: usize,
    buf: VecDeque<SweepEntry>,
}

impl SweepDensifier {
    #[must_use]
    pub fn new(max_sweeps: usize) -> Self {
        let max_s = max_sweeps.max(1);
        Self { max_sweeps: max_s, buf: VecDeque::with_capacity(max_s + 1) }
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    pub fn push(&mut self, t: f64, pose: Se2Pose, pts_lvl: Vec<[f32; 3]>) {
        self.buf.push_back(SweepEntry { t, pose, pts_lvl });
        while self.buf.len() > self.max_sweeps {
            let _ = self.buf.pop_front();
        }
    }

    /// Accumulate up to `n_sweeps` into the current ego frame as `[x, y, z, time_lag]`.
    #[must_use]
    pub fn collect_in_current(&self, n_sweeps: usize) -> Vec<[f32; 4]> {
        let Some(cur) = self.buf.back() else {
            return Vec::new();
        };
        let take = n_sweeps.min(self.buf.len());
        let start = self.buf.len() - take;
        let total_pts: usize = self.buf.iter().skip(start).map(|e| e.pts_lvl.len()).sum();
        let mut out = Vec::with_capacity(total_pts);

        let (x0, y0, yaw0) = (cur.pose.x, cur.pose.y, cur.pose.yaw);
        let (c0, s0) = ((-yaw0).cos(), (-yaw0).sin());

        for entry in self.buf.iter().skip(start) {
            let dt = (cur.t - entry.t).clamp(0.0, 1.0) as f32;
            if (entry.t - cur.t).abs() < 1e-6 {
                for p in &entry.pts_lvl {
                    out.push([p[0], p[1], p[2], 0.0]);
                }
            } else {
                let (xk, yk, yawk) = (entry.pose.x, entry.pose.y, entry.pose.yaw);
                let (ck, sk) = (yawk.cos(), yawk.sin());
                for p in &entry.pts_lvl {
                    let px = f64::from(p[0]);
                    let py = f64::from(p[1]);
                    let wx = xk + px * ck - py * sk;
                    let wy = yk + px * sk + py * ck;
                    let dx = wx - x0;
                    let dy = wy - y0;
                    let lx = (dx * c0 - dy * s0) as f32;
                    let ly = (dx * s0 + dy * c0) as f32;
                    out.push([lx, ly, p[2], dt]);
                }
            }
        }
        out
    }
}
