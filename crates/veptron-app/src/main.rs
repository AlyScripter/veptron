//! VEPTRON — Native Rust Desktop Entry Point (`eframe` + `wgpu`).

#![forbid(unsafe_code)]

mod app;
mod runtime;

use std::path::PathBuf;
use std::sync::Arc;

use image::imageops::FilterType;
use veptron_storage::{init_logging, AppConfig};

use crate::app::VeptronApp;

const APP_LOGO_WEBP: &[u8] = include_bytes!("../../../assets/images/logo-brin.webp");

fn load_app_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(APP_LOGO_WEBP).ok()?;
    let resized = img.resize_exact(128, 128, FilterType::Lanczos3).to_rgba8();
    let (width, height) = resized.dimensions();
    Some(Arc::new(egui::IconData { rgba: resized.into_raw(), width, height }))
}

fn main() -> anyhow::Result<()> {
    let log_path = PathBuf::from("logs").join("veptron.log");
    init_logging(Some(log_path.as_path()));
    tracing::info!("starting VEPTRON (Rust + wgpu)");

    let config_path = PathBuf::from("config").join("veptron_config.toml");
    let config = AppConfig::load_or_default(&config_path);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("VEPTRON")
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([1024.0, 640.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options =
        eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, ..Default::default() };

    eframe::run_native(
        "VEPTRON",
        native_options,
        Box::new(move |cc| {
            let app = VeptronApp::new(cc, config, config_path)?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|err| anyhow::anyhow!("eframe failed: {err}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use veptron_core::{AppCommand, StreamHealth};
    use veptron_storage::AppConfig;

    use crate::runtime::BackendHandle;

    #[test]
    fn test_backend_runtime_e2e_estop_and_real_rosbag_if_present(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let cfg = AppConfig {
            rig_extrinsics_path: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("config")
                .join("rig_extrinsics.json")
                .display()
                .to_string(),
            ..AppConfig::default()
        };

        let mut backend = BackendHandle::spawn(&cfg, None)?;

        // Wait for worker thread & ONNX sessions to finish cold initialization
        let init_start = Instant::now();
        while backend.state_rx.borrow().perception.active_ep == "Geometric fallback"
            && !backend.state_rx.borrow().perception.yolo_loaded
            && init_start.elapsed() < Duration::from_secs(12)
        {
            if backend.state_rx.has_changed().unwrap_or(false) {
                let _ = backend.state_rx.borrow_and_update();
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("E2E perception initialized: {:?}", backend.state_rx.borrow().perception);

        // 1. Verify E-Stop safety interlock roundtrip
        backend.cmd_tx.blocking_send(AppCommand::TriggerEmergencyStop)?;
        let t0 = Instant::now();
        while !backend.state_rx.borrow().estop_latched && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(backend.state_rx.borrow().estop_latched);

        backend.cmd_tx.blocking_send(AppCommand::ReleaseEmergencyStop)?;
        let t1 = Instant::now();
        while backend.state_rx.borrow().estop_latched && t1.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!backend.state_rx.borrow().estop_latched);

        // 2. If real Rosbag_Rute_02.bag exists, verify full end-to-end zero-disk playback
        let sample_bag = Path::new(
            r"D:\KULIAH SMT 7\MAGANG\dashboard-veptron\pipeline\rosbags\Rosbag_Rute_02.bag",
        );
        if sample_bag.exists() {
            backend
                .cmd_tx
                .blocking_send(AppCommand::OpenBag { path: sample_bag.display().to_string() })?;
            backend.cmd_tx.blocking_send(AppCommand::BagSetSpeed(4.0))?;
            backend.cmd_tx.blocking_send(AppCommand::BagPlay)?;

            let start = Instant::now();
            let mut got_scene = false;
            while start.elapsed() < Duration::from_secs(8) {
                if let Some(ref sc) = *backend.scene_rx.borrow() {
                    if !sc.points.is_empty() {
                        got_scene = true;
                        eprintln!(
                            "E2E veptron-app frame #{}: {} pts, {} objs, {:.1} ms",
                            sc.frame_idx,
                            sc.points.len(),
                            sc.objects.len(),
                            sc.stats.total_ms
                        );
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            assert!(got_scene, "expected real LidarSceneFrame from E2E backend playback");
            assert_eq!(backend.state_rx.borrow().stream_health, StreamHealth::Live);
            backend.cmd_tx.blocking_send(AppCommand::BagStop)?;
        }

        backend.shutdown();
        Ok(())
    }
}
