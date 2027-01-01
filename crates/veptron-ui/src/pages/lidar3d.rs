//! `LiDAR 3D BEV` page matching Flutter's `LidarBevPage` (`lidar_bev_page.dart`) and
//! `BevPointCloudView` (`bev_point_cloud_view.dart`) 100% in Light & Dark modes, backed
//! by native GPU `wgpu` MSAA-4x 3D rendering.

use std::time::Instant;

use egui::{CornerRadius, Frame, Margin, RichText, Sense, Stroke, Ui, Vec2};
use veptron_core::{AppCommand, DataSourceMode, StreamHealth};
use veptron_render::{Lidar3dCallback, LidarPovMode, OrbitCamera};

use crate::icons::{icon_image, LucideIcon};
use crate::pages::lidar3d_overlays::{
    paint_bottom_status_capsule, paint_class_and_objects_legend, paint_navigation_hud_banner,
    paint_object_bubbles, paint_pov_and_reset_controls, paint_telemetry_gesture_card,
};
use crate::pages::peta_widgets::show_weather_time_compact;
use crate::state::{DashboardUiState, DashboardViewData};
use crate::theme::{Radii, ThemeTokens};

/// Render the `LiDAR 3D BEV` page with 100% Flutter layout, POV presets, and overlays.
pub fn show_lidar3d_page(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let page_rect = ui.available_rect_before_wrap();

    // Smooth camera POV transition animation (`BEV` <-> `3D` and `Reset POV`)
    animate_camera_transition(ui, state);

    // Outer page container matching `lidar_bev_page.dart` (`pageBg`, padding `16, 12, 16, 12`)
    Frame::new()
        .fill(t.camera_page_bg)
        .inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 12 })
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(
                (page_rect.width() - 32.0).max(200.0),
                (page_rect.height() - 24.0).max(200.0),
            ));

            // ── TOP BAR (`LiDAR 3D BEV` 56px pill card, 12px bottom margin) ────────
            show_lidar_header_pill(ui, t);
            ui.add_space(12.0);

            // ── LiDAR 3D BEV FRAME (Expanded, nested 12px -> 4px -> 8px) ──────────
            let avail_w = ui.available_width().max(200.0);
            let avail_h = ui.available_height().max(200.0);
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(Radii::CARD))
                .inner_margin(Margin::same(4))
                .shadow(t.card_shadow)
                .show(ui, |ui| {
                    let vp_size = Vec2::new((avail_w - 8.0).max(180.0), (avail_h - 8.0).max(180.0));
                    let (rect, response) = ui.allocate_exact_size(vp_size, Sense::click_and_drag());

                    // Interactive gestures matching Flutter `BevPointCloudView`
                    if response.dragged_by(egui::PointerButton::Primary) {
                        state.lidar_ui.target_camera = None;
                        let d = response.drag_delta();
                        state.camera.orbit_drag(d.x, d.y);
                    }
                    if response.dragged_by(egui::PointerButton::Secondary) {
                        state.lidar_ui.target_camera = None;
                        let d = response.drag_delta();
                        state.camera.pan_drag(d.x, d.y);
                    }
                    if response.hovered() {
                        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                        if scroll_y.abs() > 0.01 {
                            state.lidar_ui.target_camera = None;
                            state.camera.zoom_scroll(scroll_y);
                        }
                    }
                    if response.double_clicked() {
                        state.lidar_ui.target_camera = Some(OrbitCamera::preset(state.camera.mode));
                    }

                    // Safety Rule 5.4: Clear stale 3D scene if stream stopped > 3.0s
                    let safe_scene = match view.stream_health {
                        StreamHealth::Stale | StreamHealth::Disconnected => None,
                        StreamHealth::Live | StreamHealth::Paused => view.scene.clone(),
                    };

                    // Live Navigation banner & waypoint ribbon are shown in Live Vehicle mode only
                    let is_live_mode = view.source_mode == DataSourceMode::LiveVehicle;

                    // Ego car yaw follows lookahead waypoint smoothly in BEV (Live mode only)
                    if is_live_mode {
                        update_ego_yaw(state, safe_scene.as_deref());
                    } else {
                        state.lidar_ui.smoothed_ego_yaw_rad = 0.0;
                    }

                    state.render_opts.is_dark = t.mode.is_dark();
                    state.render_opts.ego_yaw_rad =
                        if !is_live_mode || state.camera.mode == LidarPovMode::Chase3d {
                            0.0
                        } else {
                            state.lidar_ui.smoothed_ego_yaw_rad
                        };
                    let mut frame_opts = state.render_opts;
                    frame_opts.show_path = state.render_opts.show_path && is_live_mode;

                    // Canvas backdrop matching Flutter `#F8FAFC` Light / `#05070C` Dark
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(Radii::INNER),
                        t.lidar_canvas_bg,
                    );

                    // Native wgpu MSAA-4x 3D scene render callback
                    let cb = Lidar3dCallback {
                        scene: safe_scene.clone(),
                        camera: state.camera,
                        options: frame_opts,
                        viewport_points: [rect.width(), rect.height()],
                    };
                    ui.painter().add(cb.into_paint_callback(rect));

                    // Projected tailed 3D object bubbles (`[icon #ID]`)
                    if state.render_opts.show_boxes {
                        if let Some(ref sc) = safe_scene {
                            paint_object_bubbles(ui, t, rect, &state.camera, sc);
                        }
                    }

                    // Floating HUD overlays (Live Navigation banner & waypoint count only in Live mode)
                    if is_live_mode {
                        paint_navigation_hud_banner(ui, t, rect, safe_scene.as_deref());
                    }
                    paint_class_and_objects_legend(ui, t, rect, safe_scene.as_deref());
                    paint_telemetry_gesture_card(ui, t, rect, safe_scene.as_deref(), is_live_mode);
                    paint_bottom_status_capsule(
                        ui,
                        t,
                        rect,
                        safe_scene.is_some(),
                        view.source_mode,
                        state,
                    );
                    paint_pov_and_reset_controls(ui, t, rect, state);
                });
        });

    // Global `dashboard_layout.dart` compact WeatherTimeWidget top-right (`top: 12, right: 16`)
    show_weather_time_compact(ui, t, page_rect, view, actions);
}

