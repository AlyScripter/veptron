//! `Settings` page — 100% visual & functional parity with Flutter's `SettingsPage` +
//! `DataSourceSection` + `RosbagPipelineSection` styling (Ink neutral ramp + single cobalt accent).

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shadow, Stroke, Ui, Vec2,
};
use veptron_core::{AppCommand, DataSourceMode, StreamHealth};

use crate::components::format_mmss;
use crate::icons::{icon_image, LucideIcon};
use crate::pages::settings_perception::show_perception_engine_card;
use crate::state::{DashboardUiState, DashboardViewData};
use crate::theme::ThemeTokens;

/// Exact Flutter Settings Ink Neutral Ramp palette (`settings_page.dart` & `data_source_section.dart`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct SettingsPalette {
    pub page_bg: Color32,
    pub card_bg: Color32,
    pub surface_subtle: Color32,
    pub surface_raised: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub hairline: Color32,
    pub accent: Color32,
    pub primary_btn_bg: Color32,
    pub primary_btn_fg: Color32,
    pub positive: Color32,
    pub negative: Color32,
    pub warning: Color32,
    pub card_shadow: Shadow,
}

impl SettingsPalette {
    #[must_use]
    pub fn from_theme(t: &ThemeTokens) -> Self {
        let is_light = !t.mode.is_dark();
        if is_light {
            Self {
                page_bg: Color32::from_rgb(0xF5, 0xF7, 0xFA),
                card_bg: Color32::WHITE,
                surface_subtle: Color32::from_rgb(0xF5, 0xF7, 0xFA),
                surface_raised: Color32::from_rgb(0xEC, 0xEF, 0xF4),
                text_primary: Color32::from_rgb(0x11, 0x18, 0x27),
                text_secondary: Color32::from_rgb(0x4B, 0x55, 0x65),
                text_muted: Color32::from_rgb(0x6B, 0x74, 0x87),
                hairline: Color32::from_rgba_unmultiplied(0x11, 0x18, 0x27, 0x14),
                accent: Color32::from_rgb(0x25, 0x63, 0xEB),
                primary_btn_bg: Color32::from_rgb(0x25, 0x63, 0xEB),
                primary_btn_fg: Color32::WHITE,
                positive: Color32::from_rgb(0x16, 0xA3, 0x4A),
                negative: Color32::from_rgb(0xDC, 0x26, 0x26),
                warning: Color32::from_rgb(0xD9, 0x77, 0x06),
                card_shadow: Shadow {
                    offset: [0, 1],
                    blur: 2,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x0D),
                },
            }
        } else {
            Self {
                page_bg: Color32::from_rgb(0x0B, 0x0D, 0x14),
                card_bg: Color32::from_rgb(0x11, 0x14, 0x1C),
                surface_subtle: Color32::from_rgb(0x15, 0x19, 0x24),
                surface_raised: Color32::from_rgb(0x1A, 0x1E, 0x28),
                text_primary: Color32::from_rgb(0xEE, 0xF0, 0xF5),
                text_secondary: Color32::from_rgb(0xA3, 0xA9, 0xB8),
                text_muted: Color32::from_rgb(0x7A, 0x82, 0x96),
                hairline: Color32::from_rgba_unmultiplied(0xEE, 0xF0, 0xF5, 0x14),
                accent: Color32::from_rgb(0x60, 0xA5, 0xFA),
                primary_btn_bg: Color32::from_rgb(0xEE, 0xF0, 0xF5),
                primary_btn_fg: Color32::from_rgb(0x0B, 0x0D, 0x14),
                positive: Color32::from_rgb(0x4C, 0xC3, 0x8A),
                negative: Color32::from_rgb(0xE5, 0x48, 0x4D),
                warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
                card_shadow: Shadow::NONE,
            }
        }
    }
}

