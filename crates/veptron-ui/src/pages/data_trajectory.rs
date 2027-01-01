//! Slide 1 of `DataPage`: `ROSTrajectoryWidget` (`simple_trajectory_widget.dart`)
//! with Custom Trajectory Canvas + Map View toggle, Zoom controls, and 4-item Legend.

use egui::{
    Align2, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
};
use veptron_core::{haversine_meters, GpsCoord};

use crate::icons::{icon_image, LucideIcon};
use crate::map_data::{latlon_to_mercator, MapTileCoord};
use crate::state::{DashboardUiState, DashboardViewData};
use crate::theme::{Radii, ThemeTokens};

const DEFAULT_TRAJ_LAT: f64 = -6.881_270_131_388_471;
const DEFAULT_TRAJ_LON: f64 = 107.611_389_077_604_2;

/// Render Slide 1 (`Trajectory Planning`) matching Flutter's `ROSTrajectoryWidget`.
pub(crate) fn show_trajectory_slide(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
) {
    let avail = ui.available_size();
    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CARD))
        .inner_margin(Margin::ZERO)
        .shadow(t.card_shadow)
        .show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::new(avail.x.max(200.0), avail.y.max(200.0)),
                Sense::click_and_drag(),
            );

            if state.data_ui.use_map_view {
                paint_trajectory_map_view(ui, t, rect, state, view);
            } else {
                if resp.dragged() {
                    state.data_ui.traj_pan += resp.drag_delta();
                }
                if resp.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.01 {
                        let factor = (1.0 + scroll * 0.002).clamp(0.5, 2.0);
                        state.data_ui.traj_zoom =
                            (state.data_ui.traj_zoom * factor).clamp(0.1, 5.0);
                    }
                }
                paint_trajectory_custom_view(ui, t, rect, state, view);
            }

            // Bottom-Left: `Map View` / `Custom View` toggle pill (`bottom: 12, left: 12`)
            paint_view_mode_button(ui, t, rect, &mut state.data_ui.use_map_view);

            // Bottom-Center: Zoom controls (`[- 1.0x + | ⤢]`, Custom View only)
            if !state.data_ui.use_map_view {
                paint_zoom_controls(ui, t, rect, state);
            }

            // Bottom-Right: 4-item Legend (`Reference`, `Actual`, `Deviation`, `Vehicle`)
            paint_trajectory_legend(ui, t, rect);
        });
}

