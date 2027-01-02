// Hexagonal tile pass: draws hexagons, diamonds and triangles into the torus
// source texture. The cell shape is evaluated analytically in the fragment
// shader; the motif ink is sampled from the 5x4 hexagonal ink atlas.

struct HexTileParams {
    source_size: vec2<f32>,
    atlas_cell: f32,
    atlas_body: f32,
    atlas_margin: f32,
    atlas_width: f32,
    atlas_height: f32,
    atlas_cols: f32,
    atlas_rows: f32,
    fg_r: f32,
    fg_g: f32,
    fg_b: f32,
    bg_r: f32,
    bg_g: f32,
    bg_b: f32,
    _padding: f32,
};

struct Tile {
    // [cx, cy, rx, ry]
    rect: vec4<f32>,
    // [shape, shape_rot30, atlas_cell_index, ink_rot30]
    info: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: HexTileParams;
@group(0) @binding(1) var tile_atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var<storage, read> tiles: array<Tile>;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) shape: f32,
    @location(2) shape_rot: f32,
    @location(3) ink_rot: f32,
    @location(4) cell_index: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> VsOut {
    let tile = tiles[instance_index];
    let cx = tile.rect.x;
    let cy = tile.rect.y;
    let rx = tile.rect.z;
    let ry = tile.rect.w;

    // Margin expressed in normalized radius units: body spans [-1, 1]
    // (2 units) and margin is atlas_margin texels.
    let m = 2.0 * params.atlas_margin / params.atlas_body;
    let half = 1.0 + m;

    let right = vertex_index == 1u || vertex_index == 4u || vertex_index == 5u;
    let bottom = vertex_index == 2u || vertex_index == 3u || vertex_index == 5u;
    let u = select(0.0, 1.0, right);
    let v = select(0.0, 1.0, bottom);

    let local = vec2<f32>((u * 2.0 - 1.0) * half, (v * 2.0 - 1.0) * half);
    let px = (cx + local.x * rx) * 2.0;
    let py = (cy + local.y * ry) * 2.0;
    let ndc = vec2<f32>(
        px / params.source_size.x * 2.0 - 1.0,
        1.0 - py / params.source_size.y * 2.0,
    );

    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.local = local;
    out.shape = tile.info.x;
    out.shape_rot = tile.info.y;
    out.ink_rot = tile.info.w;
    out.cell_index = tile.info.z;
    return out;
}

fn rotate30(p: vec2<f32>, step: f32) -> vec2<f32> {
    let a = step * 0.5235987755982988; // pi / 6
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
}

fn shape_coverage(shape: f32, p: vec2<f32>) -> f32 {
    let aa = max(max(fwidth(p.x), fwidth(p.y)), 1e-5);
    if (shape < 0.5) {
        // Hexagon: flat top/bottom, vertices at 0°, 60°, …
        let d = min(0.8660254037844386 - abs(p.y),
                    1.0 - (abs(p.x) + abs(p.y) * 0.5773502691896258));
        return clamp(d / aa + 0.5, 0.0, 1.0);
    } else if (shape < 1.5) {
        // Diamond: vertices (±0.5, 0), (0, ±√3/2)
        let d = 1.0 - (abs(p.x) / 0.5 + abs(p.y) / 0.8660254037844386);
        return clamp(d * 0.5 / aa + 0.5, 0.0, 1.0);
    } else {
        // Triangle: vertices (1, 0), (-0.5, ±√3/2)
        let d1 = p.x + 0.5;
        let d2 = (1.0 - p.x - 1.7320508075688772 * abs(p.y)) * 0.5;
        let d = min(d1, d2);
        return clamp(d / aa + 0.5, 0.0, 1.0);
    }
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let shape_p = rotate30(in.local, -in.shape_rot);
    let shape_cov = shape_coverage(in.shape, shape_p);

    let ink_p = rotate30(in.local, -in.ink_rot);
    // Atlas cell: body spans [-1, 1], cell spans [-half, half].
    let m = 2.0 * params.atlas_margin / params.atlas_body;
    let cell_uv = (ink_p + vec2<f32>(1.0 + m, 1.0 + m)) / vec2<f32>(2.0 + 2.0 * m, 2.0 + 2.0 * m);
    let cell = floor(in.cell_index + 0.5);
    let col = cell - floor(cell / params.atlas_cols) * params.atlas_cols;
    let row = floor(cell / params.atlas_cols);
    let uv = (vec2<f32>(col, row) + cell_uv) / vec2<f32>(params.atlas_cols, params.atlas_rows);
    let ink = textureSample(tile_atlas, atlas_sampler, uv).r;

    let color = mix(
        vec3<f32>(params.bg_r, params.bg_g, params.bg_b),
        vec3<f32>(params.fg_r, params.fg_g, params.fg_b),
        ink,
    );
    let alpha = max(shape_cov, ink);
    return vec4<f32>(color, alpha);
}
