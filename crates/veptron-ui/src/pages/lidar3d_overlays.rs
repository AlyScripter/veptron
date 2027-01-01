//! Floating HUD overlays inside the `LiDAR 3D BEV` viewport matching Flutter's
//! `BevPointCloudView` (`bev_point_cloud_view.dart`) and `NavigationHudBanner`
//! (`navigation_hud_banner.dart`) 100% in Light & Dark modes.

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Shape,
    Stroke, Ui, UiBuilder, Vec2,
};
use veptron_core::{DataSourceMode, LidarClass, LidarSceneFrame, ObjectClass};
use veptron_render::{LidarPovMode, OrbitCamera};

use crate::icons::{icon_image, LucideIcon};
use crate::state::DashboardUiState;
use crate::theme::{Radii, ThemeTokens};

/// Computed autonomous navigation banner state matching Flutter `_updateLiveVoiceAndInstruction`.
struct NavHudBanner {
    text: String,
    distance_text: String,
    icon: LucideIcon,
    color: Color32,
}

fn evaluate_nav_banner(scene: Option<&LidarSceneFrame>) -> NavHudBanner {
    if let Some(sc) = scene {
        // 1. Highest priority: obstacle/object directly ahead in ego lane (0.8..7.5m, |y| < 1.4m)
        if let Some(hazard) =
            sc.objects.iter().find(|o| o.cx > 0.8 && o.cx < 7.5 && o.cy.abs() < 1.4)
        {
            let is_obstacle = hazard.class == ObjectClass::Obstacle;
            let label = match hazard.class {
                ObjectClass::Person => "Pedestrian",
                other => other.hmi_label(),
            };
            let dist_str = format!("{:.1}m", hazard.cx);
            return NavHudBanner {
                text: format!("Warning: {label} ahead ({dist_str})"),
                distance_text: dist_str,
                icon: if is_obstacle {
                    LucideIcon::TriangleAlert
                } else {
                    LucideIcon::OctagonAlert
                },
                color: if is_obstacle {
                    Color32::from_rgb(0xD9, 0x77, 0x06)
                } else {
                    Color32::from_rgb(0xDC, 0x26, 0x26)
                },
            };
        }

        // 2. Path curvature / maneuver analysis from ego waypoints
        if sc.path_ego.len() >= 2 {
            let near_idx =
                sc.path_ego.iter().position(|p| p[0] * p[0] + p[1] * p[1] >= 4.0).unwrap_or(0);
            let near = sc.path_ego[near_idx];
            let near_ang = near[1].atan2(near[0]);

            let mut max_defl_rad = 0.0_f32;
            let mut man_dist = 15.0_f32;
            for p in &sc.path_ego[(near_idx + 1)..] {
                let dist = (p[0] * p[0] + p[1] * p[1]).sqrt();
                if dist > 28.0 {
                    break;
                }
                let mut diff = p[1].atan2(p[0]) - near_ang;
                while diff > std::f32::consts::PI {
                    diff -= std::f32::consts::TAU;
                }
                while diff < -std::f32::consts::PI {
                    diff += std::f32::consts::TAU;
                }
                if diff.abs() > max_defl_rad.abs() {
                    max_defl_rad = diff;
                    man_dist = dist;
                }
            }

            let defl_deg = max_defl_rad.to_degrees();
            let dist_int = (man_dist.round() as i32).max(2);
            if defl_deg > 18.0 {
                return if man_dist > 7.0 {
                    NavHudBanner {
                        text: format!("In {dist_int} meters, turn left"),
                        distance_text: format!("{dist_int}m"),
                        icon: LucideIcon::CornerUpLeft,
                        color: Color32::from_rgb(0x00, 0xB0, 0xFF),
                    }
                } else {
                    NavHudBanner {
                        text: "Turn left now".to_owned(),
                        distance_text: "Turn".to_owned(),
                        icon: LucideIcon::ArrowUpLeft,
                        color: Color32::from_rgb(0x40, 0xC4, 0xFF),
                    }
                };
            } else if defl_deg < -18.0 {
                return if man_dist > 7.0 {
                    NavHudBanner {
                        text: format!("In {dist_int} meters, turn right"),
                        distance_text: format!("{dist_int}m"),
                        icon: LucideIcon::CornerUpRight,
                        color: Color32::from_rgb(0x00, 0xC8, 0x53),
                    }
                } else {
                    NavHudBanner {
                        text: "Turn right now".to_owned(),
                        distance_text: "Turn".to_owned(),
                        icon: LucideIcon::ArrowUpRight,
                        color: Color32::from_rgb(0x00, 0xE6, 0x76),
                    }
                };
            }

            return NavHudBanner {
                text: "Continue straight on route".to_owned(),
                distance_text: "Straight".to_owned(),
                icon: LucideIcon::ArrowUp,
                color: Color32::from_rgb(0x02, 0x88, 0xD1),
            };
        }
    }

    NavHudBanner {
        text: "Live Autonomous Navigation Active".to_owned(),
        distance_text: "Live".to_owned(),
        icon: LucideIcon::Radio,
        color: Color32::from_rgb(0x00, 0xC8, 0x53),
    }
}