/// Render the `Settings` page matching Flutter's `settings_page.dart` (`24, 20, 24, 20` canvas,
/// quiet top bar, asymmetric `5:6` two-column layout with `16px` gap).
pub fn show_settings_page(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    // Sync Jetson/Camera IP inputs from persisted URLs once on first open
    if !state.settings.ips_synced_from_urls {
        state.settings.ips_synced_from_urls = true;
        if let Some(ip) = extract_host(&state.settings.ros_ws_url) {
            state.settings.live_jetson_ip = ip;
        }
        if let Some(ip) = extract_host(&state.settings.camera_mjpeg_url) {
            state.settings.live_camera_ip = ip;
        }
    }

    let p = SettingsPalette::from_theme(t);

    Frame::new().fill(p.page_bg).inner_margin(Margin::symmetric(24, 20)).show(ui, |ui| {
        ui.set_min_size(ui.available_size());

        // Header Row: `56px` Settings Title Card (matching `Data` & `LiDAR 3D` headers) + right action pills
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 56.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                Frame::new()
                    .fill(p.card_bg)
                    .stroke(Stroke::new(1.0, p.hairline))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 8))
                    .shadow(p.card_shadow)
                    .show(ui, |ui| {
                        ui.set_height(40.0);
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.add(icon_image(LucideIcon::Settings, 16.0, p.accent));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Settings")
                                        .font(ThemeTokens::font_semibold(14.0))
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new("Vehicle data source and real-time perception")
                                        .size(11.0)
                                        .color(p.text_secondary),
                                );
                            });
                        });
                    });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // `About` pill button (`height: 36`, `padding: 0 12`, `radius: 8`)
                    if top_bar_button(ui, &p, LucideIcon::Info, "About", false).clicked() {
                        state.show_about_modal = true;
                    }

                    // Emergency Stop quick safety button (`height: 36`, `radius: 8`)
                    let e_lbl =
                        if view.estop_latched { "Release E-Stop" } else { "Emergency Stop" };
                    if top_bar_button(ui, &p, LucideIcon::OctagonAlert, e_lbl, view.estop_latched)
                        .clicked()
                    {
                        actions.push(if view.estop_latched {
                            AppCommand::ReleaseEmergencyStop
                        } else {
                            AppCommand::TriggerEmergencyStop
                        });
                    }
                });
            },
        );

        ui.add_space(16.0);

        // Main Content — asymmetric 5:6 proportion (`16px` gap) matching Flutter `Expanded(flex: 5 / 6)`
        let total_w = ui.available_width();
        let avail_h = ui.available_height().max(320.0);
        let gap = 16.0;
        let left_w = ((total_w - gap) * (5.0 / 11.0)).max(310.0);
        let right_w = (total_w - gap - left_w).max(340.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left column (flex 5): DataSourceSection
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    show_data_source_section(ui, &p, state, view, actions);
                },
            );

            // Right column (flex 6): Real-time perception engine (styled like RosbagPipelineSection)
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("veptron_settings_right_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            show_perception_engine_card(ui, &p, state, view, actions);
                        });
                },
            );
        });
    });
}

fn show_data_source_section(
    ui: &mut Ui,
    p: &SettingsPalette,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    settings_card(ui, p, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("veptron_settings_left_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                // 1. Connection status + Reconnect button
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Connection status")
                            .font(ThemeTokens::font_medium(15.0))
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_action_pill(ui, p, LucideIcon::RefreshCw, "Reconnect").clicked() {
                            match state.settings.source_mode {
                                DataSourceMode::LiveVehicle => {
                                    apply_live_urls(state);
                                    actions.push(AppCommand::ConnectLive {
                                        ros_ws_url: state.settings.ros_ws_url.clone(),
                                        camera_mjpeg_url: state.settings.camera_mjpeg_url.clone(),
                                        use_native_ros1: state.settings.use_native_ros1,
                                    });
                                }
                                DataSourceMode::DirectRosbag => {
                                    if !state.settings.bag_path_input.trim().is_empty() {
                                        actions.push(AppCommand::OpenBag {
                                            path: state.settings.bag_path_input.trim().to_owned(),
                                        });
                                        actions.push(AppCommand::BagPlay);
                                    }
                                }
                            }
                        }
                    });
                });

                ui.add_space(12.0);
                show_status_row(ui, p, state.settings.source_mode, view);
                ui.add_space(20.0);

                // 2. Data source mode (2-card selector matching `_buildModeSelector`)
                section_label(ui, p, "Data source mode");
                ui.add_space(8.0);
                show_mode_selector(ui, p, &mut state.settings.source_mode, actions);

                ui.add_space(20.0);
                hairline_divider(ui, p);
                ui.add_space(20.0);

                // 3. Mode-specific settings
                match state.settings.source_mode {
                    DataSourceMode::LiveVehicle => show_live_settings(ui, p, state, view, actions),
                    DataSourceMode::DirectRosbag => {
                        show_rosbag_settings(ui, p, state, view, actions)
                    }
                }
            });
    });
}

