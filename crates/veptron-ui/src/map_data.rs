//! Offline-first BRIN Bandung GeoJSON, exact 33-waypoint CBF predefined trips from Flutter
//! (`LocationsData.predefinedTrips`), slippy-map tile coordinates, and Web Mercator / heading math.

use serde_json::Value;
use veptron_core::GpsCoord;

const BRIN_COMPLETE_GEOJSON: &str =
    include_str!("../../../assets/maps/brin_bandung_complete.geojson");
const BRIN_INTERNAL_ROUTE_GEOJSON: &str =
    include_str!("../../../assets/maps/internal_route.geojson");
const BRIN_MISSION_JSON: &str = include_str!("../../../assets/maps/brin_waypoint_mission.json");

/// Slippy-map tile identifier shared between `veptron-ui` and `veptron-app`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MapTileCoord {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub dark: bool,
}

/// Decoded RGBA8 tile payload passed from backend to `veptron-ui`.
#[derive(Debug, Clone)]
pub struct MapTileFrame {
    pub coord: MapTileCoord,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Weather condition icon variant surfaced by `WeatherTimeWidget`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherUiIcon {
    #[default]
    Clear,
    Cloudy,
    Rain,
    Storm,
    Fog,
}

/// Weather snapshot displayed in `WeatherTimeWidget`.
#[derive(Debug, Clone, Default)]
pub struct WeatherUiInfo {
    pub temp_c: Option<f32>,
    pub condition: String,
    pub icon: WeatherUiIcon,
    pub is_loading: bool,
    pub has_error: bool,
    pub is_live: bool,
}

/// Visual category matching Flutter `_TripResultItem` badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TripCategory {
    Tour,
    Building,
    Lab,
    Park,
    Gate,
}

/// Predefined BRIN autonomous trip matching `LocationsData.predefinedTrips`.
#[derive(Debug, Clone)]
pub struct PredefinedTrip {
    pub name: String,
    pub dest_label: String,
    pub description: String,
    pub category: TripCategory,
    pub destination: GpsCoord,
    pub waypoints: Vec<GpsCoord>,
}

impl PredefinedTrip {
    /// Reference autonomous cruise speed (20 km/h = 5.556 m/s, matching Flutter `TripData`).
    pub const CRUISE_SPEED_MPS: f64 = 20.0 * 1000.0 / 3600.0;

    /// Total Haversine distance in meters along waypoints to destination.
    #[must_use]
    pub fn total_distance_m(&self) -> f64 {
        if self.waypoints.is_empty() {
            return 0.0;
        }
        let mut total: f64 = self.waypoints.windows(2).map(|w| haversine_m(w[0], w[1])).sum();
        if let Some(&last) = self.waypoints.last() {
            let tail = haversine_m(last, self.destination);
            if tail > 3.0 {
                total += tail;
            }
        }
        total
    }

    #[must_use]
    pub fn total_distance_km(&self) -> f64 {
        self.total_distance_m() / 1000.0
    }

    /// Compact English ETA (`'20 sec'`, `'1 min'`).
    #[must_use]
    pub fn formatted_duration(&self) -> String {
        let secs = (self.total_distance_m() / Self::CRUISE_SPEED_MPS).round() as u64;
        if secs < 55 {
            format!("{} sec", secs.max(5))
        } else {
            let mins = ((secs as f64) / 60.0).round() as u64;
            format!("{} min", mins.max(1))
        }
    }

    /// Long English ETA (`'20 sec'`, `'1 min'`).
    #[must_use]
    pub fn formatted_duration_long(&self) -> String {
        let secs = (self.total_distance_m() / Self::CRUISE_SPEED_MPS).round() as u64;
        if secs < 55 {
            format!("{} sec", secs.max(5))
        } else {
            let mins = ((secs as f64) / 60.0).round() as u64;
            format!("{} min", mins.max(1))
        }
    }
}

/// Named point of interest on the offline campus map.
#[derive(Debug, Clone)]
pub struct MapPoi {
    pub name: String,
    pub category: String,
    pub coord: GpsCoord,
}

/// Building or campus boundary polygon.
#[derive(Debug, Clone)]
pub struct MapPolygon {
    pub name: String,
    pub category: String,
    pub ring: Vec<GpsCoord>,
}

/// Road or internal route polyline.
#[derive(Debug, Clone)]
pub struct MapPolyline {
    pub name: String,
    pub points: Vec<GpsCoord>,
}

