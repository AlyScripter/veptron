//! Floating HUD overlays inside the `Kamera` viewport matching Flutter's
//! `ZedCameraStreamWidget` and `LocalUvcWidget` (`videostream.dart`).

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Stroke, Ui, UiBuilder, Vec2,
};
use veptron_core::{AppCommand, StreamHealth};

use crate::icons::{icon_image, LucideIcon};
use crate::pages::peta_widgets::paint_arc_spinner;
use crate::state::DashboardUiState;
use crate::theme::{Radii, ThemeTokens};

/// Paint Flutter's centered `No signal` placeholder (`Icons.videocam_off` 48px + `No signal`).
pub(crate) fn paint_no_signal(ui: &mut Ui, t: &ThemeTokens, rect: Rect) {
    let c = rect.center();
    let icon_rect = Rect::from_center_size(Pos2::new(c.x, c.y - 12.0), Vec2::splat(48.0));
    icon_image(LucideIcon::VideoOff, 48.0, t.camera_nosignal_icon).paint_at(ui, icon_rect);
    ui.painter().text(
        Pos2::new(c.x, c.y + 24.0),
        Align2::CENTER_CENTER,
        "No signal",
        ThemeTokens::font_medium(12.0),
        t.camera_nosignal_text,
    );
}

/// Paint Flutter's `ZedCameraStreamWidget` connecting / error dark scrim overlay.
pub(crate) fn paint_ros_status_scrim(
    ui: &mut Ui,
    t: &ThemeTokens,
    rect: Rect,
    is_connecting: bool,
    stream_url: &str,
    state: &mut DashboardUiState,
    actions: &mut Vec<AppCommand>,
) {
    let error_msg = state.camera_ui.ros_error.clone();
    if !is_connecting && error_msg.is_none() {
        return;
    }
    ui.painter().rect_filled(rect, CornerRadius::same(Radii::INNER), t.camera_scrim_bg);

    let box_rect = Rect::from_center_size(rect.center(), Vec2::new(rect.width().min(440.0), 220.0));
    ui.scope_builder(UiBuilder::new().max_rect(box_rect), |ui| {
        ui.vertical_centered(|ui| {
            if is_connecting {
                ui.ctx().request_repaint();
                paint_arc_spinner(ui, Color32::WHITE, 36.0, 3.0);
                ui.add_space(16.0);
                ui.label(
                    RichText::new("Connecting to ZED (ROS)...").size(14.0).color(Color32::WHITE),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(stream_url)
                        .font(ThemeTokens::font_mono(10.0))
                        .color(Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x8A)),
                );
            } else if let Some(msg) = error_msg {
                ui.add(icon_image(LucideIcon::CircleAlert, 48.0, t.camera_dot_offline));
                ui.add_space(16.0);
                ui.label(
                    RichText::new("ZED Stream Error")
                        .font(ThemeTokens::font_semibold(16.0))
                        .color(Color32::WHITE),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(msg)
                        .size(12.0)
                        .color(Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3)),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("URL: {stream_url}"))
                        .font(ThemeTokens::font_mono(10.0))
                        .color(Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x8A)),
                );
                ui.add_space(16.0);
                let retry_btn = egui::Button::image_and_text(
                    icon_image(LucideIcon::RefreshCw, 15.0, Color32::WHITE),
                    RichText::new("Retry")
                        .font(ThemeTokens::font_medium(13.0))
                        .color(Color32::WHITE),
                )
                .fill(t.camera_toggle_active_bg)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(Radii::CONTROL))
                .min_size(Vec2::new(96.0, 34.0));
                if ui.add(retry_btn).clicked() {
                    state.camera_ui.ros_error = None;
                    state.camera_ui.ros_connecting_until =
                        Some(Instant::now() + Duration::from_secs(3));
                    actions.push(AppCommand::ConnectLive {
                        ros_ws_url: state.settings.ros_ws_url.clone(),
                        camera_mjpeg_url: state.settings.camera_mjpeg_url.clone(),
                        use_native_ros1: state.settings.use_native_ros1,
                    });
                }
            }
        });
    });
}