fn show_status_row(
    ui: &mut Ui,
    p: &SettingsPalette,
    mode: DataSourceMode,
    view: &DashboardViewData,
) {
    let is_live = mode == DataSourceMode::LiveVehicle;
    let is_connected = view.stream_health == StreamHealth::Live;
    let is_bag_playing = view.bag.is_playing && !view.bag.is_paused;
    let active = if is_live { is_connected } else { is_bag_playing || is_connected };
    let dot_col = if active { p.positive } else { p.warning };

    let title = if is_live { "Live Vehicle" } else { "Rosbag Playback" };
    let subtitle = if !is_live && is_bag_playing {
        "Connected · Streaming"
    } else if active {
        "Connected"
    } else if view.stream_health == StreamHealth::Paused {
        "Paused"
    } else {
        "Disconnected"
    };

    Frame::new()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(dot_r.center(), 4.0, dot_col);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(title)
                            .font(ThemeTokens::font_medium(13.0))
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(subtitle)
                            .font(ThemeTokens::font_regular(12.0))
                            .color(dot_col),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ico = if is_live { LucideIcon::Car } else { LucideIcon::Play };
                    ui.add(icon_image(ico, 16.0, p.text_muted));
                });
            });
        });
}

fn show_mode_selector(
    ui: &mut Ui,
    p: &SettingsPalette,
    mode: &mut DataSourceMode,
    actions: &mut Vec<AppCommand>,
) {
    let w = ((ui.available_width() - 12.0) * 0.5).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if mode_option_card(
            ui,
            p,
            w,
            LucideIcon::Car,
            "Live",
            "Vehicle stream",
            *mode == DataSourceMode::LiveVehicle,
            "veptron_mode_live",
        ) {
            *mode = DataSourceMode::LiveVehicle;
            actions.push(AppCommand::BagStop);
        }
        if mode_option_card(
            ui,
            p,
            w,
            LucideIcon::Play,
            "Rosbag",
            "Direct playback",
            *mode == DataSourceMode::DirectRosbag,
            "veptron_mode_bag",
        ) {
            *mode = DataSourceMode::DirectRosbag;
            actions.push(AppCommand::Disconnect);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn mode_option_card(
    ui: &mut Ui,
    p: &SettingsPalette,
    width: f32,
    icon: LucideIcon,
    title: &str,
    subtitle: &str,
    selected: bool,
    id_salt: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if selected { p.surface_raised } else { p.surface_subtle };
    let border = if selected { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.hairline) };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(rect, CornerRadius::same(8), border, egui::StrokeKind::Inside);

    icon_image(icon, 16.0, if selected { p.accent } else { p.text_muted }).paint_at(
        ui,
        Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0)),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 38.0, rect.top() + 12.0),
        Align2::LEFT_TOP,
        title,
        ThemeTokens::font_medium(13.0),
        p.text_primary,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 38.0, rect.top() + 30.0),
        Align2::LEFT_TOP,
        subtitle,
        ThemeTokens::font_regular(12.0),
        p.text_muted,
    );
    if selected {
        icon_image(LucideIcon::Check, 16.0, p.accent).paint_at(
            ui,
            Rect::from_center_size(
                Pos2::new(rect.right() - 20.0, rect.center().y),
                Vec2::splat(16.0),
            ),
        );
    }
    let _ = id_salt;
    resp.clicked()
}

