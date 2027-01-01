//! Reusable VEPTRON HMI components governed strictly by the unslop design system.

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, Sense, Stroke, Ui,
    Vec2,
};
use veptron_core::{AppCommand, DataSourceMode, StreamHealth};

use crate::icons::{icon_image, LucideIcon};
use crate::state::{BagUiStatus, DashboardViewData};
use crate::theme::{Radii, Spacing, ThemeTokens};

/// Button visual hierarchy (quiet chrome; accent reserved for primary actions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Optional subtle status tone for metric cards and indicators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Ok,
    Warn,
    Danger,
}

/// Standard VEPTRON surface card (`12px` radius, `1px` hairline, `20px` padding, zero glow).
pub fn vep_card<R>(ui: &mut Ui, t: &ThemeTokens, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CARD))
        .inner_margin(Margin::same(Spacing::S20 as i8))
        .shadow(t.card_shadow)
        .show(ui, add_contents)
        .inner
}

/// Nested viewport frame (`12px` outer card -> `4px` padding -> `8px` inner media radius).
pub fn vep_viewport_frame<R>(
    ui: &mut Ui,
    t: &ThemeTokens,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CARD))
        .inner_margin(Margin::same(Spacing::S4 as i8))
        .shadow(t.card_shadow)
        .show(ui, add_contents)
        .inner
}

/// Quiet `56px` instrumental page header with title, optional subtitle, and right-aligned tools.
pub fn page_header(
    ui: &mut Ui,
    t: &ThemeTokens,
    title: &str,
    subtitle: Option<&str>,
    right_controls: impl FnOnce(&mut Ui),
) {
    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .inner_margin(Margin::symmetric(Spacing::S20 as i8, Spacing::S8 as i8))
        .show(ui, |ui| {
            ui.set_min_height(Spacing::HEADER_HEIGHT - Spacing::S16);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .font(ThemeTokens::font_semibold(16.0))
                            .color(t.text_primary),
                    );
                    if let Some(sub) = subtitle {
                        ui.label(RichText::new(sub).size(12.0).color(t.text_secondary));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = Spacing::S8;
                    right_controls(ui);
                });
            });
        });
}

/// VEPTRON Signature Detail: compact mono pipeline telemetry pill (`10.0 Hz · 34 ms · Live`).
pub fn telemetry_signature_pill(ui: &mut Ui, t: &ThemeTokens, view: &DashboardViewData) {
    let (dot_color, mode_tag) = match view.stream_health {
        StreamHealth::Live => {
            let tag = match view.source_mode {
                DataSourceMode::LiveVehicle => "Live".to_owned(),
                DataSourceMode::DirectRosbag => format!("Rosbag {:.1}x", view.bag.speed.max(0.1)),
            };
            (t.status_ok, tag)
        }
        StreamHealth::Paused => (t.status_warn, "Paused".to_owned()),
        StreamHealth::Stale => (t.status_danger, "Stale".to_owned()),
        StreamHealth::Disconnected => (t.text_muted, "Offline".to_owned()),
    };

    let (fps, ms) =
        view.scene.as_ref().map_or((0.0_f32, 0.0_f32), |s| (s.stats.fps, s.stats.total_ms));

    let text = if view.stream_health == StreamHealth::Live {
        format!("{fps:>4.1} Hz · {ms:>4.0} ms · {mode_tag}")
    } else {
        mode_tag
    };

    Frame::new()
        .fill(t.bg_raised)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::TAG))
        .inner_margin(Margin::symmetric(Spacing::S12 as i8, Spacing::S4 as i8))
        .show(ui, |ui| {
            ui.set_min_height(24.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = Spacing::S8;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 3.5, dot_color);
                ui.label(
                    RichText::new(text).font(ThemeTokens::font_mono(12.0)).color(t.text_secondary),
                );
            });
        });
}

/// Consistent HMI action button (`36px` height, `8px` radius, sentence-case label + Lucide icon).
pub fn action_button(
    ui: &mut Ui,
    t: &ThemeTokens,
    icon: Option<LucideIcon>,
    label: &str,
    variant: ButtonVariant,
) -> Response {
    let (fill, text_color, stroke_color) = match variant {
        ButtonVariant::Primary => (t.accent_primary, t.accent_on_primary, t.accent_primary),
        ButtonVariant::Secondary => (t.bg_raised, t.text_primary, t.border_hairline),
        ButtonVariant::Ghost => (Color32::TRANSPARENT, t.text_secondary, Color32::TRANSPARENT),
        ButtonVariant::Danger => (t.status_danger, Color32::WHITE, t.status_danger),
    };

    let mut btn = if let Some(ic) = icon {
        egui::Button::image_and_text(
            icon_image(ic, 16.0, text_color),
            RichText::new(label).font(ThemeTokens::font_medium(13.0)).color(text_color),
        )
    } else {
        egui::Button::new(
            RichText::new(label).font(ThemeTokens::font_medium(13.0)).color(text_color),
        )
    };
    btn = btn
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke_color))
        .corner_radius(CornerRadius::same(Radii::CONTROL))
        .min_size(Vec2::new(0.0, Spacing::CONTROL_HEIGHT));

    ui.add(btn)
}

