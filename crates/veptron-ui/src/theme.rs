//! Single source of truth for VEPTRON design tokens (Ink Neutral Ramp, Light & Dark),
//! strict 4px spacing scale, nested radii, and bundled offline typography.

use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke,
    TextStyle, Visuals,
};
use serde::{Deserialize, Serialize};
use veptron_core::{LidarClass, ObjectClass};

/// Active cockpit theme polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    /// Toggle between Light and Dark cockpit themes.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Strict 4px spacing scale (unslop rule 1).
#[derive(Debug, Clone, Copy)]
pub struct Spacing;
impl Spacing {
    pub const S4: f32 = 4.0;
    pub const S8: f32 = 8.0;
    pub const S12: f32 = 12.0;
    pub const S16: f32 = 16.0;
    pub const S20: f32 = 20.0;
    pub const S24: f32 = 24.0;
    pub const S32: f32 = 32.0;
    pub const RAIL_WIDTH: f32 = 84.0;
    pub const HEADER_HEIGHT: f32 = 56.0;
    pub const CONTROL_HEIGHT: f32 = 36.0;
}

/// Nested border radius scale (`inner = outer - padding`).
#[derive(Debug, Clone, Copy)]
pub struct Radii;
impl Radii {
    pub const CARD: u8 = 12;
    pub const INNER: u8 = 8;
    pub const CONTROL: u8 = 8;
    pub const TAG: u8 = 6;
    pub const RAIL_PILL: u8 = 14;
}

/// Ink Neutral Ramp semantic design tokens (Light & Dark).
#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub mode: ThemeMode,
    pub rail_bg: Color32,
    pub rail_top: Color32,
    pub rail_bottom: Color32,
    pub rail_right_border: Color32,
    pub rail_active_bg: Color32,
    pub rail_active_grad_start: Color32,
    pub rail_active_grad_end: Color32,
    pub rail_active_shadow: Color32,
    pub rail_active_fg: Color32,
    pub rail_inactive_fg: Color32,
    pub rail_inactive_bg: Color32,
    pub rail_hover_bg: Color32,
    pub rail_edge_bar: Color32,
    pub rail_edge_glow: Color32,
    pub rail_divider: Color32,
    pub rail_theme_bg: Color32,
    pub rail_theme_fg: Color32,
    pub rail_theme_glow: Color32,

    pub bg_canvas: Color32,
    pub bg_surface: Color32,
    pub bg_raised: Color32,
    pub border_hairline: Color32,
    pub border_strong: Color32,

    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    pub accent_primary: Color32,
    pub accent_on_primary: Color32,
    pub accent_subtle: Color32,

    pub status_ok: Color32,
    pub status_ok_subtle: Color32,
    pub status_warn: Color32,
    pub status_warn_subtle: Color32,
    pub status_danger: Color32,
    pub status_danger_subtle: Color32,

    pub hud_overlay_bg: Color32,
    pub media_canvas_bg: Color32,
    pub media_text_primary: Color32,
    pub media_text_secondary: Color32,
    pub camera_page_bg: Color32,
    pub camera_canvas_bg: Color32,
    pub camera_scrim_bg: Color32,
    pub camera_pill_bg: Color32,
    pub camera_pill_border: Color32,
    pub camera_pill_sep: Color32,
    pub camera_pill_fg: Color32,
    pub camera_pill_muted: Color32,
    pub camera_fps_green: Color32,
    pub camera_toggle_active_bg: Color32,
    pub camera_toggle_inactive_bg: Color32,
    pub camera_nosignal_icon: Color32,
    pub camera_nosignal_text: Color32,
    pub camera_dot_live: Color32,
    pub camera_dot_connecting: Color32,
    pub camera_dot_offline: Color32,
    pub lidar_canvas_bg: Color32,
    pub lidar_panel_bg: Color32,
    pub lidar_voice_bg: Color32,
    pub lidar_voice_muted_bg: Color32,
    pub lidar_voice_muted_fg: Color32,
    pub map_bg: Color32,
    pub map_grid: Color32,
    pub map_polygon_fill: Color32,
    pub map_road: Color32,
    pub chart_series_tertiary: Color32,
    pub route_traveled: Color32,
    pub rail_theme_sun: Color32,
    pub rail_theme_sun_bg: Color32,
    pub trip_tour_fg: Color32,
    pub trip_tour_bg: Color32,
    pub trip_building_fg: Color32,
    pub trip_building_bg: Color32,
    pub trip_lab_fg: Color32,
    pub trip_lab_bg: Color32,
    pub trip_park_fg: Color32,
    pub trip_park_bg: Color32,
    pub trip_gate_fg: Color32,
    pub trip_gate_bg: Color32,

    pub card_shadow: Shadow,
    pub hud_shadow: Shadow,
}

