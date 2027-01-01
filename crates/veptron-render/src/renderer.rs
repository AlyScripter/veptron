//! Persistent `wgpu` 3D Renderer (MSAA 4x offscreen + Depth32Float + Blit into `egui`).
//!
//! Pre-allocates vertex/instance buffers so steady-state 60 FPS rendering performs zero
//! per-frame GPU buffer allocations and uploads point clouds only when `frame_idx` changes.

use std::borrow::Cow;
use std::path::Path;

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt as _;
use veptron_core::{LidarPointGpu, LidarSceneFrame, MAX_LIDAR_POINTS};

use crate::camera::{LidarPovMode, OrbitCamera};
use crate::geometry::{
    build_overlay_lines, build_unit_cube_solid, build_unit_cube_wireframe, BoxInstance, LineVertex,
    SceneUniforms,
};
use crate::glb::EgoCarMesh;
use crate::pipelines::{
    create_blit_pipeline, create_box_solid_pipeline, create_box_wire_pipeline, create_ego_pipeline,
    create_line_pipeline, create_point_pipeline, DEPTH_FORMAT, MSAA_SAMPLES, OFFSCREEN_FORMAT,
};

const INITIAL_POINT_CAP: usize = 65_536;
const INITIAL_BOX_CAP: usize = 256;
const INITIAL_LINE_CAP: usize = 8_192;

/// User-controlled visual options for the LiDAR 3D viewport.
#[derive(Debug, Clone, Copy)]
pub struct LidarRenderOptions {
    pub is_dark: bool,
    pub show_boxes: bool,
    pub show_path: bool,
    pub show_rings: bool,
    pub ego_yaw_rad: f32,
}

impl Default for LidarRenderOptions {
    fn default() -> Self {
        Self {
            is_dark: false,
            show_boxes: true,
            show_path: true,
            show_rings: true,
            ego_yaw_rad: 0.0,
        }
    }
}

/// Per-frame parameters passed into [`Lidar3dRenderer::prepare_and_render_offscreen`].
#[derive(Debug, Clone, Copy)]
pub struct RenderFrameParams<'a> {
    pub viewport_px: [u32; 2],
    pub camera: &'a OrbitCamera,
    pub options: LidarRenderOptions,
    pub scene: Option<&'a LidarSceneFrame>,
}

struct OffscreenTargets {
    width: u32,
    height: u32,
    msaa_view: wgpu::TextureView,
    resolve_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    blit_bind_group: wgpu::BindGroup,
}

/// Persistent GPU resources stored once in `egui_wgpu::CallbackResources`.
pub struct Lidar3dRenderer {
    uniform_buf: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    blit_bind_group_layout: wgpu::BindGroupLayout,
    blit_sampler: wgpu::Sampler,

    point_pipeline: wgpu::RenderPipeline,
    ego_pipeline: wgpu::RenderPipeline,
    box_solid_pipeline: wgpu::RenderPipeline,
    box_wire_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,

    // Persistent geometry buffers
    point_buf: wgpu::Buffer,
    point_cap: usize,
    point_count: u32,
    last_uploaded_frame_idx: Option<u64>,

    ego_vbuf: wgpu::Buffer,
    ego_ibuf: wgpu::Buffer,
    ego_index_count: u32,

    cube_solid_vbuf: wgpu::Buffer,
    cube_solid_ibuf: wgpu::Buffer,
    cube_solid_index_count: u32,
    cube_wire_vbuf: wgpu::Buffer,

    box_inst_buf: wgpu::Buffer,
    box_inst_cap: usize,
    box_count: u32,

    line_buf: wgpu::Buffer,
    line_cap: usize,
    line_count: u32,

    // Reusable CPU scratch buffers (zero steady-state allocations)
    box_scratch: Vec<BoxInstance>,
    line_scratch: Vec<LineVertex>,

    offscreen: Option<OffscreenTargets>,
}

impl std::fmt::Debug for Lidar3dRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lidar3dRenderer")
            .field("point_count", &self.point_count)
            .field("box_count", &self.box_count)
            .field("line_count", &self.line_count)
            .finish()
    }
}

