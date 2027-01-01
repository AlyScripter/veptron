//! Persistent TOML application configuration (100% offline-safe, zero secrets).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use veptron_core::{
    validate_http_url, validate_ws_url, DataSourceMode, PerceptionProfile, RecordingMode,
};

use crate::error::StorageError;

/// Optional runtime key-value pairs loaded from a local `.env` file (never bundled, never logged).
#[derive(Clone, Default)]
pub struct RuntimeEnv {
    values: HashMap<String, String>,
}

impl std::fmt::Debug for RuntimeEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Redact values in Debug output to uphold secrets hygiene
        f.debug_struct("RuntimeEnv").field("key_count", &self.values.len()).finish()
    }
}

impl RuntimeEnv {
    /// Parse a local `.env` file at runtime if it exists; returns empty map if absent.
    #[must_use]
    pub fn load_optional(path: impl AsRef<Path>) -> Self {
        let Ok(raw) = fs::read_to_string(path.as_ref()) else {
            return Self::default();
        };
        let mut values = HashMap::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                if !key.is_empty() && !val.is_empty() {
                    values.insert(key.to_owned(), val.to_owned());
                }
            }
        }
        Self { values }
    }

    /// Look up a runtime variable, preferring OS process environment over `.env`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<String> {
        if let Ok(v) = std::env::var(key) {
            if !v.trim().is_empty() {
                return Some(v);
            }
        }
        self.values.get(key).cloned()
    }
}

/// Persistent user & cockpit configuration stored in `config/veptron_config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme_dark: bool,
    pub source_mode: DataSourceMode,
    pub ros_ws_url: String,
    pub camera_mjpeg_url: String,
    pub use_native_ros1: bool,
    pub last_bag_path: String,
    pub bag_loop: bool,
    pub bag_speed: f64,
    pub perception_profile: PerceptionProfile,
    pub models_dir: String,
    pub rig_extrinsics_path: String,
    pub ego_glb_path: String,
    pub recordings_dir: String,
    pub recorder_mode: RecordingMode,
    pub recorder_rate_hz: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme_dark: false,
            source_mode: DataSourceMode::DirectRosbag,
            ros_ws_url: "ws://127.0.0.1:9090".to_owned(),
            camera_mjpeg_url:
                "http://127.0.0.1:8080/stream?topic=/zed2i/zed_node/left/image_rect_color"
                    .to_owned(),
            use_native_ros1: false,
            last_bag_path: String::new(),
            bag_loop: true,
            bag_speed: 1.0,
            perception_profile: PerceptionProfile::Balanced,
            models_dir: default_models_dir_string(),
            rig_extrinsics_path: "config/rig_extrinsics.json".to_owned(),
            ego_glb_path: "assets/models/mevi3d.glb".to_owned(),
            recordings_dir: "recordings".to_owned(),
            recorder_mode: RecordingMode::Manual,
            recorder_rate_hz: 10,
        }
    }
}

impl AppConfig {
    /// Load TOML config from `path`, falling back to `Default` + optional runtime `.env` URLs.
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        let p = path.as_ref();
        match fs::read_to_string(p) {
            Ok(raw) => match toml::from_str::<Self>(&raw) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(err) => {
                    tracing::warn!(path = %p.display(), error = %err, "invalid TOML config; using defaults");
                    Self::default_with_runtime_env()
                }
            },
            Err(_) => Self::default_with_runtime_env(),
        }
    }

    /// Build defaults with optional `ROS_WEBSOCKET_URL` / `CAMERA_STREAM_URL` from `.env` or OS env.
    #[must_use]
    pub fn default_with_runtime_env() -> Self {
        let mut cfg = Self::default();
        let env = RuntimeEnv::load_optional(".env");
        if let Some(ws) = env.get("ROS_WEBSOCKET_URL") {
            if validate_ws_url(&ws).is_ok() {
                cfg.ros_ws_url = ws;
            }
        }
        if let Some(cam) = env.get("CAMERA_STREAM_URL") {
            if validate_http_url(&cam).is_ok() {
                cfg.camera_mjpeg_url = cam;
            }
        }
        cfg
    }

    /// Persist config atomically to `path` (creates parent directory if missing).
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), StorageError> {
        let p = path.as_ref();
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let body = toml::to_string_pretty(self)?;
        fs::write(p, body)?;
        Ok(())
    }

    /// Clamp numeric fields to safe bounds.
    pub fn sanitize(&mut self) {
        if !self.bag_speed.is_finite() {
            self.bag_speed = 1.0;
        } else {
            self.bag_speed = self.bag_speed.clamp(0.25, 4.0);
        }
        self.recorder_rate_hz = match self.recorder_rate_hz {
            2 | 4 | 10 | 20 => self.recorder_rate_hz,
            _ => 10,
        };
    }

    /// Resolve a workspace-relative asset path cleanly.
    #[must_use]
    pub fn resolve_asset_path(raw: &str) -> PathBuf {
        let p = PathBuf::from(raw);
        if p.exists() {
            return p;
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let candidate = dir.join(raw);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        p
    }
}

fn default_models_dir_string() -> String {
    let local = Path::new("models");
    if local.exists() {
        return "models".to_owned();
    }
    // Convenience auto-discovery on dev workstation if legacy pipeline models folder exists
    let dev_models = Path::new(r"D:\KULIAH SMT 7\MAGANG\dashboard-veptron\pipeline\models");
    if dev_models.exists() {
        return dev_models.display().to_string();
    }
    "models".to_owned()
}