/// Complete offline map dataset parsed from bundled BRIN Bandung assets + 6 CBF trips.
#[derive(Debug, Clone, Default)]
pub struct OfflineMapBundle {
    pub pois: Vec<MapPoi>,
    pub polygons: Vec<MapPolygon>,
    pub roads: Vec<MapPolyline>,
    pub mission_name: String,
    pub mission_waypoints: Vec<GpsCoord>,
    pub predefined_trips: Vec<PredefinedTrip>,
}

impl OfflineMapBundle {
    /// Load bundled BRIN GeoJSON, mission JSON, and the 6 exact Flutter CBF trips.
    #[must_use]
    pub fn load_default() -> Self {
        let mut bundle = Self {
            mission_name: "BRIN Waypoint Mission".to_owned(),
            predefined_trips: build_brin_predefined_trips(),
            ..Self::default()
        };

        parse_geojson_into(BRIN_COMPLETE_GEOJSON, &mut bundle);
        if bundle.roads.is_empty() {
            parse_geojson_into(BRIN_INTERNAL_ROUTE_GEOJSON, &mut bundle);
        }
        parse_mission_into(BRIN_MISSION_JSON, &mut bundle);
        bundle
    }

    /// Default map center matching Flutter `NavigationPage` (`-6.881378, 107.611548`).
    #[must_use]
    pub fn default_center(&self) -> GpsCoord {
        GpsCoord { lat: -6.881_377_969_504_214, lon: 107.611_547_613_599_56 }
    }
}

/// Exact 33-waypoint BRIN CBF route table migrated from `lib/data/waypoints.dart`.
const BRIN_CBF_33: [(f64, f64); 33] = [
    (-6.882_483_58, 107.610_738_32),
    (-6.882_438_01, 107.610_754_95),
    (-6.882_414_14, 107.610_783_67),
    (-6.882_407_63, 107.610_827_51),
    (-6.882_409_80, 107.610_880_42),
    (-6.882_416_31, 107.610_934_84),
    (-6.882_420_65, 107.611_001_36),
    (-6.882_416_31, 107.611_039_15),
    (-6.882_398_95, 107.611_066_36),
    (-6.882_377_25, 107.611_084_50),
    (-6.882_351_21, 107.611_095_09),
    (-6.882_296_96, 107.611_102_65),
    (-6.882_201_48, 107.611_111_72),
    (-6.882_006_18, 107.611_131_37),
    (-6.881_800_03, 107.611_154_04),
    (-6.881_600_39, 107.611_175_21),
    (-6.881_405_08, 107.611_197_88),
    (-6.881_331_30, 107.611_206_95),
    (-6.881_274_88, 107.611_238_70),
    (-6.881_261_86, 107.611_285_56),
    (-6.881_266_20, 107.611_332_43),
    (-6.881_281_39, 107.611_465_46),
    (-6.881_296_58, 107.611_601_52),
    (-6.881_305_26, 107.611_696_76),
    (-6.881_335_64, 107.611_739_08),
    (-6.881_374_70, 107.611_748_16),
    (-6.881_428_95, 107.611_746_64),
    (-6.881_498_39, 107.611_736_06),
    (-6.881_563_50, 107.611_726_99),
    (-6.881_804_37, 107.611_701_29),
    (-6.882_006_18, 107.611_681_64),
    (-6.882_203_65, 107.611_658_96),
    (-6.882_405_46, 107.611_636_29),
];

fn slice_wps(count: usize) -> Vec<GpsCoord> {
    BRIN_CBF_33.iter().take(count).map(|&(lat, lon)| GpsCoord { lat, lon }).collect()
}