/// Compact toggle pill used for layer switches (`Box 3D`, `Path`, `Rings`, `Loop`).
pub fn toggle_chip(
    ui: &mut Ui,
    t: &ThemeTokens,
    icon: Option<LucideIcon>,
    label: &str,
    active: &mut bool,
) -> bool {
    let (fill, fg, stroke) = if *active {
        (t.accent_subtle, t.accent_primary, t.accent_primary)
    } else {
        (t.bg_raised, t.text_secondary, t.border_hairline)
    };

    let mut btn = if let Some(ic) = icon {
        egui::Button::image_and_text(
            icon_image(ic, 15.0, fg),
            RichText::new(label).font(ThemeTokens::font_medium(12.5)).color(fg),
        )
    } else {
        egui::Button::new(RichText::new(label).font(ThemeTokens::font_medium(12.5)).color(fg))
    };
    btn = btn
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(Radii::CONTROL))
        .min_size(Vec2::new(0.0, 32.0));

    let resp = ui.add(btn);
    if resp.clicked() {
        *active = !*active;
        true
    } else {
        false
    }
}

/// Segmented control (`BEV | 3D`, `Direct rosbag | Live vehicle`, Data tabs).
pub fn segmented_toggle<T: Copy + PartialEq>(
    ui: &mut Ui,
    t: &ThemeTokens,
    options: &[(T, &str)],
    selected: &mut T,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(t.bg_raised)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CONTROL))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label) in options {
                    let is_active = *selected == val;
                    let fill = if is_active { t.bg_surface } else { Color32::TRANSPARENT };
                    let fg = if is_active { t.text_primary } else { t.text_secondary };
                    let stroke =
                        if is_active { Stroke::new(1.0, t.border_hairline) } else { Stroke::NONE };
                    let btn = egui::Button::new(
                        RichText::new(label).font(ThemeTokens::font_medium(12.5)).color(fg),
                    )
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(Radii::TAG))
                    .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(btn).clicked() && !is_active {
                        *selected = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Compact stat card (pure tabular mono number, unit, quiet label, zero filler sparklines).
pub fn stat_card(
    ui: &mut Ui,
    t: &ThemeTokens,
    icon: LucideIcon,
    label: &str,
    value_mono: &str,
    unit: &str,
    tone: StatusTone,
) {
    let accent = match tone {
        StatusTone::Neutral => t.text_primary,
        StatusTone::Ok => t.status_ok,
        StatusTone::Warn => t.status_warn,
        StatusTone::Danger => t.status_danger,
    };

    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CARD))
        .inner_margin(Margin::symmetric(Spacing::S16 as i8, Spacing::S12 as i8))
        .shadow(t.card_shadow)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(icon_image(icon, 15.0, t.text_muted));
                ui.label(RichText::new(label).size(12.5).color(t.text_secondary));
            });
            ui.add_space(Spacing::S4);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = Spacing::S4;
                ui.label(
                    RichText::new(value_mono)
                        .font(ThemeTokens::font_mono_medium(22.0))
                        .color(accent),
                );
                if !unit.is_empty() {
                    ui.label(
                        RichText::new(unit).font(ThemeTokens::font_mono(12.0)).color(t.text_muted),
                    );
                }
            });
        });
}

/// Shared Direct Rosbag playback transport bar (used on `LiDAR 3D` and `Kamera`).
pub fn playback_bar(
    ui: &mut Ui,
    t: &ThemeTokens,
    bag: &BagUiStatus,
    actions: &mut Vec<AppCommand>,
) {
    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CARD))
        .inner_margin(Margin::symmetric(Spacing::S12 as i8, Spacing::S8 as i8))
        .shadow(t.hud_shadow)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = Spacing::S8;

                let play_icon = if bag.is_playing && !bag.is_paused {
                    LucideIcon::Pause
                } else {
                    LucideIcon::Play
                };
                let play_label = if bag.is_playing && !bag.is_paused { "Pause" } else { "Play" };
                if action_button(ui, t, Some(play_icon), play_label, ButtonVariant::Primary)
                    .clicked()
                {
                    if bag.is_playing && !bag.is_paused {
                        actions.push(AppCommand::BagPause);
                    } else {
                        actions.push(AppCommand::BagPlay);
                    }
                }

                if action_button(ui, t, Some(LucideIcon::Square), "Stop", ButtonVariant::Secondary)
                    .clicked()
                {
                    actions.push(AppCommand::BagStop);
                }

                let pos_str = format_mmss(bag.position_s);
                let dur_str = format_mmss(bag.duration_s);
                ui.label(
                    RichText::new(format!("{pos_str} / {dur_str}"))
                        .font(ThemeTokens::font_mono(12.5))
                        .color(t.text_secondary),
                );

                // Interactive timeline scrubber
                let mut frac = bag.progress();
                let slider_w = (ui.available_width() - 180.0).max(120.0);
                let resp = ui.add_sized(
                    Vec2::new(slider_w, 24.0),
                    egui::Slider::new(&mut frac, 0.0..=1.0).show_value(false),
                );
                if resp.drag_stopped() || (resp.clicked() && !resp.dragged()) {
                    actions.push(AppCommand::BagSeekFraction(f64::from(frac)));
                }

                let mut loop_on = bag.loop_enabled;
                if toggle_chip(ui, t, Some(LucideIcon::Repeat), "Loop", &mut loop_on) {
                    actions.push(AppCommand::BagSetLoop(loop_on));
                }

                let speeds = [0.5_f64, 1.0, 1.5, 2.0];
                let speed_text = format!("{:.1}x", bag.speed.max(0.5));
                if action_button(ui, t, None, &speed_text, ButtonVariant::Secondary).clicked() {
                    let next =
                        speeds.iter().copied().find(|&s| s > bag.speed + 0.05).unwrap_or(speeds[0]);
                    actions.push(AppCommand::BagSetSpeed(next));
                }
            });
        });
}

/// Format seconds into deterministic `MM:SS` tabular string.
#[must_use]
pub fn format_mmss(seconds: f64) -> String {
    let clamped = if seconds.is_finite() && seconds > 0.0 { seconds as u64 } else { 0 };
    let mins = clamped / 60;
    let secs = clamped % 60;
    format!("{mins:02}:{secs:02}")
}
