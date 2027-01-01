//! Strongly-typed domain models for VEPTRON perception, telemetry, and control.

use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::error::CoreError;
use crate::{MAX_JPEG_BYTES, MAX_LIDAR_POINTS};

/// Semantic LiDAR point classes (6-class VEPTRON palette).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LidarClass {
    #[default]
    Unknown = 0,
    Road = 1,
    Vegetation = 2,
    Building = 3,
    Vehicle = 4,
    Person = 5,
}

impl LidarClass {
    /// Convert a raw class ID into a valid `LidarClass`.
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Road,
            2 => Self::Vegetation,
            3 => Self::Building,
            4 => Self::Vehicle,
            5 => Self::Person,
            _ => Self::Unknown,
        }
    }

    /// Canonical class display name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Road => "Road",
            Self::Vegetation => "Vegetation",
            Self::Building => "Building",
            Self::Vehicle => "Vehicle",
            Self::Person => "Person",
        }
    }

    /// Canonical sRGB color `[r, g, b]` matching Flutter `_fallbackClassColors`.
    #[must_use]
    pub const fn default_rgb(self) -> [u8; 3] {
        match self {
            Self::Unknown => [0xE6, 0x00, 0x7E],
            Self::Road => [0x1F, 0x4E, 0x9C],
            Self::Vegetation => [0x2E, 0x8B, 0x2E],
            Self::Building => [0xC9, 0x7B, 0x2E],
            Self::Vehicle => [0x00, 0xE5, 0xFF],
            Self::Person => [0xFF, 0x4D, 0x4D],
        }
    }
}

/// Detected 3D object classes following Autoware Universe / VEPTRON HMI standards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ObjectClass {
    Car,
    Truck,
    Bus,
    Motorcycle,
    Bicycle,
    Person,
    #[default]
    Obstacle,
}

impl ObjectClass {
    /// Parse a class string from detector / ROS JSON.
    #[must_use]
    pub fn from_label(label: &str) -> Self {
        match label {
            "Car" => Self::Car,
            "Truck" => Self::Truck,
            "Bus" => Self::Bus,
            "Motorcycle" => Self::Motorcycle,
            "Bicycle" => Self::Bicycle,
            "Person" => Self::Person,
            _ => Self::Obstacle,
        }
    }

    /// English HMI display label.
    #[must_use]
    pub const fn hmi_label(self) -> &'static str {
        match self {
            Self::Car => "Car",
            Self::Truck => "Truck",
            Self::Bus => "Bus",
            Self::Motorcycle => "Motorcycle",
            Self::Bicycle => "Bicycle",
            Self::Person => "Person",
            Self::Obstacle => "Obstacle",
        }
    }

    /// Corresponding semantic LiDAR point class.
    #[must_use]
    pub const fn lidar_class(self) -> LidarClass {
        match self {
            Self::Person => LidarClass::Person,
            _ => LidarClass::Vehicle,
        }
    }

    /// Default HMI box color `[r, g, b]`.
    #[must_use]
    pub const fn default_rgb(self) -> [u8; 3] {
        match self {
            Self::Car => [0x7B, 0x2C, 0xBF],
            Self::Truck => [0x0E, 0xA5, 0xE9],
            Self::Bus => [0x63, 0x66, 0xF1],
            Self::Motorcycle => [0xF9, 0x73, 0x16],
            Self::Bicycle => [0x22, 0xC5, 0x5E],
            Self::Person => [0xE0, 0x00, 0x00],
            Self::Obstacle => [0xFA, 0xCC, 0x15],
        }
    }
}

/// GPU-ready LiDAR vertex (16 bytes, zero-copy `bytemuck::Pod`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable, Serialize, Deserialize)]
pub struct LidarPointGpu {
    pub pos: [f32; 3],
    pub class_id: u32,
}

/// Raw LiDAR point unpacked from ROS1 `sensor_msgs/PointCloud2`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LidarRawPoint {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub intensity: f32,
    pub ring: u16,
    pub time: f32,
}

/// Raw 3D LiDAR scan in memory (validated finite & bounded).
#[derive(Debug, Clone)]
pub struct LidarScanRaw {
    pub timestamp_s: f64,
    pub points: Vec<LidarRawPoint>,
}

impl LidarScanRaw {
    /// Validate scan size and timestamp finiteness.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.timestamp_s.is_finite() {
            return Err(CoreError::NonFiniteFloat { field: "LidarScanRaw.timestamp_s" });
        }
        if self.points.len() > MAX_LIDAR_POINTS {
            return Err(CoreError::PayloadLimitExceeded {
                kind: "lidar_points",
                actual: self.points.len(),
                limit: MAX_LIDAR_POINTS,
            });
        }
        Ok(())
    }
}

