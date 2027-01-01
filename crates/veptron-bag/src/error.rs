//! Error types for `veptron-bag`.

use thiserror::Error;

/// Errors returned while opening, indexing, streaming, or decoding a ROS1 `.bag` v2.0 file.
#[derive(Debug, Error)]
pub enum BagError {
    #[error("I/O error while reading rosbag: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid ROS1 bag v2.0 header magic")]
    InvalidMagic,

    #[error("unindexed rosbag (missing or zero index_pos)")]
    UnindexedBag,

    #[error("unsupported chunk compression: `{0}`")]
    UnsupportedCompression(String),

    #[error("chunk size limit exceeded ({actual} > {limit} bytes)")]
    ChunkTooLarge { actual: usize, limit: usize },

    #[error("malformed ROS1 record or truncated payload: {0}")]
    MalformedData(String),

    #[error("unsupported image encoding: `{0}`")]
    UnsupportedImageEncoding(String),

    #[error("validation error: {0}")]
    Core(#[from] veptron_core::CoreError),
}