fn show_live_settings(
    ui: &mut Ui,
    p: &SettingsPalette,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    section_label(ui, p, "Vehicle connection");
    ui.add_space(12.0);

    // Quick IP Presets (`_buildQuickIpPresets`)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        for (label, ip) in [
            ("Laptop · 192.168.1.100", "192.168.1.100"),
            ("VEPTRON Car · 192.168.4.1", "192.168.4.1"),
            ("Local · localhost", "localhost"),
        ] {
            if preset_chip(ui, p, label).clicked() {
                state.settings.live_jetson_ip = ip.to_owned();
                state.settings.live_camera_ip = ip.to_owned();
                apply_live_urls(state);
            }
        }
    });

    ui.add_space(12.0);
    if labeled_ip_input(
        ui,
        p,
        "Jetson IP (ROS Bridge)",
        "192.168.1.101",
        LucideIcon::Cpu,
        &mut state.settings.live_jetson_ip,
    ) {
        apply_live_urls(state);
    }

    ui.add_space(12.0);
    if labeled_ip_input(
        ui,
        p,
        "Camera IP (ZED 2i / Laptop)",
        "192.168.1.100",
        LucideIcon::Camera,
        &mut state.settings.live_camera_ip,
    ) {
        apply_live_urls(state);
    }

    ui.add_space(12.0);
    // Active endpoints preview box (`_buildGeneratedUrlsInfo`)
    let j_ip = state.settings.live_jetson_ip.trim();
    let c_ip = state.settings.live_camera_ip.trim();
    let ros_ep = if j_ip.is_empty() {
        "ws://[jetson-ip]:9090".to_owned()
    } else {
        format!("ws://{j_ip}:9090")
    };
    let cam_ep = if c_ip.is_empty() {
        "http://[camera-ip]:8080/stream?topic=...".to_owned()
    } else {
        format!("http://{c_ip}:8080/stream?topic=/zed2i/...")
    };
    Frame::new()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new("Active endpoints")
                    .font(ThemeTokens::font_medium(12.0))
                    .color(p.text_secondary),
            );
            ui.add_space(8.0);
            endpoint_row(ui, p, "ROS", &ros_ep);
            ui.add_space(4.0);
            endpoint_row(ui, p, "Camera", &cam_ep);
        });

    ui.add_space(12.0);
    option_checkbox_box(
        ui,
        p,
        "Native ROS1 TCPROS transport (Jetson)",
        &mut state.settings.use_native_ros1,
    );

    ui.add_space(16.0);
    let can_save = !j_ip.is_empty() && !c_ip.is_empty();
    if primary_full_width_btn(ui, p, LucideIcon::Wifi, "Save & apply", can_save) {
        apply_live_urls(state);
        actions.push(AppCommand::ConnectLive {
            ros_ws_url: state.settings.ros_ws_url.clone(),
            camera_mjpeg_url: state.settings.camera_mjpeg_url.clone(),
            use_native_ros1: state.settings.use_native_ros1,
        });
    }
    if view.stream_health == StreamHealth::Live {
        ui.add_space(8.0);
        if secondary_full_width_btn(ui, p, LucideIcon::WifiOff, "Disconnect") {
            actions.push(AppCommand::Disconnect);
        }
    }
}