fn build_brin_predefined_trips() -> Vec<PredefinedTrip> {
    vec![
        PredefinedTrip {
            name: "Keliling Area BRIN (CBF Route)".to_owned(),
            dest_label: "Finish - BRIN".to_owned(),
            description: "Tour lengkap area BRIN menggunakan jalur CBF Navigation yang sudah teruji (33 waypoints)"
                .to_owned(),
            category: TripCategory::Tour,
            destination: GpsCoord { lat: -6.882_405_46, lon: 107.611_636_29 },
            waypoints: slice_wps(33),
        },
        PredefinedTrip {
            name: "Gedung 10 BRIN".to_owned(),
            dest_label: "Gedung 10 - BRIN".to_owned(),
            description: "Menuju Gedung 10 area BRIN via jalur CBF (13 waypoints)".to_owned(),
            category: TripCategory::Building,
            destination: GpsCoord { lat: -6.881_784_050_362_436, lon: 107.611_133_306_323_3 },
            waypoints: slice_wps(13),
        },
        PredefinedTrip {
            name: "Lab Autonomous BRIN".to_owned(),
            dest_label: "Lab Autonomous - BRIN".to_owned(),
            description: "Menuju Lab Autonomous area BRIN via jalur CBF (22 waypoints)".to_owned(),
            category: TripCategory::Lab,
            destination: GpsCoord { lat: -6.881_283_780_406_986, lon: 107.611_440_004_895_5 },
            waypoints: slice_wps(22),
        },
        PredefinedTrip {
            name: "Gedung 80 BRIN".to_owned(),
            dest_label: "Gedung 80 - BRIN".to_owned(),
            description: "Menuju Gedung 80 area BRIN via jalur CBF (4 waypoints)".to_owned(),
            category: TripCategory::Building,
            destination: GpsCoord { lat: -6.882_398_919_774_277, lon: 107.610_898_305_495 },
            waypoints: slice_wps(4),
        },
        PredefinedTrip {
            name: "Taman BRIN".to_owned(),
            dest_label: "Taman - BRIN".to_owned(),
            description: "Menuju Taman area BRIN via jalur CBF (24 waypoints)".to_owned(),
            category: TripCategory::Park,
            destination: GpsCoord { lat: -6.882_229_538_516_845, lon: 107.611_605_451_004_4 },
            waypoints: slice_wps(24),
        },
        PredefinedTrip {
            name: "Pos Satpam BRIN".to_owned(),
            dest_label: "Finish - BRIN".to_owned(),
            description: "Menuju Pos Satpam (Gerbang Keluar) via jalur CBF lengkap (33 waypoints)"
                .to_owned(),
            category: TripCategory::Gate,
            destination: GpsCoord { lat: -6.882_405_46, lon: 107.611_636_29 },
            waypoints: slice_wps(33),
        },
    ]
}

