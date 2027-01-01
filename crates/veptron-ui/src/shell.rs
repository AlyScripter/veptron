//! Top-level VEPTRON Dashboard Shell orchestrating the 84px `SideNavRail`, active page,
//! theme application, bounded telemetry history updates, and About dialog.

use egui::{Align2, Color32, Context, Frame, Margin, RichText, Stroke, Vec2};
use veptron_core::{AppCommand, DataSourceMode, StreamHealth};

use crate::icons::install_icon_loaders;
use crate::nav_rail::show_side_nav_rail;
use crate::pages::{data, kamera, lidar3d, peta, settings};
use crate::state::{ActivePage, DashboardUiState, DashboardViewData};
use crate::theme::{apply_egui_theme, install_fonts, ThemeMode, ThemeTokens};

/// Stateless orchestrator for the 5-page VEPTRON dashboard UI.
#[derive(Debug)]
pub struct DashboardShell {
    applied_theme: Option<ThemeMode>,
}

impl Default for DashboardShell {
    fn default() -> Self {
        Self::new()
    }
}

impl DashboardShell {
    #[must_use]
    pub const fn new() -> Self {
        Self { applied_theme: None }
    }

    /// Install bundled offline fonts and Lucide SVG image loaders once on startup.
    pub fn init(ctx: &Context, initial_theme: ThemeMode) -> Self {
        install_fonts(ctx);
        install_icon_loaders(ctx);
        let tokens = ThemeTokens::for_mode(initial_theme);
        apply_egui_theme(ctx, &tokens);
        Self { applied_theme: Some(initial_theme) }
    }

    /// Render one frame of the VEPTRON dashboard and collect outgoing `AppCommand`s.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut DashboardUiState,
        view: &DashboardViewData,
    ) -> Vec<AppCommand> {
        let ctx = ui.ctx().clone();
        // Re-apply theme tokens only when user switches Light <-> Dark
        if self.applied_theme != Some(state.theme_mode) {
            let tokens = ThemeTokens::for_mode(state.theme_mode);
            apply_egui_theme(&ctx, &tokens);
            self.applied_theme = Some(state.theme_mode);
        }
        let tokens = ThemeTokens::for_mode(state.theme_mode);

        // Clear all visual telemetry & release offscreen GPU resources when stream is stopped/disconnected
        let stream_cleared =
            matches!(view.stream_health, StreamHealth::Disconnected | StreamHealth::Stale)
                || (view.source_mode == DataSourceMode::DirectRosbag && !view.bag.is_playing);

        if stream_cleared {
            if !state.history.is_empty() {
                state.history.clear();
            }
            state.map.last_move_pos = None;
            state.map.vehicle_heading_deg = 189.0;
            state.lidar_ui.smoothed_ego_yaw_rad = 0.0;
            state.camera_ui.reset_stream_stats();
        } else if view.stream_health == StreamHealth::Live {
            // Append latest telemetry snapshot into bounded 600-sample ring buffer
            state.history.record(&view.telemetry);
        }

        // Release GPU camera texture immediately when Kamera page is not visible
        if state.active_page != ActivePage::Kamera && state.rgb_texture.is_some() {
            state.rgb_texture = None;
            state.last_uploaded_rgb_ts = f64::NEG_INFINITY;
        }

        let mut actions = Vec::new();

        // Persistent 84px SideNavRail matching Flutter side_nav_rail.dart 100%
        show_side_nav_rail(
            ui,
            &tokens,
            &mut state.active_page,
            &mut state.theme_mode,
            &mut state.theme_toggle_anim_at,
        );

        // Global keyboard shortcut for 1-action Emergency Stop (`Ctrl+Shift+E`)
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::E)) {
            actions.push(if view.estop_latched {
                AppCommand::ReleaseEmergencyStop
            } else {
                AppCommand::TriggerEmergencyStop
            });
        }

        // Zero-margin CentralPanel so Peta is full-bleed and headers span edge-to-edge
        egui::CentralPanel::default()
            .frame(Frame::new().fill(tokens.bg_canvas).inner_margin(Margin::ZERO))
            .show(ui, |ui| match state.active_page {
                ActivePage::Peta => peta::show_peta_page(ui, &tokens, state, view, &mut actions),
                ActivePage::Kamera => {
                    kamera::show_kamera_page(ui, &tokens, state, view, &mut actions);
                }
                ActivePage::Lidar3d => {
                    lidar3d::show_lidar3d_page(ui, &tokens, state, view, &mut actions);
                }
                ActivePage::Data => data::show_data_page(ui, &tokens, state, view, &mut actions),
                ActivePage::Settings => {
                    settings::show_settings_page(ui, &tokens, state, view, &mut actions);
                }
            });

        if state.show_about_modal {
            show_about_modal(&ctx, &tokens, &mut state.show_about_modal);
        }

        actions
    }
}

