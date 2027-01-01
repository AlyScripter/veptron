//! `Kamera` page matching Flutter's `CameraPage` (`camera_page.dart`),
//! `ZedCameraStreamWidget` (`zed_camera_stream_widget.dart`), `LocalUvcWidget`
//! (`videostream.dart`), and `dashboard_layout.dart` overlays 100% in Light & Dark modes.

use std::time::Instant;

use egui::{
    Color32, ColorImage, CornerRadius, Frame, Image, Margin, Pos2, Rect, RichText, Sense, Stroke,
    TextureOptions, Ui, Vec2,
};
use veptron_core::{AppCommand, DataSourceMode, StreamHealth};

use crate::icons::{icon_image, LucideIcon};
use crate::pages::kamera_overlays::{
    paint_no_signal, paint_ros_host_pill, paint_ros_status_scrim, paint_ros_top_left_badge,
    paint_usb_camera_overlays,
};
use crate::pages::peta_widgets::{
    show_bottom_destination_pill, show_peta_modals, show_weather_time_compact,
};
use crate::state::{DashboardUiState, DashboardViewData};
use crate::theme::{Radii, ThemeTokens};

/// Render the `Kamera` page (RGB Camera header card + expanded framed viewport +
/// compact `WeatherTimeWidget` top-right + clickable bottom-left Destination Pill).
pub fn show_kamera_page(
    ui: &mut Ui,
    t: &ThemeTokens,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let page_rect = ui.available_rect_before_wrap();

    // Selective GPU texture upload: only upload RGB bytes while Kamera page is active
    // and the incoming frame timestamp changed (Jetson rule 4.3).
    upload_rgb_texture_if_fresh(ui, state, view);

    // Outer page container matching `camera_page.dart` (`pageBg`, padding `16, 12, 16, 12`)
    Frame::new()
        .fill(t.camera_page_bg)
        .inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 12 })
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(
                (page_rect.width() - 32.0).max(200.0),
                (page_rect.height() - 24.0).max(200.0),
            ));

            // ── TOP BAR (`RGB Camera` 56px pill card, 12px bottom margin) ──────────
            show_camera_header_pill(ui, t, view.source_mode);
            ui.add_space(12.0);

            // ── CAMERA FRAME (Expanded, 4px outer padding -> 12px/8px nested radii) ─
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
                    let (video_rect, _) = ui.allocate_exact_size(vp_size, Sense::hover());

                    // Rounded dark cinema viewport (`#0A0D12`, radius 8px)
                    ui.painter().rect_filled(
                        video_rect,
                        CornerRadius::same(Radii::INNER),
                        t.camera_canvas_bg,
                    );

                    let is_live_mode = view.source_mode == DataSourceMode::LiveVehicle;
                    if !is_live_mode || state.camera_ui.use_ros_stream {
                        show_ros_camera_viewport(
                            ui,
                            t,
                            video_rect,
                            is_live_mode,
                            state,
                            view,
                            actions,
                        );
                    } else {
                        show_usb_camera_viewport(ui, t, video_rect, is_live_mode, state, view);
                    }
                });
        });

    // Global `dashboard_layout.dart` overlays visible on CameraPage:
    // 1) Compact `WeatherTimeWidget` at top-right (`top: 12, right: 16`, height `38px`)
    show_weather_time_compact(ui, t, page_rect, view, actions);
    // 2) Theme-aware Bottom-Left Route Info Pill (clicking navigates back to Peta)
    show_bottom_destination_pill(ui, t, page_rect, state, actions);
    // 3) Cancel confirmation modal if operator taps red `X` on the route pill
    show_peta_modals(ui, t, page_rect, state, view, actions);
}

fn show_camera_header_pill(ui: &mut Ui, t: &ThemeTokens, source_mode: DataSourceMode) {
    let subtitle = match source_mode {
        DataSourceMode::DirectRosbag => "Rosbag RGB Playback",
        DataSourceMode::LiveVehicle => "Camera Vision",
    };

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
                    ui.add(icon_image(LucideIcon::Camera, 16.0, t.accent_primary));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("RGB Camera")
                                .font(ThemeTokens::font_semibold(14.0))
                                .color(t.text_primary),
                        );
                        ui.label(RichText::new(subtitle).size(11.0).color(t.text_secondary));
                    });
                });
            });
    });
}