fn parse_geojson_into(raw: &str, out: &mut OfflineMapBundle) {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    let Some(features) = root.get("features").and_then(Value::as_array) else {
        return;
    };

    for feat in features {
        let props = feat.get("properties");
        let name = props
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("Unnamed")
            .to_owned();
        let category = props
            .and_then(|p| p.get("category"))
            .and_then(Value::as_str)
            .unwrap_or("area")
            .to_owned();

        let Some(geom) = feat.get("geometry") else {
            continue;
        };
        let geom_type = geom.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(coords) = geom.get("coordinates") else {
            continue;
        };

        match geom_type {
            "Point" => {
                if let Some(pt) = parse_lon_lat(coords) {
                    out.pois.push(MapPoi { name, category, coord: pt });
                }
            }
            "LineString" => {
                let pts = parse_coord_list(coords);
                if pts.len() >= 2 {
                    out.roads.push(MapPolyline { name, points: pts });
                }
            }
            "Polygon" => {
                if let Some(first_ring) = coords.as_array().and_then(|rings| rings.first()) {
                    let ring = parse_coord_list(first_ring);
                    if ring.len() >= 3 {
                        out.polygons.push(MapPolygon { name, category, ring });
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_mission_into(raw: &str, out: &mut OfflineMapBundle) {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    if let Some(name) = root.get("mission_name").and_then(Value::as_str) {
        out.mission_name = name.to_owned();
    }
    let Some(wps) = root.get("waypoints").and_then(Value::as_array) else {
        return;
    };
    for wp in wps {
        let lat = wp.get("latitude").and_then(Value::as_f64);
        let lon = wp.get("longitude").and_then(Value::as_f64);
        let kind = wp.get("type").and_then(Value::as_str).unwrap_or("path");
        let name = wp.get("name").and_then(Value::as_str).unwrap_or("Waypoint");
        if let (Some(lat), Some(lon)) = (lat, lon) {
            let coord = GpsCoord { lat, lon };
            if !coord.is_valid() {
                continue;
            }
            if kind == "path" {
                out.mission_waypoints.push(coord);
            } else {
                out.pois.push(MapPoi {
                    name: name.to_owned(),
                    category: "mission_poi".to_owned(),
                    coord,
                });
            }
        }
    }
}

fn parse_lon_lat(v: &Value) -> Option<GpsCoord> {
    let arr = v.as_array()?;
    let lon = arr.first()?.as_f64()?;
    let lat = arr.get(1)?.as_f64()?;
    let c = GpsCoord { lat, lon };
    c.is_valid().then_some(c)
}

fn parse_coord_list(v: &Value) -> Vec<GpsCoord> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter().filter_map(parse_lon_lat).collect()
}

/// Convert WGS84 `(lat, lon)` to normalized Web Mercator `(x, y)` in `[0, 1]`.
#[must_use]
pub fn latlon_to_mercator(c: GpsCoord) -> (f64, f64) {
    let lat_clamped = c.lat.clamp(-85.051_128_78, 85.051_128_78).to_radians();
    let x = (c.lon + 180.0) / 360.0;
    let y = (1.0 - (lat_clamped.tan() + 1.0 / lat_clamped.cos()).ln() / std::f64::consts::PI) * 0.5;
    (x, y)
}

/// Convert normalized Web Mercator `(x, y)` back to WGS84 `GpsCoord`.
#[must_use]
pub fn mercator_to_latlon(x: f64, y: f64) -> GpsCoord {
    let lon = x * 360.0 - 180.0;
    let n = std::f64::consts::PI * (1.0 - 2.0 * y);
    let lat = n.sinh().atan().to_degrees();
    GpsCoord { lat: lat.clamp(-85.0, 85.0), lon: lon.clamp(-180.0, 180.0) }
}

/// Great-circle Haversine distance in meters.
#[must_use]
pub fn haversine_m(a: GpsCoord, b: GpsCoord) -> f64 {
    const EARTH_R: f64 = 6_371_000.0;
    let dlat = (b.lat - a.lat).to_radians();
    let dlon = (b.lon - a.lon).to_radians();
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let h = (dlat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon * 0.5).sin().powi(2);
    2.0 * EARTH_R * h.sqrt().min(1.0).asin()
}

/// Compass bearing in degrees `[0, 360)` from `a` to `b`.
#[must_use]
pub fn bearing_deg(a: GpsCoord, b: GpsCoord) -> f64 {
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let dlon = (b.lon - a.lon).to_radians();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// Shortest signed angular difference `target - current` in `[-180, 180)`.
#[must_use]
pub fn angle_diff_deg(target: f64, current: f64) -> f64 {
    ((target - current + 540.0) % 360.0) - 180.0
}

/// Smooth angular interpolation in degrees `[0, 360)`.
#[must_use]
pub fn blend_angles_deg(current: f64, target: f64, weight: f64) -> f64 {
    (current + angle_diff_deg(target, current) * weight + 360.0) % 360.0
}

/// Remaining distance along the route polyline from `current` in kilometers.
#[must_use]
pub fn remaining_route_distance_km(
    current: GpsCoord,
    route_wps: &[GpsCoord],
    dest: Option<GpsCoord>,
) -> f64 {
    if route_wps.is_empty() {
        return dest.map_or(0.0, |d| haversine_m(current, d) / 1000.0);
    }
    let mut best_idx = 0usize;
    let mut best_d = f64::INFINITY;
    for (i, &wp) in route_wps.iter().enumerate() {
        let d = haversine_m(current, wp);
        if d < best_d {
            best_d = d;
            best_idx = i;
        }
    }
    let mut rem_m = best_d;
    for w in route_wps[best_idx..].windows(2) {
        rem_m += haversine_m(w[0], w[1]);
    }
    if let (Some(&last), Some(d)) = (route_wps.last(), dest) {
        let tail = haversine_m(last, d);
        if tail > 3.0 {
            rem_m += tail;
        }
    }
    rem_m / 1000.0
}

/// Format live ETA string matching Flutter `_formatTravelTime` (`'0 minute'`, `'1 minute'`).
#[must_use]
pub fn format_eta_minutes(distance_km: f64, speed_kmh: f64) -> String {
    let spd = speed_kmh.max(12.0);
    let mins = ((distance_km / spd) * 60.0).floor() as u64;
    if mins == 1 {
        "1 minute".to_owned()
    } else {
        format!("{mins} minute")
    }
}

/// 8-wind cardinal label matching Flutter `HeadingHUD`.
#[must_use]
pub fn heading_to_cardinal(heading_deg: f64) -> &'static str {
    const DIRS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let idx = (((heading_deg.rem_euclid(360.0)) / 45.0).round() as usize) % 8;
    DIRS[idx]
}