impl ThemeTokens {
    /// Resolve canonical Ink Neutral Ramp tokens for the given theme mode.
    #[must_use]
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    #[must_use]
    pub fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            rail_bg: Color32::from_rgb(0x15, 0x65, 0xC0),
            rail_top: Color32::from_rgb(0x15, 0x65, 0xC0),
            rail_bottom: Color32::from_rgb(0x19, 0x76, 0xD2),
            rail_right_border: Color32::from_rgb(0x1E, 0x88, 0xE5),
            rail_active_bg: Color32::from_rgb(0xF5, 0xF9, 0xFE),
            rail_active_grad_start: Color32::from_rgb(0xFA, 0xFC, 0xFF),
            rail_active_grad_end: Color32::from_rgb(0xD3, 0xE4, 0xF7),
            rail_active_shadow: Color32::from_rgba_unmultiplied(0x0A, 0x25, 0x4E, 0x28),
            rail_active_fg: Color32::from_rgb(0x15, 0x65, 0xC0),
            rail_inactive_fg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xD4),
            rail_inactive_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1C),
            rail_hover_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x30),
            rail_edge_bar: Color32::WHITE,
            rail_edge_glow: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x99),
            rail_divider: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x52),
            rail_theme_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x2E),
            rail_theme_fg: Color32::WHITE,
            rail_theme_glow: Color32::from_rgba_unmultiplied(0x22, 0xB2, 0xFF, 0x4A),

            bg_canvas: Color32::from_rgb(0xF5, 0xF7, 0xFA),
            bg_surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_raised: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            border_hairline: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            border_strong: Color32::from_rgba_unmultiplied(0x0F, 0x17, 0x2A, 0x28),

            text_primary: Color32::from_rgb(0x0F, 0x17, 0x2A),
            text_secondary: Color32::from_rgb(0x64, 0x74, 0x8B),
            text_muted: Color32::from_rgb(0x94, 0xA3, 0xB8),

            accent_primary: Color32::from_rgb(0x25, 0x63, 0xEB),
            accent_on_primary: Color32::WHITE,
            accent_subtle: Color32::from_rgba_unmultiplied(0x25, 0x63, 0xEB, 0x1A),

            status_ok: Color32::from_rgb(0x10, 0xB9, 0x81),
            status_ok_subtle: Color32::from_rgb(0xD1, 0xFA, 0xE5),
            status_warn: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            status_warn_subtle: Color32::from_rgb(0xFE, 0xF3, 0xC7),
            status_danger: Color32::from_rgb(0xEF, 0x44, 0x44),
            status_danger_subtle: Color32::from_rgb(0xFE, 0xE2, 0xE2),

            hud_overlay_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xEC),
            media_canvas_bg: Color32::from_rgb(0x0B, 0x0D, 0x14),
            media_text_primary: Color32::from_rgb(0xEE, 0xF0, 0xF5),
            media_text_secondary: Color32::from_rgb(0xA3, 0xA9, 0xB8),
            camera_page_bg: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            camera_canvas_bg: Color32::from_rgb(0x0A, 0x0D, 0x12),
            camera_scrim_bg: Color32::from_rgba_unmultiplied(0x0A, 0x0D, 0x12, 0xCC),
            camera_pill_bg: Color32::from_rgba_unmultiplied(0x14, 0x19, 0x22, 0xE0),
            camera_pill_border: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1A),
            camera_pill_sep: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1F),
            camera_pill_fg: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            camera_pill_muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
            camera_fps_green: Color32::from_rgb(0x34, 0xD3, 0x99),
            camera_toggle_active_bg: Color32::from_rgb(0x25, 0x63, 0xEB),
            camera_toggle_inactive_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0F),
            camera_nosignal_icon: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x40),
            camera_nosignal_text: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x8C),
            camera_dot_live: Color32::from_rgb(0x22, 0xC5, 0x5E),
            camera_dot_connecting: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            camera_dot_offline: Color32::from_rgb(0xEF, 0x44, 0x44),
            lidar_canvas_bg: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            lidar_panel_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xF5),
            lidar_voice_bg: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            lidar_voice_muted_bg: Color32::from_rgb(0xFE, 0xF2, 0xF2),
            lidar_voice_muted_fg: Color32::from_rgb(0xDC, 0x26, 0x26),
            map_bg: Color32::from_rgb(0xEE, 0xF2, 0xF6),
            map_grid: Color32::from_rgba_unmultiplied(0x11, 0x18, 0x27, 0x0B),
            map_polygon_fill: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xCC),
            map_road: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            chart_series_tertiary: Color32::from_rgb(0x6D, 0x28, 0xD9),
            route_traveled: Color32::from_rgb(0xBD, 0xBD, 0xBD),
            rail_theme_sun: Color32::from_rgb(0xFF, 0xC1, 0x07),
            rail_theme_sun_bg: Color32::from_rgba_unmultiplied(0xFF, 0xC1, 0x07, 0x1F),
            trip_tour_fg: Color32::from_rgb(0x93, 0x33, 0xEA),
            trip_tour_bg: Color32::from_rgb(0xF3, 0xE8, 0xFF),
            trip_building_fg: Color32::from_rgb(0x25, 0x63, 0xEB),
            trip_building_bg: Color32::from_rgb(0xEF, 0xF6, 0xFF),
            trip_lab_fg: Color32::from_rgb(0x0D, 0x94, 0x88),
            trip_lab_bg: Color32::from_rgb(0xF0, 0xFD, 0xFA),
            trip_park_fg: Color32::from_rgb(0x16, 0xA3, 0x4A),
            trip_park_bg: Color32::from_rgb(0xEC, 0xFD, 0xF5),
            trip_gate_fg: Color32::from_rgb(0xD9, 0x77, 0x06),
            trip_gate_bg: Color32::from_rgb(0xFE, 0xF3, 0xC7),

            card_shadow: Shadow {
                offset: [0, 2],
                blur: 8,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0x0F, 0x17, 0x2A, 0x0A),
            },
            hud_shadow: Shadow {
                offset: [0, 4],
                blur: 12,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0x0F, 0x17, 0x2A, 0x14),
            },
        }
    }

    #[must_use]
    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            rail_bg: Color32::from_rgb(0x0A, 0x0D, 0x13),
            rail_top: Color32::from_rgb(0x12, 0x16, 0x1F),
            rail_bottom: Color32::from_rgb(0x0A, 0x0D, 0x13),
            rail_right_border: Color32::from_rgb(0x1E, 0x24, 0x30),
            rail_active_bg: Color32::from_rgb(0x1E, 0x7A, 0xE0),
            rail_active_grad_start: Color32::from_rgb(0x2B, 0xB0, 0xFF),
            rail_active_grad_end: Color32::from_rgb(0x15, 0x65, 0xC0),
            rail_active_shadow: Color32::from_rgba_unmultiplied(0x22, 0xB2, 0xFF, 0x59),
            rail_active_fg: Color32::WHITE,
            rail_inactive_fg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x80),
            rail_inactive_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x12),
            rail_hover_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x24),
            rail_edge_bar: Color32::from_rgb(0x22, 0xB2, 0xFF),
            rail_edge_glow: Color32::from_rgba_unmultiplied(0x22, 0xB2, 0xFF, 0xB3),
            rail_divider: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1A),
            rail_theme_bg: Color32::from_rgba_unmultiplied(0xFF, 0xC1, 0x07, 0x22),
            rail_theme_fg: Color32::from_rgb(0xFF, 0xC1, 0x07),
            rail_theme_glow: Color32::from_rgba_unmultiplied(0xFF, 0xC1, 0x07, 0x40),

            bg_canvas: Color32::from_rgb(0x0B, 0x0D, 0x14),
            bg_surface: Color32::from_rgb(0x14, 0x19, 0x22),
            bg_raised: Color32::from_rgb(0x1C, 0x22, 0x2E),
            border_hairline: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x14),
            border_strong: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x28),

            text_primary: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            text_secondary: Color32::from_rgb(0x94, 0xA3, 0xB8),
            text_muted: Color32::from_rgb(0x7A, 0x82, 0x96),

            accent_primary: Color32::from_rgb(0x60, 0xA5, 0xFA),
            accent_on_primary: Color32::from_rgb(0x07, 0x08, 0x0D),
            accent_subtle: Color32::from_rgba_unmultiplied(0x60, 0xA5, 0xFA, 0x1E),

            status_ok: Color32::from_rgb(0x10, 0xB9, 0x81),
            status_ok_subtle: Color32::from_rgba_unmultiplied(0x10, 0xB9, 0x81, 0x2E),
            status_warn: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            status_warn_subtle: Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 0x2E),
            status_danger: Color32::from_rgb(0xEF, 0x44, 0x44),
            status_danger_subtle: Color32::from_rgba_unmultiplied(0xEF, 0x44, 0x44, 0x2E),

            hud_overlay_bg: Color32::from_rgba_unmultiplied(0x14, 0x19, 0x22, 0xEC),
            media_canvas_bg: Color32::from_rgb(0x0B, 0x0D, 0x14),
            media_text_primary: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            media_text_secondary: Color32::from_rgb(0x94, 0xA3, 0xB8),
            camera_page_bg: Color32::from_rgb(0x0C, 0x0F, 0x14),
            camera_canvas_bg: Color32::from_rgb(0x0A, 0x0D, 0x12),
            camera_scrim_bg: Color32::from_rgba_unmultiplied(0x0A, 0x0D, 0x12, 0xCC),
            camera_pill_bg: Color32::from_rgba_unmultiplied(0x14, 0x19, 0x22, 0xE0),
            camera_pill_border: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1A),
            camera_pill_sep: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1F),
            camera_pill_fg: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            camera_pill_muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
            camera_fps_green: Color32::from_rgb(0x34, 0xD3, 0x99),
            camera_toggle_active_bg: Color32::from_rgb(0x25, 0x63, 0xEB),
            camera_toggle_inactive_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0F),
            camera_nosignal_icon: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x40),
            camera_nosignal_text: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x8C),
            camera_dot_live: Color32::from_rgb(0x22, 0xC5, 0x5E),
            camera_dot_connecting: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            camera_dot_offline: Color32::from_rgb(0xEF, 0x44, 0x44),
            lidar_canvas_bg: Color32::from_rgb(0x05, 0x07, 0x0C),
            lidar_panel_bg: Color32::from_rgba_unmultiplied(0x14, 0x19, 0x22, 0xEB),
            lidar_voice_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0D),
            lidar_voice_muted_bg: Color32::from_rgba_unmultiplied(0xEF, 0x44, 0x44, 0x1A),
            lidar_voice_muted_fg: Color32::from_rgb(0xF8, 0x71, 0x71),
            map_bg: Color32::from_rgb(0x0D, 0x10, 0x18),
            map_grid: Color32::from_rgba_unmultiplied(0xEE, 0xF0, 0xF5, 0x0B),
            map_polygon_fill: Color32::from_rgba_unmultiplied(0x1A, 0x1E, 0x28, 0xD0),
            map_road: Color32::from_rgb(0x2D, 0x34, 0x46),
            chart_series_tertiary: Color32::from_rgb(0xA7, 0x8B, 0xFA),
            route_traveled: Color32::from_rgb(0x64, 0x74, 0x8B),
            rail_theme_sun: Color32::from_rgb(0xFF, 0xC1, 0x07),
            rail_theme_sun_bg: Color32::from_rgba_unmultiplied(0xFF, 0xC1, 0x07, 0x1F),
            trip_tour_fg: Color32::from_rgb(0xC0, 0x84, 0xFC),
            trip_tour_bg: Color32::from_rgba_unmultiplied(0x93, 0x33, 0xEA, 0x28),
            trip_building_fg: Color32::from_rgb(0x60, 0xA5, 0xFA),
            trip_building_bg: Color32::from_rgba_unmultiplied(0x25, 0x63, 0xEB, 0x28),
            trip_lab_fg: Color32::from_rgb(0x2D, 0xD4, 0xBF),
            trip_lab_bg: Color32::from_rgba_unmultiplied(0x0D, 0x94, 0x88, 0x28),
            trip_park_fg: Color32::from_rgb(0x4A, 0xDE, 0x80),
            trip_park_bg: Color32::from_rgba_unmultiplied(0x16, 0xA3, 0x4A, 0x28),
            trip_gate_fg: Color32::from_rgb(0xFB, 0xBF, 0x24),
            trip_gate_bg: Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x06, 0x28),

            // Dark mode depth comes strictly from surface steps + hairlines (zero glow)
            card_shadow: Shadow::NONE,
            hud_shadow: Shadow::NONE,
        }
    }

    #[must_use]
    pub const fn lidar_class_color(class: LidarClass) -> Color32 {
        let [r, g, b] = class.default_rgb();
        Color32::from_rgb(r, g, b)
    }

    #[must_use]
    pub const fn object_class_color(class: ObjectClass) -> Color32 {
        let [r, g, b] = class.default_rgb();
        Color32::from_rgb(r, g, b)
    }

    /// SemiBold UI font family for titles and strong labels (weight 600 max).
    #[must_use]
    pub fn font_semibold(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(Arc::from("dm_semibold")))
    }

    /// Regular UI font family (DM Sans 400).
    #[must_use]
    pub const fn font_regular(size: f32) -> FontId {
        FontId::proportional(size)
    }

    /// Medium UI font family for buttons, tabs, and nav labels (weight 500).
    #[must_use]
    pub fn font_medium(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(Arc::from("dm_medium")))
    }

    /// Tabular monospace font for all telemetry figures, timestamps, and coordinates.
    #[must_use]
    pub fn font_mono(size: f32) -> FontId {
        FontId::new(size, FontFamily::Monospace)
    }

    /// Tabular monospace Medium for prominent numeric stat values.
    #[must_use]
    pub fn font_mono_medium(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(Arc::from("mono_medium")))
    }
}