fn show_lidar_header_pill(ui: &mut Ui, t: &ThemeTokens) {
    ui.horizontal(|ui| {
        Frame::new()
            .fill(t.bg_surface)
            .stroke(Stroke::new(1.0, t.border_hairline))
            .corner_radius(CornerRadius::same(Radii::CARD))
            .inner_margin(Margin::symmetric(16, 8))
            .shadow(t.card_shadow)
            .show(ui, |ui| {
                // Exact 56px outer height (40px inner + 8px top + 8px bottom)
                ui.set_height(40.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add(icon_image(LucideIcon::Radar, 16.0, t.accent_primary));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("LiDAR 3D BEV")
                                .font(ThemeTokens::font_semibold(14.0))
                                .color(t.text_primary),
                        );
                        ui.label(
                            RichText::new("Point Cloud & 3D Perception")
                                .size(11.0)
                                .color(t.text_secondary),
                        );
                    });
                });
            });
    });
}

fn animate_camera_transition(ui: &Ui, state: &mut DashboardUiState) {
    let now = Instant::now();
    let dt = state.lidar_ui.last_anim_at.map_or(0.016_f32, |prev| {
        now.saturating_duration_since(prev).as_secs_f32().clamp(0.001, 0.05)
    });
    state.lidar_ui.last_anim_at = Some(now);

    if let Some(goal) = state.lidar_ui.target_camera {
        let alpha = 1.0 - (-14.0 * dt).exp();
        if state.camera.damp_toward(&goal, alpha) {
            ui.ctx().request_repaint();
        } else {
            state.lidar_ui.target_camera = None;
        }
    }
}

/// Smoothly steer ego car heading toward lookahead waypoint (4.0m, clamped ±0.6 rad, EMA 0.35),
/// matching Flutter `_updateEgoHeading`.
fn update_ego_yaw(state: &mut DashboardUiState, scene: Option<&veptron_core::LidarSceneFrame>) {
    let raw = scene
        .and_then(|sc| {
            let look2 = 16.0_f32;
            let mut last: Option<[f32; 2]> = None;
            for &p in &sc.path_ego {
                if p[0] <= 0.3 {
                    continue;
                }
                if p[0] * p[0] + p[1] * p[1] >= look2 {
                    return Some(p[1].atan2(p[0]));
                }
                last = Some(p);
            }
            last.filter(|p| p[0] * p[0] + p[1] * p[1] > 1.0).map(|p| p[1].atan2(p[0]))
        })
        .unwrap_or(0.0)
        .clamp(-0.6, 0.6);

    if (raw - state.lidar_ui.smoothed_ego_yaw_rad).abs() >= 0.026 {
        state.lidar_ui.smoothed_ego_yaw_rad += 0.35 * (raw - state.lidar_ui.smoothed_ego_yaw_rad);
    }
}
