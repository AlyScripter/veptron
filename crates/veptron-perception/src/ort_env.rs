//! Shared ONNX Runtime environment initialization with platform-aware EP priority.
//!
//! Priority:
//! - Linux ARM64 (Jetson Xavier NX): `TensorRT (FP16 + cache)` -> `CUDA` -> `CPU`
//! - Windows (Development): `CUDA` -> `DirectML` -> `CPU`

#[cfg(feature = "ai-onnx")]
use std::sync::{Arc, OnceLock};

#[cfg(feature = "ai-onnx")]
use ort::environment::Environment;
#[cfg(feature = "ai-onnx")]
use ort::ep;

#[cfg(feature = "ai-onnx")]
use crate::error::PerceptionError;

/// Human-readable active execution provider summary shown in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionBackend {
    TensorRtOrCuda,
    CudaOrDirectMl,
    CpuOnly,
    Disabled,
}

impl ExecutionBackend {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TensorRtOrCuda => "TensorRT FP16 / CUDA",
            Self::CudaOrDirectMl => "CUDA / DirectML / CPU",
            Self::CpuOnly => "CPU",
            Self::Disabled => "Disabled (geometric only)",
        }
    }
}

#[cfg(feature = "ai-onnx")]
static ORT_ENV: OnceLock<Arc<Environment>> = OnceLock::new();

/// Initialize or return the shared ONNX Runtime environment without panicking.
#[cfg(feature = "ai-onnx")]
pub fn shared_ort_env() -> Result<(Arc<Environment>, ExecutionBackend), PerceptionError> {
    let backend = active_backend_hint();
    if let Some(env) = ORT_ENV.get() {
        return Ok((Arc::clone(env), backend));
    }

    let env = build_env()?;
    let arc = Arc::new(env);
    let _ = ORT_ENV.set(Arc::clone(&arc));
    Ok((ORT_ENV.get().map_or(arc, Arc::clone), backend))
}

#[cfg(feature = "ai-onnx")]
fn active_backend_hint() -> ExecutionBackend {
    #[cfg(target_os = "linux")]
    {
        ExecutionBackend::TensorRtOrCuda
    }
    #[cfg(target_os = "windows")]
    {
        ExecutionBackend::CudaOrDirectMl
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        ExecutionBackend::CpuOnly
    }
}

#[cfg(feature = "ai-onnx")]
fn build_env() -> Result<Environment, PerceptionError> {
    #[cfg(all(target_os = "linux", feature = "tensorrt"))]
    {
        let cache_dir = std::env::var("VEPTRON_TRT_CACHE_DIR").unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_owned());
            format!("{home}/.cache/veptron/trt")
        });
        let _ = std::fs::create_dir_all(&cache_dir);
        let trt = ep::TensorRT::default()
            .with_fp16(true)
            .with_engine_cache(true)
            .with_engine_cache_path(cache_dir)
            .build();
        return ort::init()
            .with_name("veptron-perception")
            .with_execution_providers([
                trt,
                ep::CUDA::default().build(),
                ep::CPU::default().build(),
            ])
            .build()
            .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()));
    }

    #[cfg(all(target_os = "linux", not(feature = "tensorrt")))]
    {
        return ort::init()
            .with_name("veptron-perception")
            .with_execution_providers([ep::CUDA::default().build(), ep::CPU::default().build()])
            .build()
            .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()));
    }

    #[cfg(target_os = "windows")]
    {
        ort::init()
            .with_name("veptron-perception")
            .with_execution_providers([
                ep::CUDA::default().build(),
                ep::DirectML::default().build(),
                ep::CPU::default().build(),
            ])
            .build()
            .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        ort::init()
            .with_name("veptron-perception")
            .with_execution_providers([ep::CPU::default().build()])
            .build()
            .map_err(|e| PerceptionError::OnnxRuntime(e.to_string()))
    }
}