/// Top-Center: `NavigationHudBanner` (`top: 12`, compact pill dead-centered inside viewport).
pub(crate) fn paint_navigation_hud_banner(
    ui: &mut Ui,
    t: &ThemeTokens,
    vp_rect: Rect,
    scene: Option<&LidarSceneFrame>,
) {
    let banner = evaluate_nav_banner(scene);
    let title_galley = ui.painter().layout_no_wrap(
        banner.text.clone(),
        ThemeTokens::font_semibold(13.0),
        t.text_primary,
    );
    let dist_galley = if banner.distance_text.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            banner.distance_text.clone(),
            ThemeTokens::font_semibold(12.0),
            banner.color,
        ))
    };

    let pad_h = 12.0_f32;
    let icon_sz = 24.0_f32;
    let dist_w = dist_galley.as_ref().map_or(0.0, |g| 8.0 + g.size().x);
    let pill_w = pad_h * 2.0 + icon_sz + 10.0 + title_galley.size().x + dist_w;
    let pill_h = 40.0_f32;

    let pill_rect = Rect::from_center_size(
        Pos2::new(vp_rect.center().x, vp_rect.top() + 12.0 + pill_h * 0.5),
        Vec2::new(pill_w, pill_h),
    );
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(pill_rect, CornerRadius::same(Radii::CARD)));
    }
    ui.painter().rect_filled(pill_rect, CornerRadius::same(Radii::CARD), t.bg_surface);
    ui.painter().rect_stroke(
        pill_rect,
        CornerRadius::same(Radii::CARD),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );

    let ic_rect = Rect::from_min_size(
        Pos2::new(pill_rect.left() + pad_h, pill_rect.center().y - icon_sz * 0.5),
        Vec2::splat(icon_sz),
    );
    ui.painter().rect_filled(ic_rect, CornerRadius::same(6), banner.color);
    icon_image(banner.icon, 14.0, Color32::WHITE)
        .paint_at(ui, Rect::from_center_size(ic_rect.center(), Vec2::splat(14.0)));

    let text_x = ic_rect.right() + 10.0;
    let title_w = title_galley.size().x;
    ui.painter().galley(
        Pos2::new(text_x, pill_rect.center().y - title_galley.size().y * 0.5),
        title_galley,
        t.text_primary,
    );

    if let Some(dg) = dist_galley {
        ui.painter().galley(
            Pos2::new(text_x + title_w + 8.0, pill_rect.center().y - dg.size().y * 0.5),
            dg,
            banner.color,
        );
    }
}

