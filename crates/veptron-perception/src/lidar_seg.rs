//! Stage 3: Fast Zero-Allocation Geometric 6-Class LiDAR Segmentation + GPU Vertex Packing.
//!
//! Replaces offline Fase 4 (400-iter RANSAC) + Fase 5 (JSON serialization) with a single
//! real-time pass using pre-allocated range-image scratch buffers and direct packing into
//! `Vec<LidarPointGpu>` (16 bytes/point, leveled ego frame).

use veptron_core::{LidarClass, LidarPointGpu, TrackedObject3D};

const N_COLS: usize = 900; // 0.4 deg azimuth bins -> 2x faster than 1800 with crisp normals
const NORMAL_GAP_COL_MAX: usize = 3;
const NORMAL_GAP_ROW_MAX: usize = 2;
const ROUGHNESS_THRESH: f32 = 0.032;
const WALL_NZ_THRESH: f32 = 0.42;
const GROUND_HEIGHT_TOL: f32 = 0.18;
const GROUND_NZ_THRESH: f32 = 0.84;
const LEDGE_HEIGHT_MIN: f32 = 1.60;
const Z_CAP_MIN_M: f32 = -0.35;
const Z_CAP_MAX_M: f32 = 2.60;

/// Reusable scratch buffers for zero-allocation real-time LiDAR semantic segmentation.
#[derive(Debug)]
pub struct FastLidarSegmenter {
    n_rows: usize,
    range_img: Vec<f32>,
    xyz_img: Vec<[f32; 3]>,
    normal_img: Vec<[f32; 3]>,
    normal_valid: Vec<bool>,
    rough_img: Vec<f32>,
    p_row: Vec<usize>,
    p_col: Vec<usize>,
}

impl Default for FastLidarSegmenter {
    fn default() -> Self {
        Self::new(32)
    }
}

impl FastLidarSegmenter {
    #[must_use]
    pub fn new(initial_rows: usize) -> Self {
        let rows = initial_rows.max(16);
        let grid = rows * N_COLS;
        Self {
            n_rows: rows,
            range_img: vec![0.0; grid],
            xyz_img: vec![[0.0; 3]; grid],
            normal_img: vec![[0.0; 3]; grid],
            normal_valid: vec![false; grid],
            rough_img: vec![0.0; grid],
            p_row: Vec::with_capacity(65_536),
            p_col: Vec::with_capacity(65_536),
        }
    }

    fn ensure_rows(&mut self, rows: usize) {
        if rows > self.n_rows {
            self.n_rows = rows;
            let grid = rows * N_COLS;
            self.range_img.resize(grid, 0.0);
            self.xyz_img.resize(grid, [0.0; 3]);
            self.normal_img.resize(grid, [0.0; 3]);
            self.normal_valid.resize(grid, false);
            self.rough_img.resize(grid, 0.0);
        }
    }