/// Top-left combined status badge inside `ZedCameraStreamWidget`:
/// `[ROS | USB] • dot Live/Connecting/Offline • XX FPS`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_ros_top_left_badge(
    ui: &mut Ui,
    t: &ThemeTokens,
    video_rect: Rect,
    show_source_toggle: bool,
    is_connecting: bool,
    is_live_stream: bool,
    fps: u32,
    state: &mut DashboardUiState,
) {
    let badge_area = Rect::from_min_size(
        Pos2::new(video_rect.left() + 12.0, video_rect.top() + 12.0),
        Vec2::new((video_rect.width() - 24.0).max(160.0), 26.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(badge_area), |ui| {
        ui.spacing_mut().interact_size = Vec2::ZERO;
        Frame::new()
            .fill(t.camera_pill_bg)
            .stroke(Stroke::new(1.0, t.camera_pill_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;

                    if show_source_toggle {
                        if source_toggle_button(ui, t, "ROS", true) {
                            state.camera_ui.use_ros_stream = true;
                        }
                        ui.add_space(4.0);
                        if source_toggle_button(ui, t, "USB", false) {
                            state.camera_ui.use_ros_stream = false;
                            state.camera_ui.usb_error = None;
                            state.camera_ui.refresh_usb_devices();
                            state.camera_ui.usb_initializing_until =
                                Some(Instant::now() + Duration::from_millis(350));
                        }
                        paint_pill_separator(ui, t);
                    }

                    let (dot_color, status_text) = if is_connecting {
                        (t.camera_dot_connecting, "Connecting")
                    } else if is_live_stream {
                        (t.camera_dot_live, "Live")
                    } else {
                        (t.camera_dot_offline, "Offline")
                    };

                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 3.0, dot_color);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(status_text)
                            .font(ThemeTokens::font_medium(11.0))
                            .color(t.camera_pill_fg),
                    );

                    if is_live_stream && fps > 0 {
                        paint_pill_separator(ui, t);
                        ui.label(
                            RichText::new(format!("{fps} FPS"))
                                .font(ThemeTokens::font_mono_medium(11.0))
                                .color(t.camera_fps_green),
                        );
                    }
                });
            });
    });
}

/// Bottom-right host pill inside `ZedCameraStreamWidget` (`127.0.0.1` or Jetson IP).
pub(crate) fn paint_ros_host_pill(ui: &mut Ui, t: &ThemeTokens, video_rect: Rect, host: &str) {
    let pill_w = (host.len() as f32 * 6.5 + 22.0).clamp(64.0, 220.0);
    let area = Rect::from_min_size(
        Pos2::new(video_rect.right() - 12.0 - pill_w, video_rect.bottom() - 12.0 - 24.0),
        Vec2::new(pill_w, 24.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            Frame::new()
                .fill(t.camera_pill_bg)
                .stroke(Stroke::new(1.0, t.camera_pill_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(host)
                            .font(ThemeTokens::font_mono(10.0))
                            .color(t.camera_pill_muted),
                    );
                });
        });
    });
}

