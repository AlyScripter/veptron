//! Slides 2 & 3 of `DataPage`: `SteeringAngleChart`, `CteChart`, `SpeedChart`, `ImuChart`
//! matching Flutter's `fl_chart` `ChartContainer` cards 100% in Light & Dark modes.

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, Ui, Vec2,
};

use crate::icons::{icon_image, LucideIcon};
use crate::state::{DashboardViewData, TelemetryHistory};
use crate::theme::{Radii, ThemeTokens};

/// Slide 2 (`Steering & CTE Analysis`): `SteeringAngleChart` + `CteChart` side-by-side (`12px` gap).
pub(crate) fn show_steering_cte_slide(
    ui: &mut Ui,
    t: &ThemeTokens,
    history: &TelemetryHistory,
    view: &DashboardViewData,
) {
    let total_w = ui.available_width().max(200.0);
    let avail_h = ui.available_height().max(200.0);
    let half_w = ((total_w - 12.0) * 0.5).max(160.0);

    let steer_val = view.telemetry.steering_angle_deg;
    let steer_dot = if steer_val.abs() < 5.0 {
        Color32::from_rgb(0x16, 0xA3, 0x4A)
    } else if steer_val.abs() < 15.0 {
        Color32::from_rgb(0xD9, 0x77, 0x06)
    } else {
        Color32::from_rgb(0xDC, 0x26, 0x26)
    };
    let steer_line = if t.mode.is_dark() {
        Color32::from_rgb(0x7D, 0xB4, 0xFF)
    } else {
        Color32::from_rgb(0x25, 0x63, 0xEB)
    };

    let cte_val = view.telemetry.cte_m;
    let cte_dot = if cte_val.abs() < 0.2 {
        Color32::from_rgb(0x16, 0xA3, 0x4A)
    } else if cte_val.abs() < 0.5 {
        Color32::from_rgb(0xD9, 0x77, 0x06)
    } else {
        Color32::from_rgb(0xDC, 0x26, 0x26)
    };
    let cte_line = if t.mode.is_dark() {
        Color32::from_rgb(0xF5, 0x9E, 0x0B)
    } else {
        Color32::from_rgb(0xD9, 0x77, 0x06)
    };

    let skip = history.len().saturating_sub(30);
    let steer_pts: Vec<f64> = history.iter().skip(skip).map(|s| s.steering_deg).collect();
    let cte_pts: Vec<f64> = history.iter().skip(skip).map(|s| s.cte_m).collect();

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        chart_container_card(
            ui,
            t,
            Vec2::new(half_w, avail_h),
            ChartCardSpec {
                icon: LucideIcon::CornerUpRight,
                title: "Steering Angle Analysis",
                dot_color: steer_dot,
                trailing_value: format!("{steer_val:.1}°"),
                line_color: steer_line,
                y_min: -30.0,
                y_max: 30.0,
                y_step: 10.0,
                unit_suffix: "°",
                empty_msg: "Waiting for steering data...",
            },
            &steer_pts,
        );
        chart_container_card(
            ui,
            t,
            Vec2::new(half_w, avail_h),
            ChartCardSpec {
                icon: LucideIcon::Crosshair,
                title: "Cross Track Error Analysis",
                dot_color: cte_dot,
                trailing_value: format!("{cte_val:.2} m"),
                line_color: cte_line,
                y_min: -2.0,
                y_max: 2.0,
                y_step: 1.0,
                unit_suffix: "m",
                empty_msg: "Waiting for CTE data...",
            },
            &cte_pts,
        );
    });
}