/// Top-Right: `_ClassLegend` (`LiDAR Classes` 6 dots + divider + `3D Objects` 7 Autoware counts).
pub(crate) fn paint_class_and_objects_legend(
    ui: &mut Ui,
    t: &ThemeTokens,
    vp_rect: Rect,
    scene: Option<&LidarSceneFrame>,
) {
    let card_w = 146.0_f32;
    let area = Rect::from_min_size(
        Pos2::new(vp_rect.right() - 12.0 - card_w, vp_rect.top() + 12.0),
        Vec2::new(card_w, (vp_rect.height() - 80.0).max(200.0)),
    );

    const LIDAR_CLASSES: [LidarClass; 6] = [
        LidarClass::Unknown,
        LidarClass::Road,
        LidarClass::Vegetation,
        LidarClass::Building,
        LidarClass::Vehicle,
        LidarClass::Person,
    ];
    const AUTOWARE_OBJECTS: [ObjectClass; 7] = [
        ObjectClass::Person,
        ObjectClass::Car,
        ObjectClass::Truck,
        ObjectClass::Bus,
        ObjectClass::Motorcycle,
        ObjectClass::Bicycle,
        ObjectClass::Obstacle,
    ];

    let body_text = if t.mode.is_dark() {
        Color32::from_rgb(0xCB, 0xD5, 0xE1)
    } else {
        Color32::from_rgb(0x47, 0x55, 0x69)
    };

    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.spacing_mut().interact_size = Vec2::ZERO;
        Frame::new()
            .fill(t.bg_surface)
            .stroke(Stroke::new(1.0, t.border_hairline))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 10))
            .shadow(t.card_shadow)
            .show(ui, |ui| {
                ui.set_width(card_w - 24.0);
                ui.spacing_mut().item_spacing.y = 3.0;

                // Section 1: LiDAR Classes
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add(icon_image(LucideIcon::Layers, 13.0, t.text_secondary));
                    ui.label(
                        RichText::new("LiDAR Classes")
                            .font(ThemeTokens::font_semibold(11.0))
                            .color(t.text_primary),
                    );
                });
                ui.add_space(3.0);

                for cls in LIDAR_CLASSES {
                    let col = ThemeTokens::lidar_class_color(cls);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.5, col);
                        ui.label(
                            RichText::new(cls.name())
                                .font(ThemeTokens::font_medium(10.5))
                                .color(body_text),
                        );
                    });
                }

                // Hairline divider
                ui.add_space(4.0);
                let (div_r, _) =
                    ui.allocate_exact_size(Vec2::new(card_w - 24.0, 1.0), Sense::hover());
                ui.painter().rect_filled(div_r, CornerRadius::ZERO, t.border_hairline);
                ui.add_space(4.0);

                // Section 2: 3D Objects
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add(icon_image(LucideIcon::Box, 13.0, t.text_secondary));
                    ui.label(
                        RichText::new("3D Objects")
                            .font(ThemeTokens::font_semibold(11.0))
                            .color(t.text_primary),
                    );
                });
                ui.add_space(2.0);

                for obj_cls in AUTOWARE_OBJECTS {
                    let count = scene.map_or(0usize, |sc| {
                        sc.objects.iter().filter(|o| o.class == obj_cls).count()
                    });
                    let active = count > 0;
                    let col = match obj_cls {
                        ObjectClass::Car => ThemeTokens::lidar_class_color(LidarClass::Vehicle),
                        ObjectClass::Person => ThemeTokens::lidar_class_color(LidarClass::Person),
                        other => ThemeTokens::object_class_color(other),
                    };

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let (sq_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        let fill = Color32::from_rgba_unmultiplied(
                            col.r(),
                            col.g(),
                            col.b(),
                            if active { 90 } else { 30 },
                        );
                        let stroke_c = Color32::from_rgba_unmultiplied(
                            col.r(),
                            col.g(),
                            col.b(),
                            if active { 255 } else { 140 },
                        );
                        ui.painter().rect_filled(sq_r, CornerRadius::same(2), fill);
                        ui.painter().rect_stroke(
                            sq_r,
                            CornerRadius::same(2),
                            Stroke::new(1.2, stroke_c),
                            egui::StrokeKind::Inside,
                        );

                        ui.label(
                            RichText::new(obj_cls.hmi_label())
                                .font(if active {
                                    ThemeTokens::font_semibold(10.5)
                                } else {
                                    egui::FontId::proportional(10.5)
                                })
                                .color(if active { t.text_primary } else { t.text_secondary }),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if active {
                                let badge_bg =
                                    Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 46);
                                Frame::new()
                                    .fill(badge_bg)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(count.to_string())
                                                .font(ThemeTokens::font_semibold(10.0))
                                                .color(col),
                                        );
                                    });
                            } else {
                                let dim = Color32::from_rgba_unmultiplied(
                                    t.text_secondary.r(),
                                    t.text_secondary.g(),
                                    t.text_secondary.b(),
                                    128,
                                );
                                ui.label(
                                    RichText::new("0")
                                        .font(ThemeTokens::font_mono(10.0))
                                        .color(dim),
                                );
                            }
                        });
                    });
                }
            });
    });
}