    /// Segment leveled LiDAR points into 6 semantic classes and pack directly into GPU vertices.
    ///
    /// Points inside any `TrackedObject3D` bounding box are cleanly promoted to `Vehicle` or
    /// `Person`, matching legacy Fase 4 behavior without writing intermediate `.npy` files.
    pub fn segment_and_pack(
        &mut self,
        pts_lvl: &[[f32; 3]],
        rings: &[u16],
        objects: &[TrackedObject3D],
        out_gpu: &mut Vec<LidarPointGpu>,
    ) {
        out_gpu.clear();
        let n = pts_lvl.len();
        if n == 0 {
            return;
        }

        let max_ring = rings.iter().copied().max().unwrap_or(15) as usize;
        let rows = (max_ring + 1).clamp(1, 128);
        self.ensure_rows(rows);
        let active_grid = rows * N_COLS;

        self.range_img[..active_grid].fill(0.0);
        self.normal_valid[..active_grid].fill(false);
        self.p_row.resize(n, 0);
        self.p_col.resize(n, 0);

        // 1. Project scan into range image (nearest point per cell wins)
        let cols_f = N_COLS as f32;
        for i in 0..n {
            let p = pts_lvl[i];
            let r = usize::from(rings.get(i).copied().unwrap_or(0)).min(rows - 1);
            let az = (p[1].atan2(p[0]).to_degrees() + 360.0).rem_euclid(360.0);
            let c = ((az / 360.0 * cols_f).floor() as usize).min(N_COLS - 1);
            let dist = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            self.p_row[i] = r;
            self.p_col[i] = c;
            let idx = r * N_COLS + c;
            if self.range_img[idx] == 0.0 || dist < self.range_img[idx] {
                self.range_img[idx] = dist;
                self.xyz_img[idx] = p;
            }
        }

        // 2. Gap-tolerant surface normals
        for r in 0..rows {
            let row_base = r * N_COLS;
            for c in 0..N_COLS {
                let idx = row_base + c;
                if self.range_img[idx] <= 0.0 {
                    continue;
                }
                let p0 = self.xyz_img[idx];
                let mut xr = None;
                for k in 1..=NORMAL_GAP_COL_MAX {
                    let ii = row_base + (c + k) % N_COLS;
                    if self.range_img[ii] > 0.0 {
                        xr = Some(self.xyz_img[ii]);
                        break;
                    }
                }
                let mut xu = None;
                for k in 1..=NORMAL_GAP_ROW_MAX {
                    if r + k < rows {
                        let ii = (r + k) * N_COLS + c;
                        if self.range_img[ii] > 0.0 {
                            xu = Some(self.xyz_img[ii]);
                            break;
                        }
                    }
                }
                if let (Some(pr), Some(pu)) = (xr, xu) {
                    let a = [pr[0] - p0[0], pr[1] - p0[1], pr[2] - p0[2]];
                    let b = [pu[0] - p0[0], pu[1] - p0[1], pu[2] - p0[2]];
                    let nx = a[1] * b[2] - a[2] * b[1];
                    let ny = a[2] * b[0] - a[0] * b[2];
                    let nz = a[0] * b[1] - a[1] * b[0];
                    let len = (nx * nx + ny * ny + nz * nz).sqrt();
                    if len >= 1e-6 {
                        self.normal_img[idx] = [nx / len, ny / len, nz / len];
                        self.normal_valid[idx] = true;
                    }
                }
            }
        }

        // 3. 3x3 normal variance (roughness) separating Vegetation from Building walls
        for r in 0..rows {
            let r_lo = r.saturating_sub(1);
            let r_hi = (r + 1).min(rows - 1);
            for c in 0..N_COLS {
                let idx = r * N_COLS + c;
                if self.range_img[idx] <= 0.0 {
                    continue;
                }
                let (mut sx, mut sy, mut sz, mut cnt) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for rr in r_lo..=r_hi {
                    let rb = rr * N_COLS;
                    for dc in [-1isize, 0, 1] {
                        let cc = (c as isize + dc).rem_euclid(N_COLS as isize) as usize;
                        let ii = rb + cc;
                        if self.normal_valid[ii] {
                            let nv = self.normal_img[ii];
                            sx += nv[0];
                            sy += nv[1];
                            sz += nv[2];
                            cnt += 1.0;
                        }
                    }
                }
                let denom = cnt.max(1.0);
                let (mx, my, mz) = (sx / denom, sy / denom, sz / denom);
                let mut var = 0.0f32;
                for rr in r_lo..=r_hi {
                    let rb = rr * N_COLS;
                    for dc in [-1isize, 0, 1] {
                        let cc = (c as isize + dc).rem_euclid(N_COLS as isize) as usize;
                        let ii = rb + cc;
                        if self.normal_valid[ii] {
                            let nv = self.normal_img[ii];
                            let dx = nv[0] - mx;
                            let dy = nv[1] - my;
                            let dz = nv[2] - mz;
                            var += dx * dx + dy * dy + dz * dz;
                        }
                    }
                }
                self.rough_img[idx] = var / denom;
            }
        }

        struct CachedBox {
            cx: f32,
            cy: f32,
            cz: f32,
            hl: f32,
            hw: f32,
            hh: f32,
            c: f32,
            s: f32,
            bcls: u32,
        }

        // Precompute trig for tracked 3D bounding boxes so point-in-box check is O(1)
        let box_cache: Vec<CachedBox> = objects
            .iter()
            .map(|o| {
                let (c, s) = (o.yaw_rad.cos(), o.yaw_rad.sin());
                CachedBox {
                    cx: o.cx,
                    cy: o.cy,
                    cz: o.cz,
                    hl: o.length * 0.5 + 0.15,
                    hw: o.width * 0.5 + 0.15,
                    hh: o.height * 0.5 + 0.15,
                    c,
                    s,
                    bcls: o.class.lidar_class() as u32,
                }
            })
            .collect();

        // 4. Classify each point & pack directly into GPU vertex array
        out_gpu.reserve(n);
        for i in 0..n {
            let p = pts_lvl[i];
            if !(p[0].is_finite() && p[1].is_finite() && p[2].is_finite()) {
                continue;
            }
            // Drop ego roof/hood self-hits (< 1.2m) and extreme vertical outliers
            if p[0].hypot(p[1]) < 1.1 || p[2] < Z_CAP_MIN_M || p[2] > Z_CAP_MAX_M {
                continue;
            }

            let mut cls_id = if p[2].abs() <= GROUND_HEIGHT_TOL {
                LidarClass::Road as u32
            } else {
                let gidx = self.p_row[i] * N_COLS + self.p_col[i];
                let has_n = self.normal_valid[gidx];
                let nz = self.normal_img[gidx][2].abs();
                let rough = self.rough_img[gidx] > ROUGHNESS_THRESH;

                if has_n && p[2] < 0.25 && nz > GROUND_NZ_THRESH && !rough {
                    LidarClass::Road as u32
                } else if has_n && !rough && (nz < WALL_NZ_THRESH || p[2] >= LEDGE_HEIGHT_MIN) {
                    LidarClass::Building as u32
                } else if rough && p[2] > 0.25 {
                    LidarClass::Vegetation as u32
                } else if p[2] > 0.30 {
                    LidarClass::Building as u32
                } else {
                    LidarClass::Unknown as u32
                }
            };

            // Promote non-ground points inside tracked 3D boxes to Vehicle / Person
            if p[2] > 0.15 {
                for b in &box_cache {
                    let dx = p[0] - b.cx;
                    let dy = p[1] - b.cy;
                    if (p[2] - b.cz).abs() <= b.hh {
                        let lx = dx * b.c + dy * b.s;
                        let ly = -dx * b.s + dy * b.c;
                        if lx.abs() <= b.hl && ly.abs() <= b.hw {
                            cls_id = b.bcls;
                            break;
                        }
                    }
                }
            }

            out_gpu.push(LidarPointGpu { pos: p, class_id: cls_id });
        }
    }
}