/// Slide 3 (`Control System Status`): `SpeedChart` + `ImuChart` side-by-side (`12px` gap).
pub(crate) fn show_control_system_slide(
    ui: &mut Ui,
    t: &ThemeTokens,
    history: &TelemetryHistory,
    view: &DashboardViewData,
) {
    let total_w = ui.available_width().max(200.0);
    let avail_h = ui.available_height().max(200.0);
    let half_w = ((total_w - 12.0) * 0.5).max(160.0);

    let spd_val = view.telemetry.speed_kmh;
    let spd_dot = if spd_val < 20.0 {
        Color32::from_rgb(0x16, 0xA3, 0x4A)
    } else if spd_val < 40.0 {
        Color32::from_rgb(0xD9, 0x77, 0x06)
    } else {
        Color32::from_rgb(0xDC, 0x26, 0x26)
    };
    let spd_line = if t.mode.is_dark() {
        Color32::from_rgb(0xA7, 0x8B, 0xFA)
    } else {
        Color32::from_rgb(0x7C, 0x3A, 0xED)
    };

    let yaw_val = view.telemetry.imu.yaw_deg;
    let yaw_line = if t.mode.is_dark() {
        Color32::from_rgb(0x2D, 0xD4, 0xBF)
    } else {
        Color32::from_rgb(0x0D, 0x94, 0x88)
    };

    let skip = history.len().saturating_sub(30);
    let spd_pts: Vec<f64> = history.iter().skip(skip).map(|s| s.speed_kmh).collect();
    let yaw_pts: Vec<f64> = history.iter().skip(skip).map(|s| s.yaw_deg).collect();

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        chart_container_card(
            ui,
            t,
            Vec2::new(half_w, avail_h),
            ChartCardSpec {
                icon: LucideIcon::Gauge,
                title: "Speed Analysis",
                dot_color: spd_dot,
                trailing_value: format!("{spd_val:.1} km/h"),
                line_color: spd_line,
                y_min: 0.0,
                y_max: 60.0,
                y_step: 10.0,
                unit_suffix: "",
                empty_msg: "Waiting for speed data...",
            },
            &spd_pts,
        );
        chart_container_card(
            ui,
            t,
            Vec2::new(half_w, avail_h),
            ChartCardSpec {
                icon: LucideIcon::Compass,
                title: "IMU Yaw Analysis",
                dot_color: yaw_line,
                trailing_value: format!("{yaw_val:.1}°"),
                line_color: yaw_line,
                y_min: -180.0,
                y_max: 180.0,
                y_step: 45.0,
                unit_suffix: "°",
                empty_msg: "Waiting for IMU data...",
            },
            &yaw_pts,
        );
    });
}

struct ChartCardSpec<'a> {
    icon: LucideIcon,
    title: &'a str,
    dot_color: Color32,
    trailing_value: String,
    line_color: Color32,
    y_min: f64,
    y_max: f64,
    y_step: f64,
    unit_suffix: &'a str,
    empty_msg: &'a str,
}

fn chart_container_card(
    ui: &mut Ui,
    t: &ThemeTokens,
    size: Vec2,
    spec: ChartCardSpec<'_>,
    values: &[f64],
) {
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        Frame::new()
            .fill(t.bg_surface)
            .stroke(Stroke::new(1.0, t.border_hairline))
            .corner_radius(CornerRadius::same(Radii::CARD))
            .inner_margin(Margin::same(16))
            .shadow(t.card_shadow)
            .show(ui, |ui| {
                ui.set_min_size(Vec2::new((size.x - 32.0).max(120.0), (size.y - 32.0).max(120.0)));
                ui.set_max_size(Vec2::new((size.x - 32.0).max(120.0), (size.y - 32.0).max(120.0)));

                // Header row (`16px` icon + `8px` + `14px` SemiBold title + right live dot & value)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(icon_image(spec.icon, 16.0, t.text_secondary));
                    ui.label(
                        RichText::new(spec.title)
                            .font(ThemeTokens::font_semibold(14.0))
                            .color(t.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(&spec.trailing_value)
                                .font(ThemeTokens::font_semibold(13.0))
                                .color(t.text_primary),
                        );
                        let (dr, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                        ui.painter().circle_filled(dr.center(), 3.0, spec.dot_color);
                    });
                });

                ui.add_space(12.0);

                let chart_avail = ui.available_size();
                let (chart_rect, resp) = ui.allocate_exact_size(
                    Vec2::new(chart_avail.x.max(100.0), chart_avail.y.max(80.0)),
                    Sense::hover(),
                );
                paint_fl_style_line_chart(ui, t, chart_rect, resp.hover_pos(), &spec, values);
            });
    });
}

