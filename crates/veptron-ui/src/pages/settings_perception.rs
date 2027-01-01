//! Right column of `Settings`: Real-Time Perception Engine card styled 100% identically
//! to Flutter's `rosbag_pipeline_section.dart` (Ink neutral ramp, 3-segment profile bar,
//! runtime environment bar, 4px latency budget rail, and diagnostic stage stepper rows).

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
    Vec2,
};
use veptron_core::{AppCommand, PerceptionProfile};

use crate::pages::settings::{hairline_divider, settings_card, SettingsPalette};
use crate::state::{DashboardUiState, DashboardViewData};
use crate::theme::ThemeTokens;

/// Render the Real-Time Perception Engine card in Flutter `RosbagPipelineSection` visual style.
pub(crate) fn show_perception_engine_card(
    ui: &mut Ui,
    p: &SettingsPalette,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let stats = view.scene.as_ref().map(|s| s.stats).unwrap_or_default();
    let is_streaming = stats.fps > 0.1 || stats.point_count > 0;
    let budget_frac = (stats.total_ms / 100.0).clamp(0.0, 1.0);
    let budget_col = if stats.total_ms > 85.0 {
        p.negative
    } else if stats.total_ms > 50.0 {
        p.warning
    } else if is_streaming {
        p.positive
    } else {
        p.accent
    };

    settings_card(ui, p, |ui| {
        // 1. Header + quiet status dot (`_buildStatusIndicator`)
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(
                    RichText::new("Real-time perception engine")
                        .font(ThemeTokens::font_medium(15.0))
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new("100% causal single-pass in-memory · zero disk writes")
                        .font(ThemeTokens::font_regular(12.0))
                        .color(p.text_muted),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let status_txt = if is_streaming {
                        format!("Active · {:.1} Hz", stats.fps)
                    } else {
                        "Idle".to_owned()
                    };
                    let dot_col = if is_streaming { p.positive } else { p.text_muted };
                    ui.label(
                        RichText::new(status_txt)
                            .font(ThemeTokens::font_mono(12.0))
                            .color(p.text_secondary),
                    );
                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                    ui.painter().circle_filled(dr.center(), 3.0, dot_col);
                });
            });
        });

        ui.add_space(16.0);

        // 2. Runtime Profile Segmented Selector (`_buildEngineSelectorRow` style)
        ui.label(
            RichText::new("Runtime profile")
                .font(ThemeTokens::font_medium(12.0))
                .color(p.text_secondary),
        );
        ui.add_space(8.0);
        if profile_segmented_bar(ui, p, &mut state.settings.selected_profile) {
            actions.push(AppCommand::SetPerceptionProfile(state.settings.selected_profile));
        }

        ui.add_space(12.0);

        // 3. Runtime Environment Bar (`_buildEnvironmentBar` style)
        Frame::new()
            .fill(p.surface_subtle)
            .stroke(Stroke::new(1.0, p.hairline))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                    let ep_active =
                        view.perception.yolo_loaded || view.perception.centerpoint_loaded;
                    ui.painter().circle_filled(
                        dr.center(),
                        3.0,
                        if ep_active { p.positive } else { p.accent },
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&view.perception.active_ep)
                            .font(ThemeTokens::font_mono(12.0))
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "RAM {:.0} MB · Stride {}",
                                view.perception.estimated_ram_mb,
                                state.settings.selected_profile.centerpoint_stride()
                            ))
                            .font(ThemeTokens::font_mono(12.0))
                            .color(p.text_muted),
                        );
                    });
                });
            });

        ui.add_space(20.0);

        // 4. Latency Budget Progress Header & 4px Rail (matching Flutter Progress Rail)
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Per-stage latency budget (10 Hz = 100 ms)")
                    .font(ThemeTokens::font_medium(12.0))
                    .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.1} ms / 100.0 ms", stats.total_ms))
                        .font(ThemeTokens::font_mono(12.0))
                        .color(p.text_muted),
                );
            });
        });
        ui.add_space(8.0);
        let (bar_r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
        ui.painter().rect_filled(bar_r, CornerRadius::same(2), p.hairline);
        if budget_frac > 0.0 {
            let fill_r = Rect::from_min_size(
                bar_r.min,
                Vec2::new((bar_r.width() * budget_frac).max(4.0), bar_r.height()),
            );
            ui.painter().rect_filled(fill_r, CornerRadius::same(2), budget_col);
        }

        ui.add_space(16.0);

        // 5. Diagnostic Stage Stepper Box (styled identically to Flutter's 11-phase stepper box)
        let stride = state.settings.selected_profile.centerpoint_stride();
        let stride_sub = format!("Keyframe stride {stride} + SE(2) odom");
        let stages = [
            (
                "01",
                "Causal approx-time sync",
                "±50 ms LiDAR anchor · zero disk",
                is_streaming,
                stats.sync_ms,
                if is_streaming { "Active" } else { "Ready" },
            ),
            (
                "02",
                "YOLO11-seg 2D segmentation",
                "In-memory RGB inference",
                view.perception.yolo_loaded,
                stats.yolo_ms,
                if view.perception.yolo_loaded { "Loaded" } else { "Fallback" },
            ),
            (
                "03",
                "CenterPoint 3D detector",
                stride_sub.as_str(),
                view.perception.centerpoint_loaded,
                stats.centerpoint_ms,
                if view.perception.centerpoint_loaded { "Loaded" } else { "Fallback" },
            ),
            (
                "04",
                "L-shape fusion & 3D tracker",
                "Zhang-2017 + CausalTracker3D",
                is_streaming,
                stats.fusion_ms,
                if is_streaming { "Active" } else { "Ready" },
            ),
            (
                "05",
                "Fast 6-class LiDAR segmentation",
                "Online ground leveler + GPU vertex pack",
                is_streaming,
                stats.lidar_seg_ms,
                if is_streaming { "Active" } else { "Ready" },
            ),
        ];

        Frame::new()
            .fill(p.surface_subtle)
            .stroke(Stroke::new(1.0, p.hairline))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for (idx, (num, title, subtitle, ok, ms, badge)) in stages.iter().enumerate() {
                    show_stage_row(ui, p, num, title, subtitle, *ok, *ms, badge);
                    if idx + 1 < stages.len() {
                        hairline_divider(ui, p);
                    }
                }
            });

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "Points {} · Objects {}",
                    stats.point_count, stats.object_count
                ))
                .font(ThemeTokens::font_mono(12.0))
                .color(p.text_muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Total {:.1} ms ({:.1} Hz)", stats.total_ms, stats.fps))
                        .font(ThemeTokens::font_mono(12.0))
                        .color(p.text_secondary),
                );
            });
        });
    });
}