impl Lidar3dRenderer {
    /// Create all GPU pipelines and upload the MEVI `.glb` ego vehicle once.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        ego_glb_path: Option<&Path>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("veptron_lidar_3d_wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders.wgsl"))),
        });

        let init_uniforms =
            SceneUniforms::new(glam::Mat4::IDENTITY, 0.0, 1280.0, 720.0, false, 2.4);
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("veptron_scene_uniforms"),
            contents: bytemuck::bytes_of(&init_uniforms),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("veptron_scene_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veptron_scene_bg"),
            layout: &scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veptron_scene_pl"),
            bind_group_layouts: &[Some(&scene_bgl)],
            immediate_size: 0,
        });

        let blit_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("veptron_blit_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("veptron_blit_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let blit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veptron_blit_pl"),
            bind_group_layouts: &[Some(&blit_bind_group_layout)],
            immediate_size: 0,
        });

        let point_pipeline = create_point_pipeline(device, &scene_layout, &shader);
        let ego_pipeline = create_ego_pipeline(device, &scene_layout, &shader);
        let box_solid_pipeline = create_box_solid_pipeline(device, &scene_layout, &shader);
        let box_wire_pipeline = create_box_wire_pipeline(device, &scene_layout, &shader);
        let line_pipeline = create_line_pipeline(device, &scene_layout, &shader);
        let blit_pipeline = create_blit_pipeline(device, &blit_layout, &shader, target_format);

        // Load MEVI ego car .glb (graceful procedural fallback if absent)
        let ego_mesh = ego_glb_path
            .and_then(|p| match EgoCarMesh::load_glb(p) {
                Ok(m) => Some(m),
                Err(err) => {
                    tracing::warn!(error = %err, "falling back to procedural ego car mesh");
                    None
                }
            })
            .unwrap_or_else(EgoCarMesh::fallback_procedural);

        let ego_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("veptron_ego_vbuf"),
            contents: bytemuck::cast_slice(&ego_mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ego_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("veptron_ego_ibuf"),
            contents: bytemuck::cast_slice(&ego_mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let ego_index_count = ego_mesh.indices.len() as u32;

        let (cube_verts, cube_indices) = build_unit_cube_solid();
        let cube_solid_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("veptron_cube_solid_vbuf"),
            contents: bytemuck::cast_slice(&cube_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let cube_solid_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("veptron_cube_solid_ibuf"),
            contents: bytemuck::cast_slice(&cube_indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let cube_solid_index_count = cube_indices.len() as u32;

        let cube_wire_verts = build_unit_cube_wireframe();
        let cube_wire_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("veptron_cube_wire_vbuf"),
            contents: bytemuck::cast_slice(&cube_wire_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let point_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("veptron_lidar_points_vbuf"),
            size: (INITIAL_POINT_CAP * std::mem::size_of::<LidarPointGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let box_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("veptron_box_inst_buf"),
            size: (INITIAL_BOX_CAP * std::mem::size_of::<BoxInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let line_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("veptron_line_buf"),
            size: (INITIAL_LINE_CAP * std::mem::size_of::<LineVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            uniform_buf,
            scene_bind_group,
            blit_bind_group_layout,
            blit_sampler,
            point_pipeline,
            ego_pipeline,
            box_solid_pipeline,
            box_wire_pipeline,
            line_pipeline,
            blit_pipeline,
            point_buf,
            point_cap: INITIAL_POINT_CAP,
            point_count: 0,
            last_uploaded_frame_idx: None,
            ego_vbuf,
            ego_ibuf,
            ego_index_count,
            cube_solid_vbuf,
            cube_solid_ibuf,
            cube_solid_index_count,
            cube_wire_vbuf,
            box_inst_buf,
            box_inst_cap: INITIAL_BOX_CAP,
            box_count: 0,
            line_buf,
            line_cap: INITIAL_LINE_CAP,
            line_count: 0,
            box_scratch: Vec::with_capacity(64),
            line_scratch: Vec::with_capacity(2048),
            offscreen: None,
        }
    }

    fn ensure_offscreen(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let w = width.clamp(16, 4096);
        let h = height.clamp(16, 4096);
        if self.offscreen.as_ref().is_some_and(|t| t.width == w && t.height == h) {
            return;
        }
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let msaa_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("veptron_3d_msaa_color"),
            size,
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let resolve_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("veptron_3d_resolve_color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("veptron_3d_msaa_depth"),
            size,
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });

        let msaa_view = msaa_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let resolve_view = resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let blit_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veptron_blit_bg"),
            layout: &self.blit_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
            ],
        });

        self.offscreen = Some(OffscreenTargets {
            width: w,
            height: h,
            msaa_view,
            resolve_view,
            depth_view,
            blit_bind_group,
        });
    }

    /// Update GPU buffers and render the MSAA 4x offscreen 3D LiDAR scene.
    pub fn prepare_and_render_offscreen(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        params: RenderFrameParams<'_>,
    ) {
        let RenderFrameParams { viewport_px, camera, options, scene } = params;
        self.ensure_offscreen(device, viewport_px[0], viewport_px[1]);
        let Some(ref targets) = self.offscreen else {
            return;
        };

        let aspect = targets.width as f32 / targets.height.max(1) as f32;
        let point_size_px = if camera.mode == LidarPovMode::Bev { 2.4 } else { 2.8 };
        let uniforms = SceneUniforms::new(
            camera.view_proj(aspect),
            options.ego_yaw_rad,
            targets.width as f32,
            targets.height as f32,
            options.is_dark,
            point_size_px,
        );
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        // Upload point cloud only when a new frame arrives (or clear when stale/disconnected)
        match scene {
            Some(fr) => {
                if self.last_uploaded_frame_idx != Some(fr.frame_idx) {
                    let count = fr.points.len().min(MAX_LIDAR_POINTS);
                    if count > self.point_cap {
                        self.point_cap = count.next_power_of_two().min(MAX_LIDAR_POINTS);
                        self.point_buf = device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("veptron_lidar_points_vbuf"),
                            size: (self.point_cap * std::mem::size_of::<LidarPointGpu>()) as u64,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                    }
                    if count > 0 {
                        queue.write_buffer(
                            &self.point_buf,
                            0,
                            bytemuck::cast_slice(&fr.points[..count]),
                        );
                    }
                    self.point_count = count as u32;
                    self.last_uploaded_frame_idx = Some(fr.frame_idx);
                }

                // Update instanced 3D bounding boxes
                self.box_scratch.clear();
                if options.show_boxes {
                    for obj in &fr.objects {
                        self.box_scratch.push(BoxInstance::from_tracked(obj));
                    }
                }
                if self.box_scratch.len() > self.box_inst_cap {
                    self.box_inst_cap = self.box_scratch.len().next_power_of_two();
                    self.box_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("veptron_box_inst_buf"),
                        size: (self.box_inst_cap * std::mem::size_of::<BoxInstance>()) as u64,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                }
                if !self.box_scratch.is_empty() {
                    queue.write_buffer(
                        &self.box_inst_buf,
                        0,
                        bytemuck::cast_slice(&self.box_scratch),
                    );
                }
                self.box_count = self.box_scratch.len() as u32;

                // BEV distance arcs (hidden in 3D Chase mode) + Open3D waypoint path + heading arrows
                let show_rings = options.show_rings && camera.mode == LidarPovMode::Bev;
                build_overlay_lines(
                    options.is_dark,
                    show_rings,
                    options.show_path,
                    &fr.path_ego,
                    fr.path_kind,
                    if options.show_boxes { &fr.objects } else { &[] },
                    &mut self.line_scratch,
                );
            }
            None => {
                self.point_count = 0;
                self.box_count = 0;
                self.last_uploaded_frame_idx = None;
                let show_rings = options.show_rings && camera.mode == LidarPovMode::Bev;
                build_overlay_lines(
                    options.is_dark,
                    show_rings,
                    false,
                    &[],
                    veptron_core::PathKind::None,
                    &[],
                    &mut self.line_scratch,
                );
            }
        }

        if self.line_scratch.len() > self.line_cap {
            self.line_cap = self.line_scratch.len().next_power_of_two();
            self.line_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("veptron_line_buf"),
                size: (self.line_cap * std::mem::size_of::<LineVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !self.line_scratch.is_empty() {
            queue.write_buffer(&self.line_buf, 0, bytemuck::cast_slice(&self.line_scratch));
        }
        self.line_count = self.line_scratch.len() as u32;

        // Clear color matching Flutter BevPointCloudView (Dark #05070C, Light #F8FAFC)
        let clear = if options.is_dark {
            wgpu::Color { r: 0.020, g: 0.027, b: 0.047, a: 1.0 }
        } else {
            wgpu::Color { r: 0.973, g: 0.980, b: 0.988, a: 1.0 }
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("veptron_3d_offscreen_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.msaa_view,
                depth_slice: None,
                resolve_target: Some(&targets.resolve_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_bind_group(0, &self.scene_bind_group, &[]);

        // 1. Ground grid, BEV distance rings, causal path ribbon
        if self.line_count > 0 {
            pass.set_pipeline(&self.line_pipeline);
            pass.set_vertex_buffer(0, self.line_buf.slice(..));
            pass.draw(0..self.line_count, 0..1);
        }

        // 2. LiDAR 6-class semantic point cloud (instanced billboard quads)
        if self.point_count > 0 {
            pass.set_pipeline(&self.point_pipeline);
            pass.set_vertex_buffer(0, self.point_buf.slice(..));
            pass.draw(0..6, 0..self.point_count);
        }

        // 3. MEVI ego vehicle (.glb)
        if self.ego_index_count > 0 {
            pass.set_pipeline(&self.ego_pipeline);
            pass.set_vertex_buffer(0, self.ego_vbuf.slice(..));
            pass.set_index_buffer(self.ego_ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.ego_index_count, 0, 0..1);
        }

        // 4. Instanced 3D bounding boxes (translucent shaded faces + crisp wireframe edges)
        if self.box_count > 0 {
            pass.set_pipeline(&self.box_solid_pipeline);
            pass.set_vertex_buffer(0, self.cube_solid_vbuf.slice(..));
            pass.set_vertex_buffer(1, self.box_inst_buf.slice(..));
            pass.set_index_buffer(self.cube_solid_ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.cube_solid_index_count, 0, 0..self.box_count);

            pass.set_pipeline(&self.box_wire_pipeline);
            pass.set_vertex_buffer(0, self.cube_wire_vbuf.slice(..));
            pass.set_vertex_buffer(1, self.box_inst_buf.slice(..));
            pass.draw(0..24, 0..self.box_count);
        }
    }

    /// Blit the resolved MSAA-4x offscreen texture into `egui`'s active render pass.
    pub fn paint_blit(&self, render_pass: &mut wgpu::RenderPass<'static>) {
        let Some(ref targets) = self.offscreen else {
            return;
        };
        render_pass.set_pipeline(&self.blit_pipeline);
        render_pass.set_bind_group(0, &targets.blit_bind_group, &[]);
        render_pass.draw(0..3, 0..1);
    }
}
