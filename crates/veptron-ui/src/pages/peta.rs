//! `Peta` page matching Flutter `NavigationPage` / `MapView` / `dashboard_layout.dart`:
//! Slippy raster map tiles (OSM Light / CartoDB Dark) + offline BRIN GeoJSON underlay,
//! smooth camera damping, real `mevicar.png` rotated car marker, 2-color route polyline,
//! real-time distance/ETA updates, arrival detection, and all Flutter overlays.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use veptron_core::{AppCommand, GpsCoord, RouteState};

use crate::map_data::{
    bearing_deg, blend_angles_deg, format_eta_minutes, haversine_m, latlon_to_mercator,
    mercator_to_latlon, remaining_route_distance_km, MapTileCoord,
};
use crate::pages::peta_widgets::{
    show_bottom_destination_pill, show_bottom_right_controls, show_center_toast, show_heading_hud,
    show_peta_modals, show_search_bar_and_dropdown, show_weather_time_widget,
};
use crate::state::{DashboardUiState, DashboardViewData, ToastKind, TripDispatchStatus};
use crate::theme::ThemeTokens;

/// Render the full-bleed `Peta` navigation page matching Flutter Light & Dark modes.
pub fn show_peta_page(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    // 1. Handle async TripDispatchStatus feedback from backend (`TripService::startTrip` parity)
    process_trip_dispatch_events(ui.ctx(), state, view);

    let avail = ui.available_size();
    let (map_rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

    // 2. Smooth exponential camera animation (~60 FPS glide)
    let now = Instant::now();
    let dt = state.map.last_anim_instant.map_or(0.016_f64, |prev| {
        now.saturating_duration_since(prev).as_secs_f64().clamp(0.001, 0.05)
    });
    state.map.last_anim_instant = Some(now);

    let alpha = 1.0 - (-10.0 * dt).exp();
    if response.dragged() {
        let world_scale = 256.0 * 2.0_f64.powf(state.map.zoom);
        let (cx_m, cy_m) = latlon_to_mercator(state.map.center);
        let delta = response.drag_delta();
        let next = mercator_to_latlon(
            (cx_m - f64::from(delta.x) / world_scale).clamp(0.0, 1.0),
            (cy_m - f64::from(delta.y) / world_scale).clamp(0.0, 1.0),
        );
        state.map.center = next;
        state.map.target_center = next;
    } else {
        let dlat = state.map.target_center.lat - state.map.center.lat;
        let dlon = state.map.target_center.lon - state.map.center.lon;
        if dlat.abs() > 1e-7 || dlon.abs() > 1e-7 {
            state.map.center.lat += dlat * alpha;
            state.map.center.lon += dlon * alpha;
            ui.ctx().request_repaint();
        }
    }

    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.01 {
            let next_z = (state.map.target_zoom + f64::from(scroll) * 0.004).clamp(10.0, 19.0);
            state.map.target_zoom = next_z;
        }
    }
    let dz = state.map.target_zoom - state.map.zoom;
    if dz.abs() > 1e-3 {
        state.map.zoom += dz * alpha;
        ui.ctx().request_repaint();
    }
    if response.clicked() && state.map.search_dropdown_open {
        state.map.search_dropdown_open = false;
    }

    // 3. Heading & Route lifecycle (DestinationSet -> Navigating -> Completed -> Reset)
    let ego_coord = view
        .telemetry
        .gps
        .filter(|g| g.is_valid())
        .unwrap_or_else(|| state.map.map_bundle.default_center());

    update_heading_and_navigation(state, view, ego_coord, now);

    // 4. Draw slippy raster tiles (OSM Light / CartoDB Dark) + offline BRIN underlay + polylines + MEVI car
    let car_tex = state.map.ensure_car_sprite(ui.ctx());
    paint_map_canvas(ui, t, map_rect, state, ego_coord, car_tex);

    // 5. Floating HUD overlays (exact Flutter layout & sizing)
    show_search_bar_and_dropdown(ui, t, map_rect, state);
    show_weather_time_widget(ui, t, map_rect, view, actions);
    show_heading_hud(ui, t, map_rect, state.map.vehicle_heading_deg);
    show_bottom_destination_pill(ui, t, map_rect, state, actions);
    show_bottom_right_controls(ui, t, map_rect, state, view);
    show_center_toast(ui, t, map_rect, state);

    // 6. Modals (Confirmation, Loading spinner, Cancel Navigation)
    show_peta_modals(ui, t, map_rect, state, view, actions);
}

