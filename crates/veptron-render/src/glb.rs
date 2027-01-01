//! Native glTF / GLB loader for the MEVI ego vehicle (`assets/models/mevi3d.glb`).
//!
//! Eliminates Chromium WebView2, `LocalAssetServerService`, and 20k-line hardcoded Dart meshes.

use std::path::Path;

use glam::{Mat4, Vec3};

use crate::error::RenderError;
use crate::geometry::MeshVertex;

/// True 1:1 physical MEVI ego vehicle dimensions in meters (`1475 × 990 × 1470 mm`).
pub const EGO_CANONICAL_LENGTH_M: f32 = 1.475;
pub const EGO_CANONICAL_WIDTH_M: f32 = 0.990;
pub const EGO_CANONICAL_HEIGHT_M: f32 = 1.470;

/// Loaded GPU-ready triangle mesh for the MEVI ego vehicle.
#[derive(Debug, Clone)]
pub struct EgoCarMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

impl EgoCarMesh {
    /// Load and normalize a `.glb` / `.gltf` vehicle mesh into ROS ego coordinates
    /// (`+X` forward, `+Y` left, `+Z` up, resting on `z = 0`, length = `4.2 m`).
    pub fn load_glb(path: impl AsRef<Path>) -> Result<Self, RenderError> {
        let path_ref = path.as_ref();
        let (doc, buffers, _images) =
            gltf::import(path_ref).map_err(|e| RenderError::Gltf(e.to_string()))?;

        let mut raw_verts: Vec<MeshVertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        for scene in doc.scenes() {
            for node in scene.nodes() {
                collect_node(&node, Mat4::IDENTITY, &buffers, &mut raw_verts, &mut indices);
            }
        }

        if raw_verts.is_empty() || indices.is_empty() {
            return Err(RenderError::EmptyMesh(path_ref.display().to_string()));
        }

        // Convert glTF right-handed Y-up -> ROS ego Z-up (+X forward, +Y left, +Z up).
        // Rotate +90 deg around X maps glTF +Y -> +Z and glTF +Z -> -Y; then inspect horizontal
        // bounding extent so the longest horizontal axis aligns cleanly with +X (vehicle length).
        let rot_yup_to_zup = Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        for v in &mut raw_verts {
            let p = rot_yup_to_zup.transform_point3(Vec3::from_array(v.pos));
            let n =
                rot_yup_to_zup.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero();
            v.pos = p.to_array();
            v.normal = if n.length_squared() > 1e-4 { n.to_array() } else { [0.0, 0.0, 1.0] };
        }

        let (mut min_v, mut max_v) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for v in &raw_verts {
            let p = Vec3::from_array(v.pos);
            min_v = min_v.min(p);
            max_v = max_v.max(p);
        }
        let ext = max_v - min_v;

        // If the model's longest horizontal axis lies along Y, rotate +90° about Z so the
        // front windshield faces +X (forward) and the rear taillight faces -X (toward chase camera).
        if ext.y > ext.x * 1.15 {
            let rot_z = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
            min_v = Vec3::splat(f32::INFINITY);
            max_v = Vec3::splat(f32::NEG_INFINITY);
            for v in &mut raw_verts {
                let p = rot_z.transform_point3(Vec3::from_array(v.pos));
                let n = rot_z.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero();
                v.pos = p.to_array();
                v.normal = n.to_array();
                min_v = min_v.min(p);
                max_v = max_v.max(p);
            }
        }

        let span = max_v - min_v;
        // Exact 1:1 physical MEVI dimensions: 1475 × 990 × 1470 mm (length × width × height).
        let sx = EGO_CANONICAL_LENGTH_M / span.x.max(1e-3);
        let sy = EGO_CANONICAL_WIDTH_M / span.y.max(1e-3);
        let sz = EGO_CANONICAL_HEIGHT_M / span.z.max(1e-3);
        let cx = 0.5 * (min_v.x + max_v.x);
        let cy = 0.5 * (min_v.y + max_v.y);
        let z_min = min_v.z;

        for v in &mut raw_verts {
            v.pos = [(v.pos[0] - cx) * sx, (v.pos[1] - cy) * sy, (v.pos[2] - z_min) * sz];
        }

        tracing::info!(
            path = %path_ref.display(),
            vertices = raw_verts.len(),
            triangles = indices.len() / 3,
            "loaded MEVI ego .glb mesh"
        );

        Ok(Self { vertices: raw_verts, indices })
    }