fn paint_trajectory_custom_view(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &DashboardUiState,
    view: &DashboardViewData,
) {
    let painter = ui.painter_at(rect);
    let is_light = !t.mode.is_dark();

    // 1. Background (`_drawBackground`: pure white in Light, deep navy tint in Dark)
    let bg = if is_light { Color32::WHITE } else { Color32::from_rgb(0x0B, 0x12, 0x20) };
    painter.rect_filled(rect, CornerRadius::same(Radii::CARD), bg);

    // 2. Fixed 10×10 coordinate grid (`_drawGrid`)
    let grid_col = if is_light {
        Color32::from_rgba_unmultiplied(0x3B, 0x82, 0xF6, 0x18)
    } else {
        Color32::from_rgba_unmultiplied(0x7D, 0xB4, 0xFF, 0x14)
    };
    const GRID_LINES: usize = 10;
    for i in 0..=GRID_LINES {
        let frac = i as f32 / GRID_LINES as f32;
        let x = rect.left() + rect.width() * frac;
        let y = rect.top() + rect.height() * frac;
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(0.5, grid_col),
        );
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(0.5, grid_col),
        );
    }

    // Vehicle-centered coordinate transform (`ROSTrajectoryPainter._gpsToCanvas`)
    let current_gps = view
        .telemetry
        .gps
        .filter(|g| g.is_valid())
        .unwrap_or(GpsCoord { lat: DEFAULT_TRAJ_LAT, lon: DEFAULT_TRAJ_LON });
    let center = rect.center() + state.data_ui.traj_pan;
    let scale = rect.width().min(rect.height()) * 8.0 * state.data_ui.traj_zoom;
    let gps_to_canvas = |lat: f64, lon: f64| -> Pos2 {
        let delta_lat = ((lat - current_gps.lat) * f64::from(scale) * 1000.0) as f32;
        let delta_lon = ((lon - current_gps.lon) * f64::from(scale) * 1000.0) as f32;
        Pos2::new(center.x + delta_lon, center.y - delta_lat)
    };

    // Reference waypoints (`LocationsData.predefinedTrips.first`)
    let ref_wps: &[GpsCoord] = state
        .map
        .map_bundle
        .predefined_trips
        .first()
        .map_or(&state.map.map_bundle.mission_waypoints, |tr| &tr.waypoints);

    // 3. Reference path (`_drawReferencePath`: green 2px stroke)
    if ref_wps.len() >= 2 {
        let ref_col = Color32::from_rgba_unmultiplied(0x4C, 0xAF, 0x50, 204);
        let screen_ref: Vec<Pos2> = ref_wps.iter().map(|w| gps_to_canvas(w.lat, w.lon)).collect();
        for pair in screen_ref.windows(2) {
            painter.line_segment([pair[0], pair[1]], Stroke::new(2.0, ref_col));
        }
    }

    // 4. Waypoints (`_drawWaypoints`: first 12 numbered blue 4px, rest orange 5px)
    for (i, w) in ref_wps.iter().enumerate() {
        let pos = gps_to_canvas(w.lat, w.lon);
        let is_path = i < 12;
        let fill = if is_path {
            Color32::from_rgb(0x21, 0x96, 0xF3)
        } else {
            Color32::from_rgb(0xFF, 0x98, 0x00)
        };
        let radius = if is_path { 4.0 } else { 5.0 };
        painter.circle_filled(pos, radius, fill);
        painter.circle_stroke(pos, radius, Stroke::new(1.0, Color32::WHITE));
        if is_path {
            painter.text(
                pos,
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                ThemeTokens::font_semibold(8.0),
                Color32::WHITE,
            );
        }
    }

    // 5. Actual MPC GPS trajectory history (`_drawMPCTrajectory`)
    let mut gps_pts: Vec<(GpsCoord, Pos2, f64)> = Vec::new();
    let mut sum_err = 0.0_f64;
    for s in state.history.iter() {
        if let Some(g) = s.gps {
            let dev = min_distance_to_ref(g, ref_wps);
            sum_err += dev;
            gps_pts.push((g, gps_to_canvas(g.lat, g.lon), dev));
        }
    }
    if gps_pts.len() >= 2 {
        let blue_col = Color32::from_rgba_unmultiplied(0x21, 0x96, 0xF3, 204);
        let yellow_col = Color32::from_rgba_unmultiplied(0xEA, 0xB3, 0x08, 230);
        for win in gps_pts.windows(2) {
            let col = if win[1].2 > 3.0 { yellow_col } else { blue_col };
            painter.line_segment([win[0].1, win[1].1], Stroke::new(3.0, col));
        }
    }

    let current_dev = min_distance_to_ref(current_gps, ref_wps);
    let avg_error = if gps_pts.is_empty() { 0.0 } else { sum_err / gps_pts.len() as f64 };
    let safety_level = if view.telemetry.nearest_obstacle_m > 0.01 {
        (view.telemetry.nearest_obstacle_m / 5.0).clamp(0.2, 1.0)
    } else {
        1.0
    };

    // 6. Vehicle marker (`_drawVehicle`: pulsing circle, speed ring, heading arrow)
    let vehicle_pos = gps_to_canvas(current_gps.lat, current_gps.lon);
    let pulse_val = ((ui.input(|i| i.time) * std::f64::consts::PI / 1.5).sin() * 0.5 + 0.5) as f32;
    let pulse_radius = 8.0 + 3.0 * pulse_val;
    let is_moving = view.telemetry.speed_kmh > 1.0;

    if current_dev > 5.0 {
        painter.circle_filled(
            vehicle_pos,
            pulse_radius + 12.0,
            Color32::from_rgba_unmultiplied(0xFF, 0xEB, 0x3B, 102),
        );
    }
    if safety_level < 0.5 {
        painter.circle_filled(
            vehicle_pos,
            pulse_radius + 8.0,
            Color32::from_rgba_unmultiplied(0xF4, 0x43, 0x36, 102),
        );
    }
    let body_col = if is_moving {
        Color32::from_rgb(0x1E, 0x88, 0xE5)
    } else {
        Color32::from_rgb(0x75, 0x75, 0x75)
    };
    painter.circle_filled(vehicle_pos, pulse_radius, body_col);
    painter.circle_stroke(vehicle_pos, pulse_radius, Stroke::new(2.0, Color32::WHITE));
    if view.telemetry.speed_kmh > 0.0 {
        painter.circle_stroke(
            vehicle_pos,
            pulse_radius + 6.0,
            Stroke::new(3.0, Color32::from_rgba_unmultiplied(0x00, 0xBC, 0xD4, 153)),
        );
    }

    // Direction arrow (`_drawDirectionArrow`)
    if gps_pts.len() >= 2 {
        let last = gps_pts[gps_pts.len() - 1].0;
        let prev = gps_pts[gps_pts.len() - 2].0;
        let dlat = last.lat - prev.lat;
        let dlon = last.lon - prev.lon;
        if dlat.hypot(dlon) > 1e-8 {
            let dir = (dlat.atan2(dlon) + std::f64::consts::FRAC_PI_2) as f32;
            paint_direction_arrow(&painter, vehicle_pos, dir);
        }
    }

    // 7. Top-Left `MPC Analytics` card (`_drawMPCMetrics`)
    paint_mpc_analytics_card(
        &painter,
        rect,
        is_light,
        avg_error,
        current_dev,
        0,
        safety_level,
        gps_pts.len(),
    );

    // Smooth 1500ms vehicle pulse animation only while stream is live
    if view.stream_health == veptron_core::StreamHealth::Live {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn paint_direction_arrow(painter: &egui::Painter, pos: Pos2, dir: f32) {
    let stroke = Stroke::new(2.0, Color32::WHITE);
    let len = 12.0_f32;
    let end = Pos2::new(pos.x + len * dir.cos(), pos.y + len * dir.sin());
    painter.line_segment([pos, end], stroke);
    let head = 4.0_f32;
    let ang = 0.5_f32;
    let left = Pos2::new(end.x - head * (dir - ang).cos(), end.y - head * (dir - ang).sin());
    let right = Pos2::new(end.x - head * (dir + ang).cos(), end.y - head * (dir + ang).sin());
    painter.line_segment([end, left], stroke);
    painter.line_segment([end, right], stroke);
}

#[allow(clippy::too_many_arguments)]
fn paint_mpc_analytics_card(
    painter: &egui::Painter,
    rect: Rect,
    is_light: bool,
    avg_error: f64,
    current_dev: f64,
    violations: usize,
    safety_level: f64,
    points: usize,
) {
    let card = Rect::from_min_size(
        Pos2::new(rect.left() + 12.0, rect.top() + 12.0),
        Vec2::new(190.0, 106.0),
    );
    let bg = if is_light {
        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 240)
    } else {
        Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 204)
    };
    let border = if is_light {
        Color32::from_rgb(0xE2, 0xE8, 0xF0)
    } else {
        Color32::from_rgba_unmultiplied(0x7D, 0xB4, 0xFF, 0x40)
    };
    painter.rect_filled(card, CornerRadius::same(12), bg);
    painter.rect_stroke(
        card,
        CornerRadius::same(12),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let header_col = if is_light {
        Color32::from_rgb(0x25, 0x63, 0xEB)
    } else {
        Color32::from_rgb(0x00, 0xBC, 0xD4)
    };
    let label_col = if is_light {
        Color32::from_rgb(0x64, 0x74, 0x8B)
    } else {
        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 179)
    };

    painter.text(
        Pos2::new(card.left() + 12.0, card.top() + 10.0),
        Align2::LEFT_TOP,
        "MPC Analytics",
        ThemeTokens::font_semibold(12.0),
        header_col,
    );

    let rows = [
        format!("Avg Error: {avg_error:.1}m"),
        format!("Current Dev: {current_dev:.1}m"),
        format!("Violations: {violations}"),
        format!("Safety: {}%", (safety_level * 100.0).round() as u32),
        format!("Points: {points}"),
    ];
    for (i, row) in rows.iter().enumerate() {
        painter.text(
            Pos2::new(card.left() + 12.0, card.top() + 30.0 + (i as f32) * 13.0),
            Align2::LEFT_TOP,
            row,
            ThemeTokens::font_medium(10.5),
            label_col,
        );
    }
}

