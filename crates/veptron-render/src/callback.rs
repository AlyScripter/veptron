//! `egui_wgpu::CallbackTrait` bridge embedding `Lidar3dRenderer` inside any `egui` viewport rect.

use std::sync::Arc;

use egui::PaintCallbackInfo;
use egui_wgpu::wgpu;
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, ScreenDescriptor};
use veptron_core::LidarSceneFrame;

use crate::camera::OrbitCamera;
use crate::renderer::{Lidar3dRenderer, LidarRenderOptions, RenderFrameParams};

/// Per-frame `egui_wgpu` paint callback for the LiDAR 3D GPU viewport.
#[derive(Debug, Clone)]
pub struct Lidar3dCallback {
    pub scene: Option<Arc<LidarSceneFrame>>,
    pub camera: OrbitCamera,
    pub options: LidarRenderOptions,
    pub viewport_points: [f32; 2],
}

impl Lidar3dCallback {
    /// Wrap this callback into an `egui::PaintCallback` ready for `ui.painter().add(...)`.
    #[must_use]
    pub fn into_paint_callback(self, rect: egui::Rect) -> egui::PaintCallback {
        Callback::new_paint_callback(rect, self)
    }
}

impl CallbackTrait for Lidar3dCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(renderer) = callback_resources.get_mut::<Lidar3dRenderer>() else {
            return Vec::new();
        };
        let ppp = screen_descriptor.pixels_per_point.max(0.5);
        let px_w = (self.viewport_points[0] * ppp).round().max(16.0) as u32;
        let px_h = (self.viewport_points[1] * ppp).round().max(16.0) as u32;
        renderer.prepare_and_render_offscreen(
            device,
            queue,
            egui_encoder,
            RenderFrameParams {
                viewport_px: [px_w, px_h],
                camera: &self.camera,
                options: self.options,
                scene: self.scene.as_deref(),
            },
        );
        Vec::new()
    }

    fn paint(
        &self,
        _info: PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        if let Some(renderer) = callback_resources.get::<Lidar3dRenderer>() {
            renderer.paint_blit(render_pass);
        }
    }
}