fn process_trip_dispatch_events(
    ctx: &egui::Context,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
) {
    match &view.trip_dispatch {
        TripDispatchStatus::Idle => {}
        TripDispatchStatus::Sending { .. } => {
            ctx.request_repaint();
        }
        TripDispatchStatus::Started { seq, trip_name } => {
            if *seq > state.map.handled_trip_seq {
                state.map.handled_trip_seq = *seq;
                if let Some(idx) = state.map.pending_trip_idx.take() {
                    if let Some(trip) = state.map.map_bundle.predefined_trips.get(idx).cloned() {
                        state.map.active_trip_name.clone_from(&trip.name);
                        state.map.active_trip_dest_label.clone_from(&trip.dest_label);
                        state.map.active_trip_waypoints = trip.waypoints.clone();
                        state.map.active_trip_dest = Some(trip.destination);
                        state.map.local_route_state = RouteState::DestinationSet;
                        state.map.state_transition_at =
                            Some(Instant::now() + Duration::from_millis(1500));
                        state.map.arrival_notified = false;
                        state.map.fit_to_waypoints(&trip.waypoints);
                    }
                }
                state.map.show_toast(
                    None,
                    format!("Trip started: {trip_name}"),
                    ToastKind::Success,
                    3,
                );
            }
        }
        TripDispatchStatus::Failed { seq, reason } => {
            if *seq > state.map.handled_trip_seq {
                state.map.handled_trip_seq = *seq;
                state.map.pending_trip_idx = None;
                state.map.show_toast(None, reason.clone(), ToastKind::Error, 4);
            }
        }
    }
}

fn update_heading_and_navigation(
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    ego_coord: GpsCoord,
    now: Instant,
) {
    if let Some(prev) = state.map.last_move_pos {
        if haversine_m(prev, ego_coord) >= 0.30 {
            let cog = bearing_deg(prev, ego_coord);
            state.map.vehicle_heading_deg =
                blend_angles_deg(state.map.vehicle_heading_deg, cog, 0.5);
            state.map.last_move_pos = Some(ego_coord);
        } else if view.telemetry.imu.yaw_deg.is_finite() && view.telemetry.imu.yaw_deg.abs() > 0.01
        {
            let imu_hdg = view.telemetry.imu.yaw_deg.rem_euclid(360.0);
            state.map.vehicle_heading_deg =
                blend_angles_deg(state.map.vehicle_heading_deg, imu_hdg, 0.2);
        }
    } else {
        state.map.last_move_pos = Some(ego_coord);
        if view.telemetry.imu.yaw_deg.is_finite() && view.telemetry.imu.yaw_deg.abs() > 0.01 {
            state.map.vehicle_heading_deg = view.telemetry.imu.yaw_deg.rem_euclid(360.0);
        }
    }

    match state.map.local_route_state {
        RouteState::DestinationSet => {
            let rem = remaining_route_distance_km(
                ego_coord,
                &state.map.active_trip_waypoints,
                state.map.active_trip_dest,
            );
            state.map.active_trip_dist_km = Some(rem);
            state.map.active_trip_eta = Some(format_eta_minutes(rem, view.telemetry.speed_kmh));
            if let Some(at) = state.map.state_transition_at {
                if now >= at {
                    state.map.local_route_state = RouteState::Navigating;
                    state.map.state_transition_at = None;
                }
            }
        }
        RouteState::Navigating => {
            let rem = remaining_route_distance_km(
                ego_coord,
                &state.map.active_trip_waypoints,
                state.map.active_trip_dest,
            );
            state.map.active_trip_dist_km = Some(rem);
            state.map.active_trip_eta = Some(format_eta_minutes(rem, view.telemetry.speed_kmh));

            // Flutter arrival check: within 10–50m of destination
            if let Some(dest) = state.map.active_trip_dest {
                let direct_m = haversine_m(ego_coord, dest);
                if direct_m <= 10.0 && !state.map.arrival_notified {
                    state.map.arrival_notified = true;
                    state.map.local_route_state = RouteState::Completed;
                    state.map.state_transition_at = Some(now + Duration::from_secs(15));
                    state.map.show_toast(
                        Some("Arrived"),
                        format!("You have arrived at your destination ({direct_m:.1}m)"),
                        ToastKind::Success,
                        5,
                    );
                }
            }
        }
        RouteState::Completed => {
            if let Some(at) = state.map.state_transition_at {
                if now >= at {
                    state.map.clear_trip();
                }
            }
        }
        RouteState::NoDestination | RouteState::Preview => {}
    }
}

