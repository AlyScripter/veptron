//! Linux / Jetson Xavier NX Native ROS1 TCPROS transport configuration & feature gate.
//!
//! On Windows development machines, live vehicle telemetry connects via `rosbridge_websocket`.
//! On Jetson Xavier NX (Linux `aarch64`), this module provides the entry point for direct
//! zero-JSON TCPROS topic subscription when enabled in `Settings`.

use crate::error::TransportError;

/// Configuration for direct ROS1 Master / TCPROS connection on Linux Jetson.
#[derive(Debug, Clone)]
pub struct NativeRos1Config {
    pub master_uri: String,
    pub node_name: String,
}

impl Default for NativeRos1Config {
    fn default() -> Self {
        Self {
            master_uri: "http://127.0.0.1:11311".to_owned(),
            node_name: "/veptron_cockpit".to_owned(),
        }
    }
}

/// Check whether Native ROS1 TCPROS is active on the current target OS.
#[must_use]
pub const fn is_native_ros1_supported() -> bool {
    cfg!(all(target_os = "linux", feature = "native-ros1"))
}

/// Validate native ROS1 availability; returns a clear non-panicking fallback error otherwise.
pub fn validate_native_ros1(cfg: &NativeRos1Config) -> Result<(), TransportError> {
    if !is_native_ros1_supported() {
        return Err(TransportError::Unsupported(format!(
            "Native ROS1 TCPROS ({}) requires Linux build with --features native-ros1; falling back to rosbridge WebSocket",
            cfg.master_uri
        )));
    }
    Ok(())
}
