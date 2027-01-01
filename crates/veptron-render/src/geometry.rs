//! GPU-ready vertex/instance structures and procedural geometry builders.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use veptron_core::{ObjectClass, PathKind, TrackedObject3D};

use crate::camera::MIN_REAR_CUTOFF_M;

/// Vertex for solid shaded meshes (`mevi3d.glb` ego vehicle and solid 3D bounding boxes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Pod, Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

/// Vertex for crisp 3D lines (ground grid, distance rings, wireframe box edges, path ribbon).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Pod, Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

/// Per-instance GPU transform + color for instanced 3D bounding boxes (48 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Pod, Zeroable)]
pub struct BoxInstance {
    /// `[cx, cy, cz, yaw_rad]`
    pub center_yaw: [f32; 4],
    /// `[length, width, height, pad]`
    pub dims: [f32; 4],
    /// `[r, g, b, a]` in linear/sRGB float `0..1`
    pub color: [f32; 4],
}

impl BoxInstance {
    #[must_use]
    pub fn from_tracked(obj: &TrackedObject3D) -> Self {
        let [r, g, b] = obj.class.default_rgb();
        Self {
            center_yaw: [obj.cx, obj.cy, obj.cz, obj.yaw_rad],
            dims: [obj.length.max(0.3), obj.width.max(0.3), obj.height.max(0.3), 0.0],
            // Translucent glass fill matching Flutter `_drawSolidBox` (`0.26` alpha)
            color: [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 0.28],
        }
    }
}

/// Shared per-frame uniform block uploaded to WGSL shaders (`std140` / 16-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SceneUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub ego_model: [[f32; 4]; 4],
    /// `[viewport_w, viewport_h, point_size_px, is_dark]`
    pub viewport_params: [f32; 4],
    /// Semantic 6-class LiDAR colors (`Unknown..Person`).
    pub class_colors: [[f32; 4]; 6],
}

impl SceneUniforms {
    #[must_use]
    pub fn new(
        view_proj: Mat4,
        ego_yaw_rad: f32,
        viewport_w: f32,
        viewport_h: f32,
        is_dark: bool,
        point_size_px: f32,
    ) -> Self {
        let ego_model = Mat4::from_rotation_z(ego_yaw_rad);
        // Exact Flutter `_fallbackClassColors` 6-class palette
        let class_colors = [
            [0.902, 0.000, 0.494, 1.0], // 0 Unknown   #E6007E
            [0.122, 0.306, 0.612, 1.0], // 1 Road      #1F4E9C
            [0.180, 0.545, 0.180, 1.0], // 2 Vegetation #2E8B2E
            [0.788, 0.482, 0.180, 1.0], // 3 Building  #C97B2E
            [0.000, 0.898, 1.000, 1.0], // 4 Vehicle   #00E5FF
            [1.000, 0.302, 0.302, 1.0], // 5 Person    #FF4D4D
        ];

        Self {
            view_proj: view_proj.to_cols_array_2d(),
            ego_model: ego_model.to_cols_array_2d(),
            viewport_params: [
                viewport_w.max(1.0),
                viewport_h.max(1.0),
                point_size_px,
                if is_dark { 1.0 } else { 0.0 },
            ],
            class_colors,
        }
    }
}