fn show_about_modal(ctx: &Context, t: &ThemeTokens, open: &mut bool) {
    let is_light = !t.mode.is_dark();
    let card_bg = if is_light { Color32::WHITE } else { Color32::from_rgb(0x11, 0x14, 0x1C) };
    let surface_raised = if is_light {
        Color32::from_rgb(0xEC, 0xEF, 0xF4)
    } else {
        Color32::from_rgb(0x1A, 0x1E, 0x28)
    };
    let text_primary = if is_light {
        Color32::from_rgb(0x11, 0x18, 0x27)
    } else {
        Color32::from_rgb(0xEE, 0xF0, 0xF5)
    };
    let text_secondary = if is_light {
        Color32::from_rgb(0x4B, 0x55, 0x65)
    } else {
        Color32::from_rgb(0xA3, 0xA9, 0xB8)
    };
    let text_muted = if is_light {
        Color32::from_rgb(0x6B, 0x74, 0x87)
    } else {
        Color32::from_rgb(0x7A, 0x82, 0x96)
    };
    let hairline = if is_light {
        Color32::from_rgba_unmultiplied(0x11, 0x18, 0x27, 0x14)
    } else {
        Color32::from_rgba_unmultiplied(0xEE, 0xF0, 0xF5, 0x14)
    };

    // Dimmed backdrop (click outside to dismiss, matching Flutter Dialog barrierDismissible: true)
    let screen = ctx.viewport_rect();
    egui::Area::new(egui::Id::unique("veptron_about_backdrop"))
        .fixed_pos(screen.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(
                screen,
                egui::CornerRadius::ZERO,
                Color32::from_black_alpha(120),
            );
            if resp.clicked() {
                *open = false;
            }
        });

    egui::Window::new("veptron_about_dialog")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .default_width(420.0)
        .max_width(420.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .frame(
            Frame::new()
                .fill(card_bg)
                .stroke(Stroke::new(1.0, hairline))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(Margin::same(20))
                .shadow(if is_light {
                    egui::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, 0x0F),
                    }
                } else {
                    egui::Shadow::NONE
                }),
        )
        .show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.set_max_width(420.0);
            ui.spacing_mut().interact_size = Vec2::ZERO;

            // Header (`About` + `X` close icon flush right)
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("About")
                        .font(ThemeTokens::font_semibold(16.0))
                        .color(text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (xr, xresp) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                    if xresp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(xr, egui::CornerRadius::same(6), surface_raised);
                    }
                    crate::icons::icon_image(crate::icons::LucideIcon::X, 16.0, text_muted)
                        .paint_at(ui, egui::Rect::from_center_size(xr.center(), Vec2::splat(16.0)));
                    if xresp.clicked() {
                        *open = false;
                    }
                });
            });

            ui.add_space(16.0);
            for (k, v, mono) in [
                ("Application", "VEPTRON", false),
                ("Version", "3.0", true),
                ("Platform", "Native Rust (wgpu)", false),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(k).font(ThemeTokens::font_regular(13.0)).color(text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let font = if mono {
                            ThemeTokens::font_mono(13.0)
                        } else {
                            ThemeTokens::font_medium(13.0)
                        };
                        ui.label(RichText::new(v).font(font).color(text_primary));
                    });
                });
                ui.add_space(8.0);
            }

            ui.add_space(8.0);
            let (d1, _) = ui.allocate_exact_size(Vec2::new(420.0, 1.0), egui::Sense::hover());
            ui.painter().line_segment(
                [egui::Pos2::new(d1.left(), d1.center().y), egui::Pos2::new(d1.right(), d1.center().y)],
                Stroke::new(1.0, hairline),
            );
            ui.add_space(16.0);

            ui.label(
                RichText::new("Connected hardware")
                    .font(ThemeTokens::font_medium(12.0))
                    .color(text_muted),
            );
            ui.add_space(10.0);

            let chip_rows: &[&[(&str, crate::icons::LucideIcon)]] = &[
                &[
                    ("Jetson Xavier NX", crate::icons::LucideIcon::Cpu),
                    ("ZED Camera", crate::icons::LucideIcon::Camera),
                    ("Velodyne LiDAR", crate::icons::LucideIcon::Radar),
                ],
                &[
                    ("Emlid RTK GPS", crate::icons::LucideIcon::Navigation),
                    ("Witmotion IMU", crate::icons::LucideIcon::Gauge),
                ],
            ];
            for (row_idx, row) in chip_rows.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for &(name, icon) in *row {
                        Frame::new()
                            .fill(surface_raised)
                            .stroke(Stroke::new(1.0, hairline))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.add(crate::icons::icon_image(icon, 14.0, text_muted));
                                    ui.label(
                                        RichText::new(name)
                                            .font(ThemeTokens::font_regular(12.0))
                                            .color(text_primary),
                                    );
                                });
                            });
                    }
                });
                if row_idx + 1 < chip_rows.len() {
                    ui.add_space(8.0);
                }
            }

            ui.add_space(16.0);
            let (d2, _) = ui.allocate_exact_size(Vec2::new(420.0, 1.0), egui::Sense::hover());
            ui.painter().line_segment(
                [egui::Pos2::new(d2.left(), d2.center().y), egui::Pos2::new(d2.right(), d2.center().y)],
                Stroke::new(1.0, hairline),
            );
            ui.add_space(16.0);

            ui.label(
                RichText::new("Development")
                    .font(ThemeTokens::font_medium(12.0))
                    .color(text_muted),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "VEPTRON — Vehicle Environment Perception and Telemetry for Real-time Observation and Navigation.",
                )
                .font(ThemeTokens::font_regular(13.0))
                .color(text_secondary),
            );
        });
}