fn paint_fl_style_line_chart(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    hover_pos: Option<Pos2>,
    spec: &ChartCardSpec<'_>,
    values: &[f64],
) {
    let painter = ui.painter_at(rect);

    if values.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            spec.empty_msg,
            egui::FontId::proportional(12.0),
            t.text_muted,
        );
        return;
    }

    let left_gutter = 38.0_f32;
    let pad_v = 8.0_f32;
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + left_gutter, rect.top() + pad_v),
        Pos2::new(rect.right() - 6.0, rect.bottom() - pad_v),
    );
    if plot.width() < 20.0 || plot.height() < 20.0 {
        return;
    }

    let grid_col = if t.mode.is_dark() {
        Color32::from_rgb(0x23, 0x2B, 0x3B)
    } else {
        Color32::from_rgb(0xF1, 0xF5, 0xF9)
    };
    let axis_col = t.text_muted;
    let y_span = (spec.y_max - spec.y_min).max(1e-3);

    // Horizontal gridlines & left Y-axis labels
    let mut yv = spec.y_min;
    while yv <= spec.y_max + 1e-4 {
        let frac = ((yv - spec.y_min) / y_span) as f32;
        let py = plot.bottom() - frac * plot.height();
        painter.line_segment(
            [Pos2::new(plot.left(), py), Pos2::new(plot.right(), py)],
            Stroke::new(1.0, grid_col),
        );
        let lbl = if spec.y_step < 1.0 || spec.unit_suffix == "m" {
            format!("{yv:.1}{}", spec.unit_suffix)
        } else {
            format!("{yv:.0}{}", spec.unit_suffix)
        };
        painter.text(
            Pos2::new(plot.left() - 6.0, py),
            Align2::RIGHT_CENTER,
            lbl,
            ThemeTokens::font_medium(10.0),
            axis_col,
        );
        yv += spec.y_step;
    }

    // Build screen-space points
    let denom = (values.len().saturating_sub(1)).max(1) as f32;
    let mut pts = Vec::with_capacity(values.len());
    for (i, &val) in values.iter().enumerate() {
        let x = plot.left() + (i as f32 / denom) * plot.width();
        let clamped = val.clamp(spec.y_min, spec.y_max);
        let frac = ((clamped - spec.y_min) / y_span) as f32;
        let y = plot.bottom() - frac * plot.height();
        pts.push(Pos2::new(x, y));
    }

    // Translucent area fill below curve (`8%` Light / `15%` Dark)
    if pts.len() >= 2 {
        let area_alpha = if t.mode.is_dark() { 38 } else { 20 };
        let fill_col = Color32::from_rgba_unmultiplied(
            spec.line_color.r(),
            spec.line_color.g(),
            spec.line_color.b(),
            area_alpha,
        );
        let mut mesh = egui::Mesh::default();
        for (i, &p) in pts.iter().enumerate() {
            let base = (i * 2) as u32;
            mesh.colored_vertex(p, fill_col);
            mesh.colored_vertex(Pos2::new(p.x, plot.bottom()), fill_col);
            if i + 1 < pts.len() {
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 1, base + 3, base + 2);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(pts.clone(), Stroke::new(2.5, spec.line_color)));
    } else if let Some(&p) = pts.first() {
        painter.circle_filled(p, 3.0, spec.line_color);
    }

    // Interactive hover tooltip matching Flutter `LineTouchTooltipData`
    if let Some(hp) = hover_pos {
        if plot.contains(hp) && !pts.is_empty() {
            let rel = ((hp.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
            let idx = ((rel * denom).round() as usize).min(pts.len() - 1);
            let sp = pts[idx];
            let val = values[idx];
            painter.circle_filled(sp, 4.0, spec.line_color);
            painter.circle_stroke(sp, 4.0, Stroke::new(1.5, Color32::WHITE));

            let tip = format!("{val:.1}{}", spec.unit_suffix);
            let tip_bg = if t.mode.is_dark() {
                Color32::from_rgb(0x1E, 0x29, 0x3B)
            } else {
                Color32::from_rgb(0xF1, 0xF5, 0xF9)
            };
            let tip_fg = if t.mode.is_dark() { Color32::WHITE } else { t.text_primary };
            let g = painter.layout_no_wrap(tip, ThemeTokens::font_semibold(11.5), tip_fg);
            let tr = Rect::from_center_size(
                Pos2::new(
                    sp.x.clamp(plot.left() + 28.0, plot.right() - 28.0),
                    (sp.y - 18.0).max(plot.top() + 12.0),
                ),
                Vec2::new(g.size().x + 14.0, g.size().y + 8.0),
            );
            painter.rect_filled(tr, CornerRadius::same(8), tip_bg);
            painter.rect_stroke(
                tr,
                CornerRadius::same(8),
                Stroke::new(1.0, t.border_strong),
                egui::StrokeKind::Inside,
            );
            painter.galley(tr.center() - g.size() * 0.5, g, tip_fg);
        }
    }
}
