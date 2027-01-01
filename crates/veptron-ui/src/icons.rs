//! Bundled offline Lucide vector icon atlas (zero emoji, uniform stroke 1.5).
//!
//! Each SVG is embedded at compile time with `stroke="#ffffff"` so `egui::Image::tint`
//! can tint any icon cleanly to the active `ThemeTokens` color at crisp HiDPI resolution.

use std::collections::HashMap;
use std::sync::OnceLock;

use egui::{Color32, Context, Image, Ui, Vec2};

/// Complete set of Lucide icons bundled under `assets/icons/lucide/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LucideIcon {
    Activity,
    ArrowUp,
    ArrowUpLeft,
    ArrowUpRight,
    BatteryCharging,
    Box,
    Building2,
    Camera,
    Car,
    Check,
    ChevronDown,
    ChevronRight,
    Circle,
    CircleAlert,
    CircleCheck,
    Clock,
    Cloud,
    CloudFog,
    CloudLightning,
    CloudRain,
    Compass,
    CornerUpLeft,
    CornerUpRight,
    Cpu,
    Crosshair,
    Database,
    Eye,
    EyeOff,
    FlaskConical,
    Focus,
    FolderOpen,
    Gauge,
    Hand,
    Infinity,
    Info,
    Layers,
    Map,
    MapPin,
    Maximize2,
    Minus,
    Moon,
    Navigation,
    OctagonAlert,
    Pause,
    Play,
    Plus,
    Radar,
    Radio,
    RefreshCw,
    Repeat,
    RotateCcw,
    Route,
    Search,
    SearchX,
    Settings,
    Shield,
    SlidersHorizontal,
    Square,
    Sun,
    Trees,
    TriangleAlert,
    Usb,
    Video,
    VideoOff,
    Volume2,
    VolumeX,
    Wifi,
    WifiOff,
    X,
}

