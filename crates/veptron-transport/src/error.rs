//! Typed error definitions for `veptron-transport`.

use thiserror::Error;
use veptron_core::CoreError;

/// Errors returned by WebSocket rosbridge, HTTP MJPEG, and Native ROS1 transport clients.
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("core validation error: {0}")]
    Core(#[from] CoreError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("WebSocket error: {0}")]
    WebSocket(String),
    #[error("MJPEG decode error: {0}")]
    Mjpeg(String),
    #[error("frame payload {actual} bytes exceeds safety limit {limit} bytes")]
    PayloadLimit { actual: usize, limit: usize },
    #[error("unsupported transport on this platform: {0}")]
    Unsupported(String),
}