fn upload_rgb_texture_if_fresh(ui: &Ui, state: &mut DashboardUiState, view: &DashboardViewData) {
    let stream_active =
        !matches!(view.stream_health, StreamHealth::Stale | StreamHealth::Disconnected);
    if !stream_active && view.rgb.is_none() {
        state.camera_ui.reset_stream_stats();
        return;
    }

    let stream_inactive =
        matches!(view.stream_health, StreamHealth::Stale | StreamHealth::Disconnected);
    if stream_inactive || view.rgb.is_none() {
        if state.rgb_texture.is_some() {
            state.rgb_texture = None;
            state.last_uploaded_rgb_ts = f64::NEG_INFINITY;
        }
        if stream_inactive {
            state.camera_ui.reset_stream_stats();
        }
        return;
    }

    if let Some(ref rgb) = view.rgb {
        if (rgb.timestamp_s - state.last_uploaded_rgb_ts).abs() > 1e-6
            && rgb.width > 0
            && rgb.height > 0
            && rgb.rgb8.len() == (rgb.width as usize).saturating_mul(rgb.height as usize) * 3
        {
            let img = ColorImage::from_rgb([rgb.width as usize, rgb.height as usize], &rgb.rgb8);
            match state.rgb_texture.as_mut() {
                Some(tex) => tex.set(img, TextureOptions::LINEAR),
                None => {
                    state.rgb_texture = Some(ui.ctx().load_texture(
                        "veptron_camera_rgb",
                        img,
                        TextureOptions::LINEAR,
                    ));
                }
            }
            state.last_uploaded_rgb_ts = rgb.timestamp_s;
            state.camera_ui.note_frame_received();
        }
    }
}

fn show_ros_camera_viewport(
    ui: &mut Ui,
    t: &ThemeTokens,
    video_rect: Rect,
    show_source_toggle: bool,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let stream_active =
        !matches!(view.stream_health, StreamHealth::Stale | StreamHealth::Disconnected);
    let has_video = stream_active && state.rgb_texture.is_some() && view.rgb.is_some();

    let is_connecting = !has_video
        && state.camera_ui.ros_connecting_until.is_some_and(|until| {
            if Instant::now() < until {
                ui.ctx().request_repaint();
                true
            } else {
                false
            }
        });
    if !is_connecting && state.camera_ui.ros_connecting_until.is_some() {
        state.camera_ui.ros_connecting_until = None;
    }

    // 1. Video frame (`BoxFit.cover` + 8px rounded clip + smooth fade-in) or `No signal`
    if let (true, Some(tex), Some(rgb)) = (stream_active, &state.rgb_texture, &view.rgb) {
        let fade_alpha = compute_fade_alpha(ui, state.camera_ui.video_fade_started_at);
        let uv = compute_cover_uv(rgb.width as f32, rgb.height as f32, video_rect, false);
        Image::from_texture((tex.id(), video_rect.size()))
            .uv(uv)
            .corner_radius(CornerRadius::same(Radii::INNER))
            .tint(Color32::from_white_alpha(fade_alpha))
            .paint_at(ui, video_rect);

        if state.show_yolo_2d_overlay {
            if let Some(ref sc) = view.scene {
                paint_2d_detection_boxes_cover(
                    ui,
                    t,
                    video_rect,
                    uv,
                    rgb.width as f32,
                    rgb.height as f32,
                    sc,
                );
            }
        }
    } else {
        paint_no_signal(ui, t, video_rect);
    }

    let stream_url = match view.source_mode {
        DataSourceMode::DirectRosbag => {
            "http://127.0.0.1:8080/stream?topic=/zed2i/zed_node/left/image_rect_color&type=mjpeg"
                .to_owned()
        }
        DataSourceMode::LiveVehicle => state.settings.camera_mjpeg_url.clone(),
    };
    let host = extract_url_host(&stream_url).to_owned();

    // 2. Connecting / Error dark scrim overlay
    paint_ros_status_scrim(ui, t, video_rect, is_connecting, &stream_url, state, actions);

    // 3. Top-Left combined status badge: [ROS | USB] • dot Live • XX FPS
    paint_ros_top_left_badge(
        ui,
        t,
        video_rect,
        show_source_toggle,
        is_connecting,
        has_video,
        state.camera_ui.fps,
        state,
    );

    // 4. Bottom-right host pill (`127.0.0.1` or Jetson IP)
    paint_ros_host_pill(ui, t, video_rect, &host);
}