fn show_rosbag_settings(
    ui: &mut Ui,
    p: &SettingsPalette,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    section_label(ui, p, "Rosbag direct playback");
    ui.add_space(12.0);

    // ROS1 .bag file selector header + Browse action
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("ROS1 .bag file")
                .font(ThemeTokens::font_medium(12.0))
                .color(p.text_secondary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let resp = ui.add(
                egui::Button::new(
                    RichText::new("Browse .bag")
                        .font(ThemeTokens::font_medium(12.0))
                        .color(p.accent),
                )
                .frame(false),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                if let Some(path) =
                    rfd::FileDialog::new().add_filter("ROS1 Bag", &["bag"]).pick_file()
                {
                    let path_str = path.display().to_string();
                    state.settings.bag_path_input.clone_from(&path_str);
                    actions.push(AppCommand::OpenBag { path: path_str });
                }
            }
        });
    });

    ui.add_space(8.0);
    // File display box (`height: 40`, `radius: 8`, `surface_subtle`)
    let bag_name = bag_basename(&state.settings.bag_path_input).to_owned();
    let has_bag = !state.settings.bag_path_input.trim().is_empty();
    let (file_rect, file_resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
    if file_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(file_rect, CornerRadius::same(8), p.surface_subtle);
    ui.painter().rect_stroke(
        file_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, p.hairline),
        egui::StrokeKind::Inside,
    );
    icon_image(LucideIcon::FolderOpen, 16.0, p.text_muted).paint_at(
        ui,
        Rect::from_center_size(
            Pos2::new(file_rect.left() + 20.0, file_rect.center().y),
            Vec2::splat(16.0),
        ),
    );
    ui.painter().text(
        Pos2::new(file_rect.left() + 36.0, file_rect.center().y),
        Align2::LEFT_CENTER,
        if has_bag { bag_name.as_str() } else { "Select a .bag file..." },
        ThemeTokens::font_regular(13.0),
        if has_bag { p.text_primary } else { p.text_muted },
    );
    if has_bag {
        ui.painter().text(
            Pos2::new(file_rect.right() - 12.0, file_rect.center().y),
            Align2::RIGHT_CENTER,
            "ready",
            ThemeTokens::font_mono(12.0),
            p.positive,
        );
    }
    if file_resp.clicked() {
        if let Some(path) = rfd::FileDialog::new().add_filter("ROS1 Bag", &["bag"]).pick_file() {
            let path_str = path.display().to_string();
            state.settings.bag_path_input.clone_from(&path_str);
            actions.push(AppCommand::OpenBag { path: path_str });
        }
    }

    ui.add_space(12.0);
    // 2-Column Playback options (`Loop playback` + `Speed`, `height: 40`)
    let half_w = ((ui.available_width() - 12.0) * 0.5).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;

        // Left: Loop playback toggle box
        let (loop_r, loop_resp) = ui.allocate_exact_size(Vec2::new(half_w, 40.0), Sense::click());
        if loop_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let loop_on = state.settings.bag_loop;
        ui.painter().rect_filled(loop_r, CornerRadius::same(8), p.surface_subtle);
        ui.painter().rect_stroke(
            loop_r,
            CornerRadius::same(8),
            Stroke::new(1.0, if loop_on { p.accent.gamma_multiply(0.55) } else { p.hairline }),
            egui::StrokeKind::Inside,
        );
        icon_image(
            if loop_on { LucideIcon::CircleCheck } else { LucideIcon::Square },
            16.0,
            if loop_on { p.accent } else { p.text_muted },
        )
        .paint_at(
            ui,
            Rect::from_center_size(
                Pos2::new(loop_r.left() + 20.0, loop_r.center().y),
                Vec2::splat(16.0),
            ),
        );
        ui.painter().text(
            Pos2::new(loop_r.left() + 36.0, loop_r.center().y),
            Align2::LEFT_CENTER,
            "Loop playback",
            ThemeTokens::font_regular(13.0),
            if loop_on { p.text_primary } else { p.text_secondary },
        );
        if loop_resp.clicked() {
            state.settings.bag_loop = !state.settings.bag_loop;
            actions.push(AppCommand::BagSetLoop(state.settings.bag_loop));
        }

        // Right: Speed selector box (`0.25x, 0.5x, 1.0x, 1.5x, 2.0x`)
        let (spd_r, spd_resp) = ui.allocate_exact_size(Vec2::new(half_w, 40.0), Sense::click());
        if spd_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(spd_r, CornerRadius::same(8), p.surface_subtle);
        ui.painter().rect_stroke(
            spd_r,
            CornerRadius::same(8),
            Stroke::new(1.0, p.hairline),
            egui::StrokeKind::Inside,
        );
        icon_image(LucideIcon::Gauge, 16.0, p.text_muted).paint_at(
            ui,
            Rect::from_center_size(
                Pos2::new(spd_r.left() + 20.0, spd_r.center().y),
                Vec2::splat(16.0),
            ),
        );
        ui.painter().text(
            Pos2::new(spd_r.left() + 36.0, spd_r.center().y),
            Align2::LEFT_CENTER,
            "Speed",
            ThemeTokens::font_regular(12.0),
            p.text_muted,
        );
        let speed_lbl = if (state.settings.bag_speed - 0.25).abs() < 0.05 {
            "0.25x".to_owned()
        } else {
            format!("{:.1}x", state.settings.bag_speed)
        };
        ui.painter().text(
            Pos2::new(spd_r.right() - 28.0, spd_r.center().y),
            Align2::RIGHT_CENTER,
            speed_lbl,
            ThemeTokens::font_mono(13.0),
            p.text_primary,
        );
        icon_image(LucideIcon::ChevronDown, 14.0, p.text_muted).paint_at(
            ui,
            Rect::from_center_size(
                Pos2::new(spd_r.right() - 14.0, spd_r.center().y),
                Vec2::splat(14.0),
            ),
        );
        if spd_resp.clicked() {
            let speeds = [0.25_f64, 0.5, 1.0, 1.5, 2.0];
            let cur_idx = speeds
                .iter()
                .position(|&s| (s - state.settings.bag_speed).abs() < 0.05)
                .unwrap_or(2);
            let next = speeds[(cur_idx + 1) % speeds.len()];
            state.settings.bag_speed = next;
            actions.push(AppCommand::BagSetSpeed(next));
        }
    });

    ui.add_space(12.0);
    // Playback control card (`_buildPlaybackControls`)
    let is_playing = view.bag.is_playing && !view.bag.is_paused;
    Frame::new()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(
            1.0,
            if is_playing { p.positive.gamma_multiply(0.45) } else { p.hairline },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(if is_playing { "Now playing" } else { "Playback control" })
                            .font(ThemeTokens::font_medium(13.0))
                            .color(if is_playing { p.positive } else { p.text_primary }),
                    );
                    let sub = if has_bag {
                        if view.bag.duration_s > 0.1 {
                            format!(
                                "{} · {} / {}",
                                bag_name,
                                format_mmss(view.bag.position_s),
                                format_mmss(view.bag.duration_s)
                            )
                        } else {
                            bag_name.clone()
                        }
                    } else {
                        "Select a .bag file above".to_owned()
                    };
                    ui.label(
                        RichText::new(sub)
                            .font(ThemeTokens::font_regular(12.0))
                            .color(p.text_muted),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if playback_pill_btn(
                        ui,
                        p,
                        LucideIcon::Square,
                        "Stop",
                        false,
                        view.bag.is_playing,
                    ) {
                        actions.push(AppCommand::BagStop);
                    }
                    if playback_pill_btn(
                        ui,
                        p,
                        if is_playing { LucideIcon::Pause } else { LucideIcon::Play },
                        if is_playing { "Pause" } else { "Play" },
                        true,
                        has_bag,
                    ) {
                        if is_playing {
                            actions.push(AppCommand::BagPause);
                        } else {
                            if view.bag.file_path.as_deref()
                                != Some(state.settings.bag_path_input.as_str())
                                && has_bag
                            {
                                actions.push(AppCommand::OpenBag {
                                    path: state.settings.bag_path_input.trim().to_owned(),
                                });
                            }
                            actions.push(AppCommand::BagPlay);
                        }
                    }
                });
            });
        });

    ui.add_space(12.0);
    // Compact rosbag metadata summary (File size · Duration · LiDAR · Camera)
    Frame::new()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            kv_row_mono(ui, p, "File size", &format!("{:.1} MB", view.bag.file_size_mb));
            kv_row_mono(ui, p, "Duration", &format_mmss(view.bag.duration_s));
            kv_row_mono(ui, p, "LiDAR scans", &view.bag.lidar_frames.to_string());
            kv_row_mono(ui, p, "Camera frames", &view.bag.rgb_frames.to_string());
        });

    ui.add_space(12.0);
    ui.label(
        RichText::new(
            "Zero-disk streaming directly in RAM through the real-time perception engine",
        )
        .font(ThemeTokens::font_regular(12.0))
        .color(p.text_muted),
    );

    ui.add_space(12.0);
    if primary_full_width_btn(ui, p, LucideIcon::Play, "Save & apply", has_bag) {
        actions.push(AppCommand::OpenBag { path: state.settings.bag_path_input.trim().to_owned() });
        actions.push(AppCommand::BagSetLoop(state.settings.bag_loop));
        actions.push(AppCommand::BagSetSpeed(state.settings.bag_speed));
        actions.push(AppCommand::BagPlay);
    }
}