/// Bottom-Left: Telemetry & Gestures info card (`Waiting for /bev/frame` or frame stats + hint).
pub(crate) fn paint_telemetry_gesture_card(
    ui: &mut Ui,
    t: &ThemeTokens,
    vp_rect: Rect,
    scene: Option<&LidarSceneFrame>,
    show_waypoints: bool,
) {
    let text = match scene {
        None => "Waiting for /bev/frame".to_owned(),
        Some(sc) => {
            let nearest = sc
                .objects
                .iter()
                .map(|o| o.distance_m)
                .filter(|d| d.is_finite() && *d > 0.0)
                .fold(f32::INFINITY, f32::min);
            let obj_summary = if nearest.is_finite() {
                format!("{} objects (nearest {:.1}m)", sc.objects.len(), nearest)
            } else {
                format!("{} objects", sc.objects.len())
            };
            if show_waypoints {
                format!(
                    "Frame {} · {} pts · {} · {} wp\nDrag to orbit · Scroll or pinch to zoom · Double-tap to reset",
                    sc.frame_idx,
                    sc.points.len(),
                    obj_summary,
                    sc.path_ego.len()
                )
            } else {
                format!(
                    "Frame {} · {} pts · {}\nDrag to orbit · Scroll or pinch to zoom · Double-tap to reset",
                    sc.frame_idx,
                    sc.points.len(),
                    obj_summary,
                )
            }
        }
    };
    let text_col =
        if t.mode.is_dark() { t.text_secondary } else { Color32::from_rgb(0x47, 0x55, 0x69) };
    let galley = ui.painter().layout_no_wrap(text, ThemeTokens::font_medium(11.0), text_col);
    let pad_h = 12.0_f32;
    let card_w = (galley.size().x + pad_h * 2.0).min((vp_rect.width() * 0.42).max(160.0));
    let card_h = (galley.size().y + 16.0).max(34.0);

    let card_rect = Rect::from_min_size(
        Pos2::new(vp_rect.left() + 12.0, vp_rect.bottom() - 12.0 - card_h),
        Vec2::new(card_w, card_h),
    );
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(card_rect, CornerRadius::same(8)));
    }
    ui.painter().rect_filled(card_rect, CornerRadius::same(8), t.lidar_panel_bg);
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(card_rect.left() + pad_h, card_rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );
}