fn profile_segmented_bar(
    ui: &mut Ui,
    p: &SettingsPalette,
    selected: &mut PerceptionProfile,
) -> bool {
    let mut changed = false;
    let options = [
        (PerceptionProfile::Balanced, "Balanced (Jetson)"),
        (PerceptionProfile::UltraLite, "Ultra-lite"),
        (PerceptionProfile::HighAccuracy, "High accuracy"),
    ];
    Frame::new()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            let seg_w = ((ui.available_width() - 6.0) / 3.0).max(80.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (prof, label) in options {
                    let active = *selected == prof;
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(seg_w, 28.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if active {
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(6),
                            p.accent.gamma_multiply(0.14),
                        );
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(6),
                            Stroke::new(1.0, p.accent.gamma_multiply(0.45)),
                            egui::StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(6), p.surface_raised);
                    }
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        if active {
                            ThemeTokens::font_semibold(12.0)
                        } else {
                            ThemeTokens::font_regular(12.0)
                        },
                        if active { p.accent } else { p.text_secondary },
                    );
                    if resp.clicked() && !active {
                        *selected = prof;
                        changed = true;
                    }
                }
            });
        });
    changed
}

#[allow(clippy::too_many_arguments)]
fn show_stage_row(
    ui: &mut Ui,
    p: &SettingsPalette,
    num: &str,
    title: &str,
    subtitle: &str,
    active: bool,
    ms: f32,
    badge: &str,
) {
    Frame::new().inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            let (dr, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
            let dot_col = if active { p.positive } else { p.text_muted };
            ui.painter().circle_filled(dr.center(), 3.0, dot_col);
            ui.add_space(6.0);
            ui.label(RichText::new(num).font(ThemeTokens::font_mono(11.5)).color(p.text_muted));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new(title).font(ThemeTokens::font_medium(13.0)).color(p.text_primary),
                );
                ui.label(
                    RichText::new(subtitle)
                        .font(ThemeTokens::font_regular(11.5))
                        .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(
                    RichText::new(format!("{ms:.1} ms"))
                        .font(ThemeTokens::font_mono(12.0))
                        .color(p.text_primary),
                );
                let badge_col =
                    if active { p.positive } else { Color32::from_rgb(0x7A, 0x82, 0x96) };
                ui.label(RichText::new(badge).font(ThemeTokens::font_mono(11.5)).color(badge_col));
            });
        });
    });
}
