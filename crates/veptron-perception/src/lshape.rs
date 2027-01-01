//! Search-Based L-Shape Fitting (Zhang et al., IEEE IV 2017), 5x5 mask erosion,
//! 2D DBSCAN core cluster selection, Constrained L-Shape Refinement, and 2D SAT overlap.

use std::f64::consts::PI;

use veptron_core::wrap_pi;

/// Result of L-Shape fitting in leveled ego coordinates (`+x` forward, `+y` left, `z=0` ground).
#[derive(Debug, Clone)]
pub struct LShapeFit {
    pub cx: f64,
    pub cy: f64,
    pub cz: f64,
    pub l: f64,
    pub w: f64,
    pub h: f64,
    pub yaw: f64,
    pub n_points: usize,
    pub closeness_score: f64,
    pub has_strong_l: bool,
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    sorted.get(idx.min(sorted.len() - 1)).copied().unwrap_or(0.0)
}

/// Binary 5x5 erosion on a 0/1 mask `(h x w)` to reject background leakage at mask edges.
#[must_use]
pub fn erode_mask_5x5(mask: &[u8], h: usize, w: usize) -> Vec<u8> {
    let total = h.saturating_mul(w);
    if mask.len() < total || h < 5 || w < 5 {
        return mask.to_vec();
    }
    let mut out = vec![0u8; total];
    let mut sum_out = 0usize;
    for y in 2..(h - 2) {
        for x in 2..(w - 2) {
            let mut ok = true;
            'outer: for dy in -2isize..=2 {
                let row = (y as isize + dy) as usize * w;
                for dx in -2isize..=2 {
                    if mask[row + (x as isize + dx) as usize] == 0 {
                        ok = false;
                        break 'outer;
                    }
                }
            }
            if ok {
                out[y * w + x] = 1;
                sum_out += 1;
            }
        }
    }
    if sum_out < 35 {
        mask.to_vec()
    } else {
        out
    }
}

/// Fast 2D DBSCAN clustering (`eps` meters, `min_pts`).
#[must_use]
pub fn dbscan_2d(xy: &[[f64; 2]], eps: f64, min_pts: usize) -> Vec<i32> {
    let n = xy.len();
    let mut labels = vec![-1i32; n];
    let mut cid = 0i32;
    let eps2 = eps * eps;
    let mut queue = Vec::with_capacity(64);
    let mut nbrs2 = Vec::with_capacity(32);

    for i in 0..n {
        if labels[i] != -1 {
            continue;
        }
        queue.clear();
        for (j, p) in xy.iter().enumerate() {
            let dx = p[0] - xy[i][0];
            let dy = p[1] - xy[i][1];
            if dx * dx + dy * dy <= eps2 {
                queue.push(j);
            }
        }
        if queue.len() < min_pts {
            labels[i] = -2;
            continue;
        }
        labels[i] = cid;
        let mut head = 0usize;
        while head < queue.len() {
            let j = queue[head];
            head += 1;
            if labels[j] == -2 {
                labels[j] = cid;
            }
            if labels[j] != -1 {
                continue;
            }
            labels[j] = cid;
            nbrs2.clear();
            for (k, p) in xy.iter().enumerate() {
                let dx = p[0] - xy[j][0];
                let dy = p[1] - xy[j][1];
                if dx * dx + dy * dy <= eps2 {
                    nbrs2.push(k);
                }
            }
            if nbrs2.len() >= min_pts {
                for &k in &nbrs2 {
                    if labels[k] == -1 || labels[k] == -2 {
                        queue.push(k);
                    }
                }
            }
        }
        cid += 1;
    }
    labels
}

/// 2D Separating Axis Theorem (SAT) oriented bounding box intersection check.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn oriented_boxes_overlap(
    ax: f64,
    ay: f64,
    al: f64,
    aw: f64,
    ayaw: f64,
    bx: f64,
    by: f64,
    bl: f64,
    bw: f64,
    byaw: f64,
    shrink: f64,
) -> bool {
    let ahl = (al * 0.5 - shrink).max(0.15);
    let ahw = (aw * 0.5 - shrink).max(0.15);
    let bhl = (bl * 0.5 - shrink).max(0.15);
    let bhw = (bw * 0.5 - shrink).max(0.15);

    let r_sum = ahl.hypot(ahw) + bhl.hypot(bhw);
    let dx = bx - ax;
    let dy = by - ay;
    if dx * dx + dy * dy > r_sum * r_sum {
        return false;
    }

    let (ca, sa) = (ayaw.cos(), ayaw.sin());
    let (cb, sb) = (byaw.cos(), byaw.sin());
    let axes = [(ca, sa), (-sa, ca), (cb, sb), (-sb, cb)];
    for &(ux, uy) in &axes {
        let dist = (dx * ux + dy * uy).abs();
        let ra = ahl * (ca * ux + sa * uy).abs() + ahw * (-sa * ux + ca * uy).abs();
        let rb = bhl * (cb * ux + sb * uy).abs() + bhw * (-sb * ux + cb * uy).abs();
        if dist > ra + rb {
            return false;
        }
    }
    true
}