fn min_distance_to_ref(pos: GpsCoord, ref_wps: &[GpsCoord]) -> f64 {
    let mut best = f64::INFINITY;
    for &w in ref_wps {
        let d = haversine_meters(pos, w);
        if d < best {
            best = d;
        }
    }
    if best.is_finite() {
        best
    } else {
        0.0
    }
}

fn paint_trajectory_map_view(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(Radii::CARD), t.map_bg);

    let center = view
        .telemetry
        .gps
        .filter(|g| g.is_valid())
        .unwrap_or_else(|| state.map.map_bundle.default_center());
    let zoom = 18.0_f64;
    let world_scale = 256.0 * 2.0_f64.powf(zoom);
    let (cx_m, cy_m) = latlon_to_mercator(center);
    let to_screen = |c: GpsCoord| -> Pos2 {
        let (mx, my) = latlon_to_mercator(c);
        Pos2::new(
            rect.center().x + ((mx - cx_m) * world_scale) as f32,
            rect.center().y + ((my - cy_m) * world_scale) as f32,
        )
    };

    let tile_z = 18u8;
    let n_tiles = 1_u32 << tile_z;
    let tile_px = (world_scale / f64::from(n_tiles)) as f32;
    let min_tx = (((cx_m - f64::from(rect.width() * 0.5) / world_scale) * f64::from(n_tiles))
        .floor() as i64)
        .clamp(0, i64::from(n_tiles) - 1) as u32;
    let max_tx = (((cx_m + f64::from(rect.width() * 0.5) / world_scale) * f64::from(n_tiles))
        .floor() as i64)
        .clamp(0, i64::from(n_tiles) - 1) as u32;
    let min_ty = (((cy_m - f64::from(rect.height() * 0.5) / world_scale) * f64::from(n_tiles))
        .floor() as i64)
        .clamp(0, i64::from(n_tiles) - 1) as u32;
    let max_ty = (((cy_m + f64::from(rect.height() * 0.5) / world_scale) * f64::from(n_tiles))
        .floor() as i64)
        .clamp(0, i64::from(n_tiles) - 1) as u32;

    let dark = t.mode.is_dark();
    for tx in min_tx..=max_tx {
        for ty in min_ty..=max_ty {
            let coord = MapTileCoord { z: tile_z, x: tx, y: ty, dark };
            let tl = Pos2::new(
                rect.center().x
                    + ((f64::from(tx) / f64::from(n_tiles) - cx_m) * world_scale) as f32,
                rect.center().y
                    + ((f64::from(ty) / f64::from(n_tiles) - cy_m) * world_scale) as f32,
            );
            let tr = Rect::from_min_size(tl, Vec2::splat(tile_px + 0.5));
            if let Some(tex) = state.map.tile_textures.get(&coord) {
                painter.image(
                    tex.id(),
                    tr,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else if state.map.requested_tiles.insert(coord) {
                state.map.pending_tile_requests.push(coord);
            }
        }
    }

    // Green reference polyline on map
    let ref_wps = state
        .map
        .map_bundle
        .predefined_trips
        .first()
        .map_or(&state.map.map_bundle.mission_waypoints, |tr| &tr.waypoints);
    let pts: Vec<Pos2> = ref_wps.iter().copied().map(to_screen).collect();
    for pair in pts.windows(2) {
        painter.line_segment(
            [pair[0], pair[1]],
            Stroke::new(3.5, Color32::from_rgba_unmultiplied(0x16, 0xA3, 0x4A, 0xCC)),
        );
    }

    // Actual GPS trajectory history on map (blue safe / yellow high deviation)
    let gps_pts: Vec<(Pos2, f64)> = state
        .history
        .iter()
        .filter_map(|s| s.gps.map(|g| (to_screen(g), min_distance_to_ref(g, ref_wps))))
        .collect();
    if gps_pts.len() >= 2 {
        for win in gps_pts.windows(2) {
            let col = if win[1].1 > 3.0 {
                Color32::from_rgba_unmultiplied(0xEA, 0xB3, 0x08, 204)
            } else {
                Color32::from_rgba_unmultiplied(0x21, 0x96, 0xF3, 204)
            };
            painter.line_segment([win[0].0, win[1].0], Stroke::new(3.0, col));
        }
    }

    // Ego marker
    let ep = to_screen(center);
    painter.circle_filled(ep, 8.0, t.accent_primary);
    painter.circle_stroke(ep, 8.0, Stroke::new(2.0, Color32::WHITE));
}

fn paint_view_mode_button(ui: &mut Ui, t: &ThemeTokens, rect: Rect, use_map_view: &mut bool) {
    let (icon, label) = if *use_map_view {
        (LucideIcon::Radar, "Custom View")
    } else {
        (LucideIcon::Map, "Map View")
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        ThemeTokens::font_medium(12.0),
        t.text_primary,
    );
    let w = 12.0 + 16.0 + 8.0 + galley.size().x + 12.0;
    let h = 34.0_f32;
    let btn_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 12.0, rect.bottom() - 12.0 - h),
        Vec2::new(w, h),
    );
    let id = ui.make_persistent_id("veptron_data_traj_view_toggle");
    let resp = ui.interact(btn_rect, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(btn_rect, CornerRadius::same(8)));
    }
    ui.painter().rect_filled(
        btn_rect,
        CornerRadius::same(8),
        if resp.hovered() { t.bg_raised } else { t.bg_surface },
    );
    ui.painter().rect_stroke(
        btn_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );
    icon_image(icon, 16.0, t.accent_primary).paint_at(
        ui,
        Rect::from_center_size(
            Pos2::new(btn_rect.left() + 20.0, btn_rect.center().y),
            Vec2::splat(16.0),
        ),
    );
    ui.painter().galley(
        Pos2::new(btn_rect.left() + 36.0, btn_rect.center().y - galley.size().y * 0.5),
        galley,
        t.text_primary,
    );
    if resp.clicked() {
        *use_map_view = !*use_map_view;
    }
}

