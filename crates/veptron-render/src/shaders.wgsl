// VEPTRON 3D LiDAR WGSL Shaders (Point Cloud Billboards, Ego Mesh, Instanced 3D Boxes, Lines, Blit)

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    ego_model: mat4x4<f32>,
    viewport_params: vec4<f32>, // (width, height, point_size_px, is_dark)
    class_colors: array<vec4<f32>, 6>,
};

@group(0) @binding(0)
var<uniform> u_scene: SceneUniforms;

// ============================================================================
// 1. LIDAR POINT CLOUD (Instanced Screen-Space Quads — crisp on DX12 & Vulkan!)
// ============================================================================
struct PointOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_point_cloud(
    @builtin(vertex_index) vid: u32,
    @location(0) world_pos: vec3<f32>,
    @location(1) class_id: u32,
) -> PointOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    let corner = quad[vid];
    let clip = u_scene.view_proj * vec4<f32>(world_pos, 1.0);
    let pt_px = u_scene.viewport_params.z;
    let ndc_offset = vec2<f32>(
        corner.x * pt_px / max(u_scene.viewport_params.x, 1.0),
        corner.y * pt_px / max(u_scene.viewport_params.y, 1.0),
    );

    let safe_cls = min(class_id, 5u);
    var out: PointOut;
    out.clip_pos = vec4<f32>(clip.xy + ndc_offset * clip.w, clip.z, clip.w);
    out.color = u_scene.class_colors[safe_cls];
    out.uv = corner;
    return out;
}

@fragment
fn fs_point_cloud(in: PointOut) -> @location(0) vec4<f32> {
    if (dot(in.uv, in.uv) > 1.0) {
        discard;
    }
    return in.color;
}

// ============================================================================
// 2. SOLID SHADED EGO CAR MESH (Studio Clay Hemisphere + Directional Lighting)
// ============================================================================
struct MeshOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_ego_mesh(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
) -> MeshOut {
    let wp = u_scene.ego_model * vec4<f32>(pos, 1.0);
    let wn = normalize((u_scene.ego_model * vec4<f32>(normal, 0.0)).xyz);
    var out: MeshOut;
    out.clip_pos = u_scene.view_proj * wp;
    out.normal = wn;
    out.color = color;
    return out;
}

@fragment
fn fs_solid_shaded(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let sun_dir = normalize(vec3<f32>(0.45, 0.35, 0.82));
    let ndl = max(dot(n, sun_dir), 0.0);
    let hemi = 0.55 + 0.25 * max(n.z, 0.0);
    let lit = clamp(hemi + 0.45 * ndl, 0.35, 1.15);
    return vec4<f32>(in.color.rgb * lit, in.color.a);
}

// ============================================================================
// 3. INSTANCED 3D BOUNDING BOXES (Solid Faces & Wireframe Edges)
// ============================================================================
@vertex
fn vs_box_instanced(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) _vcolor: vec4<f32>,
    @location(3) center_yaw: vec4<f32>,
    @location(4) dims: vec4<f32>,
    @location(5) inst_color: vec4<f32>,
) -> MeshOut {
    let scaled = pos * dims.xyz;
    let c = cos(center_yaw.w);
    let s = sin(center_yaw.w);
    let world = vec3<f32>(
        center_yaw.x + scaled.x * c - scaled.y * s,
        center_yaw.y + scaled.x * s + scaled.y * c,
        center_yaw.z + scaled.z,
    );
    let wn = normalize(vec3<f32>(
        normal.x * c - normal.y * s,
        normal.x * s + normal.y * c,
        normal.z,
    ));
    var out: MeshOut;
    out.clip_pos = u_scene.view_proj * vec4<f32>(world, 1.0);
    out.normal = wn;
    out.color = inst_color;
    return out;
}

@fragment
fn fs_box_wireframe(in: MeshOut) -> @location(0) vec4<f32> {
    let boost = select(0.75, 1.20, u_scene.viewport_params.w > 0.5);
    return vec4<f32>(clamp(in.color.rgb * boost, vec3<f32>(0.0), vec3<f32>(1.0)), 0.96);
}

// ============================================================================
// 4. 3D LINES (Grid, Distance Rings, Path Corridor)
// ============================================================================
struct LineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_lines(
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
) -> LineOut {
    var out: LineOut;
    out.clip_pos = u_scene.view_proj * vec4<f32>(pos, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_lines(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}

// ============================================================================
// 5. FULLSCREEN BLIT (Resolved MSAA-4x Offscreen Texture -> egui Render Pass)
// ============================================================================
@group(0) @binding(0)
var t_resolved: texture_2d<f32>;
@group(0) @binding(1)
var s_resolved: sampler;

struct BlitOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) vid: u32) -> BlitOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>( 3.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 2.0),
        vec2<f32>(2.0, 0.0),
        vec2<f32>(0.0, 0.0),
    );
    var out: BlitOut;
    out.pos = vec4<f32>(pts[vid], 0.0, 1.0);
    out.uv = uvs[vid];
    return out;
}

@fragment
fn fs_blit(in: BlitOut) -> @location(0) vec4<f32> {
    return textureSample(t_resolved, s_resolved, in.uv);
}