fn zhang2017_angle_score(
    xy: &[[f64; 2]],
    th: f64,
    c1_buf: &mut [f64],
    c2_buf: &mut [f64],
    s1_buf: &mut [f64],
    s2_buf: &mut [f64],
) -> (f64, f64) {
    let n = xy.len();
    let (ct, st) = (th.cos(), th.sin());
    for i in 0..n {
        let v1 = xy[i][0] * ct + xy[i][1] * st;
        let v2 = -xy[i][0] * st + xy[i][1] * ct;
        c1_buf[i] = v1;
        c2_buf[i] = v2;
        s1_buf[i] = v1;
        s2_buf[i] = v2;
    }
    s1_buf.sort_by(f64::total_cmp);
    s2_buf.sort_by(f64::total_cmp);
    let c1_min = percentile_sorted(s1_buf, 0.02);
    let c1_max = percentile_sorted(s1_buf, 0.98);
    let c2_min = percentile_sorted(s2_buf, 0.02);
    let c2_max = percentile_sorted(s2_buf, 0.98);

    let d0 = 0.06f64;
    let mut closeness = 0.0f64;
    let (mut sum1, mut sum1_sq, mut cnt1) = (0.0, 0.0, 0usize);
    let (mut sum2, mut sum2_sq, mut cnt2) = (0.0, 0.0, 0usize);
    for i in 0..n {
        let d1 = (c1_max - c1_buf[i]).abs().min((c1_buf[i] - c1_min).abs());
        let d2 = (c2_max - c2_buf[i]).abs().min((c2_buf[i] - c2_min).abs());
        let d_edge = d1.min(d2);
        closeness += 1.0 / d_edge.max(d0);
        if d1 < d2 {
            sum1 += d1;
            sum1_sq += d1 * d1;
            cnt1 += 1;
        } else {
            sum2 += d2;
            sum2_sq += d2 * d2;
            cnt2 += 1;
        }
    }
    let var1 = if cnt1 >= 2 {
        ((sum1_sq / cnt1 as f64) - (sum1 / cnt1 as f64).powi(2)).max(0.0)
    } else {
        0.0
    };
    let var2 = if cnt2 >= 2 {
        ((sum2_sq / cnt2 as f64) - (sum2 / cnt2 as f64).powi(2)).max(0.0)
    } else {
        0.0
    };
    let mean_close = closeness / n.max(1) as f64;
    (mean_close - 6.0 * (var1 + var2), mean_close)
}

fn select_core_cluster(
    pts: &[[f64; 3]],
    z_depth_hint: Option<f64>,
    max_span_m: f64,
    min_top_z: f64,
) -> Vec<[f64; 3]> {
    if pts.len() < 4 {
        return Vec::new();
    }
    let xy: Vec<[f64; 2]> = pts.iter().map(|p| [p[0], p[1]]).collect();
    let labels = dbscan_2d(&xy, 0.45, 4);
    let max_cid = labels.iter().copied().max().unwrap_or(-1);
    if max_cid < 0 {
        return Vec::new();
    }

    let mut best_cid = -1i32;
    let mut best_score = f64::NEG_INFINITY;
    for cid in 0..=max_cid {
        let mut cnt = 0usize;
        let (mut xmin, mut xmax) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut rs = Vec::new();
        let mut zs = Vec::new();
        for (i, &l) in labels.iter().enumerate() {
            if l == cid {
                cnt += 1;
                xmin = xmin.min(pts[i][0]);
                xmax = xmax.max(pts[i][0]);
                ymin = ymin.min(pts[i][1]);
                ymax = ymax.max(pts[i][1]);
                rs.push(pts[i][0].hypot(pts[i][1]));
                zs.push(pts[i][2]);
            }
        }
        if cnt < 4 || (xmax - xmin).max(ymax - ymin) > max_span_m {
            continue;
        }
        zs.sort_by(f64::total_cmp);
        if percentile_sorted(&zs, 0.90) < min_top_z {
            continue;
        }
        rs.sort_by(f64::total_cmp);
        let r_med = rs.get(rs.len() / 2).copied().unwrap_or(0.0);

        if let Some(zh) = z_depth_hint {
            if (2.0..=36.0).contains(&zh) {
                let tol = if zh > 20.0 { (0.35 * zh).max(5.5) } else { (0.28 * zh).max(3.5) };
                if (r_med - zh).abs() > tol || r_med < 0.62 * zh {
                    continue;
                }
            }
        }

        let sc = match z_depth_hint {
            Some(zh) => cnt as f64 / (1.0 + 0.85 * (r_med - zh).abs()),
            None => cnt as f64,
        };
        if sc > best_score {
            best_score = sc;
            best_cid = cid;
        }
    }
    if best_cid < 0 {
        return Vec::new();
    }
    pts.iter()
        .enumerate()
        .filter_map(|(i, p)| if labels[i] == best_cid { Some(*p) } else { None })
        .collect()
}

