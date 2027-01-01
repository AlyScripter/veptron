//! VEPTRON Dashboard UI crate (`egui` + Ink Neutral Ramp unslop design system + 5 pages).

#![forbid(unsafe_code)]

pub mod components;
pub mod icons;
pub mod map_data;
pub mod nav_rail;
pub mod pages;
pub mod shell;
pub mod state;
pub mod theme;

pub use icons::LucideIcon;
pub use map_data::{MapTileCoord, MapTileFrame, OfflineMapBundle, PredefinedTrip, WeatherUiInfo};
pub use shell::DashboardShell;
pub use state::{
    ActivePage, BagUiStatus, CsvRecorderUiStatus, DashboardUiState, DashboardViewData, DataTab,
    PerceptionRuntimeInfo, TelemetryHistory, TripDispatchStatus,
};
pub use theme::{Radii, Spacing, ThemeMode, ThemeTokens};

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;
    use veptron_core::TelemetrySnapshot;

    fn relative_luminance(c: Color32) -> f64 {
        let lin = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn test_theme_tokens_wcag_contrast_aa() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let t = ThemeTokens::for_mode(mode);
            // Primary text on surface >= 7:1, secondary text >= 4.5:1, accent button text >= 4.5:1
            assert!(contrast_ratio(t.text_primary, t.bg_surface) >= 7.0);
            assert!(contrast_ratio(t.text_secondary, t.bg_surface) >= 4.5);
            assert!(contrast_ratio(t.accent_on_primary, t.accent_primary) >= 4.5);
        }
    }

    #[test]
    fn test_offline_brin_map_bundle_loads_real_geojson() {
        let bundle = OfflineMapBundle::load_default();
        assert!(!bundle.pois.is_empty(), "BRIN POIs should parse from bundled GeoJSON");
        assert!(!bundle.polygons.is_empty(), "BRIN campus polygons should parse");
        assert!(bundle.mission_waypoints.len() >= 10, "BRIN mission waypoints should parse");
        assert!(bundle.default_center().is_valid());
    }

    #[test]
    fn test_telemetry_history_bounded_o1() {
        let mut hist = TelemetryHistory::new(100);
        for i in 0..250 {
            let snap = TelemetrySnapshot {
                timestamp_s: f64::from(i) * 0.1,
                speed_kmh: 12.0,
                ..TelemetrySnapshot::default()
            };
            hist.record(&snap);
        }
        assert_eq!(hist.len(), 100);
    }

    #[test]
    fn test_headless_egui_renders_all_5_pages_light_and_dark() {
        let ctx = egui::Context::default();
        let mut shell = DashboardShell::init(&ctx, ThemeMode::Light);
        let mut state = DashboardUiState::default();
        let view = DashboardViewData::default();

        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            state.theme_mode = mode;
            for (w, h) in [(1280.0_f32, 720.0_f32), (1920.0, 1080.0)] {
                for page in ActivePage::ALL {
                    state.active_page = page;
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(w, h),
                        )),
                        ..Default::default()
                    };
                    let mut full_out = ctx.run_ui(input, |ui| {
                        let _ = shell.show(ui, &mut state, &view);
                    });
                    assert!(
                        !full_out.shapes.is_empty(),
                        "page {page:?} ({mode:?} {w}x{h}) rendered empty"
                    );
                    full_out.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    fn test_kamera_page_renders_ros_usb_and_rosbag_modes() {
        let ctx = egui::Context::default();
        let mut shell = DashboardShell::init(&ctx, ThemeMode::Light);
        let mut state = DashboardUiState { active_page: ActivePage::Kamera, ..Default::default() };
        assert_eq!(DashboardUiState::default().active_page, ActivePage::Peta);

        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            state.theme_mode = mode;
            for (src, use_ros) in [
                (veptron_core::DataSourceMode::DirectRosbag, true),
                (veptron_core::DataSourceMode::LiveVehicle, true),
                (veptron_core::DataSourceMode::LiveVehicle, false),
            ] {
                state.camera_ui.use_ros_stream = use_ros;
                let view = DashboardViewData {
                    source_mode: src,
                    local_time_hhmm: "13.14".to_owned(),
                    ..Default::default()
                };
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 720.0),
                    )),
                    ..Default::default()
                };
                let mut full_out = ctx.run_ui(input, |ui| {
                    let _ = shell.show(ui, &mut state, &view);
                });
                assert!(!full_out.shapes.is_empty());
                full_out.textures_delta.clear();
            }
        }
    }
}