/// Bottom-Center: Compact `● Waiting | Voice` capsule dead-centered at `bottom: 12`.
pub(crate) fn paint_bottom_status_capsule(
    ui: &mut Ui,
    t: &ThemeTokens,
    vp_rect: Rect,
    has_frame: bool,
    source_mode: DataSourceMode,
    state: &mut DashboardUiState,
) {
    let dot_col = if has_frame { t.status_ok } else { t.status_warn };
    let status_lbl = if has_frame {
        match source_mode {
            DataSourceMode::LiveVehicle => "Live ROS",
            DataSourceMode::DirectRosbag => "Rosbag Live",
        }
    } else {
        "Waiting"
    };
    let txt_col = if has_frame { t.text_primary } else { t.text_secondary };
    let status_galley =
        ui.painter().layout_no_wrap(status_lbl.to_owned(), ThemeTokens::font_medium(12.0), txt_col);

    let muted = state.lidar_ui.voice_muted;
    let (v_icon, v_lbl, v_fg, v_bg) = if muted {
        (LucideIcon::VolumeX, "Muted", t.lidar_voice_muted_fg, t.lidar_voice_muted_bg)
    } else {
        (LucideIcon::Volume2, "Voice", t.accent_primary, t.lidar_voice_bg)
    };
    let v_txt_col = if muted { v_fg } else { t.text_primary };
    let voice_galley =
        ui.painter().layout_no_wrap(v_lbl.to_owned(), ThemeTokens::font_medium(12.0), v_txt_col);

    let left_w = 10.0 + 6.0 + 8.0 + status_galley.size().x + 10.0;
    let div_w = 9.0;
    let btn_w = 10.0 + 14.0 + 6.0 + voice_galley.size().x + 10.0;
    let cap_w = 4.0 + left_w + div_w + btn_w + 4.0;
    let cap_h = 34.0_f32;

    let cap_rect = Rect::from_center_size(
        Pos2::new(vp_rect.center().x, vp_rect.bottom() - 12.0 - cap_h * 0.5),
        Vec2::new(cap_w, cap_h),
    );
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(cap_rect, CornerRadius::same(10)));
    }
    ui.painter().rect_filled(cap_rect, CornerRadius::same(10), t.bg_surface);
    ui.painter().rect_stroke(
        cap_rect,
        CornerRadius::same(10),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );

    // Status dot + text
    let dot_c = Pos2::new(cap_rect.left() + 4.0 + 10.0 + 3.0, cap_rect.center().y);
    ui.painter().circle_filled(dot_c, 3.0, dot_col);
    ui.painter().galley(
        Pos2::new(dot_c.x + 11.0, cap_rect.center().y - status_galley.size().y * 0.5),
        status_galley,
        txt_col,
    );

    // Vertical divider
    let div_x = cap_rect.left() + 4.0 + left_w + 4.5;
    ui.painter().line_segment(
        [Pos2::new(div_x, cap_rect.center().y - 8.0), Pos2::new(div_x, cap_rect.center().y + 8.0)],
        Stroke::new(1.0, t.border_hairline),
    );

    // Voice / Muted button
    let btn_rect = Rect::from_min_size(
        Pos2::new(cap_rect.left() + 4.0 + left_w + div_w, cap_rect.top() + 4.0),
        Vec2::new(btn_w, cap_h - 8.0),
    );
    let btn_id = ui.make_persistent_id("veptron_lidar_voice_btn");
    let resp = ui.interact(btn_rect, btn_id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(btn_rect, CornerRadius::same(6), v_bg);
    icon_image(v_icon, 14.0, v_fg).paint_at(
        ui,
        Rect::from_center_size(
            Pos2::new(btn_rect.left() + 10.0 + 7.0, btn_rect.center().y),
            Vec2::splat(14.0),
        ),
    );
    ui.painter().galley(
        Pos2::new(btn_rect.left() + 30.0, btn_rect.center().y - voice_galley.size().y * 0.5),
        voice_galley,
        v_txt_col,
    );
    if resp
        .on_hover_text(if muted { "Unmute Navigation Voice" } else { "Mute Navigation Voice" })
        .clicked()
    {
        state.lidar_ui.voice_muted = !state.lidar_ui.voice_muted;
    }
}