fn paint_map_canvas(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &mut DashboardUiState,
    ego_coord: GpsCoord,
    car_tex: Option<egui::TextureId>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, t.map_bg);

    let world_scale = 256.0 * 2.0_f64.powf(state.map.zoom);
    let (cx_m, cy_m) = latlon_to_mercator(state.map.center);
    let to_screen = |c: GpsCoord| -> Pos2 {
        let (mx, my) = latlon_to_mercator(c);
        Pos2::new(
            rect.center().x + ((mx - cx_m) * world_scale) as f32,
            rect.center().y + ((my - cy_m) * world_scale) as f32,
        )
    };

    // A. Offline BRIN GeoJSON vector underlay
    paint_offline_vector_underlay(&painter, t, rect, &state.map.map_bundle, &to_screen);

    // B. Online/cached slippy raster map tiles (OSM Light / CartoDB Dark)
    let tile_z = state.map.zoom.round().clamp(10.0, 19.0) as u8;
    let n_tiles = 1_u32 << tile_z;
    let tile_world_px = world_scale / f64::from(n_tiles);

    let left_m = cx_m - f64::from(rect.width() * 0.5) / world_scale;
    let right_m = cx_m + f64::from(rect.width() * 0.5) / world_scale;
    let top_m = cy_m - f64::from(rect.height() * 0.5) / world_scale;
    let bot_m = cy_m + f64::from(rect.height() * 0.5) / world_scale;

    let min_tx =
        ((left_m * f64::from(n_tiles)).floor() as i64).clamp(0, i64::from(n_tiles) - 1) as u32;
    let max_tx =
        ((right_m * f64::from(n_tiles)).floor() as i64).clamp(0, i64::from(n_tiles) - 1) as u32;
    let min_ty =
        ((top_m * f64::from(n_tiles)).floor() as i64).clamp(0, i64::from(n_tiles) - 1) as u32;
    let max_ty =
        ((bot_m * f64::from(n_tiles)).floor() as i64).clamp(0, i64::from(n_tiles) - 1) as u32;

    let dark = t.mode.is_dark();
    for tx in min_tx..=max_tx {
        for ty in min_ty..=max_ty {
            let coord = MapTileCoord { z: tile_z, x: tx, y: ty, dark };
            let tile_left = rect.center().x
                + ((f64::from(tx) / f64::from(n_tiles) - cx_m) * world_scale) as f32;
            let tile_top = rect.center().y
                + ((f64::from(ty) / f64::from(n_tiles) - cy_m) * world_scale) as f32;
            let tile_rect = Rect::from_min_size(
                Pos2::new(tile_left, tile_top),
                Vec2::splat(tile_world_px as f32 + 0.5),
            );

            if let Some(tex) = state.map.tile_textures.get(&coord) {
                painter.image(
                    tex.id(),
                    tile_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else if state.map.requested_tiles.insert(coord) {
                state.map.pending_tile_requests.push(coord);
            }
        }
    }

    // C. Dual-color RoutePolyline + Google-Maps-style Waypoint Nodes
    let route_wps = &state.map.active_trip_waypoints;
    if route_wps.len() >= 2 {
        let mut closest_idx = 0usize;
        let mut best_d = f64::INFINITY;
        for (i, &wp) in route_wps.iter().enumerate() {
            let d = haversine_m(ego_coord, wp);
            if d < best_d {
                best_d = d;
                closest_idx = i;
            }
        }
        let split_at = if best_d < 25.0 { closest_idx } else { 0 };
        let screen_pts: Vec<Pos2> = route_wps.iter().copied().map(&to_screen).collect();

        for pair in screen_pts[..=split_at].windows(2) {
            painter.line_segment([pair[0], pair[1]], Stroke::new(3.0, t.route_traveled));
        }
        for pair in screen_pts[split_at..].windows(2) {
            painter.line_segment(
                [pair[0], pair[1]],
                Stroke::new(5.0, Color32::from_rgb(0x19, 0x76, 0xD2)),
            );
        }

        for (i, &pt) in screen_pts.iter().enumerate() {
            if !rect.contains(pt) {
                continue;
            }
            if i == 0 {
                painter.circle_filled(pt, 11.0, Color32::from_rgb(0x2E, 0x7D, 0x32));
                painter.circle_stroke(pt, 11.0, Stroke::new(2.2, Color32::WHITE));
                let tri = vec![
                    Pos2::new(pt.x - 3.0, pt.y - 4.5),
                    Pos2::new(pt.x + 5.0, pt.y),
                    Pos2::new(pt.x - 3.0, pt.y + 4.5),
                ];
                painter.add(egui::Shape::convex_polygon(tri, Color32::WHITE, Stroke::NONE));
            } else {
                let blue = Color32::from_rgb(0x19, 0x76, 0xD2);
                painter.circle_filled(pt, 6.0, Color32::WHITE);
                painter.circle_stroke(pt, 6.0, Stroke::new(2.0, blue));
                painter.circle_filled(pt, 2.0, blue);
            }
        }
    }

    // D. Destination pin marker (Material blue halo + drop pin from Screenshot 6)
    if let Some(dest) = state.map.active_trip_dest {
        let dp = to_screen(dest);
        if rect.contains(dp) {
            let blue = Color32::from_rgb(0x19, 0x76, 0xD2);
            painter.circle_filled(
                dp,
                12.0,
                Color32::from_rgba_unmultiplied(0x19, 0x76, 0xD2, 0x33),
            );
            let pin_top = Pos2::new(dp.x, dp.y - 16.0);
            let tri =
                vec![Pos2::new(dp.x - 8.0, dp.y - 12.0), Pos2::new(dp.x + 8.0, dp.y - 12.0), dp];
            painter.add(egui::Shape::convex_polygon(tri, blue, Stroke::NONE));
            painter.circle_filled(pin_top, 9.0, blue);
            painter.circle_filled(pin_top, 3.4, Color32::WHITE);
        }
    }

    // E. VehicleCarMarker: 48x48 white circle + #1976D2 border + pointer + mevicar.png
    let ep = to_screen(ego_coord);
    if rect.contains(ep) {
        let blue = Color32::from_rgb(0x19, 0x76, 0xD2);
        let rad = (state.map.vehicle_heading_deg as f32).to_radians();
        let fwd = Vec2::new(rad.sin(), -rad.cos());
        let right = Vec2::new(-fwd.y, fwd.x);

        painter.circle_filled(ep, 26.0, Color32::from_rgba_unmultiplied(0x19, 0x76, 0xD2, 0x24));
        painter.circle_filled(ep, 24.0, Color32::WHITE);
        painter.circle_stroke(ep, 24.0, Stroke::new(2.2, blue));

        // Forward pointer triangle near top edge of circle
        let ptr_tip = ep + fwd * 22.0;
        let ptr_base = ep + fwd * 16.0;
        painter.add(egui::Shape::convex_polygon(
            vec![ptr_tip, ptr_base + right * 4.5, ptr_base - right * 4.5],
            blue,
            Stroke::NONE,
        ));

        if let Some(tex_id) = car_tex {
            // Rotated textured quad (32×38 matching Flutter VehicleCarMarker)
            let hw = 16.0_f32;
            let hh = 19.0_f32;
            let mut mesh = egui::Mesh::with_texture(tex_id);
            let corners = [
                (ep + fwd * hh - right * hw, Pos2::new(0.0, 0.0)),
                (ep + fwd * hh + right * hw, Pos2::new(1.0, 0.0)),
                (ep - fwd * hh + right * hw, Pos2::new(1.0, 1.0)),
                (ep - fwd * hh - right * hw, Pos2::new(0.0, 1.0)),
            ];
            for (pos, uv) in corners {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
        }
    }

    // F. Subtle attribution pill (matching OSM + CARTO bottom-right)
    painter.text(
        Pos2::new(rect.right() - 14.0, rect.bottom() - 6.0),
        Align2::RIGHT_BOTTOM,
        "© CARTO  ·  © OpenStreetMap contributors",
        egui::FontId::proportional(10.0),
        t.text_muted,
    );
}

fn paint_offline_vector_underlay(
    painter: &egui::Painter,
    t: &ThemeTokens,
    rect: Rect,
    bundle: &crate::map_data::OfflineMapBundle,
    to_screen: &impl Fn(GpsCoord) -> Pos2,
) {
    let step = 64.0;
    let mut x = rect.left() + (rect.width() % step) * 0.5;
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, t.map_grid),
        );
        x += step;
    }
    let mut y = rect.top() + (rect.height() % step) * 0.5;
    while y < rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, t.map_grid),
        );
        y += step;
    }

    for poly in &bundle.polygons {
        let pts: Vec<Pos2> = poly.ring.iter().copied().map(to_screen).collect();
        if pts.len() >= 3 {
            painter.add(egui::Shape::convex_polygon(
                pts,
                t.map_polygon_fill,
                Stroke::new(1.0, t.border_strong),
            ));
        }
    }
    for road in &bundle.roads {
        let pts: Vec<Pos2> = road.points.iter().copied().map(to_screen).collect();
        for pair in pts.windows(2) {
            painter.line_segment([pair[0], pair[1]], Stroke::new(4.0, t.map_road));
        }
    }
}