fn paint_zoom_controls(ui: &mut Ui, t: &ThemeTokens, rect: Rect, state: &mut DashboardUiState) {
    let zoom_txt = format!("{:.1}x", state.data_ui.traj_zoom);
    let zoom_galley =
        ui.painter().layout_no_wrap(zoom_txt, ThemeTokens::font_semibold(12.0), t.text_primary);
    let w = 4.0 + 28.0 + 20.0 + zoom_galley.size().x + 28.0 + 9.0 + 28.0 + 4.0;
    let h = 36.0_f32;
    let bar = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.bottom() - 12.0 - h * 0.5),
        Vec2::new(w, h),
    );
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(bar, CornerRadius::same(10)));
    }
    ui.painter().rect_filled(bar, CornerRadius::same(10), t.bg_surface);
    ui.painter().rect_stroke(
        bar,
        CornerRadius::same(10),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );

    let mut x = bar.left() + 4.0;
    let cy = bar.center().y;
    if small_icon_btn(ui, t, Pos2::new(x + 14.0, cy), LucideIcon::Minus, "veptron_traj_zout") {
        state.data_ui.traj_zoom = (state.data_ui.traj_zoom / 1.5).clamp(0.1, 5.0);
    }
    x += 28.0 + 10.0;
    let zw = zoom_galley.size().x;
    ui.painter().galley(Pos2::new(x, cy - zoom_galley.size().y * 0.5), zoom_galley, t.text_primary);
    x += zw + 10.0;
    if small_icon_btn(ui, t, Pos2::new(x + 14.0, cy), LucideIcon::Plus, "veptron_traj_zin") {
        state.data_ui.traj_zoom = (state.data_ui.traj_zoom * 1.5).clamp(0.1, 5.0);
    }
    x += 28.0 + 4.5;
    ui.painter().line_segment(
        [Pos2::new(x, cy - 8.0), Pos2::new(x, cy + 8.0)],
        Stroke::new(1.0, t.border_hairline),
    );
    x += 4.5;
    if small_icon_btn(ui, t, Pos2::new(x + 14.0, cy), LucideIcon::Maximize2, "veptron_traj_zrst") {
        state.data_ui.traj_zoom = 1.0;
        state.data_ui.traj_pan = Vec2::ZERO;
    }
}