/// Bottom-Right: `[BEV | 3D]` POV toggle (BEV left, 3D right) + `Reset POV` button (`bottom: 12, right: 12`).
pub(crate) fn paint_pov_and_reset_controls(
    ui: &mut Ui,
    t: &ThemeTokens,
    vp_rect: Rect,
    state: &mut DashboardUiState,
) {
    let ctrl_h = 34.0_f32;
    let reset_galley = ui.painter().layout_no_wrap(
        "Reset POV".to_owned(),
        ThemeTokens::font_medium(12.0),
        t.text_primary,
    );
    let reset_w = 12.0 + 16.0 + 8.0 + reset_galley.size().x + 12.0;
    let pov_w = 3.0 + 44.0 + 2.0 + 38.0 + 3.0;
    let total_w = pov_w + 8.0 + reset_w;

    let left_x = vp_rect.right() - 12.0 - total_w;
    let top_y = vp_rect.bottom() - 12.0 - ctrl_h;

    // 1. `[BEV | 3D]` container (BEV on LEFT, 3D on RIGHT — exact Flutter order!)
    let pov_rect = Rect::from_min_size(Pos2::new(left_x, top_y), Vec2::new(pov_w, ctrl_h));
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(pov_rect, CornerRadius::same(8)));
    }
    ui.painter().rect_filled(pov_rect, CornerRadius::same(8), t.bg_surface);
    ui.painter().rect_stroke(
        pov_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );

    let active_mode = state.lidar_ui.target_camera.map_or(state.camera.mode, |c| c.mode);
    let buttons = [(LidarPovMode::Bev, 44.0_f32), (LidarPovMode::Chase3d, 38.0_f32)];
    let mut bx = pov_rect.left() + 3.0;
    for (mode, bw) in buttons {
        let is_active = active_mode == mode;
        let br =
            Rect::from_min_size(Pos2::new(bx, pov_rect.top() + 3.0), Vec2::new(bw, ctrl_h - 6.0));
        let bid = ui.make_persistent_id(("veptron_lidar_pov_btn", mode.label()));
        let resp = ui.interact(br, bid, Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if is_active {
            ui.painter().rect_filled(br, CornerRadius::same(6), t.camera_toggle_active_bg);
        } else if resp.hovered() {
            ui.painter().rect_filled(br, CornerRadius::same(6), t.bg_raised);
        }
        let fg = if is_active { Color32::WHITE } else { t.text_secondary };
        let font = if is_active {
            ThemeTokens::font_semibold(12.0)
        } else {
            ThemeTokens::font_medium(12.0)
        };
        let g = ui.painter().layout_no_wrap(mode.label().to_owned(), font, fg);
        ui.painter().galley(br.center() - g.size() * 0.5, g, fg);
        if resp.clicked() {
            state.lidar_ui.target_camera = Some(OrbitCamera::preset(mode));
        }
        bx += bw + 2.0;
    }

    // 2. `Reset POV` button (flush right, exact same 34px height!)
    let reset_rect =
        Rect::from_min_size(Pos2::new(pov_rect.right() + 8.0, top_y), Vec2::new(reset_w, ctrl_h));
    let r_id = ui.make_persistent_id("veptron_lidar_reset_pov_btn");
    let r_resp = ui.interact(reset_rect, r_id, Sense::click());
    if r_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if t.card_shadow != egui::Shadow::NONE {
        ui.painter().add(t.card_shadow.as_shape(reset_rect, CornerRadius::same(8)));
    }
    ui.painter().rect_filled(
        reset_rect,
        CornerRadius::same(8),
        if r_resp.hovered() { t.bg_raised } else { t.bg_surface },
    );
    ui.painter().rect_stroke(
        reset_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, t.border_hairline),
        egui::StrokeKind::Inside,
    );
    icon_image(LucideIcon::Focus, 16.0, t.accent_primary).paint_at(
        ui,
        Rect::from_center_size(
            Pos2::new(reset_rect.left() + 12.0 + 8.0, reset_rect.center().y),
            Vec2::splat(16.0),
        ),
    );
    ui.painter().galley(
        Pos2::new(reset_rect.left() + 36.0, reset_rect.center().y - reset_galley.size().y * 0.5),
        reset_galley,
        t.text_primary,
    );
    if r_resp.on_hover_text("Reset Camera POV").clicked() {
        state.lidar_ui.target_camera = Some(OrbitCamera::preset(state.camera.mode));
    }
}

