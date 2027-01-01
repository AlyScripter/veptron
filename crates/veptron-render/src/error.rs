//! Error types for `veptron-render`.

use thiserror::Error;

/// Errors produced while loading 3D assets or initializing GPU resources.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("glTF/GLB load error: {0}")]
    Gltf(String),

    #[error("3D asset `{0}` contained no drawable triangle geometry")]
    EmptyMesh(String),
}
