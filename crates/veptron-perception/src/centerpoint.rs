//! Autoware Foundation `lidar_centerpoint` ONNX Engine (Apache-2.0) with fused Rayon PFN.
//!
//! Zero-allocation grid scatter (`spatial_buf` and `grid_vid` reused across frames) and
//! profile-selectable variant (`base` 480x480 for Jetson Balanced, `short_range` for HighAccuracy).

use std::f64::consts::PI;
use std::path::Path;

use rayon::prelude::*;
use serde::Deserialize;
use veptron_core::{wrap_pi, ObjectClass, PerceptionProfile};

use crate::error::PerceptionError;

#[cfg(feature = "ai-onnx")]
use ort::session::Session;
#[cfg(feature = "ai-onnx")]
use ort::value::TensorRef;

const MAX_POINTS_PER_VOXEL: usize = 32;
const PILLAR_CHANNELS: usize = 32;
const CP_CLASSES: [ObjectClass; 5] = [
    ObjectClass::Car,
    ObjectClass::Truck,
    ObjectClass::Bus,
    ObjectClass::Bicycle,
    ObjectClass::Person,
];

#[derive(Debug, Clone, Copy)]
struct CpVariantCfg {
    range_min_x: f32,
    range_min_y: f32,
    range_min_z: f32,
    range_max_x: f32,
    range_max_y: f32,
    range_max_z: f32,
    voxel_x: f32,
    voxel_y: f32,
    voxel_z: f32,
    grid_x: usize,
    grid_y: usize,
    downsample: usize,
    max_voxels: usize,
}

const CFG_BASE: CpVariantCfg = CpVariantCfg {
    range_min_x: -76.8,
    range_min_y: -76.8,
    range_min_z: -4.0,
    range_max_x: 76.8,
    range_max_y: 76.8,
    range_max_z: 6.0,
    voxel_x: 0.32,
    voxel_y: 0.32,
    voxel_z: 10.0,
    grid_x: 480,
    grid_y: 480,
    downsample: 1,
    max_voxels: 40_000,
};

const CFG_SHORT_RANGE: CpVariantCfg = CpVariantCfg {
    range_min_x: -51.2,
    range_min_y: -51.2,
    range_min_z: -3.0,
    range_max_x: 51.2,
    range_max_y: 51.2,
    range_max_z: 5.0,
    voxel_x: 0.16,
    voxel_y: 0.16,
    voxel_z: 8.0,
    grid_x: 640,
    grid_y: 640,
    downsample: 4,
    max_voxels: 64_000,
};

/// 3D LiDAR detection returned by CenterPoint in leveled ego coordinates.
#[derive(Debug, Clone)]
pub struct CenterPointBox {
    pub class: ObjectClass,
    pub score: f32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub l: f64,
    pub w: f64,
    pub h: f64,
    pub yaw: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Deserialize)]
struct PfnWeightsRaw {
    w0: Vec<Vec<f32>>,
    b0: Vec<f32>,
    w1: Vec<Vec<f32>>,
    b1: Vec<f32>,
}

#[derive(Debug)]
struct PfnWeights {
    in_dim: usize,
    w0: [[f32; 16]; 10],
    b0: [f32; 16],
    w1: [[f32; 32]; 32],
    b1: [f32; 32],
    h0_zero: [f32; 16],
}

impl PfnWeights {
    fn load(path: &Path) -> Result<Self, PerceptionError> {
        let raw: PfnWeightsRaw = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let in_dim = raw.w0.len().min(10);
        let mut w0 = [[0.0f32; 16]; 10];
        for (dst, row) in w0.iter_mut().take(in_dim).zip(raw.w0.iter()) {
            let n = 16.min(row.len());
            dst[..n].copy_from_slice(&row[..n]);
        }
        let mut b0 = [0.0f32; 16];
        let mut h0_zero = [0.0f32; 16];
        for j in 0..16.min(raw.b0.len()) {
            b0[j] = raw.b0[j];
            h0_zero[j] = raw.b0[j].max(0.0);
        }
        let mut w1 = [[0.0f32; 32]; 32];
        for (dst, row) in w1.iter_mut().zip(raw.w1.iter()) {
            let n = 32.min(row.len());
            dst[..n].copy_from_slice(&row[..n]);
        }
        let mut b1 = [0.0f32; 32];
        let nb1 = 32.min(raw.b1.len());
        b1[..nb1].copy_from_slice(&raw.b1[..nb1]);
        Ok(Self { in_dim, w0, b0, w1, b1, h0_zero })
    }

