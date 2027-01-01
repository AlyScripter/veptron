//! `Data` page matching Flutter's `DataPage` (`data_page.dart`), `DataPageHeader`
//! (`data_page_header.dart`), `SensorStatusRow` (`sensor_status_row.dart`), and
//! `MetricCard` (`metric_card.dart`) 100% in Light & Dark modes.

use egui::{
    Align, Align2, Area, Color32, CornerRadius, Frame, Id, Layout, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, Ui, Vec2,
};
use veptron_core::{AppCommand, RecordingMode};

use crate::icons::{icon_image, LucideIcon};
use crate::pages::data_charts::{show_control_system_slide, show_steering_cte_slide};
use crate::pages::data_trajectory::show_trajectory_slide;
use crate::pages::peta_widgets::show_weather_time_compact;
use crate::state::{DashboardUiState, DashboardViewData, DataTab};
use crate::theme::{Radii, Spacing, ThemeTokens};

/// Render the `Data` telemetry & recording page with 100% Flutter parity.
pub fn show_data_page(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let page_rect = ui.available_rect_before_wrap();

    // Keyboard slide navigation (Left/Right arrows when no modal open)
    if !state.data_ui.show_rec_settings_modal {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            state.data_tab = next_slide(state.data_tab);
        } else if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            state.data_tab = prev_slide(state.data_tab);
        }
    }

    Frame::new()
        .fill(t.camera_page_bg)
        .inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 12 })
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(
                (page_rect.width() - 32.0).max(200.0),
                (page_rect.height() - 24.0).max(200.0),
            ));

            // 1. Top Bar: `VEPTRON Telemetry` card + `Record` control card (`56px` height)
            show_data_header_row(ui, t, state, view, actions);
            ui.add_space(12.0);

            // 2. `SensorStatusRow`: 5 equal-width `88px` MetricCards (`8px` gap)
            show_sensor_status_row(ui, t, view);
            ui.add_space(12.0);

            // 3. Slide Title + Animated Dot Indicator + `1 / 3` counter
            show_slide_indicator_bar(ui, t, &mut state.data_tab);
            ui.add_space(8.0);

            // 4. Expanded Slide Content (`PageView` 3 slides)
            match state.data_tab {
                DataTab::Trajectory => show_trajectory_slide(ui, t, state, view),
                DataTab::SteeringCte => show_steering_cte_slide(ui, t, &state.history, view),
                DataTab::ControlImu => show_control_system_slide(ui, t, &state.history, view),
            }
        });

    // Global compact `WeatherTimeWidget` top-right (`top: 12, right: 16`)
    show_weather_time_compact(ui, t, page_rect, view, actions);

    // Optional `Recording Settings` dialog modal
    if state.data_ui.show_rec_settings_modal {
        show_recording_settings_modal(ui, t, page_rect, state);
    }
}