/// Complete `LocalUvcWidget` overlay set matching Flutter's `videostream.dart`:
/// Top USB controls bar (`USB icon` + device dropdown + `Left` + `ZED` + refresh),
/// initializing/error scrim, and bottom-right `[ROS | USB]` toggle + status badge.
pub(crate) fn paint_usb_camera_overlays(
    ui: &mut Ui,
    t: &ThemeTokens,
    video_rect: Rect,
    show_source_toggle: bool,
    stream_health: StreamHealth,
    state: &mut DashboardUiState,
) {
    let is_initializing = state.camera_ui.usb_initializing_until.is_some_and(|until| {
        if Instant::now() < until {
            ui.ctx().request_repaint();
            true
        } else {
            false
        }
    });
    if !is_initializing && state.camera_ui.usb_initializing_until.is_some() {
        state.camera_ui.usb_initializing_until = None;
        if state.camera_ui.usb_devices.is_empty() {
            state.camera_ui.usb_error =
                Some("No local UVC camera device detected on this host.".to_owned());
        }
    }

    // 1. Top controls bar (`top: 12, left: 12, right: 12`)
    let bar_rect = Rect::from_min_size(
        Pos2::new(video_rect.left() + 12.0, video_rect.top() + 12.0),
        Vec2::new((video_rect.width() - 24.0).max(220.0), 38.0),
    );
    let mut dropdown_anchor = Pos2::new(bar_rect.left() + 34.0, bar_rect.bottom() + 4.0);
    let mut dropdown_w = (bar_rect.width() - 210.0).max(120.0);

    ui.scope_builder(UiBuilder::new().max_rect(bar_rect), |ui| {
        Frame::new()
            .fill(t.camera_pill_bg)
            .stroke(Stroke::new(1.0, t.camera_pill_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(bar_rect.width() - 20.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add(icon_image(LucideIcon::Usb, 16.0, t.camera_pill_muted));
                    ui.add_space(2.0);

                    // Expanded device selector button
                    let selector_w = (ui.available_width() - 148.0).max(100.0);
                    dropdown_w = selector_w;
                    let selected_label = state
                        .camera_ui
                        .selected_usb_device
                        .as_deref()
                        .and_then(|id| {
                            state
                                .camera_ui
                                .usb_devices
                                .iter()
                                .find(|d| d.id == id)
                                .map(|d| &d.label)
                        })
                        .map_or("Select camera device", String::as_str);
                    let has_sel = state.camera_ui.selected_usb_device.is_some();

                    let (sel_r, sel_resp) =
                        ui.allocate_exact_size(Vec2::new(selector_w, 24.0), Sense::click());
                    dropdown_anchor = Pos2::new(sel_r.left(), bar_rect.bottom() + 4.0);
                    if sel_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().text(
                        Pos2::new(sel_r.left() + 2.0, sel_r.center().y),
                        Align2::LEFT_CENTER,
                        selected_label,
                        egui::FontId::proportional(12.0),
                        if has_sel {
                            Color32::WHITE
                        } else {
                            Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3)
                        },
                    );
                    icon_image(LucideIcon::ChevronDown, 14.0, t.camera_pill_muted).paint_at(
                        ui,
                        Rect::from_center_size(
                            Pos2::new(sel_r.right() - 8.0, sel_r.center().y),
                            Vec2::splat(14.0),
                        ),
                    );
                    if sel_resp.clicked() {
                        state.camera_ui.usb_dropdown_open = !state.camera_ui.usb_dropdown_open;
                    }

                    // `Left` tiny toggle (crop left half for ZED UVC SBS)
                    if tiny_usb_toggle(ui, t, "Left", state.camera_ui.crop_left) {
                        state.camera_ui.crop_left = !state.camera_ui.crop_left;
                    }

                    // `ZED` tiny toggle (auto-pick ZED device)
                    if tiny_usb_toggle(ui, t, "ZED", state.camera_ui.prefer_zed) {
                        state.camera_ui.prefer_zed = !state.camera_ui.prefer_zed;
                        if state.camera_ui.prefer_zed {
                            if let Some(zed_id) = state.camera_ui.pick_zed_device() {
                                state.camera_ui.selected_usb_device = Some(zed_id);
                            }
                        }
                    }

                    // Refresh devices icon button
                    let (ref_r, ref_resp) =
                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    if ref_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(
                            ref_r,
                            CornerRadius::same(6),
                            t.camera_toggle_inactive_bg,
                        );
                    }
                    icon_image(
                        LucideIcon::RefreshCw,
                        16.0,
                        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3),
                    )
                    .paint_at(ui, Rect::from_center_size(ref_r.center(), Vec2::splat(16.0)));
                    if ref_resp.on_hover_text("Refresh devices").clicked() {
                        state.camera_ui.usb_error = None;
                        state.camera_ui.refresh_usb_devices();
                        state.camera_ui.usb_initializing_until =
                            Some(Instant::now() + Duration::from_millis(350));
                    }
                });
            });
    });

    // Optional USB device dropdown list
    if state.camera_ui.usb_dropdown_open {
        let menu_rect = Rect::from_min_size(dropdown_anchor, Vec2::new(dropdown_w, 160.0));
        ui.scope_builder(UiBuilder::new().max_rect(menu_rect), |ui| {
            Frame::new()
                .fill(Color32::from_rgb(0x14, 0x19, 0x22))
                .stroke(Stroke::new(1.0, t.camera_pill_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(dropdown_w - 16.0);
                    if state.camera_ui.usb_devices.is_empty() {
                        ui.label(
                            RichText::new("No USB camera devices found")
                                .size(11.5)
                                .color(t.camera_pill_muted),
                        );
                    } else {
                        let devs = state.camera_ui.usb_devices.clone();
                        for dev in devs {
                            let is_sel =
                                state.camera_ui.selected_usb_device.as_deref() == Some(&dev.id);
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 26.0),
                                Sense::click(),
                            );
                            if resp.hovered() || is_sel {
                                ui.painter().rect_filled(
                                    r,
                                    CornerRadius::same(6),
                                    if is_sel {
                                        t.camera_toggle_active_bg
                                    } else {
                                        t.camera_toggle_inactive_bg
                                    },
                                );
                            }
                            ui.painter().text(
                                Pos2::new(r.left() + 8.0, r.center().y),
                                Align2::LEFT_CENTER,
                                &dev.label,
                                egui::FontId::proportional(12.0),
                                Color32::WHITE,
                            );
                            if resp.clicked() {
                                state.camera_ui.selected_usb_device = Some(dev.id);
                                state.camera_ui.usb_dropdown_open = false;
                            }
                        }
                    }
                });
        });
    }

    // 2. Initializing / Error center scrim (`rgba(10,13,18, 0.80)`)
    let has_error = state.camera_ui.usb_error.is_some();
    if is_initializing || has_error {
        ui.painter().rect_filled(video_rect, CornerRadius::same(Radii::INNER), t.camera_scrim_bg);
        let center_box = Rect::from_center_size(
            video_rect.center(),
            Vec2::new(video_rect.width().min(420.0), 210.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(center_box), |ui| {
            ui.vertical_centered(|ui| {
                if is_initializing {
                    paint_arc_spinner(ui, Color32::WHITE, 36.0, 3.0);
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("Initializing camera...").size(14.0).color(Color32::WHITE),
                    );
                } else if let Some(err) = state.camera_ui.usb_error.clone() {
                    ui.add(icon_image(LucideIcon::CircleAlert, 48.0, t.camera_dot_offline));
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Camera Error")
                            .font(ThemeTokens::font_semibold(16.0))
                            .color(Color32::WHITE),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(err)
                            .size(12.0)
                            .color(Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3)),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let total_w = 240.0;
                        let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
                        ui.add_space(pad);
                        let retry_btn = egui::Button::image_and_text(
                            icon_image(LucideIcon::RefreshCw, 14.0, Color32::WHITE),
                            RichText::new("Retry")
                                .font(ThemeTokens::font_medium(12.5))
                                .color(Color32::WHITE),
                        )
                        .fill(t.camera_toggle_active_bg)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(Radii::CONTROL))
                        .min_size(Vec2::new(88.0, 32.0));
                        if ui.add(retry_btn).clicked() {
                            state.camera_ui.usb_error = None;
                            state.camera_ui.refresh_usb_devices();
                            state.camera_ui.usb_initializing_until =
                                Some(Instant::now() + Duration::from_millis(350));
                        }
                        ui.add_space(10.0);
                        let ref_btn = egui::Button::image_and_text(
                            icon_image(LucideIcon::Usb, 14.0, Color32::WHITE),
                            RichText::new("Refresh devices")
                                .font(ThemeTokens::font_medium(12.5))
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0, t.camera_pill_border))
                        .corner_radius(CornerRadius::same(Radii::CONTROL))
                        .min_size(Vec2::new(136.0, 32.0));
                        if ui.add(ref_btn).clicked() {
                            state.camera_ui.usb_error = None;
                            state.camera_ui.refresh_usb_devices();
                            state.camera_ui.usb_initializing_until =
                                Some(Instant::now() + Duration::from_millis(350));
                        }
                    });
                }
            });
        });
    }

    // 3. Bottom-right `[ROS | USB]` toggle + status badge (`bottom: 12, right: 12`)
    let br_area = Rect::from_min_size(
        Pos2::new(video_rect.right() - 12.0 - 290.0, video_rect.bottom() - 12.0 - 30.0),
        Vec2::new(290.0, 30.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(br_area), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            let short_id = state.camera_ui.selected_usb_device.as_deref().map_or("default", |id| {
                if id.len() > 8 {
                    &id[..8]
                } else {
                    id
                }
            });
            let (dot_color, status_lbl) = if has_error {
                (t.camera_dot_offline, "Offline")
            } else if is_initializing {
                (t.camera_dot_connecting, "Connecting")
            } else if stream_health == StreamHealth::Live {
                (t.camera_dot_live, "Live")
            } else {
                (t.camera_dot_offline, "Offline")
            };

            Frame::new()
                .fill(t.camera_pill_bg)
                .stroke(Stroke::new(1.0, t.camera_pill_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.0, dot_color);
                        ui.label(
                            RichText::new(format!("{status_lbl} • {short_id}"))
                                .font(ThemeTokens::font_mono_medium(11.0))
                                .color(t.camera_pill_fg),
                        );
                    });
                });

            if show_source_toggle {
                Frame::new()
                    .fill(t.camera_pill_bg)
                    .stroke(Stroke::new(1.0, t.camera_pill_border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if source_toggle_button(ui, t, "ROS", false) {
                                state.camera_ui.use_ros_stream = true;
                                state.camera_ui.usb_dropdown_open = false;
                            }
                            let _ = source_toggle_button(ui, t, "USB", true);
                        });
                    });
            }
        });
    });
}