/// Uncompressed RGB8 camera image in RAM (zero-disk).
#[derive(Debug, Clone)]
pub struct RgbFrame {
    pub timestamp_s: f64,
    pub width: u32,
    pub height: u32,
    pub rgb8: Vec<u8>,
}

impl RgbFrame {
    /// Validate frame dimensions and byte buffer size.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.timestamp_s.is_finite() {
            return Err(CoreError::NonFiniteFloat { field: "RgbFrame.timestamp_s" });
        }
        let expected = (self.width as usize).saturating_mul(self.height as usize).saturating_mul(3);
        if self.rgb8.len() != expected {
            return Err(CoreError::LengthMismatch {
                kind: "rgb8",
                expected,
                actual: self.rgb8.len(),
            });
        }
        Ok(())
    }
}

/// Encoded JPEG frame received from MJPEG stream.
#[derive(Debug, Clone)]
pub struct EncodedJpegFrame {
    pub timestamp_s: f64,
    pub bytes: Vec<u8>,
}

impl EncodedJpegFrame {
    /// Validate JPEG frame payload limit.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.bytes.len() > MAX_JPEG_BYTES {
            return Err(CoreError::PayloadLimitExceeded {
                kind: "mjpeg_frame",
                actual: self.bytes.len(),
                limit: MAX_JPEG_BYTES,
            });
        }
        Ok(())
    }
}

/// Depth image (`f32` meters, row-major) in RAM for camera-LiDAR fusion.
#[derive(Debug, Clone)]
pub struct DepthFrame {
    pub timestamp_s: f64,
    pub width: u32,
    pub height: u32,
    pub depth_m: Vec<f32>,
}

impl DepthFrame {
    /// Validate depth dimensions and element count.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.timestamp_s.is_finite() {
            return Err(CoreError::NonFiniteFloat { field: "DepthFrame.timestamp_s" });
        }
        let expected = (self.width as usize).saturating_mul(self.height as usize);
        if self.depth_m.len() != expected {
            return Err(CoreError::LengthMismatch {
                kind: "depth_m",
                expected,
                actual: self.depth_m.len(),
            });
        }
        Ok(())
    }
}

/// Camera intrinsic calibration matrix from `/camera_info`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraIntrinsics {
    pub width: u32,
    pub height: u32,
    pub k: [[f64; 3]; 3],
    pub d: Vec<f64>,
}

impl Default for CameraIntrinsics {
    /// Calibrated ZED 2i 640x360 fallback intrinsics.
    fn default() -> Self {
        Self {
            width: 640,
            height: 360,
            k: [[264.0, 0.0, 320.0], [0.0, 264.0, 180.0], [0.0, 0.0, 1.0]],
            d: vec![0.0; 5],
        }
    }
}

/// 9-DoF IMU sample.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ImuSample {
    pub timestamp_s: f64,
    pub roll_deg: f64,
    pub pitch_deg: f64,
    pub yaw_deg: f64,
    pub angular_vel: [f64; 3],
    pub linear_accel: [f64; 3],
}

/// Vehicle odometry pose in world frame.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct OdomPose {
    pub timestamp_s: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw_rad: f64,
    pub vx: f64,
    pub vy: f64,
    pub wz: f64,
}

/// WGS84 GPS coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct GpsCoord {
    pub lat: f64,
    pub lon: f64,
}

impl GpsCoord {
    /// Returns true if latitude and longitude are finite and within valid WGS84 bounds.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.lat.is_finite()
            && self.lon.is_finite()
            && (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
    }
}

/// Causal 3D tracked object in leveled ego frame (`+x` forward, `+y` left, `+z` up).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackedObject3D {
    pub track_id: i64,
    pub class: ObjectClass,
    pub score: f32,
    pub bbox2d: [f32; 4],
    pub cx: f32,
    pub cy: f32,
    pub cz: f32,
    pub length: f32,
    pub width: f32,
    pub height: f32,
    pub yaw_rad: f32,
    pub distance_m: f32,
    pub is_lidar_ok: bool,
}

/// Source kind for the ego-frame path ribbon rendered in the LiDAR 3D viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PathKind {
    #[default]
    None,
    MissionRoute,
    PredictedKinematic,
}

/// Per-stage latency telemetry reported in Settings and LiDAR 3D signature pill.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PerceptionTimingStats {
    pub sync_ms: f32,
    pub yolo_ms: f32,
    pub centerpoint_ms: f32,
    pub fusion_ms: f32,
    pub lidar_seg_ms: f32,
    pub total_ms: f32,
    pub fps: f32,
    pub point_count: usize,
    pub object_count: usize,
}

/// Complete GPU-ready perception snapshot streamed to UI via `watch<Arc<LidarSceneFrame>>`.
#[derive(Debug, Clone, Default)]
pub struct LidarSceneFrame {
    pub frame_idx: u64,
    pub timestamp_s: f64,
    pub points: Vec<LidarPointGpu>,
    pub objects: Vec<TrackedObject3D>,
    pub path_ego: Vec<[f32; 2]>,
    pub path_kind: PathKind,
    pub stats: PerceptionTimingStats,
}