    #[inline]
    fn encode_pillar(&self, pts: &[[f32; 4]], cx: f32, cy: f32, cz: f32) -> [f32; 32] {
        let cnt = pts.len().min(MAX_POINTS_PER_VOXEL);
        let inv = 1.0 / cnt.max(1) as f32;
        let (mut mx, mut my, mut mz) = (0.0f32, 0.0f32, 0.0f32);
        for p in &pts[..cnt] {
            mx += p[0];
            my += p[1];
            mz += p[2];
        }
        mx *= inv;
        my *= inv;
        mz *= inv;

        let mut h0 = [[0.0f32; 16]; MAX_POINTS_PER_VOXEL];
        let mut m0 =
            if cnt < MAX_POINTS_PER_VOXEL { self.h0_zero } else { [f32::NEG_INFINITY; 16] };
        let nd = self.in_dim;
        for pi in 0..cnt {
            let p = pts[pi];
            let f = [
                p[0],
                p[1],
                p[2],
                p[3],
                p[0] - mx,
                p[1] - my,
                p[2] - mz,
                p[0] - cx,
                p[1] - cy,
                p[2] - cz,
            ];
            for j in 0..16 {
                let mut acc = self.b0[j];
                for i in 0..nd {
                    acc += f[i] * self.w0[i][j];
                }
                let v = acc.max(0.0);
                h0[pi][j] = v;
                if v > m0[j] {
                    m0[j] = v;
                }
            }
        }

        let mut base_m0 = self.b1;
        for i in 0..16 {
            let mv = m0[i];
            if mv != 0.0 {
                let row = &self.w1[16 + i];
                for j in 0..32 {
                    base_m0[j] += mv * row[j];
                }
            }
        }

        let mut out = if cnt < MAX_POINTS_PER_VOXEL {
            let mut pad_out = base_m0;
            for i in 0..16 {
                let zv = self.h0_zero[i];
                if zv != 0.0 {
                    let row = &self.w1[i];
                    for j in 0..32 {
                        pad_out[j] += zv * row[j];
                    }
                }
            }
            for cell in &mut pad_out {
                *cell = cell.max(0.0);
            }
            pad_out
        } else {
            [f32::NEG_INFINITY; 32]
        };

        for row_h0 in &h0[..cnt] {
            let mut acc = base_m0;
            for i in 0..16 {
                let hv = row_h0[i];
                if hv != 0.0 {
                    let row = &self.w1[i];
                    for j in 0..32 {
                        acc[j] += hv * row[j];
                    }
                }
            }
            for j in 0..32 {
                let v = acc[j].max(0.0);
                if v > out[j] {
                    out[j] = v;
                }
            }
        }
        out
    }
}

/// Stateful Autoware CenterPoint ONNX engine.
#[derive(Debug)]
pub struct CenterPointEngine {
    cfg: CpVariantCfg,
    pfn: PfnWeights,
    #[cfg(feature = "ai-onnx")]
    head: Session,
    spatial_buf: Vec<f32>,
    grid_vid: Vec<i32>,
    variant_label: String,
}