fn show_usb_camera_viewport(
    ui: &mut Ui,
    t: &ThemeTokens,
    video_rect: Rect,
    show_source_toggle: bool,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
) {
    let stream_active =
        !matches!(view.stream_health, StreamHealth::Stale | StreamHealth::Disconnected);
    let has_usb_dev = !state.camera_ui.usb_devices.is_empty();

    if let (true, true, Some(tex), Some(rgb)) =
        (has_usb_dev, stream_active, &state.rgb_texture, &view.rgb)
    {
        let uv = compute_cover_uv(
            rgb.width as f32,
            rgb.height as f32,
            video_rect,
            state.camera_ui.crop_left,
        );
        Image::from_texture((tex.id(), video_rect.size()))
            .uv(uv)
            .corner_radius(CornerRadius::same(Radii::INNER))
            .paint_at(ui, video_rect);
    } else {
        paint_no_signal(ui, t, video_rect);
    }

    paint_usb_camera_overlays(ui, t, video_rect, show_source_toggle, view.stream_health, state);
}

/// Compute normalized UV rectangle for Flutter-accurate `BoxFit.cover` (and optional left-50% ZED SBS crop).
fn compute_cover_uv(src_w: f32, src_h: f32, dst: Rect, crop_left_half: bool) -> Rect {
    let u_limit = if crop_left_half { 0.5 } else { 1.0 };
    let eff_w = (src_w * u_limit).max(1.0);
    let eff_h = src_h.max(1.0);
    let src_aspect = eff_w / eff_h;
    let dst_aspect = (dst.width() / dst.height().max(1.0)).max(0.05);

    if src_aspect > dst_aspect {
        let visible_u = u_limit * (dst_aspect / src_aspect);
        let u_pad = (u_limit - visible_u) * 0.5;
        Rect::from_min_max(Pos2::new(u_pad, 0.0), Pos2::new(u_limit - u_pad, 1.0))
    } else {
        let visible_v = src_aspect / dst_aspect;
        let v_pad = (1.0 - visible_v) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, v_pad), Pos2::new(u_limit, 1.0 - v_pad))
    }
}

fn compute_fade_alpha(ui: &Ui, started_at: Option<Instant>) -> u8 {
    let Some(t0) = started_at else {
        return 255;
    };
    let frac = (t0.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0);
    if frac < 1.0 {
        ui.ctx().request_repaint();
    }
    let ease = 1.0 - (1.0 - frac).powi(3);
    (ease * 255.0).round() as u8
}

/// Parse the host segment from an HTTP stream URL (`Uri.parse(url).host` parity).
fn extract_url_host(url: &str) -> &str {
    let trimmed = url.trim();
    let without_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let authority = without_scheme.split('/').next().unwrap_or(without_scheme);
    let host = authority.split(':').next().unwrap_or(authority);
    if host.is_empty() || host == "localhost" {
        "127.0.0.1"
    } else {
        host
    }
}

fn paint_2d_detection_boxes_cover(
    ui: &Ui,
    t: &ThemeTokens,
    draw_rect: Rect,
    uv: Rect,
    src_w: f32,
    src_h: f32,
    scene: &veptron_core::LidarSceneFrame,
) {
    if src_w < 1.0 || src_h < 1.0 || uv.width() <= 1e-4 || uv.height() <= 1e-4 {
        return;
    }
    let painter = ui.painter_at(draw_rect);
    let map_pt = |px: f32, py: f32| -> Pos2 {
        let u = px / src_w;
        let v = py / src_h;
        Pos2::new(
            draw_rect.left() + ((u - uv.min.x) / uv.width()) * draw_rect.width(),
            draw_rect.top() + ((v - uv.min.y) / uv.height()) * draw_rect.height(),
        )
    };

    for obj in &scene.objects {
        let [x1, y1, x2, y2] = obj.bbox2d;
        if x2 <= x1 + 2.0 || y2 <= y1 + 2.0 {
            continue;
        }
        let b = Rect::from_min_max(map_pt(x1, y1), map_pt(x2, y2));
        if !b.intersects(draw_rect) {
            continue;
        }
        let color = ThemeTokens::object_class_color(obj.class);
        painter.rect_stroke(
            b,
            CornerRadius::same(Radii::TAG),
            Stroke::new(2.0, color),
            egui::StrokeKind::Inside,
        );

        let tag = format!("{} #{} · {:.1} m", obj.class.hmi_label(), obj.track_id, obj.distance_m);
        let galley = painter.layout_no_wrap(tag, ThemeTokens::font_mono(11.0), Color32::WHITE);
        let tag_rect = Rect::from_min_size(
            Pos2::new(b.left(), (b.top() - galley.size().y - 6.0).max(draw_rect.top())),
            Vec2::new(galley.size().x + 10.0, galley.size().y + 4.0),
        );
        painter.rect_filled(tag_rect, CornerRadius::same(4), color);
        painter.galley(
            Pos2::new(tag_rect.left() + 5.0, tag_rect.top() + 2.0),
            galley,
            t.text_primary,
        );
    }
}