fn show_data_header_row(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let is_rec = view.recorder.is_recording;

    let rec_bg = if is_rec {
        if t.mode.is_dark() {
            Color32::from_rgb(0x23, 0x13, 0x16)
        } else {
            Color32::from_rgb(0xFE, 0xF2, 0xF2)
        }
    } else {
        t.bg_surface
    };
    let rec_border = if is_rec {
        if t.mode.is_dark() {
            Color32::from_rgba_unmultiplied(0xEF, 0x44, 0x44, 0x59)
        } else {
            Color32::from_rgb(0xFC, 0xA5, 0xA5)
        }
    } else {
        t.border_hairline
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;

        // Card 1: `VEPTRON Telemetry` (`height: 56px`, identical proportions to LiDAR 3D BEV header)
        Frame::new()
            .fill(t.bg_surface)
            .stroke(Stroke::new(1.0, t.border_hairline))
            .corner_radius(CornerRadius::same(Radii::CARD))
            .inner_margin(Margin::symmetric(16, 8))
            .shadow(t.card_shadow)
            .show(ui, |ui| {
                ui.set_height(40.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add(icon_image(LucideIcon::Activity, 16.0, t.accent_primary));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("VEPTRON Telemetry")
                                .font(ThemeTokens::font_semibold(14.0))
                                .color(t.text_primary),
                        );
                        ui.label(
                            RichText::new("Sensors & Control Data")
                                .size(11.0)
                                .color(t.text_secondary),
                        );
                    });
                });
            });

        // Card 2: `Record` / `Recording` Control Card (`height: 56px`)
        Frame::new()
            .fill(rec_bg)
            .stroke(Stroke::new(1.0, rec_border))
            .corner_radius(CornerRadius::same(Radii::CARD))
            .inner_margin(Margin::symmetric(12, 8))
            .shadow(t.card_shadow)
            .show(ui, |ui| {
                ui.set_height(40.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    // 32×32 Start/Stop record button
                    let (btn_r, btn_resp) =
                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    if btn_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let red = Color32::from_rgb(0xDC, 0x26, 0x26);
                    let btn_bg = if is_rec {
                        red
                    } else if t.mode.is_dark() {
                        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0F)
                    } else {
                        Color32::from_rgb(0xF1, 0xF5, 0xF9)
                    };
                    ui.painter().rect_filled(btn_r, CornerRadius::same(8), btn_bg);
                    let (ic, ic_col) = if is_rec {
                        (LucideIcon::Square, Color32::WHITE)
                    } else {
                        (LucideIcon::Circle, red)
                    };
                    icon_image(ic, 14.0, ic_col)
                        .paint_at(ui, Rect::from_center_size(btn_r.center(), Vec2::splat(14.0)));
                    if btn_resp.clicked() {
                        if is_rec {
                            actions.push(AppCommand::StopCsvRecording);
                        } else {
                            actions.push(AppCommand::StartCsvRecording {
                                mode: state.recorder_mode,
                                rate_hz: state.recorder_rate_hz,
                            });
                        }
                    }

                    // Label + Timer/Mode
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(if is_rec { "Recording" } else { "Record" })
                                .font(ThemeTokens::font_semibold(12.0))
                                .color(if is_rec { red } else { t.text_primary }),
                        );
                        if is_rec {
                            let timer_col = if t.mode.is_dark() {
                                Color32::from_rgb(0xF8, 0x71, 0x71)
                            } else {
                                red
                            };
                            ui.label(
                                RichText::new(format_hhmmss(view.recorder.elapsed_s))
                                    .font(ThemeTokens::font_mono_medium(11.0))
                                    .color(timer_col),
                            );
                        } else {
                            ui.label(
                                RichText::new(mode_label(state.recorder_mode))
                                    .size(11.0)
                                    .color(t.text_secondary),
                            );
                        }
                    });

                    if is_rec {
                        let pts_col = if t.mode.is_dark() {
                            Color32::from_rgb(0xFC, 0xA5, 0xA5)
                        } else {
                            Color32::from_rgb(0xB9, 0x1C, 0x1C)
                        };
                        ui.label(
                            RichText::new(format!("{} pts", view.recorder.rows_written))
                                .font(ThemeTokens::font_mono_medium(11.0))
                                .color(pts_col),
                        );
                    }

                    // 32×32 Settings sliders button
                    let (set_r, set_resp) =
                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    if set_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let set_bg = if t.mode.is_dark() {
                        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0F)
                    } else {
                        Color32::from_rgb(0xF8, 0xFA, 0xFC)
                    };
                    ui.painter().rect_filled(set_r, CornerRadius::same(8), set_bg);
                    ui.painter().rect_stroke(
                        set_r,
                        CornerRadius::same(8),
                        Stroke::new(1.0, t.border_hairline),
                        egui::StrokeKind::Inside,
                    );
                    icon_image(LucideIcon::SlidersHorizontal, 16.0, t.text_secondary)
                        .paint_at(ui, Rect::from_center_size(set_r.center(), Vec2::splat(16.0)));
                    if set_resp.clicked() {
                        state.data_ui.draft_rec_mode = state.recorder_mode;
                        state.data_ui.draft_rec_interval_ms =
                            (1000 / state.recorder_rate_hz.max(1)).clamp(50, 500);
                        state.data_ui.show_rec_settings_modal = true;
                    }
                });
            });
    });
}