/// Fit an oriented 3D bounding box via Zhang-2017 L-Shape + Visible-Face L-Corner Anchoring.
#[must_use]
pub fn fit_l_shape_zhang2017(
    pts_raw: &[[f64; 3]],
    cls: &str,
    z_depth_hint: Option<f64>,
) -> Option<LShapeFit> {
    let (l_prior, w_prior, h_prior, l_min, l_max, w_min, w_max, max_span, min_top_z) = match cls {
        "Car" => (4.35, 1.85, 1.55, 3.80, 5.10, 1.70, 2.15, 5.8, 0.72),
        "Truck" => (6.40, 2.35, 2.60, 4.80, 8.80, 1.95, 2.65, 9.5, 1.15),
        "Bus" => (9.50, 2.50, 3.05, 6.80, 12.50, 2.15, 2.75, 13.0, 1.60),
        "Motorcycle" => (2.05, 0.82, 1.35, 1.70, 2.40, 0.65, 1.05, 3.0, 0.65),
        "Bicycle" => (1.80, 0.65, 1.25, 1.45, 2.15, 0.50, 0.85, 2.6, 0.60),
        "Person" => (0.65, 0.65, 1.70, 0.50, 0.90, 0.50, 0.90, 1.8, 0.75),
        _ => (4.35, 1.85, 1.55, 3.80, 5.10, 1.70, 2.15, 5.8, 0.72),
    };

    let core = select_core_cluster(pts_raw, z_depth_hint, max_span, min_top_z);
    if core.len() < 4 {
        return None;
    }

    if cls == "Person" {
        let mut xs: Vec<f64> = core.iter().map(|p| p[0]).collect();
        let mut ys: Vec<f64> = core.iter().map(|p| p[1]).collect();
        let mut zs: Vec<f64> = core.iter().map(|p| p[2]).collect();
        xs.sort_by(f64::total_cmp);
        ys.sort_by(f64::total_cmp);
        zs.sort_by(f64::total_cmp);
        let cx = xs[xs.len() / 2];
        let cy = ys[ys.len() / 2];
        let h = percentile_sorted(&zs, 0.95).clamp(1.45, 1.90);
        return Some(LShapeFit {
            cx,
            cy,
            cz: 0.5 * h,
            l: l_prior,
            w: w_prior,
            h,
            yaw: 0.0,
            n_points: core.len(),
            closeness_score: 1.0,
            has_strong_l: false,
        });
    }

    let stride = (core.len() / 360).max(1);
    let xy: Vec<[f64; 2]> = core.iter().step_by(stride).map(|p| [p[0], p[1]]).collect();
    let n = xy.len();
    if n < 4 {
        return None;
    }

    let mut best_score = f64::NEG_INFINITY;
    let mut best_theta = 0.0f64;
    let mut best_closeness = 0.0f64;
    let mut c1_buf = vec![0.0f64; n];
    let mut c2_buf = vec![0.0f64; n];
    let mut s1_buf = vec![0.0f64; n];
    let mut s2_buf = vec![0.0f64; n];

    for deg in 0..90 {
        let th = f64::from(deg).to_radians();
        let (sc, mc) =
            zhang2017_angle_score(&xy, th, &mut c1_buf, &mut c2_buf, &mut s1_buf, &mut s2_buf);
        if sc > best_score {
            best_score = sc;
            best_theta = th;
            best_closeness = mc;
        }
    }

    let eval_axes = |th: f64| -> (f64, f64, f64, f64) {
        let (ct, st) = (th.cos(), th.sin());
        let mut p1: Vec<f64> = core.iter().map(|p| p[0] * ct + p[1] * st).collect();
        let mut p2: Vec<f64> = core.iter().map(|p| -p[0] * st + p[1] * ct).collect();
        p1.sort_by(f64::total_cmp);
        p2.sort_by(f64::total_cmp);
        (
            percentile_sorted(&p1, 0.02),
            percentile_sorted(&p1, 0.98),
            percentile_sorted(&p2, 0.02),
            percentile_sorted(&p2, 0.98),
        )
    };

    let (c1_min0, c1_max0, c2_min0, c2_max0) = eval_axes(best_theta);
    let span1_0 = c1_max0 - c1_min0;
    let span2_0 = c2_max0 - c2_min0;

    let mut final_theta = best_theta;
    if cls == "Car" && span1_0 < 2.25 && span2_0 < 2.25 {
        let mx = core.iter().map(|p| p[0]).sum::<f64>() / core.len() as f64;
        let my = core.iter().map(|p| p[1]).sum::<f64>() / core.len() as f64;
        let r_len = mx.hypot(my).max(1e-6);
        let (rx, ry) = (mx / r_len, my / r_len);
        let (ct, st) = (best_theta.cos(), best_theta.sin());
        if (-rx * st + ry * ct).abs() > (rx * ct + ry * st).abs() {
            final_theta += PI * 0.5;
        }
    } else if span2_0 > span1_0 {
        final_theta += PI * 0.5;
    }

    let (c1_min, c1_max, c2_min, c2_max) = eval_axes(final_theta);
    let span1 = c1_max - c1_min;
    let span2 = c2_max - c2_min;

    let l_fit = span1.max(l_prior * 0.95).clamp(l_min, l_max);
    let w_fit = span2.max(w_prior * 0.95).clamp(w_min, w_max);

    let c1_c = if span1 >= l_fit {
        0.5 * (c1_min + c1_max)
    } else if c1_min.abs() < c1_max.abs() {
        c1_min + 0.5 * l_fit
    } else {
        c1_max - 0.5 * l_fit
    };
    let c2_c = if span2 >= w_fit {
        0.5 * (c2_min + c2_max)
    } else if c2_min.abs() < c2_max.abs() {
        c2_min + 0.5 * w_fit
    } else {
        c2_max - 0.5 * w_fit
    };

    let (ct, st) = (final_theta.cos(), final_theta.sin());
    let cx = c1_c * ct - c2_c * st;
    let cy = c1_c * st + c2_c * ct;

    let mut zs: Vec<f64> = core.iter().map(|p| p[2]).collect();
    zs.sort_by(f64::total_cmp);
    let h_fit =
        percentile_sorted(&zs, 0.96).max(h_prior * 0.90).clamp(h_prior * 0.85, h_prior * 1.25);

    Some(LShapeFit {
        cx,
        cy,
        cz: 0.5 * h_fit,
        l: l_fit,
        w: w_fit,
        h: h_fit,
        yaw: wrap_pi(final_theta),
        n_points: core.len(),
        closeness_score: best_closeness,
        has_strong_l: core.len() >= 14 && (span1 >= 2.2 || (span1 >= 1.2 && span2 >= 0.8)),
    })
}

