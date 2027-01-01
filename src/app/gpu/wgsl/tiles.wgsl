// Tile rendering pass: draws the CPU-generated tile list into the torus source
// texture using a motif mask atlas, so tile changes don't rasterize pixels on
// the CPU.
//
// The atlas contains one cell per motif: white ink, black tile background,
// transparent outside painted polygons. Each instance is one tile; the vertex
// shader maps the padded tile cell into the source texture and computes the
// inverse rotation/mirror transform to sample the atlas.

struct TileParams {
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
    rect: vec4<f32>,
    info: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: TileParams;
@group(0) @binding(1) var tile_atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var<storage, read> tiles: array<Tile>;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) invert: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> VsOut {
    let tile = tiles[instance_index];
    let size = tile.rect.z;
    let margin = size * (params.atlas_margin / params.atlas_body);
    let x0 = tile.rect.x - margin;
    let y0 = tile.rect.y - margin;
    let extent = size + 2.0 * margin;

    let right = vertex_index == 1u || vertex_index == 4u || vertex_index == 5u;
    let bottom = vertex_index == 2u || vertex_index == 3u || vertex_index == 5u;
    let u = select(0.0, 1.0, right);
    let v = select(0.0, 1.0, bottom);

    // Source texture is SUPERSAMPLE (2x) times output resolution.
    let px = (x0 + u * extent) * 2.0;
    let py = (y0 + v * extent) * 2.0;
    let ndc = vec2<f32>(
        px / params.source_size.x * 2.0 - 1.0,
        1.0 - py / params.source_size.y * 2.0,
    );

    // Local coordinates relative to the tile centre, in body units, covering
    // the whole padded cell (including the overhang margin).
    let scale = params.atlas_cell / params.atlas_body;
    let lu = (u - 0.5) * scale;
    let lv = (v - 0.5) * scale;

    // Undo the tile's mirror (reflection is self-inverse).
    let mirror = u32(tile.info.z);
    let mu = select(lu, -lu, (mirror & 1u) != 0u);
    let mv = select(lv, -lv, (mirror & 2u) != 0u);

    // Undo the quarter-turn rotation.
    let rot = u32(tile.info.y) & 3u;
    var su = mu;
    var sv = mv;
    if (rot == 1u) {
        su = mv;
        sv = -mu;
    } else if (rot == 2u) {
        su = -mu;
        sv = -mv;
    } else if (rot == 3u) {
        su = -mv;
        sv = mu;
    }

    let motif = u32(tile.info.x);
    let col = motif % u32(params.atlas_cols);
    let row = motif / u32(params.atlas_cols);
    let a = 0.5 + su * (params.atlas_body / params.atlas_cell);
    let b = 0.5 + sv * (params.atlas_body / params.atlas_cell);
    let uv = vec2<f32>(f32(col) + a, f32(row) + b)
        / vec2<f32>(params.atlas_cols, params.atlas_rows);

    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = uv;
    out.invert = tile.info.w;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let mask = textureSample(tile_atlas, atlas_sampler, in.uv);
    let ink = mask.r;
    let amount = select(ink, 1.0 - ink, in.invert > 0.5);
    let color = mix(
        vec3<f32>(params.bg_r, params.bg_g, params.bg_b),
        vec3<f32>(params.fg_r, params.fg_g, params.fg_b),
        amount,
    );
    return vec4<f32>(color, mask.a);
}