    /// Graceful procedural low-poly fallback ego car (zero panic if `.glb` is missing).
    #[must_use]
    pub fn fallback_procedural() -> Self {
        let (mut verts, indices) = crate::geometry::build_unit_cube_solid();
        for v in &mut verts {
            v.pos[0] *= 4.2;
            v.pos[1] *= 1.85;
            v.pos[2] = (v.pos[2] + 0.5) * 1.45;
            v.color = [0.92, 0.94, 0.97, 1.0];
        }
        Self { vertices: verts, indices }
    }
}

fn collect_node(
    node: &gltf::Node<'_>,
    parent_tf: Mat4,
    buffers: &[gltf::buffer::Data],
    out_verts: &mut Vec<MeshVertex>,
    out_indices: &mut Vec<u32>,
) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent_tf * local;

    if let Some(mesh) = node.mesh() {
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let Some(pos_iter) = reader.read_positions() else {
                continue;
            };
            let positions: Vec<[f32; 3]> = pos_iter.collect();
            if positions.is_empty() {
                continue;
            }
            let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(Iterator::collect);
            let base_color = prim.material().pbr_metallic_roughness().base_color_factor();
            // Keep studio-clay legibility: brighten near-black unlit PBR defaults slightly
            let color = [
                base_color[0].clamp(0.14, 0.96),
                base_color[1].clamp(0.14, 0.96),
                base_color[2].clamp(0.14, 0.96),
                1.0,
            ];

            let base_idx = out_verts.len() as u32;
            let local_indices: Vec<u32> = match reader.read_indices() {
                Some(idx_iter) => idx_iter.into_u32().collect(),
                None => (0..positions.len() as u32).collect(),
            };

            // Transform vertices into root node space
            let mut world_pos = Vec::with_capacity(positions.len());
            for &p in &positions {
                world_pos.push(world.transform_point3(Vec3::from_array(p)));
            }

            let mut computed_normals = vec![Vec3::ZERO; positions.len()];
            if let Some(ref ns) = normals {
                for (i, &n) in ns.iter().enumerate() {
                    if let Some(slot) = computed_normals.get_mut(i) {
                        *slot = world.transform_vector3(Vec3::from_array(n)).normalize_or_zero();
                    }
                }
            } else {
                let (tris, _) = local_indices.as_chunks::<3>();
                for &[i0, i1, i2] in tris {
                    if let (Some(&p0), Some(&p1), Some(&p2)) = (
                        world_pos.get(i0 as usize),
                        world_pos.get(i1 as usize),
                        world_pos.get(i2 as usize),
                    ) {
                        let fnrm = (p1 - p0).cross(p2 - p0).normalize_or_zero();
                        for &idx in &[i0 as usize, i1 as usize, i2 as usize] {
                            if let Some(slot) = computed_normals.get_mut(idx) {
                                *slot += fnrm;
                            }
                        }
                    }
                }
                for n in &mut computed_normals {
                    *n = n.normalize_or_zero();
                }
            }

            for (i, wp) in world_pos.into_iter().enumerate() {
                let n = computed_normals
                    .get(i)
                    .copied()
                    .filter(|v| v.length_squared() > 1e-4)
                    .unwrap_or(Vec3::Y);
                out_verts.push(MeshVertex { pos: wp.to_array(), normal: n.to_array(), color });
            }
            for idx in local_indices {
                out_indices.push(base_idx + idx);
            }
        }
    }

    for child in node.children() {
        collect_node(&child, world, buffers, out_verts, out_indices);
    }
}
