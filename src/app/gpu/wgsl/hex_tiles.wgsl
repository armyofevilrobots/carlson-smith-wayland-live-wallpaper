// Hexagonal tile pass: draws the motif ink of hexagonal, diamond and triangle
// tiles into the torus source texture from the 5x4 hexagonal ink atlas.
//
// Like the reference hexrecur output, tiles are an ink-only overlay: there is
// no opaque per-cell background, so a motif's overhang (half-dots on shared
// hex edges, rounded caps) stays complete even when neighbouring tiles are at
// another subdivision depth. The torus source is cleared to the background
// colour by the render pass; deeper generations are drawn later and simply
// add ink on top.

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
    // [cx, cy, rx, ry] in output pixels
    rect: vec4<f32>,
    // [atlas_cell_index, ink_rot30, mirror, unused]
    info: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: HexTileParams;
@group(0) @binding(1) var tile_atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var<storage, read> tiles: array<Tile>;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) ink_rot: f32,
    @location(2) cell_index: f32,
    @location(3) mirror: f32,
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

    // Margin expressed in normalized radius units: the atlas body spans
    // [-1, 1] (2 units) and the margin is atlas_margin texels.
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
    out.ink_rot = tile.info.y;
    out.cell_index = tile.info.x;
    out.mirror = tile.info.z;
    return out;
}

fn rotate30(p: vec2<f32>, step: f32) -> vec2<f32> {
    let a = step * 0.5235987755982988; // pi / 6
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Undo the tile's ink rotation to get design-local coordinates, then
    // undo a local mirror (reflection across the design's x axis).
    let rotated = rotate30(in.local, -in.ink_rot);
    let ink_p = select(rotated, vec2<f32>(rotated.x, -rotated.y), in.mirror > 0.5);

    // Atlas cell: body spans [-1, 1], cell spans [-(1+m), 1+m].
    let m = 2.0 * params.atlas_margin / params.atlas_body;
    let cell_uv = (ink_p + vec2<f32>(1.0 + m, 1.0 + m)) / vec2<f32>(2.0 + 2.0 * m, 2.0 + 2.0 * m);

    let cell = floor(in.cell_index + 0.5);
    let col = cell - floor(cell / params.atlas_cols) * params.atlas_cols;
    let row = floor(cell / params.atlas_cols);

    // The instance quad is square: rotated cell corners can fall outside the
    // cell. Clamp the lookup and mask points outside the cell so neighbouring
    // atlas cells can never bleed ink into this tile.
    let within_cell = abs(ink_p.x) <= (1.0 + m) && abs(ink_p.y) <= (1.0 + m);
    let uv = (vec2<f32>(col, row) + clamp(cell_uv, vec2<f32>(0.0), vec2<f32>(1.0)))
        / vec2<f32>(params.atlas_cols, params.atlas_rows);
    let sampled = textureSample(tile_atlas, atlas_sampler, uv).r;
    let ink = select(0.0, sampled, within_cell);

    return vec4<f32>(params.fg_r, params.fg_g, params.fg_b, ink);
}