/// Tailed 3D object floating bubbles matching Flutter `_drawBadge` (`[icon #ID]` + pointer tail).
pub(crate) fn paint_object_bubbles(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    camera: &OrbitCamera,
    scene: &LidarSceneFrame,
) {
    let painter = ui.painter_at(rect);
    let border_col = if t.mode.is_dark() {
        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x8C)
    } else {
        Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x40)
    };

    for obj in &scene.objects {
        let anchor_world = glam::Vec3::new(obj.cx, obj.cy, obj.cz + obj.height * 0.5 + 0.4);
        let Some([ax, ay]) = camera.project_to_viewport(
            anchor_world,
            [rect.left(), rect.top()],
            [rect.width(), rect.height()],
        ) else {
            continue;
        };
        if ax < rect.left() - 40.0
            || ax > rect.right() + 40.0
            || ay < rect.top() - 40.0
            || ay > rect.bottom() + 40.0
        {
            continue;
        }

        let base = match obj.class {
            ObjectClass::Car => ThemeTokens::lidar_class_color(LidarClass::Vehicle),
            ObjectClass::Person => ThemeTokens::lidar_class_color(LidarClass::Person),
            other => ThemeTokens::object_class_color(other),
        };
        let bg = Color32::from_rgba_unmultiplied(
            (f32::from(base.r()) * 0.72).round() as u8,
            (f32::from(base.g()) * 0.72).round() as u8,
            (f32::from(base.b()) * 0.72).round() as u8,
            242,
        );

        let id_str = if obj.distance_m.is_finite() && obj.distance_m > 0.0 {
            format!("#{} · {:.1}m", obj.track_id, obj.distance_m)
        } else {
            format!("#{}", obj.track_id)
        };
        let galley =
            painter.layout_no_wrap(id_str, ThemeTokens::font_semibold(10.5), Color32::WHITE);
        let pad_h = 6.0_f32;
        let pad_v = 3.5_f32;
        let icon_sz = 13.0_f32;
        let gap = 4.0_f32;
        let tail = 5.0_f32;
        let w = pad_h * 2.0 + icon_sz + gap + galley.size().x;
        let h = pad_v * 2.0 + icon_sz.max(galley.size().y);

        let pill_rect =
            Rect::from_min_size(Pos2::new(ax - w * 0.5, ay - tail - h), Vec2::new(w, h));
        painter.rect_filled(pill_rect, CornerRadius::same(8), bg);
        painter.rect_stroke(
            pill_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border_col),
            egui::StrokeKind::Inside,
        );
        // Downward pointer triangle tail
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(ax - 4.0, pill_rect.bottom() - 0.5),
                Pos2::new(ax + 4.0, pill_rect.bottom() - 0.5),
                Pos2::new(ax, ay),
            ],
            bg,
            Stroke::NONE,
        ));

        let obj_icon = match obj.class {
            ObjectClass::Obstacle => LucideIcon::TriangleAlert,
            _ => LucideIcon::Car,
        };
        let ic_rect = Rect::from_center_size(
            Pos2::new(pill_rect.left() + pad_h + icon_sz * 0.5, pill_rect.center().y),
            Vec2::splat(icon_sz),
        );
        icon_image(obj_icon, icon_sz, Color32::WHITE).paint_at(ui, ic_rect);
        painter.galley(
            Pos2::new(
                pill_rect.left() + pad_h + icon_sz + gap,
                pill_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            Color32::WHITE,
        );
    }
}
