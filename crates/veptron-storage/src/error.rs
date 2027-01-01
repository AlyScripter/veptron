//! Typed error definitions for `veptron-storage`.

use thiserror::Error;

/// Errors returned by configuration, CSV recording, and logging storage operations.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse TOML configuration: {0}")]
    TomlDeserialize(#[from] toml::de::Error),
    #[error("failed to serialize TOML configuration: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("unsafe or invalid storage path: {0}")]
    InvalidPath(String),
}