/// Snapshot of scalar vehicle telemetry for Data charts, Peta HUD, and CSV Recorder.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub timestamp_s: f64,
    pub gps: Option<GpsCoord>,
    pub speed_kmh: f64,
    pub steering_angle_deg: f64,
    pub cte_m: f64,
    pub heading_error_deg: f64,
    pub cbf_barrier_value: f64,
    pub cbf_active: bool,
    pub nearest_obstacle_m: f64,
    pub obstacle_position: String,
    pub battery_pct: f64,
    pub distance_traveled_m: f64,
    pub imu: ImuSample,
    pub odom: Option<OdomPose>,
    pub lidar_min_m: f64,
    pub lidar_max_m: f64,
    pub lidar_point_count: usize,
}

/// Runtime AI model profile selectable in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PerceptionProfile {
    #[default]
    Balanced,
    UltraLite,
    HighAccuracy,
}

impl PerceptionProfile {
    /// Human-readable label (sentence case per unslop).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced (Jetson)",
            Self::UltraLite => "Ultra-lite",
            Self::HighAccuracy => "High accuracy",
        }
    }

    /// Keyframe stride for CenterPoint 3D detection (`0` disables CenterPoint).
    #[must_use]
    pub const fn centerpoint_stride(self) -> usize {
        match self {
            Self::Balanced => 3,
            Self::UltraLite => 0,
            Self::HighAccuracy => 2,
        }
    }
}

/// Active sensor ingestion mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DataSourceMode {
    #[default]
    DirectRosbag,
    LiveVehicle,
}

/// Unified sensor packet emitted by BOTH `DirectBagSource` and `LiveRosSource`.
#[derive(Debug, Clone)]
pub enum RawSensorPacket {
    Lidar(Arc<LidarScanRaw>),
    Rgb(Arc<RgbFrame>),
    Depth(Arc<DepthFrame>),
    CameraInfo(CameraIntrinsics),
    Imu(ImuSample),
    Odom(OdomPose),
    Latitude { timestamp_s: f64, value: f64 },
    Longitude { timestamp_s: f64, value: f64 },
    VelocityMs { timestamp_s: f64, value: f64 },
    SteeringAngleDeg { timestamp_s: f64, value: f64 },
    CteMeters { timestamp_s: f64, value: f64 },
    HeadingErrorDeg { timestamp_s: f64, value: f64 },
    YawRad { timestamp_s: f64, value: f64 },
    BatteryPct { timestamp_s: f64, value: f64 },
    CbfBarrier { timestamp_s: f64, value: f64 },
    CbfActive { timestamp_s: f64, active: bool },
    ObstacleDistance { timestamp_s: f64, meters: f64 },
}

/// CSV recording trigger mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RecordingMode {
    #[default]
    Manual,
    AutoGoal,
    Continuous,
}

/// Commands sent from `veptron-ui` to backend workers via bounded MPSC channel.
#[derive(Debug, Clone)]
pub enum AppCommand {
    ConnectLive {
        ros_ws_url: String,
        camera_mjpeg_url: String,
        use_native_ros1: bool,
    },
    Disconnect,
    OpenBag {
        path: String,
    },
    BagPlay,
    BagPause,
    BagStop,
    BagSeekFraction(f64),
    BagSetSpeed(f64),
    BagSetLoop(bool),
    SetPerceptionProfile(PerceptionProfile),
    SetMissionRoute {
        name: String,
        waypoints: Vec<GpsCoord>,
    },
    StartTrip {
        trip_name: String,
        description: String,
        destination: GpsCoord,
        waypoints: Vec<GpsCoord>,
    },
    StartNavigation,
    CancelNavigation,
    TriggerEmergencyStop,
    ReleaseEmergencyStop,
    StartCsvRecording {
        mode: RecordingMode,
        rate_hz: u32,
    },
    StopCsvRecording,
    RefreshWeather,
}

/// Validate a WebSocket URL (`ws://` or `wss://`).
pub fn validate_ws_url(url: &str) -> Result<(), CoreError> {
    let trimmed = url.trim();
    if (trimmed.starts_with("ws://") || trimmed.starts_with("wss://")) && trimmed.len() > 6 {
        Ok(())
    } else {
        Err(CoreError::InvalidUrl { url: url.to_string(), allowed: "ws:// or wss://" })
    }
}

/// Validate an HTTP(S) URL (`http://` or `https://`).
pub fn validate_http_url(url: &str) -> Result<(), CoreError> {
    let trimmed = url.trim();
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://")) && trimmed.len() > 8 {
        Ok(())
    } else {
        Err(CoreError::InvalidUrl { url: url.to_string(), allowed: "http:// or https://" })
    }
}
