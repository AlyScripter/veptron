//! Error types for `veptron-core`.

use thiserror::Error;

/// Domain validation and state-machine errors.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CoreError {
    /// A floating-point input was `NaN` or infinite.
    #[error("non-finite floating point value in field `{field}`")]
    NonFiniteFloat { field: &'static str },

    /// A payload exceeded configured DoS / OOM safety limits.
    #[error("payload `{kind}` exceeded limit: {actual} > {limit}")]
    PayloadLimitExceeded { kind: &'static str, actual: usize, limit: usize },

    /// Buffer or pixel data dimensions did not match byte length.
    #[error("buffer length mismatch for `{kind}`: expected {expected}, got {actual}")]
    LengthMismatch { kind: &'static str, expected: usize, actual: usize },

    /// A URL failed scheme validation (`ws://`, `wss://`, `http://`, `https://`).
    #[error("invalid URL `{url}`: expected one of {allowed}")]
    InvalidUrl { url: String, allowed: &'static str },

    /// Safety interlock blocked a vehicle control transition.
    #[error("safety interlock rejected action: {reason}")]
    SafetyInterlock { reason: String },
}