pub(crate) fn settings_card(ui: &mut Ui, p: &SettingsPalette, add_contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(20))
        .shadow(p.card_shadow)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
}

pub(crate) fn hairline_divider(ui: &mut Ui, p: &SettingsPalette) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(r.left(), r.center().y), Pos2::new(r.right(), r.center().y)],
        Stroke::new(1.0, p.hairline),
    );
}

fn section_label(ui: &mut Ui, p: &SettingsPalette, text: &str) {
    ui.label(RichText::new(text).font(ThemeTokens::font_medium(12.0)).color(p.text_secondary));
}

fn top_bar_button(
    ui: &mut Ui,
    p: &SettingsPalette,
    icon: LucideIcon,
    label: &str,
    danger_active: bool,
) -> egui::Response {
    let fg = if danger_active { Color32::WHITE } else { p.text_primary };
    let icon_col = if danger_active { Color32::WHITE } else { p.text_secondary };
    let bg = if danger_active { p.negative } else { p.card_bg };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), ThemeTokens::font_medium(13.0), fg);
    let w = 12.0 + 16.0 + 8.0 + galley.size().x + 12.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if p.card_shadow != Shadow::NONE && !danger_active {
        ui.painter().add(p.card_shadow.as_shape(rect, CornerRadius::same(8)));
    }
    let fill = if resp.hovered() && !danger_active { p.surface_raised } else { bg };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    if !danger_active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, p.hairline),
            egui::StrokeKind::Inside,
        );
    }
    icon_image(icon, 16.0, icon_col).paint_at(
        ui,
        Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0)),
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 36.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp
}

