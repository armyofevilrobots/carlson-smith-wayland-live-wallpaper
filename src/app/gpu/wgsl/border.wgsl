// Debug border pass: draws a 1px border (in output pixels, i.e. SUPERSAMPLE
// texels) around every changed tile directly into the torus source texture.

struct BorderParams {
    period: vec2<f32>,
    thickness: f32,
    _padding: f32,
};

@group(0) @binding(0) var<uniform> params: BorderParams;
@group(0) @binding(1) var<storage, read> changed: array<vec4<f32>>;

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
    let tile = changed[instance_index / 4u];
    let edge = instance_index % 4u;
    let tex_size = params.period * 2.0;
    var x0 = tile.x;
    var y0 = tile.y;
    var x1 = tile.z;
    var y1 = tile.w;
    let t = params.thickness;
    if (edge == 0u) {
        y1 = min(y0 + t, y1);
    } else if (edge == 1u) {
        y0 = max(y1 - t, y0);
    } else if (edge == 2u) {
        x1 = min(x0 + t, x1);
    } else {
        x0 = max(x1 - t, x0);
    }
    // Two triangles covering the quad: (0,0) (1,0) (0,1) and (0,1) (1,0) (1,1).
    let right = vertex_index == 1u || vertex_index == 4u || vertex_index == 5u;
    let bottom = vertex_index == 2u || vertex_index == 3u || vertex_index == 5u;
    let px = select(x0, x1, right);
    let py = select(y0, y1, bottom);
    let ndc = vec2<f32>(px / tex_size.x * 2.0 - 1.0, 1.0 - py / tex_size.y * 2.0);
    return vec4<f32>(ndc, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
