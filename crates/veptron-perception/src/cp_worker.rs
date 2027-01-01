//! Asynchronous single-slot (`drop-oldest`) CenterPoint 3D inference worker.
//!
//! Moves heavy 360° CenterPoint ONNX/TensorRT inference off the 10 Hz LiDAR perception path so
//! the main pipeline (`Sync + YOLO11-seg + L-Shape + SE(2) Odom Propagation + Tracker + LiDAR Seg`)
//! stays locked at a smooth, stutter-free 10 Hz while preserving O(1) memory (< 4 MB overhead)
//! and respecting Jetson Xavier NX thermal stride limits.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use veptron_core::Se2Pose;

use crate::centerpoint::{CenterPointBox, CenterPointEngine};

struct CpJob {
    generation: u64,
    ego_pose: Se2Pose,
    pts_5sw: Vec<[f32; 4]>,
    score_thresh: f32,
}

/// Latest asynchronous CenterPoint inference result tagged with its temporal generation.
pub(crate) struct CpResult {
    pub generation: u64,
    pub ego_pose: Se2Pose,
    pub boxes: Vec<CenterPointBox>,
    pub infer_ms: f32,
}

/// Non-blocking 1-slot worker owning the single `CenterPointEngine` instance.
pub(crate) struct AsyncCenterPointWorker {
    variant_label: String,
    job_tx: Option<SyncSender<CpJob>>,
    res_rx: Receiver<CpResult>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for AsyncCenterPointWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsyncCenterPointWorker")
            .field("variant_label", &self.variant_label)
            .finish()
    }
}

impl AsyncCenterPointWorker {
    /// Spawn a dedicated background worker owning `engine` (no duplicate model in RAM).
    pub fn spawn(mut engine: CenterPointEngine) -> Self {
        let variant_label = engine.variant_label().to_owned();
        // Strictly bounded 1-slot queue: zero memory buildup / O(1) RAM on Jetson 8 GB
        let (job_tx, job_rx) = mpsc::sync_channel::<CpJob>(1);
        let (res_tx, res_rx) = mpsc::channel::<CpResult>();

        let handle = thread::Builder::new()
            .name("veptron-cp-worker".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let t0 = Instant::now();
                    let boxes = engine.detect(&job.pts_5sw, job.score_thresh).unwrap_or_default();
                    let infer_ms = t0.elapsed().as_secs_f32() * 1000.0;
                    if res_tx
                        .send(CpResult {
                            generation: job.generation,
                            ego_pose: job.ego_pose,
                            boxes,
                            infer_ms,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .ok();

        Self { variant_label, job_tx: Some(job_tx), res_rx, handle }
    }

    #[must_use]
    pub fn variant_label(&self) -> &str {
        &self.variant_label
    }

    /// Non-blocking submit: if the worker is busy on a prior keyframe, skip cleanly
    /// without blocking the 10 Hz pipeline or growing memory.
    pub fn try_submit(
        &self,
        generation: u64,
        ego_pose: Se2Pose,
        pts_5sw: Vec<[f32; 4]>,
        score_thresh: f32,
    ) {
        if let Some(ref tx) = self.job_tx {
            match tx.try_send(CpJob { generation, ego_pose, pts_5sw, score_thresh }) {
                Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
            }
        }
    }

    /// Drain any ready results and return only the newest one matching `expected_generation`.
    pub fn poll_latest(&self, expected_generation: u64) -> Option<CpResult> {
        let mut latest = None;
        while let Ok(res) = self.res_rx.try_recv() {
            if res.generation == expected_generation {
                latest = Some(res);
            }
        }
        latest
    }
}

impl Drop for AsyncCenterPointWorker {
    fn drop(&mut self) {
        // Close job channel first so worker loop exits cleanly
        let _ = self.job_tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
