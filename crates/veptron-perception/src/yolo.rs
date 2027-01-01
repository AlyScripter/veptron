//! Zero-Disk In-Memory `YOLO11-seg` ONNX Engine (`384x640`, reusable CHW scratch buffer).
//!
//! Performs single-pass fused bilinear letterbox + RGB8->planar f32 normalization directly
//! from `&RgbFrame` in RAM without touching disk or allocating intermediate image copies.

use std::path::Path;

use veptron_core::{ObjectClass, PerceptionProfile, RgbFrame};

use crate::error::PerceptionError;

#[cfg(feature = "ai-onnx")]
use ort::session::Session;
#[cfg(feature = "ai-onnx")]
use ort::value::TensorRef;

pub const YOLO_IN_H: usize = 384;
pub const YOLO_IN_W: usize = 640;

/// Single 2D instance segmentation detection in image pixel coordinates.
#[derive(Debug, Clone)]
pub struct Det2D {
    pub class: ObjectClass,
    pub class_name: &'static str,
    pub conf: f32,
    pub bbox2d: [f64; 4],
    pub mask: Vec<u8>,
}

fn coco_to_local(cid: usize) -> Option<(ObjectClass, &'static str, f32)> {
    match cid {
        0 => Some((ObjectClass::Person, "Person", 0.72)),
        1 => Some((ObjectClass::Bicycle, "Bicycle", 0.65)),
        2 => Some((ObjectClass::Car, "Car", 0.50)),
        3 => Some((ObjectClass::Motorcycle, "Motorcycle", 0.65)),
        5 => Some((ObjectClass::Bus, "Bus", 0.60)),
        7 => Some((ObjectClass::Truck, "Truck", 0.60)),
        _ => None,
    }
}