/// Register bundled offline DM Sans (400/500/600) and JetBrains Mono (400/500) fonts.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "dm_regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/DMSans-Regular.ttf"))),
    );
    fonts.font_data.insert(
        "dm_medium".to_owned(),
        Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/DMSans-Medium.ttf"))),
    );
    fonts.font_data.insert(
        "dm_semibold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/DMSans-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "mono_regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "mono_medium".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Medium.ttf"
        ))),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "dm_regular".to_owned());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "mono_regular".to_owned());
    }

    fonts.families.insert(FontFamily::Name(Arc::from("dm_medium")), vec!["dm_medium".to_owned()]);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("dm_semibold")), vec!["dm_semibold".to_owned()]);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("mono_medium")), vec!["mono_medium".to_owned()]);

    ctx.set_fonts(fonts);
}

/// Apply `ThemeTokens` onto `egui::Context` so every native widget inherits the Ink neutral ramp.
pub fn apply_egui_theme(ctx: &Context, t: &ThemeTokens) {
    let mut visuals = if t.mode.is_dark() { Visuals::dark() } else { Visuals::light() };

    visuals.panel_fill = t.bg_canvas;
    visuals.window_fill = t.bg_surface;
    visuals.faint_bg_color = t.bg_raised;
    visuals.extreme_bg_color = t.bg_raised;
    visuals.override_text_color = Some(t.text_primary);
    visuals.hyperlink_color = t.accent_primary;
    visuals.warn_fg_color = t.status_warn;
    visuals.error_fg_color = t.status_danger;
    visuals.window_corner_radius = CornerRadius::same(Radii::CARD);
    visuals.window_stroke = Stroke::new(1.0, t.border_hairline);
    visuals.window_shadow = t.hud_shadow;
    visuals.popup_shadow = t.hud_shadow;

    visuals.selection.bg_fill = t.accent_subtle;
    visuals.selection.stroke = Stroke::new(1.0, t.accent_primary);

    visuals.widgets.noninteractive.bg_fill = t.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = t.bg_raised;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border_hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(Radii::CONTROL);

    visuals.widgets.inactive.bg_fill = t.bg_raised;
    visuals.widgets.inactive.weak_bg_fill = t.bg_raised;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, t.border_hairline);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(Radii::CONTROL);

    visuals.widgets.hovered.bg_fill = t.bg_raised;
    visuals.widgets.hovered.weak_bg_fill = t.bg_raised;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, t.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(Radii::CONTROL);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = t.accent_subtle;
    visuals.widgets.active.weak_bg_fill = t.accent_subtle;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, t.accent_primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, t.accent_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(Radii::CONTROL);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = t.bg_surface;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, t.accent_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(Radii::CONTROL);

    let egui_theme = if t.mode.is_dark() { egui::Theme::Dark } else { egui::Theme::Light };
    let mut style = (*ctx.style_of(egui_theme)).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(Spacing::S8, Spacing::S8);
    style.spacing.button_padding = egui::vec2(Spacing::S12, Spacing::S8);
    style.spacing.interact_size = egui::vec2(Spacing::CONTROL_HEIGHT, Spacing::CONTROL_HEIGHT);
    style.spacing.slider_width = 160.0;
    style.animation_time = 0.14;

    style.text_styles.insert(TextStyle::Heading, ThemeTokens::font_semibold(18.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, ThemeTokens::font_medium(13.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
    style.text_styles.insert(TextStyle::Monospace, ThemeTokens::font_mono(12.5));

    ctx.set_style_of(egui_theme, style);
    ctx.set_theme(if t.mode.is_dark() {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
}
