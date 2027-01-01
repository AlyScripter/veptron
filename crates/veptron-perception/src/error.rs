//! Error types for `veptron-perception`.

use thiserror::Error;

/// Errors produced by calibration loading, ONNX inference, or perception processing.
#[derive(Debug, Error)]
pub enum PerceptionError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("calibration error: {0}")]
    Calibration(String),

    #[error("ONNX Runtime error: {0}")]
    OnnxRuntime(String),

    #[error("invalid model or tensor layout: {0}")]
    InvalidTensor(String),

    #[error("domain validation error: {0}")]
    Core(#[from] veptron_core::CoreError),
}