#[must_use]
pub fn bbox_iou_f64(a: [f64; 4], b: [f64; 4]) -> f64 {
    let ix1 = a[0].max(b[0]);
    let iy1 = a[1].max(b[1]);
    let ix2 = a[2].min(b[2]);
    let iy2 = a[3].min(b[3]);
    let inter = (ix2 - ix1).max(0.0) * (iy2 - iy1).max(0.0);
    let ua = (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0)
        + (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
        - inter;
    if ua > 0.0 {
        inter / ua
    } else {
        0.0
    }
}

/// Fused in-memory letterbox resize + HWC RGB8 -> CHW f32 `[0..1]` into pre-allocated `dst`.
pub fn letterbox_rgb8_into(frame: &RgbFrame, dst: &mut [f32]) -> (f32, usize, usize) {
    let ow = frame.width as usize;
    let oh = frame.height as usize;
    let hw = YOLO_IN_H * YOLO_IN_W;
    let pad_val = 114.0_f32 / 255.0_f32;
    dst.fill(pad_val);
    if ow == 0 || oh == 0 || dst.len() < 3 * hw || frame.rgb8.len() < ow * oh * 3 {
        return (1.0, 0, 0);
    }

    let scale = (YOLO_IN_W as f32 / ow as f32).min(YOLO_IN_H as f32 / oh as f32);
    let nw = ((ow as f32 * scale).round() as usize).clamp(1, YOLO_IN_W);
    let nh = ((oh as f32 * scale).round() as usize).clamp(1, YOLO_IN_H);
    let pad_x = (YOLO_IN_W - nw) / 2;
    let pad_y = (YOLO_IN_H - nh) / 2;
    let inv_255 = 1.0_f32 / 255.0_f32;

    for y in 0..nh {
        let src_y = ((y as f32 + 0.5) * (oh as f32 / nh as f32) - 0.5).clamp(0.0, (oh - 1) as f32);
        let y0 = src_y.floor() as usize;
        let y1 = (y0 + 1).min(oh - 1);
        let wy = src_y - y0 as f32;
        let wy0 = 1.0 - wy;
        let dst_row = (y + pad_y) * YOLO_IN_W + pad_x;

        for x in 0..nw {
            let src_x =
                ((x as f32 + 0.5) * (ow as f32 / nw as f32) - 0.5).clamp(0.0, (ow - 1) as f32);
            let x0 = src_x.floor() as usize;
            let x1 = (x0 + 1).min(ow - 1);
            let wx = src_x - x0 as f32;
            let wx0 = 1.0 - wx;

            let i00 = (y0 * ow + x0) * 3;
            let i01 = (y0 * ow + x1) * 3;
            let i10 = (y1 * ow + x0) * 3;
            let i11 = (y1 * ow + x1) * 3;

            let w00 = wx0 * wy0;
            let w01 = wx * wy0;
            let w10 = wx0 * wy;
            let w11 = wx * wy;

            let di = dst_row + x;
            for c in 0..3 {
                let v = f32::from(frame.rgb8[i00 + c]) * w00
                    + f32::from(frame.rgb8[i01 + c]) * w01
                    + f32::from(frame.rgb8[i10 + c]) * w10
                    + f32::from(frame.rgb8[i11 + c]) * w11;
                dst[c * hw + di] = v * inv_255;
            }
        }
    }
    (scale, pad_x, pad_y)
}

/// Stateful in-memory YOLO11-seg ONNX engine.
#[derive(Debug)]
pub struct YoloSegEngine {
    #[cfg(feature = "ai-onnx")]
    session: Session,
    input_scratch: Vec<f32>,
    model_name: String,
}

impl YoloSegEngine {
    /// Try to load the profile-appropriate YOLO11-seg ONNX model (`None` if absent -> graceful fallback).
    pub fn try_load(
        models_dir: &Path,
        profile: PerceptionProfile,
    ) -> Result<Option<Self>, PerceptionError> {
        #[cfg(not(feature = "ai-onnx"))]
        {
            let _ = (models_dir, profile);
            Ok(None)
        }

        #[cfg(feature = "ai-onnx")]
        {
            let candidates: &[&str] = match profile {
                PerceptionProfile::UltraLite => &["yolo11n-seg.onnx", "yolo11s-seg.onnx"],
                PerceptionProfile::Balanced => &["yolo11s-seg.onnx", "yolo11l-seg.onnx"],
                PerceptionProfile::HighAccuracy => &["yolo11l-seg.onnx", "yolo11s-seg.onnx"],
            };

            let Some((name, path)) =
                candidates.iter().map(|&n| (n, models_dir.join(n))).find(|(_, p)| p.exists())
            else {
                tracing::info!(
                    dir = %models_dir.display(),
                    ?profile,
                    "YOLO11-seg ONNX model not found; camera 2D detection disabled"
                );
                return Ok(None);
            };

            let (env, _backend) = crate::ort_env::shared_ort_env()?;
            let session = Session::builder(&env)
                .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?
                .commit_from_file(&path)
                .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?;

            tracing::info!(model = name, path = %path.display(), "loaded YOLO11-seg ONNX");
            Ok(Some(Self {
                session,
                input_scratch: vec![0.0f32; 3 * YOLO_IN_H * YOLO_IN_W],
                model_name: name.to_string(),
            }))
        }
    }

    #[must_use]
    pub fn model_name(&self) -> &str {
        &self.model_name
    }

    /// Run YOLO11-seg directly on an in-memory `RgbFrame`.
    pub fn detect(&mut self, frame: &RgbFrame) -> Result<Vec<Det2D>, PerceptionError> {
        #[cfg(not(feature = "ai-onnx"))]
        {
            let _ = frame;
            Ok(Vec::new())
        }

        #[cfg(feature = "ai-onnx")]
        {
            let ow = frame.width as usize;
            let oh = frame.height as usize;
            if ow == 0 || oh == 0 {
                return Ok(Vec::new());
            }

            let (scale, pad_x, pad_y) = letterbox_rgb8_into(frame, &mut self.input_scratch);
            let tensor = TensorRef::from_array_view((
                [1usize, 3, YOLO_IN_H, YOLO_IN_W],
                self.input_scratch.as_slice(),
            ))
            .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?;

            let outputs = self
                .session
                .run(ort::inputs![tensor])
                .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))?;

            let (s0, out0) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;
            let (s1, out1) = outputs[1]
                .try_extract_tensor::<f32>()
                .map_err(|e| PerceptionError::InvalidTensor(e.to_string()))?;

            if s0.len() < 3 || s1.len() < 4 {
                return Err(PerceptionError::InvalidTensor(
                    "unexpected YOLO11-seg output rank".to_string(),
                ));
            }
            let n_ch = s0[1] as usize;
            let n_anc = s0[2] as usize;
            let n_masks = s1[1] as usize;
            let mh = s1[2] as usize;
            let mw = s1[3] as usize;
            let n_cls = n_ch.saturating_sub(4 + n_masks);

            struct Cand {
                class: ObjectClass,
                class_name: &'static str,
                conf: f32,
                box_orig: [f64; 4],
                coeffs: Vec<f32>,
            }

            let mut cands = Vec::new();
            for a in 0..n_anc {
                let mut best_all_c = 0usize;
                let mut best_all_s = 0.0f32;
                let mut best_non_target_s = 0.0f32;
                for cid in 0..n_cls {
                    let sc = out0[(4 + cid) * n_anc + a];
                    if sc > best_all_s {
                        best_all_s = sc;
                        best_all_c = cid;
                    }
                    if coco_to_local(cid).is_none() && sc > best_non_target_s {
                        best_non_target_s = sc;
                    }
                }
                if best_all_s < 0.50 {
                    continue;
                }
                let Some((class, class_name, min_conf)) = coco_to_local(best_all_c) else {
                    continue;
                };
                if best_all_s < min_conf
                    || best_non_target_s >= 0.25
                    || best_non_target_s >= 0.40 * best_all_s
                {
                    continue;
                }

                let cx = out0[a];
                let cy = out0[n_anc + a];
                let bw = out0[2 * n_anc + a];
                let bh = out0[3 * n_anc + a];
                let ox1 = f64::from((cx - bw * 0.5 - pad_x as f32) / scale).clamp(0.0, ow as f64);
                let oy1 = f64::from((cy - bh * 0.5 - pad_y as f32) / scale).clamp(0.0, oh as f64);
                let ox2 = f64::from((cx + bw * 0.5 - pad_x as f32) / scale).clamp(0.0, ow as f64);
                let oy2 = f64::from((cy + bh * 0.5 - pad_y as f32) / scale).clamp(0.0, oh as f64);
                let pw = ox2 - ox1;
                let ph = oy2 - oy1;

                let geom_ok = match class {
                    ObjectClass::Person => {
                        pw >= 14.0
                            && ph >= 34.0
                            && (ph / pw.max(1.0)) >= 1.15
                            && (ph >= 48.0 || best_all_s >= 0.78)
                    }
                    ObjectClass::Car => pw >= 26.0 && ph >= 16.0,
                    ObjectClass::Truck | ObjectClass::Bus => pw >= 32.0 && ph >= 22.0,
                    ObjectClass::Motorcycle | ObjectClass::Bicycle => pw >= 18.0 && ph >= 20.0,
                    ObjectClass::Obstacle => pw >= 12.0 && ph >= 12.0,
                };
                if !geom_ok {
                    continue;
                }

                let mut coeffs = Vec::with_capacity(n_masks);
                for m in 0..n_masks {
                    coeffs.push(out0[(4 + n_cls + m) * n_anc + a]);
                }
                cands.push(Cand {
                    class,
                    class_name,
                    conf: best_all_s,
                    box_orig: [ox1, oy1, ox2, oy2],
                    coeffs,
                });
            }

            cands.sort_by(|a, b| b.conf.total_cmp(&a.conf));
            let mut kept: Vec<Cand> = Vec::new();
            for c in cands {
                if kept.iter().all(|k| bbox_iou_f64(k.box_orig, c.box_orig) < 0.45) {
                    kept.push(c);
                }
            }

            let m_plane = mh * mw;
            let mut dets = Vec::with_capacity(kept.len());
            for c in kept {
                let mut proto_mask = vec![0.0f32; m_plane];
                for (m, &w) in c.coeffs.iter().enumerate().take(n_masks) {
                    let base = m * m_plane;
                    for p in 0..m_plane {
                        proto_mask[p] += w * out1[base + p];
                    }
                }
                let mut mask = vec![0u8; oh * ow];
                let x0 = (c.box_orig[0].floor() as usize).min(ow);
                let y0 = (c.box_orig[1].floor() as usize).min(oh);
                let x1 = (c.box_orig[2].ceil() as usize).min(ow);
                let y1 = (c.box_orig[3].ceil() as usize).min(oh);

                for py in y0..y1 {
                    let in_y = py as f32 * scale + pad_y as f32;
                    let my =
                        (in_y * mh as f32 / YOLO_IN_H as f32 - 0.5).clamp(0.0, (mh - 1) as f32);
                    let my0 = my.floor() as usize;
                    let my1 = (my0 + 1).min(mh - 1);
                    let wy = my - my0 as f32;
                    for px in x0..x1 {
                        let in_x = px as f32 * scale + pad_x as f32;
                        let mx =
                            (in_x * mw as f32 / YOLO_IN_W as f32 - 0.5).clamp(0.0, (mw - 1) as f32);
                        let mx0 = mx.floor() as usize;
                        let mx1 = (mx0 + 1).min(mw - 1);
                        let wx = mx - mx0 as f32;
                        let v00 = proto_mask[my0 * mw + mx0];
                        let v01 = proto_mask[my0 * mw + mx1];
                        let v10 = proto_mask[my1 * mw + mx0];
                        let v11 = proto_mask[my1 * mw + mx1];
                        let v = (v00 * (1.0 - wx) + v01 * wx) * (1.0 - wy)
                            + (v10 * (1.0 - wx) + v11 * wx) * wy;
                        if v > 0.0 {
                            mask[py * ow + px] = 1;
                        }
                    }
                }
                dets.push(Det2D {
                    class: c.class,
                    class_name: c.class_name,
                    conf: c.conf,
                    bbox2d: c.box_orig,
                    mask,
                });
            }
            Ok(dets)
        }
    }
}
