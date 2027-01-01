//! Native GPU 3D rendering engine (`wgpu` + MSAA 4x) for the VEPTRON LiDAR 3D viewport.
//!
//! Renders 6-class semantic point cloud billboards, instanced solid shaded 3D bounding boxes,
//! ground grid / distance rings, causal path ribbon, and the MEVI `.glb` ego vehicle.

#![forbid(unsafe_code)]

pub mod callback;
pub mod camera;
pub mod error;
pub mod geometry;
pub mod glb;
mod pipelines;
pub mod renderer;

pub use callback::Lidar3dCallback;
pub use camera::{LidarPovMode, OrbitCamera, MIN_REAR_CUTOFF_M};
pub use error::RenderError;
pub use geometry::{BoxInstance, LineVertex, MeshVertex, SceneUniforms};
pub use glb::{EgoCarMesh, EGO_CANONICAL_LENGTH_M};
pub use renderer::{Lidar3dRenderer, LidarRenderOptions, RenderFrameParams};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use std::path::PathBuf;
    use veptron_core::PathKind;

    #[test]
    fn test_load_real_mevi3d_glb_normalized() -> Result<(), Box<dyn std::error::Error>> {
        let glb_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("models")
            .join("mevi3d.glb");
        assert!(glb_path.exists(), "mevi3d.glb asset missing");

        let mesh = EgoCarMesh::load_glb(&glb_path)?;
        assert!(!mesh.vertices.is_empty());
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);

        let (mut min_v, mut max_v) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for v in &mesh.vertices {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite());
            assert!(v.normal[0].is_finite() && v.normal[1].is_finite() && v.normal[2].is_finite());
            let p = Vec3::from_array(v.pos);
            min_v = min_v.min(p);
            max_v = max_v.max(p);
        }
        let span = max_v - min_v;
        eprintln!(
            "mevi3d.glb: {} verts, {} tris, min={min_v:?}, max={max_v:?}, span={span:?}",
            mesh.vertices.len(),
            mesh.indices.len() / 3
        );
        // Normalized MEVI rests on z = 0 with exact 1:1 physical dimensions (1475 × 990 × 1470 mm)
        assert!(min_v.z.abs() < 0.02);
        assert!((span.x - EGO_CANONICAL_LENGTH_M).abs() < 0.01);
        assert!((span.y - 0.990).abs() < 0.01);
        assert!((span.z - 1.470).abs() < 0.01);
        Ok(())
    }

    #[test]
    fn test_orbit_camera_presets_and_projection() {
        let mut cam = OrbitCamera::preset(LidarPovMode::Bev);
        let vp = cam.view_proj(16.0 / 9.0);
        assert!(vp.is_finite());

        // Ego origin (0, 0, 0) must project inside the viewport in BEV mode
        let proj = cam.project_to_viewport(Vec3::new(10.0, 0.0, 0.5), [0.0, 0.0], [1280.0, 720.0]);
        assert!(proj.is_some());
        if let Some([sx, sy]) = proj {
            assert!((0.0..=1280.0).contains(&sx));
            assert!((0.0..=720.0).contains(&sy));
        }

        // Orbit/pan/zoom clamping safety
        cam.orbit_drag(100.0, -5000.0);
        assert!((0.12..=1.55).contains(&cam.elevation));
        cam.zoom_scroll(50_000.0);
        assert!((4.0..=150.0).contains(&cam.distance));

        cam.set_mode(LidarPovMode::Chase3d);
        assert_eq!(cam.mode, LidarPovMode::Chase3d);
        assert!(cam.view_proj(16.0 / 9.0).is_finite());
    }

    #[test]
    fn test_gpu_struct_alignment_and_overlay_lines() {
        assert_eq!(std::mem::size_of::<MeshVertex>(), 40);
        assert_eq!(std::mem::size_of::<LineVertex>(), 28);
        assert_eq!(std::mem::size_of::<BoxInstance>(), 48);
        assert_eq!(std::mem::size_of::<SceneUniforms>() % 16, 0);

        let mut lines = Vec::new();
        let path = [[0.0_f32, 0.0], [5.0, 0.2], [10.0, 0.6]];
        geometry::build_overlay_lines(
            true,
            true,
            true,
            &path,
            PathKind::MissionRoute,
            &[],
            &mut lines,
        );
        assert!(lines.len() >= 480);
        assert_eq!(lines.len() % 2, 0);
    }

    #[test]
    fn test_headless_wgpu_renderer_and_wgsl_validation() -> Result<(), Box<dyn std::error::Error>> {
        use egui_wgpu::wgpu;
        use veptron_core::{
            LidarPointGpu, LidarSceneFrame, ObjectClass, PerceptionTimingStats, TrackedObject3D,
        };

        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        rt.block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let Ok(adapter) = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: false,
                    ..Default::default()
                })
                .await
            else {
                // Headless CI without GPU adapter: skip gracefully
                return Ok(());
            };
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
                .map_err(|e| format!("request_device failed: {e}"))?;

            let glb_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("assets")
                .join("models")
                .join("mevi3d.glb");

            let mut renderer = Lidar3dRenderer::new(
                &device,
                wgpu::TextureFormat::Bgra8Unorm,
                Some(glb_path.as_path()),
            );

            let scene = LidarSceneFrame {
                frame_idx: 1,
                timestamp_s: 1.0,
                points: vec![
                    LidarPointGpu { pos: [5.0, 0.0, 0.1], class_id: 1 },
                    LidarPointGpu { pos: [8.0, 1.5, 0.8], class_id: 4 },
                    LidarPointGpu { pos: [6.0, -1.2, 0.9], class_id: 5 },
                ],
                objects: vec![TrackedObject3D {
                    track_id: 7,
                    class: ObjectClass::Car,
                    score: 0.92,
                    bbox2d: [100.0, 100.0, 220.0, 200.0],
                    cx: 8.0,
                    cy: 1.5,
                    cz: 0.75,
                    length: 4.2,
                    width: 1.8,
                    height: 1.5,
                    yaw_rad: 0.1,
                    distance_m: 8.14,
                    is_lidar_ok: true,
                }],
                path_ego: vec![[0.0, 0.0], [5.0, 0.1], [10.0, 0.4]],
                path_kind: PathKind::MissionRoute,
                stats: PerceptionTimingStats::default(),
            };

            let cam = OrbitCamera::preset(LidarPovMode::Bev);
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.prepare_and_render_offscreen(
                &device,
                &queue,
                &mut encoder,
                RenderFrameParams {
                    viewport_px: [640, 360],
                    camera: &cam,
                    options: LidarRenderOptions::default(),
                    scene: Some(&scene),
                },
            );
            queue.submit(std::iter::once(encoder.finish()));
            let _ = device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
            eprintln!(
                "Headless wgpu MSAA-4x offscreen pass OK on adapter: {}",
                adapter.get_info().name
            );
            Ok(())
        })
    }
}