/// Constrained Zhang-2017 refinement (`yaw_prior ± 22°`, shift ≤ 0.70 m) on CenterPoint priors.
#[must_use]
pub fn refine_box_with_constrained_lshape(
    cx: f64,
    cy: f64,
    l: f64,
    w: f64,
    yaw_prior: f64,
    pts_lvl_xyzt: &[[f32; 4]],
) -> Option<(f64, f64, f64, usize)> {
    let (cy_p, sy_p) = (yaw_prior.cos(), yaw_prior.sin());
    let hl = l * 0.5 + 0.55;
    let hw = w * 0.5 + 0.55;

    let mut local_xy: Vec<[f64; 2]> = Vec::with_capacity(128);
    for p in pts_lvl_xyzt {
        let z = f64::from(p[2]);
        if !(0.28..=2.35).contains(&z) {
            continue;
        }
        let px = f64::from(p[0]);
        let py = f64::from(p[1]);
        let dx = px - cx;
        let dy = py - cy;
        let lx = dx * cy_p + dy * sy_p;
        let ly = -dx * sy_p + dy * cy_p;
        if lx.abs() <= hl && ly.abs() <= hw {
            local_xy.push([px, py]);
        }
    }
    if local_xy.len() < 12 {
        return None;
    }

    let stride = (local_xy.len() / 320).max(1);
    let sub_xy: Vec<[f64; 2]> = local_xy.iter().step_by(stride).copied().collect();
    let labels = dbscan_2d(&sub_xy, 0.45, 4);
    let max_cid = labels.iter().copied().max().unwrap_or(-1);
    if max_cid < 0 {
        return None;
    }

    let mut best_cid = -1i32;
    let mut best_sc = f64::NEG_INFINITY;
    for cid in 0..=max_cid {
        let (mut cnt, mut sx, mut sy) = (0usize, 0.0, 0.0);
        for (i, &lb) in labels.iter().enumerate() {
            if lb == cid {
                cnt += 1;
                sx += sub_xy[i][0];
                sy += sub_xy[i][1];
            }
        }
        if cnt < 8 {
            continue;
        }
        let d = (sx / cnt as f64 - cx).hypot(sy / cnt as f64 - cy);
        let sc = (cnt as f64) / (0.6 + d);
        if sc > best_sc {
            best_sc = sc;
            best_cid = cid;
        }
    }
    if best_cid < 0 {
        return None;
    }
    let core_xy: Vec<[f64; 2]> = sub_xy
        .iter()
        .enumerate()
        .filter_map(|(i, p)| if labels[i] == best_cid { Some(*p) } else { None })
        .collect();
    let n = core_xy.len();
    if n < 12 {
        return None;
    }

    let (mut xmin, mut xmax) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &core_xy {
        xmin = xmin.min(p[0]);
        xmax = xmax.max(p[0]);
        ymin = ymin.min(p[1]);
        ymax = ymax.max(p[1]);
    }
    if (xmax - xmin).hypot(ymax - ymin) < 1.1 {
        return None;
    }

    let mut c1_buf = vec![0.0f64; n];
    let mut c2_buf = vec![0.0f64; n];
    let mut s1_buf = vec![0.0f64; n];
    let mut s2_buf = vec![0.0f64; n];
    let (mut best_score, _) = zhang2017_angle_score(
        &core_xy,
        yaw_prior,
        &mut c1_buf,
        &mut c2_buf,
        &mut s1_buf,
        &mut s2_buf,
    );
    let mut best_yaw = yaw_prior;

    for d_deg in -22..=22 {
        let th = yaw_prior + f64::from(d_deg).to_radians();
        let (sc, _) =
            zhang2017_angle_score(&core_xy, th, &mut c1_buf, &mut c2_buf, &mut s1_buf, &mut s2_buf);
        let reg = 0.0015 * f64::from(d_deg) * f64::from(d_deg);
        if sc - reg > best_score {
            best_score = sc - reg;
            best_yaw = th;
        }
    }
    let best_yaw = wrap_pi(best_yaw);

    let (ct, st) = (best_yaw.cos(), best_yaw.sin());
    for i in 0..n {
        s1_buf[i] = core_xy[i][0] * ct + core_xy[i][1] * st;
        s2_buf[i] = -core_xy[i][0] * st + core_xy[i][1] * ct;
    }
    s1_buf.sort_by(f64::total_cmp);
    s2_buf.sort_by(f64::total_cmp);
    let c1_min = percentile_sorted(&s1_buf, 0.02);
    let c1_max = percentile_sorted(&s1_buf, 0.98);
    let c2_min = percentile_sorted(&s2_buf, 0.02);
    let c2_max = percentile_sorted(&s2_buf, 0.98);
    let span1 = c1_max - c1_min;
    let span2 = c2_max - c2_min;

    let c1_c = if span1 >= l {
        0.5 * (c1_min + c1_max)
    } else if c1_min.abs() < c1_max.abs() {
        c1_min + 0.5 * l
    } else {
        c1_max - 0.5 * l
    };
    let c2_c = if span2 >= w {
        0.5 * (c2_min + c2_max)
    } else if c2_min.abs() < c2_max.abs() {
        c2_min + 0.5 * w
    } else {
        c2_max - 0.5 * w
    };

    let rx = c1_c * ct - c2_c * st;
    let ry = c1_c * st + c2_c * ct;
    let shift = (rx - cx).hypot(ry - cy);
    let (fx, fy) = if shift > 0.70 {
        let s = 0.70 / shift;
        (cx + (rx - cx) * s, cy + (ry - cy) * s)
    } else {
        (rx, ry)
    };
    Some((fx, fy, best_yaw, n))
}