impl LucideIcon {
    #[must_use]
    const fn uri(self) -> &'static str {
        match self {
            Self::Activity => "bytes://lucide/activity.svg",
            Self::ArrowUp => "bytes://lucide/arrow-up.svg",
            Self::ArrowUpLeft => "bytes://lucide/arrow-up-left.svg",
            Self::ArrowUpRight => "bytes://lucide/arrow-up-right.svg",
            Self::BatteryCharging => "bytes://lucide/battery-charging.svg",
            Self::Box => "bytes://lucide/box.svg",
            Self::Building2 => "bytes://lucide/building-2.svg",
            Self::Camera => "bytes://lucide/camera.svg",
            Self::Car => "bytes://lucide/car.svg",
            Self::Check => "bytes://lucide/check.svg",
            Self::ChevronDown => "bytes://lucide/chevron-down.svg",
            Self::ChevronRight => "bytes://lucide/chevron-right.svg",
            Self::Circle => "bytes://lucide/circle.svg",
            Self::CircleAlert => "bytes://lucide/circle-alert.svg",
            Self::CircleCheck => "bytes://lucide/circle-check.svg",
            Self::Clock => "bytes://lucide/clock.svg",
            Self::Cloud => "bytes://lucide/cloud.svg",
            Self::CloudFog => "bytes://lucide/cloud-fog.svg",
            Self::CloudLightning => "bytes://lucide/cloud-lightning.svg",
            Self::CloudRain => "bytes://lucide/cloud-rain.svg",
            Self::Compass => "bytes://lucide/compass.svg",
            Self::CornerUpLeft => "bytes://lucide/corner-up-left.svg",
            Self::CornerUpRight => "bytes://lucide/corner-up-right.svg",
            Self::Cpu => "bytes://lucide/cpu.svg",
            Self::Crosshair => "bytes://lucide/crosshair.svg",
            Self::Database => "bytes://lucide/database.svg",
            Self::Eye => "bytes://lucide/eye.svg",
            Self::EyeOff => "bytes://lucide/eye-off.svg",
            Self::FlaskConical => "bytes://lucide/flask-conical.svg",
            Self::Focus => "bytes://lucide/focus.svg",
            Self::FolderOpen => "bytes://lucide/folder-open.svg",
            Self::Gauge => "bytes://lucide/gauge.svg",
            Self::Hand => "bytes://lucide/hand.svg",
            Self::Infinity => "bytes://lucide/infinity.svg",
            Self::Info => "bytes://lucide/info.svg",
            Self::Layers => "bytes://lucide/layers.svg",
            Self::Map => "bytes://lucide/map.svg",
            Self::MapPin => "bytes://lucide/map-pin.svg",
            Self::Maximize2 => "bytes://lucide/maximize-2.svg",
            Self::Minus => "bytes://lucide/minus.svg",
            Self::Moon => "bytes://lucide/moon.svg",
            Self::Navigation => "bytes://lucide/navigation.svg",
            Self::OctagonAlert => "bytes://lucide/octagon-alert.svg",
            Self::Pause => "bytes://lucide/pause.svg",
            Self::Play => "bytes://lucide/play.svg",
            Self::Plus => "bytes://lucide/plus.svg",
            Self::Radar => "bytes://lucide/radar.svg",
            Self::Radio => "bytes://lucide/radio.svg",
            Self::RefreshCw => "bytes://lucide/refresh-cw.svg",
            Self::Repeat => "bytes://lucide/repeat.svg",
            Self::RotateCcw => "bytes://lucide/rotate-ccw.svg",
            Self::Route => "bytes://lucide/route.svg",
            Self::Search => "bytes://lucide/search.svg",
            Self::SearchX => "bytes://lucide/search-x.svg",
            Self::Settings => "bytes://lucide/settings.svg",
            Self::Shield => "bytes://lucide/shield.svg",
            Self::SlidersHorizontal => "bytes://lucide/sliders-horizontal.svg",
            Self::Square => "bytes://lucide/square.svg",
            Self::Sun => "bytes://lucide/sun.svg",
            Self::Trees => "bytes://lucide/trees.svg",
            Self::TriangleAlert => "bytes://lucide/triangle-alert.svg",
            Self::Usb => "bytes://lucide/usb.svg",
            Self::Video => "bytes://lucide/video.svg",
            Self::VideoOff => "bytes://lucide/video-off.svg",
            Self::Volume2 => "bytes://lucide/volume-2.svg",
            Self::VolumeX => "bytes://lucide/volume-x.svg",
            Self::Wifi => "bytes://lucide/wifi.svg",
            Self::WifiOff => "bytes://lucide/wifi-off.svg",
            Self::X => "bytes://lucide/x.svg",
        }
    }

    #[must_use]
    const fn raw_svg(self) -> &'static str {
        match self {
            Self::Activity => include_str!("../../../assets/icons/lucide/activity.svg"),
            Self::ArrowUp => include_str!("../../../assets/icons/lucide/arrow-up.svg"),
            Self::ArrowUpLeft => include_str!("../../../assets/icons/lucide/arrow-up-left.svg"),
            Self::ArrowUpRight => include_str!("../../../assets/icons/lucide/arrow-up-right.svg"),
            Self::BatteryCharging => {
                include_str!("../../../assets/icons/lucide/battery-charging.svg")
            }
            Self::Box => include_str!("../../../assets/icons/lucide/box.svg"),
            Self::Building2 => include_str!("../../../assets/icons/lucide/building-2.svg"),
            Self::Camera => include_str!("../../../assets/icons/lucide/camera.svg"),
            Self::Car => include_str!("../../../assets/icons/lucide/car.svg"),
            Self::Check => include_str!("../../../assets/icons/lucide/check.svg"),
            Self::ChevronDown => include_str!("../../../assets/icons/lucide/chevron-down.svg"),
            Self::ChevronRight => include_str!("../../../assets/icons/lucide/chevron-right.svg"),
            Self::Circle => include_str!("../../../assets/icons/lucide/circle.svg"),
            Self::CircleAlert => include_str!("../../../assets/icons/lucide/circle-alert.svg"),
            Self::CircleCheck => include_str!("../../../assets/icons/lucide/circle-check.svg"),
            Self::Clock => include_str!("../../../assets/icons/lucide/clock.svg"),
            Self::Cloud => include_str!("../../../assets/icons/lucide/cloud.svg"),
            Self::CloudFog => include_str!("../../../assets/icons/lucide/cloud-fog.svg"),
            Self::CloudLightning => {
                include_str!("../../../assets/icons/lucide/cloud-lightning.svg")
            }
            Self::CloudRain => include_str!("../../../assets/icons/lucide/cloud-rain.svg"),
            Self::Compass => include_str!("../../../assets/icons/lucide/compass.svg"),
            Self::CornerUpLeft => include_str!("../../../assets/icons/lucide/corner-up-left.svg"),
            Self::CornerUpRight => include_str!("../../../assets/icons/lucide/corner-up-right.svg"),
            Self::Cpu => include_str!("../../../assets/icons/lucide/cpu.svg"),
            Self::Crosshair => include_str!("../../../assets/icons/lucide/crosshair.svg"),
            Self::Database => include_str!("../../../assets/icons/lucide/database.svg"),
            Self::Eye => include_str!("../../../assets/icons/lucide/eye.svg"),
            Self::EyeOff => include_str!("../../../assets/icons/lucide/eye-off.svg"),
            Self::FlaskConical => include_str!("../../../assets/icons/lucide/flask-conical.svg"),
            Self::Focus => include_str!("../../../assets/icons/lucide/focus.svg"),
            Self::FolderOpen => include_str!("../../../assets/icons/lucide/folder-open.svg"),
            Self::Gauge => include_str!("../../../assets/icons/lucide/gauge.svg"),
            Self::Hand => include_str!("../../../assets/icons/lucide/hand.svg"),
            Self::Infinity => include_str!("../../../assets/icons/lucide/infinity.svg"),
            Self::Info => include_str!("../../../assets/icons/lucide/info.svg"),
            Self::Layers => include_str!("../../../assets/icons/lucide/layers.svg"),
            Self::Map => include_str!("../../../assets/icons/lucide/map.svg"),
            Self::MapPin => include_str!("../../../assets/icons/lucide/map-pin.svg"),
            Self::Maximize2 => include_str!("../../../assets/icons/lucide/maximize-2.svg"),
            Self::Minus => include_str!("../../../assets/icons/lucide/minus.svg"),
            Self::Moon => include_str!("../../../assets/icons/lucide/moon.svg"),
            Self::Navigation => include_str!("../../../assets/icons/lucide/navigation.svg"),
            Self::OctagonAlert => include_str!("../../../assets/icons/lucide/octagon-alert.svg"),
            Self::Pause => include_str!("../../../assets/icons/lucide/pause.svg"),
            Self::Play => include_str!("../../../assets/icons/lucide/play.svg"),
            Self::Plus => include_str!("../../../assets/icons/lucide/plus.svg"),
            Self::Radar => include_str!("../../../assets/icons/lucide/radar.svg"),
            Self::Radio => include_str!("../../../assets/icons/lucide/radio.svg"),
            Self::RefreshCw => include_str!("../../../assets/icons/lucide/refresh-cw.svg"),
            Self::Repeat => include_str!("../../../assets/icons/lucide/repeat.svg"),
            Self::RotateCcw => include_str!("../../../assets/icons/lucide/rotate-ccw.svg"),
            Self::Route => include_str!("../../../assets/icons/lucide/route.svg"),
            Self::Search => include_str!("../../../assets/icons/lucide/search.svg"),
            Self::SearchX => include_str!("../../../assets/icons/lucide/search-x.svg"),
            Self::Settings => include_str!("../../../assets/icons/lucide/settings.svg"),
            Self::Shield => include_str!("../../../assets/icons/lucide/shield.svg"),
            Self::SlidersHorizontal => {
                include_str!("../../../assets/icons/lucide/sliders-horizontal.svg")
            }
            Self::Square => include_str!("../../../assets/icons/lucide/square.svg"),
            Self::Sun => include_str!("../../../assets/icons/lucide/sun.svg"),
            Self::Trees => include_str!("../../../assets/icons/lucide/trees.svg"),
            Self::TriangleAlert => include_str!("../../../assets/icons/lucide/triangle-alert.svg"),
            Self::Usb => include_str!("../../../assets/icons/lucide/usb.svg"),
            Self::Video => include_str!("../../../assets/icons/lucide/video.svg"),
            Self::VideoOff => include_str!("../../../assets/icons/lucide/video-off.svg"),
            Self::Volume2 => include_str!("../../../assets/icons/lucide/volume-2.svg"),
            Self::VolumeX => include_str!("../../../assets/icons/lucide/volume-x.svg"),
            Self::Wifi => include_str!("../../../assets/icons/lucide/wifi.svg"),
            Self::WifiOff => include_str!("../../../assets/icons/lucide/wifi-off.svg"),
            Self::X => include_str!("../../../assets/icons/lucide/x.svg"),
        }
    }

    fn white_svg_bytes(self) -> &'static [u8] {
        static CACHE: OnceLock<HashMap<LucideIcon, Vec<u8>>> = OnceLock::new();
        let map = CACHE.get_or_init(|| {
            let all = [
                Self::Activity,
                Self::ArrowUp,
                Self::ArrowUpLeft,
                Self::ArrowUpRight,
                Self::BatteryCharging,
                Self::Box,
                Self::Building2,
                Self::Camera,
                Self::Car,
                Self::Check,
                Self::ChevronDown,
                Self::ChevronRight,
                Self::Circle,
                Self::CircleAlert,
                Self::CircleCheck,
                Self::Clock,
                Self::Cloud,
                Self::CloudFog,
                Self::CloudLightning,
                Self::CloudRain,
                Self::Compass,
                Self::CornerUpLeft,
                Self::CornerUpRight,
                Self::Cpu,
                Self::Crosshair,
                Self::Database,
                Self::Eye,
                Self::EyeOff,
                Self::FlaskConical,
                Self::Focus,
                Self::FolderOpen,
                Self::Gauge,
                Self::Hand,
                Self::Infinity,
                Self::Info,
                Self::Layers,
                Self::Map,
                Self::MapPin,
                Self::Maximize2,
                Self::Minus,
                Self::Moon,
                Self::Navigation,
                Self::OctagonAlert,
                Self::Pause,
                Self::Play,
                Self::Plus,
                Self::Radar,
                Self::Radio,
                Self::RefreshCw,
                Self::Repeat,
                Self::RotateCcw,
                Self::Route,
                Self::Search,
                Self::SearchX,
                Self::Settings,
                Self::Shield,
                Self::SlidersHorizontal,
                Self::Square,
                Self::Sun,
                Self::Trees,
                Self::TriangleAlert,
                Self::Usb,
                Self::Video,
                Self::VideoOff,
                Self::Volume2,
                Self::VolumeX,
                Self::Wifi,
                Self::WifiOff,
                Self::X,
            ];
            let mut m = HashMap::with_capacity(all.len());
            for icon in all {
                // Force white stroke and uniform 1.5 stroke-width so egui Image::tint works cleanly
                let patched = icon
                    .raw_svg()
                    .replace("stroke=\"currentColor\"", "stroke=\"#ffffff\"")
                    .replace("stroke-width=\"2\"", "stroke-width=\"1.5\"");
                m.insert(icon, patched.into_bytes());
            }
            m
        });
        map.get(&self).map_or(&[], Vec::as_slice)
    }
}

/// Install `egui_extras` SVG/image loaders once during app initialization.
pub fn install_icon_loaders(ctx: &Context) {
    egui_extras::install_image_loaders(ctx);
}

/// Build an `egui::Image` for a Lucide icon tinted to `color` at `size_px` square.
pub fn icon_image(icon: LucideIcon, size_px: f32, color: Color32) -> Image<'static> {
    Image::from_bytes(icon.uri(), icon.white_svg_bytes())
        .fit_to_exact_size(Vec2::splat(size_px))
        .tint(color)
}

/// Render a Lucide icon directly into `ui`.
pub fn show_icon(ui: &mut Ui, icon: LucideIcon, size_px: f32, color: Color32) {
    ui.add(icon_image(icon, size_px, color));
}