impl CenterPointEngine {
    /// Load CenterPoint ONNX according to `PerceptionProfile` (`None` if disabled or absent).
    pub fn try_load(
        models_dir: &Path,
        profile: PerceptionProfile,
    ) -> Result<Option<Self>, PerceptionError> {
        if profile.centerpoint_stride() == 0 {
            return Ok(None);
        }

        #[cfg(not(feature = "ai-onnx"))]
        {
            let _ = models_dir;
            Ok(None)
        }

        #[cfg(feature = "ai-onnx")]
        {
            let candidates: &[(&str, &str, CpVariantCfg)] = match profile {
                PerceptionProfile::HighAccuracy => &[
                    ("short_range (640x640)", "centerpoint_short_range", CFG_SHORT_RANGE),
                    ("base (480x480)", "centerpoint_base", CFG_BASE),
                ],
                _ => &[
                    ("base (480x480)", "centerpoint_base", CFG_BASE),
                    ("short_range (640x640)", "centerpoint_short_range", CFG_SHORT_RANGE),
                ],
            };

            for &(label, folder, cfg) in candidates {
                let dir = models_dir.join(folder);
                let pfn_path = dir.join("pfn_weights.json");
                let head_path = dir.join("pts_backbone_neck_head.onnx");
                if !pfn_path.exists() || !head_path.exists() {
                    continue;
                }
                let pfn = PfnWeights::load(&pfn_path)?;
                let (env, _backend) = crate::ort_env::shared_ort_env()?;
                let head = Session::builder(&env)
                    .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?
                    .commit_from_file(&head_path)
                    .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?;

                tracing::info!(
                    variant = label,
                    path = %head_path.display(),
                    "loaded Autoware CenterPoint ONNX"
                );
                return Ok(Some(Self {
                    cfg,
                    pfn,
                    head,
                    spatial_buf: vec![0.0f32; PILLAR_CHANNELS * cfg.grid_y * cfg.grid_x],
                    grid_vid: vec![-1i32; cfg.grid_y * cfg.grid_x],
                    variant_label: label.to_string(),
                }));
            }

            tracing::info!(
                dir = %models_dir.display(),
                "CenterPoint ONNX model not found; running camera + L-Shape only"
            );
            Ok(None)
        }
    }

    #[must_use]
    pub fn variant_label(&self) -> &str {
        &self.variant_label
    }