fn show_sensor_status_row(ui: &mut Ui, t: &ThemeTokens, view: &DashboardViewData) {
    let tel = &view.telemetry;
    let battery = if tel.battery_pct > 0.0 { tel.battery_pct } else { 85.0 };
    let front_dist = tel.odom.map_or(0.0, |o| (o.x * o.x + o.y * o.y).sqrt());
    let nearest = if tel.nearest_obstacle_m.is_finite() && tel.nearest_obstacle_m > 0.0 {
        tel.nearest_obstacle_m
    } else {
        0.0
    };

    let cards = [
        (LucideIcon::Gauge, "Speed", format!("{:.1}", tel.speed_kmh), "km/h"),
        (LucideIcon::Radar, "Distance", format!("{front_dist:.2}"), "m"),
        (LucideIcon::TriangleAlert, "Nearest", format!("{nearest:.2}"), "m"),
        (LucideIcon::Compass, "IMU Yaw", format!("{:.1}", tel.imu.yaw_deg), "°"),
        (LucideIcon::BatteryCharging, "Battery", format!("{battery:.0}"), "%"),
    ];

    let total_w = ui.available_width().max(200.0);
    let card_w = ((total_w - 8.0 * 4.0) / 5.0).max(110.0);
    let card_h = 88.0_f32;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (icon, label, value, unit) in cards {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::hover());
            if t.card_shadow != egui::Shadow::NONE {
                ui.painter().add(t.card_shadow.as_shape(rect, CornerRadius::same(Radii::CARD)));
            }
            ui.painter().rect_filled(rect, CornerRadius::same(Radii::CARD), t.bg_surface);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(Radii::CARD),
                Stroke::new(1.0, t.border_hairline),
                egui::StrokeKind::Inside,
            );

            // Top row: 16px icon + 8px + 12px Medium label
            let top_y = rect.top() + 20.0;
            icon_image(icon, 16.0, t.text_secondary).paint_at(
                ui,
                Rect::from_center_size(Pos2::new(rect.left() + 20.0, top_y), Vec2::splat(16.0)),
            );
            ui.painter().text(
                Pos2::new(rect.left() + 36.0, top_y),
                Align2::LEFT_CENTER,
                label,
                ThemeTokens::font_medium(12.0),
                t.text_secondary,
            );

            // Bottom row: 22px SemiBold tabular value + 4px + 12px unit
            let bot_y = rect.bottom() - 22.0;
            let val_g = ui.painter().layout_no_wrap(
                value,
                ThemeTokens::font_semibold(22.0),
                t.text_primary,
            );
            let vw = val_g.size().x;
            ui.painter().galley(
                Pos2::new(rect.left() + 12.0, bot_y - val_g.size().y * 0.5),
                val_g,
                t.text_primary,
            );
            ui.painter().text(
                Pos2::new(rect.left() + 12.0 + vw + 4.0, bot_y + 4.0),
                Align2::LEFT_CENTER,
                unit,
                egui::FontId::proportional(12.0),
                t.text_muted,
            );
        }
    });
}