/// Build unit cube (`[-0.5, 0.5]^3`) with crisp flat face normals for instanced 3D boxes.
#[must_use]
pub fn build_unit_cube_solid() -> (Vec<MeshVertex>, Vec<u32>) {
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        // +Z top
        ([0.0, 0.0, 1.0], [[-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [0.5, 0.5, 0.5], [-0.5, 0.5, 0.5]]),
        // -Z bottom
        (
            [0.0, 0.0, -1.0],
            [[-0.5, 0.5, -0.5], [0.5, 0.5, -0.5], [0.5, -0.5, -0.5], [-0.5, -0.5, -0.5]],
        ),
        // +X front
        ([1.0, 0.0, 0.0], [[0.5, -0.5, -0.5], [0.5, 0.5, -0.5], [0.5, 0.5, 0.5], [0.5, -0.5, 0.5]]),
        // -X back
        (
            [-1.0, 0.0, 0.0],
            [[-0.5, 0.5, -0.5], [-0.5, -0.5, -0.5], [-0.5, -0.5, 0.5], [-0.5, 0.5, 0.5]],
        ),
        // +Y left
        ([0.0, 1.0, 0.0], [[0.5, 0.5, -0.5], [-0.5, 0.5, -0.5], [-0.5, 0.5, 0.5], [0.5, 0.5, 0.5]]),
        // -Y right
        (
            [0.0, -1.0, 0.0],
            [[-0.5, -0.5, -0.5], [0.5, -0.5, -0.5], [0.5, -0.5, 0.5], [-0.5, -0.5, 0.5]],
        ),
    ];

    let mut verts = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (normal, quad) in faces {
        let base = verts.len() as u32;
        for pos in quad {
            verts.push(MeshVertex { pos, normal, color: [1.0, 1.0, 1.0, 1.0] });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (verts, indices)
}

/// Build unit cube 12-edge wireframe vertex pairs (24 vertices).
#[must_use]
pub fn build_unit_cube_wireframe() -> Vec<MeshVertex> {
    let c = [
        [-0.5, -0.5, -0.5],
        [0.5, -0.5, -0.5],
        [0.5, 0.5, -0.5],
        [-0.5, 0.5, -0.5],
        [-0.5, -0.5, 0.5],
        [0.5, -0.5, 0.5],
        [0.5, 0.5, 0.5],
        [-0.5, 0.5, 0.5],
    ];
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut out = Vec::with_capacity(24);
    for (a, b) in edges {
        out.push(MeshVertex { pos: c[a], normal: [0.0, 0.0, 1.0], color: [1.0, 1.0, 1.0, 1.0] });
        out.push(MeshVertex { pos: c[b], normal: [0.0, 0.0, 1.0], color: [1.0, 1.0, 1.0, 1.0] });
    }
    out
}

/// Populate Flutter-exact BEV distance arcs (`10..50m` clipped at `x >= -5m`),
/// rear cutoff baseline (`x = -5m`), Open3D-orange trajectory line, and vehicle heading arrows.
pub fn build_overlay_lines(
    is_dark: bool,
    show_bev_rings: bool,
    show_path: bool,
    path_ego: &[[f32; 2]],
    path_kind: PathKind,
    objects: &[TrackedObject3D],
    out: &mut Vec<LineVertex>,
) {
    out.clear();

    // Flutter `_drawGroundGrid`: concentric distance arcs (10, 20, 30, 40, 50m) clipped at x >= -5.0m
    // plus the horizontal rear cutoff line at x = -5.0m (hidden in 3D Chase POV).
    if show_bev_rings {
        let grid_color = if is_dark { [1.0, 1.0, 1.0, 0.08] } else { [0.0, 0.0, 0.0, 0.12] };
        let z = -0.01_f32;
        let steps = 48usize;
        for &radius in &[10.0_f32, 20.0, 30.0, 40.0, 50.0] {
            let max_angle = (MIN_REAR_CUTOFF_M / radius).clamp(-1.0, 1.0).acos();
            for s in 0..steps {
                let a0 = -max_angle + (2.0 * max_angle) * (s as f32 / steps as f32);
                let a1 = -max_angle + (2.0 * max_angle) * ((s + 1) as f32 / steps as f32);
                out.push(LineVertex {
                    pos: [radius * a0.cos(), radius * a0.sin(), z],
                    color: grid_color,
                });
                out.push(LineVertex {
                    pos: [radius * a1.cos(), radius * a1.sin(), z],
                    color: grid_color,
                });
            }
        }
        // Rear cutoff baseline at x = -5.0m
        out.push(LineVertex { pos: [MIN_REAR_CUTOFF_M, -80.0, z], color: grid_color });
        out.push(LineVertex { pos: [MIN_REAR_CUTOFF_M, 80.0, z], color: grid_color });
    }

    // Waypoint / predicted trajectory line matching Flutter `_waypointColor` (#FFA726 at z = 0.05)
    if show_path && path_ego.len() >= 2 && path_kind != PathKind::None {
        let wp_col = [1.000, 0.655, 0.149, 0.96];
        let zp = 0.05_f32;
        for win in path_ego.windows(2) {
            let p0 = Vec3::new(win[0][0], win[0][1], zp);
            let p1 = Vec3::new(win[1][0], win[1][1], zp);
            out.push(LineVertex { pos: p0.to_array(), color: wp_col });
            out.push(LineVertex { pos: p1.to_array(), color: wp_col });
        }
    }

    // Heading direction vector (+x local) for vehicles matching Flutter `_drawSolidBox`
    for obj in objects {
        if matches!(obj.class, ObjectClass::Person | ObjectClass::Obstacle) {
            continue;
        }
        let [r, g, b] = obj.class.default_rgb();
        let col = [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 0.95];
        let tip_len = obj.length.max(0.3) * 0.5 + 0.85;
        let (s, c) = obj.yaw_rad.sin_cos();
        out.push(LineVertex { pos: [obj.cx, obj.cy, obj.cz], color: col });
        out.push(LineVertex {
            pos: [obj.cx + tip_len * c, obj.cy + tip_len * s, obj.cz],
            color: col,
        });
    }
}