fn small_action_pill(
    ui: &mut Ui,
    p: &SettingsPalette,
    icon: LucideIcon,
    label: &str,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        ThemeTokens::font_medium(12.0),
        p.text_primary,
    );
    let w = 10.0 + 14.0 + 6.0 + galley.size().x + 10.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(8),
        if resp.hovered() { p.surface_raised } else { p.surface_subtle },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, p.hairline),
        egui::StrokeKind::Inside,
    );
    icon_image(icon, 14.0, p.text_secondary).paint_at(
        ui,
        Rect::from_center_size(Pos2::new(rect.left() + 17.0, rect.center().y), Vec2::splat(14.0)),
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 30.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );
    resp
}

fn preset_chip(ui: &mut Ui, p: &SettingsPalette, label: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        ThemeTokens::font_regular(12.0),
        p.text_secondary,
    );
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(galley.size().x + 20.0, 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(6),
        if resp.hovered() { p.surface_raised } else { p.surface_subtle },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, p.hairline),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_secondary,
    );
    resp
}

fn labeled_ip_input(
    ui: &mut Ui,
    p: &SettingsPalette,
    label: &str,
    hint: &str,
    icon: LucideIcon,
    value: &mut String,
) -> bool {
    ui.label(RichText::new(label).font(ThemeTokens::font_medium(12.0)).color(p.text_secondary));
    ui.add_space(6.0);
    let mut changed = false;
    Frame::new()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(icon_image(icon, 16.0, p.text_muted));
                ui.add_space(4.0);
                let resp = ui.add_sized(
                    Vec2::new(ui.available_width(), 22.0),
                    egui::TextEdit::singleline(value)
                        .frame(Frame::NONE)
                        .font(ThemeTokens::font_mono(13.0))
                        .text_color(p.text_primary)
                        .hint_text(
                            RichText::new(hint)
                                .font(ThemeTokens::font_mono(13.0))
                                .color(p.text_muted),
                        ),
                );
                changed = resp.changed();
            });
        });
    changed
}

fn endpoint_row(ui: &mut Ui, p: &SettingsPalette, label: &str, url: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(56.0, 16.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(label).font(ThemeTokens::font_regular(12.0)).color(p.text_muted),
                );
            },
        );
        ui.label(RichText::new(url).font(ThemeTokens::font_mono(12.0)).color(p.text_primary));
    });
}

