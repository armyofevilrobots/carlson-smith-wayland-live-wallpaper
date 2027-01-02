// Outline pass: draws each hexagonal tile's notional shape boundary (hexagon,
// diamond or triangle) as a red line. Each instance is one boundary edge
// `[x0, y0, x1, y1]` in source-texture texels; the vertex shader expands it
// into a quad of `params.thickness` texels.

struct OutlineParams {
    period: vec2<f32>,
    thickness: f32,
    _padding: f32,
};

struct OutlineSegment {
    geometry: vec4<f32>, // x0, y0, x1, y1
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: OutlineParams;
@group(0) @binding(1) var<storage, read> segments: array<OutlineSegment>;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> VsOut {
    let seg = segments[instance_index].geometry;
    let p0 = seg.xy;
    let p1 = seg.zw;
    let d = p1 - p0;
    let len = max(length(d), 1e-6);
    let u = d / len;
    let half = params.thickness * 0.5;
    let n = vec2<f32>(-u.y, u.x) * half;
    // Extend the segment by half a thickness so corners meet without notches.
    let a = p0 - u * half;
    let b = p1 + u * half;

    let right = vertex_index == 1u || vertex_index == 4u || vertex_index == 5u;
    let bottom = vertex_index == 2u || vertex_index == 3u || vertex_index == 5u;
    let px = select(a.x, b.x, right) + select(-n.x, n.x, bottom);
    let py = select(a.y, b.y, right) + select(-n.y, n.y, bottom);

    let tex_size = params.period * 2.0;
    let ndc = vec2<f32>(px / tex_size.x * 2.0 - 1.0, 1.0 - py / tex_size.y * 2.0);
    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.color = segments[instance_index].color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