    /// Run 360° LiDAR 3D object detection on leveled multi-sweep points `[x, y, z, dt]`.
    pub fn detect(
        &mut self,
        pts_xyzt: &[[f32; 4]],
        score_thr: f32,
    ) -> Result<Vec<CenterPointBox>, PerceptionError> {
        #[cfg(not(feature = "ai-onnx"))]
        {
            let _ = (pts_xyzt, score_thr);
            Ok(Vec::new())
        }

        #[cfg(feature = "ai-onnx")]
        {
            if pts_xyzt.is_empty() {
                return Ok(Vec::new());
            }
            let cfg = self.cfg;
            let mut vox_xy: Vec<(usize, usize)> = Vec::with_capacity(8192);
            let mut vox_pts: Vec<Vec<[f32; 4]>> = Vec::with_capacity(8192);

            let inv_vx = 1.0 / cfg.voxel_x;
            let inv_vy = 1.0 / cfg.voxel_y;
            let gx_max = cfg.grid_x as isize - 1;
            let gy_max = cfg.grid_y as isize - 1;

            for p in pts_xyzt {
                let (x, y, z) = (p[0], p[1], p[2]);
                if x < cfg.range_min_x
                    || x >= cfg.range_max_x
                    || y < cfg.range_min_y
                    || y >= cfg.range_max_y
                    || z < cfg.range_min_z
                    || z >= cfg.range_max_z
                {
                    continue;
                }
                let ix =
                    (((x - cfg.range_min_x) * inv_vx).floor() as isize).clamp(0, gx_max) as usize;
                let iy =
                    (((y - cfg.range_min_y) * inv_vy).floor() as isize).clamp(0, gy_max) as usize;
                let cell = iy * cfg.grid_x + ix;
                let vid = self.grid_vid[cell];
                if vid >= 0 {
                    let bucket = &mut vox_pts[vid as usize];
                    if bucket.len() < MAX_POINTS_PER_VOXEL {
                        bucket.push(*p);
                    }
                } else if vox_xy.len() < cfg.max_voxels {
                    let new_vid = vox_xy.len();
                    self.grid_vid[cell] = new_vid as i32;
                    vox_xy.push((ix, iy));
                    let mut v = Vec::with_capacity(8);
                    v.push(*p);
                    vox_pts.push(v);
                }
            }
            for &(ix, iy) in &vox_xy {
                self.grid_vid[iy * cfg.grid_x + ix] = -1;
            }

            let nvox = vox_xy.len();
            if nvox == 0 {
                return Ok(Vec::new());
            }

            let cz_center = cfg.range_min_z + 0.5 * cfg.voxel_z;
            let pfn = &self.pfn;
            let pillar_feats: Vec<[f32; 32]> = (0..nvox)
                .into_par_iter()
                .map(|v| {
                    let (ix, iy) = vox_xy[v];
                    let cx = cfg.range_min_x + (ix as f32 + 0.5) * cfg.voxel_x;
                    let cy = cfg.range_min_y + (iy as f32 + 0.5) * cfg.voxel_y;
                    pfn.encode_pillar(&vox_pts[v], cx, cy, cz_center)
                })
                .collect();

            self.spatial_buf.fill(0.0);
            let hw = cfg.grid_y * cfg.grid_x;
            for (v, &(ix, iy)) in vox_xy.iter().enumerate() {
                let cell = iy * cfg.grid_x + ix;
                let pf = &pillar_feats[v];
                for c in 0..PILLAR_CHANNELS {
                    self.spatial_buf[c * hw + cell] = pf[c];
                }
            }

            let spatial_tensor = TensorRef::from_array_view((
                [1usize, PILLAR_CHANNELS, cfg.grid_y, cfg.grid_x],
                self.spatial_buf.as_slice(),
            ))
            .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?;

            let head_out = self
                .head
                .run(ort::inputs!["spatial_features" => spatial_tensor])
                .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?;

            let (hm_s, hm) = head_out[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;
            let (_, reg) = head_out[1]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;
            let (_, height) = head_out[2]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;
            let (_, dim) = head_out[3]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;
            let (_, rot) = head_out[4]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;
            let (_, vel) = head_out[5]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;

            if hm_s.len() != 4 {
                return Err(PerceptionError::InvalidTensor(format!(
                    "unexpected CenterPoint heatmap shape: {hm_s:?}"
                )));
            }
            let n_cls = hm_s[1] as usize;
            let out_h = hm_s[2] as usize;
            let out_w = hm_s[3] as usize;
            let grid_sz = out_h * out_w;

            let logit_thr = (score_thr / (1.0 - score_thr)).ln();
            let mut raw_boxes = Vec::new();
            for yi in 0..out_h {
                let row_off = yi * out_w;
                for xi in 0..out_w {
                    let idx = row_off + xi;
                    let mut best_c = 0usize;
                    let mut best_logit = f32::NEG_INFINITY;
                    for c in 0..n_cls {
                        let lg = hm[c * grid_sz + idx];
                        if lg > best_logit {
                            best_logit = lg;
                            best_c = c;
                        }
                    }
                    if best_logit < logit_thr {
                        continue;
                    }
                    let best_sc = 1.0 / (1.0 + (-best_logit.clamp(-20.0, 20.0)).exp());
                    let ox = reg[idx];
                    let oy = reg[grid_sz + idx];
                    let x = f64::from(
                        cfg.voxel_x * cfg.downsample as f32 * (xi as f32 + ox) + cfg.range_min_x,
                    );
                    let y = f64::from(
                        cfg.voxel_y * cfg.downsample as f32 * (yi as f32 + oy) + cfg.range_min_y,
                    );
                    let dist = x.hypot(y);
                    if !(1.8..=45.0).contains(&dist) {
                        continue;
                    }
                    let rs = f64::from(rot[idx]);
                    let rc = f64::from(rot[grid_sz + idx]);
                    if best_c != 4 && rs.hypot(rc) < 0.25 {
                        continue;
                    }
                    let z = f64::from(height[idx]);
                    let w = f64::from(dim[idx].clamp(-4.0, 4.0).exp());
                    let l = f64::from(dim[grid_sz + idx].clamp(-4.0, 4.0).exp());
                    let h = f64::from(dim[2 * grid_sz + idx].clamp(-4.0, 4.0).exp());
                    let yaw = wrap_pi(-rs.atan2(rc) - PI * 0.5);
                    let vx = f64::from(vel[idx]);
                    let vy = f64::from(vel[grid_sz + idx]);
                    let class = CP_CLASSES.get(best_c).copied().unwrap_or(ObjectClass::Car);

                    raw_boxes.push(CenterPointBox {
                        class,
                        score: best_sc,
                        x,
                        y,
                        z,
                        l,
                        w,
                        h,
                        yaw,
                        vx,
                        vy,
                    });
                }
            }

            raw_boxes.sort_by(|a, b| b.score.total_cmp(&a.score));
            let mut kept: Vec<CenterPointBox> = Vec::new();
            for b in raw_boxes {
                let r_thr = if b.class == ObjectClass::Person { 0.75 } else { 2.1 };
                if !kept.iter().any(|k| (b.x - k.x).hypot(b.y - k.y) < r_thr) {
                    kept.push(b);
                }
            }
            Ok(kept)
        }
    }
}