fn option_checkbox_box(ui: &mut Ui, p: &SettingsPalette, label: &str, checked: &mut bool) {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(rect, CornerRadius::same(8), p.surface_subtle);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, if *checked { p.accent.gamma_multiply(0.5) } else { p.hairline }),
        egui::StrokeKind::Inside,
    );
    icon_image(
        if *checked { LucideIcon::CircleCheck } else { LucideIcon::Square },
        16.0,
        if *checked { p.accent } else { p.text_muted },
    )
    .paint_at(
        ui,
        Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0)),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        ThemeTokens::font_regular(13.0),
        if *checked { p.text_primary } else { p.text_secondary },
    );
    if resp.clicked() {
        *checked = !*checked;
    }
}

fn playback_pill_btn(
    ui: &mut Ui,
    p: &SettingsPalette,
    icon: LucideIcon,
    label: &str,
    is_primary: bool,
    enabled: bool,
) -> bool {
    let bg = if !enabled {
        p.surface_raised
    } else if is_primary {
        p.primary_btn_bg
    } else {
        p.card_bg
    };
    let fg = if !enabled {
        p.text_muted
    } else if is_primary {
        p.primary_btn_fg
    } else {
        p.text_primary
    };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), ThemeTokens::font_medium(13.0), fg);
    let w = 12.0 + 14.0 + 6.0 + galley.size().x + 12.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    if !is_primary {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, p.hairline),
            egui::StrokeKind::Inside,
        );
    }
    icon_image(icon, 14.0, fg).paint_at(
        ui,
        Rect::from_center_size(Pos2::new(rect.left() + 19.0, rect.center().y), Vec2::splat(14.0)),
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 32.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    enabled && resp.clicked()
}

fn primary_full_width_btn(
    ui: &mut Ui,
    p: &SettingsPalette,
    icon: LucideIcon,
    label: &str,
    enabled: bool,
) -> bool {
    let bg = if enabled { p.primary_btn_bg } else { p.surface_raised };
    let fg = if enabled { p.primary_btn_fg } else { p.text_muted };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), ThemeTokens::font_medium(13.0), fg);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    let total_inner = 16.0 + 8.0 + galley.size().x;
    let start_x = rect.center().x - total_inner * 0.5;
    icon_image(icon, 16.0, fg).paint_at(
        ui,
        Rect::from_center_size(Pos2::new(start_x + 8.0, rect.center().y), Vec2::splat(16.0)),
    );
    ui.painter().galley(
        Pos2::new(start_x + 24.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    enabled && resp.clicked()
}

fn secondary_full_width_btn(
    ui: &mut Ui,
    p: &SettingsPalette,
    icon: LucideIcon,
    label: &str,
) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        ThemeTokens::font_medium(13.0),
        p.text_primary,
    );
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(8),
        if resp.hovered() { p.surface_raised } else { p.surface_subtle },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, p.hairline),
        egui::StrokeKind::Inside,
    );
    let total_inner = 14.0 + 8.0 + galley.size().x;
    let start_x = rect.center().x - total_inner * 0.5;
    icon_image(icon, 14.0, p.text_secondary).paint_at(
        ui,
        Rect::from_center_size(Pos2::new(start_x + 7.0, rect.center().y), Vec2::splat(14.0)),
    );
    ui.painter().galley(
        Pos2::new(start_x + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );
    resp.clicked()
}

fn kv_row_mono(ui: &mut Ui, p: &SettingsPalette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(ThemeTokens::font_regular(12.0)).color(p.text_muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).font(ThemeTokens::font_mono(12.0)).color(p.text_primary));
        });
    });
}

fn apply_live_urls(state: &mut DashboardUiState) {
    let j = state.settings.live_jetson_ip.trim();
    if !j.is_empty() {
        state.settings.ros_ws_url = format!("ws://{j}:9090");
    }
    let c = state.settings.live_camera_ip.trim();
    if !c.is_empty() {
        state.settings.camera_mjpeg_url =
            format!("http://{c}:8080/stream?topic=/zed2i/zed_node/left/image_rect_color");
    }
}

fn extract_host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("ws://")
        .or_else(|| url.strip_prefix("wss://"))
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("https://"))?;
    let host_port = rest.split('/').next()?;
    let host = host_port.split(':').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_owned())
    }
}

fn bag_basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