fn small_icon_btn(
    ui: &mut Ui,
    t: &ThemeTokens,
    center: Pos2,
    icon: LucideIcon,
    id_salt: &str,
) -> bool {
    let r = Rect::from_center_size(center, Vec2::splat(28.0));
    let resp = ui.interact(r, ui.make_persistent_id(id_salt), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(r, CornerRadius::same(6), t.bg_raised);
    }
    icon_image(icon, 14.0, t.text_primary)
        .paint_at(ui, Rect::from_center_size(center, Vec2::splat(14.0)));
    resp.clicked()
}

fn paint_trajectory_legend(ui: &Ui, t: &ThemeTokens, rect: Rect) {
    let items = [
        ("Reference", Color32::from_rgb(0x16, 0xA3, 0x4A)),
        ("Actual", Color32::from_rgb(0x25, 0x63, 0xEB)),
        ("Deviation", Color32::from_rgb(0xD9, 0x77, 0x06)),
        ("Vehicle", t.text_secondary),
    ];
    let w = 104.0_f32;
    let h = 92.0_f32;
    let card = Rect::from_min_size(
        Pos2::new(rect.right() - 12.0 - w, rect.bottom() - 12.0 - h),
        Vec2::new(w, h),
    );
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(card, CornerRadius::same(10)));
    }
    ui.painter().rect_filled(card, CornerRadius::same(10), t.bg_surface);
    ui.painter().rect_stroke(
        card,
        CornerRadius::same(10),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );

    let mut y = card.top() + 14.0;
    for (label, col) in items {
        let dot_c = Pos2::new(card.left() + 16.0, y);
        ui.painter().add(Shape::circle_filled(dot_c, 4.0, col));
        ui.painter().text(
            Pos2::new(card.left() + 26.0, y),
            Align2::LEFT_CENTER,
            label,
            ThemeTokens::font_medium(11.0),
            t.text_secondary,
        );
        y += 20.0;
    }
}