fn source_toggle_button(ui: &mut Ui, t: &ThemeTokens, label: &str, selected: bool) -> bool {
    let font =
        if selected { ThemeTokens::font_semibold(10.0) } else { ThemeTokens::font_medium(10.0) };
    let text_color = if selected { Color32::WHITE } else { t.camera_pill_muted };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, text_color);
    let size = Vec2::new(galley.size().x + 16.0, galley.size().y + 6.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.camera_toggle_active_bg);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.camera_toggle_inactive_bg);
    }
    ui.painter().galley(Pos2::new(rect.left() + 8.0, rect.top() + 3.0), galley, text_color);
    resp.clicked()
}

fn tiny_usb_toggle(ui: &mut Ui, t: &ThemeTokens, label: &str, value: bool) -> bool {
    let font =
        if value { ThemeTokens::font_semibold(11.0) } else { ThemeTokens::font_medium(11.0) };
    let text_color = if value { Color32::WHITE } else { t.camera_pill_muted };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, text_color);
    let size = Vec2::new(galley.size().x + 20.0, galley.size().y + 10.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if value { t.camera_toggle_active_bg } else { t.camera_toggle_inactive_bg };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, t.camera_pill_border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(Pos2::new(rect.left() + 10.0, rect.top() + 5.0), galley, text_color);
    resp.clicked()
}

fn paint_pill_separator(ui: &mut Ui, t: &ThemeTokens) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(17.0, 14.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(r.center().x, r.top() + 1.0), Pos2::new(r.center().x, r.bottom() - 1.0)],
        Stroke::new(1.0, t.camera_pill_sep),
    );
}