fn show_slide_indicator_bar(ui: &mut Ui, t: &ThemeTokens, tab: &mut DataTab) {
    let (idx, title) = match *tab {
        DataTab::Trajectory => (0usize, "Trajectory Planning"),
        DataTab::SteeringCte => (1usize, "Steering & CTE Analysis"),
        DataTab::ControlImu => (2usize, "Control System Status"),
    };

    let (row_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width().max(200.0), 22.0), Sense::hover());

    // Left: slide title (`14px` SemiBold)
    ui.painter().text(
        Pos2::new(row_rect.left(), row_rect.center().y),
        Align2::LEFT_CENTER,
        title,
        ThemeTokens::font_semibold(14.0),
        t.text_primary,
    );

    // Center: animated clickable dot indicator (`[=== • •]`)
    let tabs = [DataTab::Trajectory, DataTab::SteeringCte, DataTab::ControlImu];
    let inactive_col = if t.mode.is_dark() {
        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x33)
    } else {
        Color32::from_rgb(0xCB, 0xD5, 0xE1)
    };
    let widths: [f32; 3] = std::array::from_fn(|i| {
        let id = ui.make_persistent_id(("veptron_data_dot", i));
        let anim = ui.ctx().animate_bool_with_time(id, i == idx, 0.22);
        6.0 + 14.0 * anim
    });
    let total_dots_w: f32 = widths.iter().sum::<f32>() + 16.0;
    let mut dx = row_rect.center().x - total_dots_w * 0.5;
    for (i, &target_tab) in tabs.iter().enumerate() {
        let w = widths[i];
        let dot_r =
            Rect::from_min_size(Pos2::new(dx, row_rect.center().y - 3.0), Vec2::new(w, 6.0));
        let hit_r = dot_r.expand2(Vec2::new(4.0, 6.0));
        let resp =
            ui.interact(hit_r, ui.make_persistent_id(("veptron_data_dot_hit", i)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(
            dot_r,
            CornerRadius::same(3),
            if i == idx { t.accent_primary } else { inactive_col },
        );
        if resp.clicked() {
            *tab = target_tab;
        }
        dx += w + 8.0;
    }

    // Right: `1 / 3` counter (`12px` Medium tabular)
    ui.painter().text(
        Pos2::new(row_rect.right(), row_rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{} / 3", idx + 1),
        ThemeTokens::font_medium(12.0),
        t.text_secondary,
    );
}

fn show_recording_settings_modal(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &mut DashboardUiState,
) {
    Area::new(Id::unique("veptron_data_rec_backdrop"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .show(ui.ctx(), |ui| {
            let (full, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            ui.painter().rect_filled(
                full,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 128),
            );
        });

    let half_rail = Spacing::RAIL_WIDTH * 0.5;
    Area::new(Id::unique("veptron_data_rec_modal"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::new(half_rail, 0.0))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(Radii::CARD))
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.set_width(360.0);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add(icon_image(LucideIcon::SlidersHorizontal, 16.0, t.text_secondary));
                        ui.label(
                            RichText::new("Recording Settings")
                                .font(ThemeTokens::font_semibold(15.0))
                                .color(t.text_primary),
                        );
                    });
                    ui.add_space(14.0);

                    ui.label(
                        RichText::new("Recording Mode")
                            .font(ThemeTokens::font_medium(12.0))
                            .color(t.text_secondary),
                    );
                    ui.add_space(8.0);

                    let options = [
                        (
                            RecordingMode::Manual,
                            "Manual",
                            "Start and stop recording via button",
                            LucideIcon::Hand,
                        ),
                        (
                            RecordingMode::AutoGoal,
                            "Auto (Goal-based)",
                            "Record when navigating to a destination",
                            LucideIcon::Navigation,
                        ),
                        (
                            RecordingMode::Continuous,
                            "Continuous",
                            "Record while connected to vehicle",
                            LucideIcon::Infinity,
                        ),
                    ];
                    for (mode, title, desc, icon) in options {
                        let selected = state.data_ui.draft_rec_mode == mode;
                        let fill = if selected {
                            Color32::from_rgba_unmultiplied(
                                t.accent_primary.r(),
                                t.accent_primary.g(),
                                t.accent_primary.b(),
                                20,
                            )
                        } else if t.mode.is_dark() {
                            Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x08)
                        } else {
                            Color32::from_rgb(0xF8, 0xFA, 0xFC)
                        };
                        let border = if selected { t.accent_primary } else { t.border_hairline };

                        let (opt_r, opt_resp) =
                            ui.allocate_exact_size(Vec2::new(360.0, 52.0), Sense::click());
                        if opt_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.painter().rect_filled(opt_r, CornerRadius::same(8), fill);
                        ui.painter().rect_stroke(
                            opt_r,
                            CornerRadius::same(8),
                            Stroke::new(1.0, border),
                            egui::StrokeKind::Inside,
                        );
                        icon_image(
                            icon,
                            16.0,
                            if selected { t.accent_primary } else { t.text_secondary },
                        )
                        .paint_at(
                            ui,
                            Rect::from_center_size(
                                Pos2::new(opt_r.left() + 20.0, opt_r.center().y),
                                Vec2::splat(16.0),
                            ),
                        );
                        ui.painter().text(
                            Pos2::new(opt_r.left() + 40.0, opt_r.top() + 18.0),
                            Align2::LEFT_CENTER,
                            title,
                            ThemeTokens::font_semibold(13.0),
                            t.text_primary,
                        );
                        ui.painter().text(
                            Pos2::new(opt_r.left() + 40.0, opt_r.bottom() - 16.0),
                            Align2::LEFT_CENTER,
                            desc,
                            egui::FontId::proportional(11.0),
                            t.text_secondary,
                        );

                        let radio_c = Pos2::new(opt_r.right() - 18.0, opt_r.center().y);
                        ui.painter().circle_stroke(
                            radio_c,
                            7.0,
                            Stroke::new(if selected { 4.0 } else { 1.5 }, border),
                        );

                        if opt_resp.clicked() {
                            state.data_ui.draft_rec_mode = mode;
                        }
                        ui.add_space(6.0);
                    }

                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(12.0);

                    let hz = (1000 / state.data_ui.draft_rec_interval_ms.max(50)).max(1);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Recording Rate")
                                .font(ThemeTokens::font_medium(12.0))
                                .color(t.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{hz} Hz · {} ms",
                                    state.data_ui.draft_rec_interval_ms
                                ))
                                .font(ThemeTokens::font_semibold(12.0))
                                .color(t.text_primary),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    ui.add(
                        egui::Slider::new(&mut state.data_ui.draft_rec_interval_ms, 50..=500)
                            .step_by(50.0)
                            .show_value(false),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Higher rate produces more data points and larger files")
                            .size(11.0)
                            .color(t.text_muted),
                    );

                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let save_bg = if t.mode.is_dark() {
                            Color32::from_rgb(0xF1, 0xF5, 0xF9)
                        } else {
                            Color32::from_rgb(0x25, 0x63, 0xEB)
                        };
                        let save_fg = if t.mode.is_dark() {
                            Color32::from_rgb(0x0C, 0x0F, 0x14)
                        } else {
                            Color32::WHITE
                        };
                        let save_btn = egui::Button::new(
                            RichText::new("Save")
                                .font(ThemeTokens::font_semibold(12.0))
                                .color(save_fg),
                        )
                        .fill(save_bg)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(68.0, 32.0));
                        if ui.add(save_btn).clicked() {
                            state.recorder_mode = state.data_ui.draft_rec_mode;
                            state.recorder_rate_hz =
                                (1000 / state.data_ui.draft_rec_interval_ms.max(50)).clamp(2, 20);
                            state.data_ui.show_rec_settings_modal = false;
                        }

                        let cancel_btn = egui::Button::new(
                            RichText::new("Cancel")
                                .font(ThemeTokens::font_medium(12.0))
                                .color(t.text_secondary),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(64.0, 32.0));
                        if ui.add(cancel_btn).clicked() {
                            state.data_ui.show_rec_settings_modal = false;
                        }
                    });
                });
        });
}

const fn next_slide(tab: DataTab) -> DataTab {
    match tab {
        DataTab::Trajectory => DataTab::SteeringCte,
        DataTab::SteeringCte => DataTab::ControlImu,
        DataTab::ControlImu => DataTab::Trajectory,
    }
}

const fn prev_slide(tab: DataTab) -> DataTab {
    match tab {
        DataTab::Trajectory => DataTab::ControlImu,
        DataTab::SteeringCte => DataTab::Trajectory,
        DataTab::ControlImu => DataTab::SteeringCte,
    }
}

const fn mode_label(mode: RecordingMode) -> &'static str {
    match mode {
        RecordingMode::Manual => "Manual",
        RecordingMode::AutoGoal => "Auto (Goal)",
        RecordingMode::Continuous => "Continuous",
    }
}

fn format_hhmmss(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 { seconds as u64 } else { 0 };
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}
