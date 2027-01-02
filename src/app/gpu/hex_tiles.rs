//! Hexagonal tile pass: motif ink atlas, tile instance packing and uniforms.

use bytemuck::{Pod, Zeroable};

use super::mips::{create_mip_views, generate_mips, make_mip_bind_groups};
use super::tiles::{rgb_components, AtlasResources, TileParams};
use super::GpuRenderer;
use crate::settings::Config;
use crate::truchet::hex::geometry::shape_points_inset;
use crate::truchet::hex::motifs::atlas_cell;
use crate::truchet::media::hex_motif_atlas;
use crate::truchet::Pattern;

/// Uniform for the hexagonal GPU tile pass (matches `HexTileParams` in
/// `hex_tiles.wgsl`, 64 bytes — same size as [`TileParams`], so the tile
/// bind-group layout is shared).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct HexTileParams {
    source_size: [f32; 2],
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
}

const _: () = assert!(std::mem::size_of::<HexTileParams>() == std::mem::size_of::<TileParams>());

/// Build the hexagonal ink atlas texture (R8Unorm) with its mip chain.
pub(super) fn create_hex_atlas(
    renderer: &GpuRenderer,
    cfg: &Config,
) -> Result<AtlasResources, String> {
    let atlas = hex_motif_atlas(cfg.base.max(1));
    let width = atlas.width as u32;
    let height = atlas.height as u32;
    if width == 0 || height == 0 {
        return Err("empty hex motif atlas".into());
    }
    let mip_levels = 32 - width.max(height).leading_zeros();
    let format = wgpu::TextureFormat::R8Unorm;
    let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("truchet hex motif atlas"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    renderer.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &atlas.r8,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let sampling_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mip_views = create_mip_views(&texture, mip_levels);
    let mip_bind_groups = make_mip_bind_groups(renderer, &mip_views);
    let mip_pipeline = renderer.create_mip_pipeline(format);
    generate_mips(
        renderer,
        &mip_pipeline,
        mip_levels,
        &mip_views,
        &mip_bind_groups,
    );
    Ok(AtlasResources {
        sampling_view,
        cell: (atlas.radius * 2 + 2 * atlas.margin) as f32,
        body: (atlas.radius * 2) as f32,
        margin: atlas.margin as f32,
        width: width as f32,
        height: height as f32,
    })
}

/// Build the uniform and clear color for the hexagonal tile pass.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_hex_tile_params(
    grid: (usize, usize),
    atlas_cell: f32,
    atlas_body: f32,
    atlas_margin: f32,
    atlas_width: f32,
    atlas_height: f32,
    cfg: &Config,
    srgb: bool,
) -> (HexTileParams, wgpu::Color) {
    let fg = rgb_components(cfg.fg, srgb);
    let bg = rgb_components(cfg.bg, srgb);
    let params = HexTileParams {
        source_size: [
            (grid.0 * crate::truchet::SUPERSAMPLE) as f32,
            (grid.1 * crate::truchet::SUPERSAMPLE) as f32,
        ],
        atlas_cell,
        atlas_body,
        atlas_margin,
        atlas_width,
        atlas_height,
        atlas_cols: crate::truchet::media::HEX_MOTIF_ATLAS_COLS as f32,
        atlas_rows: crate::truchet::media::HEX_MOTIF_ATLAS_ROWS as f32,
        fg_r: fg[0],
        fg_g: fg[1],
        fg_b: fg[2],
        bg_r: bg[0],
        bg_g: bg[1],
        bg_b: bg[2],
        _padding: 0.0,
    };
    let clear_color = wgpu::Color {
        r: bg[0] as f64,
        g: bg[1] as f64,
        b: bg[2] as f64,
        a: 1.0,
    };
    (params, clear_color)
}

/// Pack hexagonal tile instances into `[cx, cy, rx, ry, shape, shape_rot30,
/// atlas_cell, ink_rot30]` rows.
pub(super) fn hex_tile_instance_data(pattern: &Pattern) -> Vec<[f32; 8]> {
    pattern
        .hex_tile_instances()
        .iter()
        .map(|t| {
            [
                t.cx,
                t.cy,
                t.rx,
                t.ry,
                atlas_cell(t.shape, t.design, t.invert) as f32,
                ((t.shape_rotation + t.design_rotation) % 12) as f32,
                t.mirror as f32,
                0.0,
            ]
        })
        .collect()
}

/// Initial capacity (in outline segments) of a surface's hex outline buffer.
pub(super) const OUTLINE_DEFAULT_CAPACITY: usize = 1024;

/// Build the outline segments of every hexagonal tile's notional boundary.
/// Each segment is `[x0, y0, x1, y1, r, g, b, a]` in source-texture texels
/// (pattern pixels × `SUPERSAMPLE`), including wrapped torus copies. The
/// outline is inset by one output pixel and coloured blue for inverted cells
/// and red for non-inverted cells. Only the shape boundary is emitted, never
/// the overhanging parts of the motif.
pub(super) fn hex_outline_segments(pattern: &Pattern) -> Vec<[f32; 8]> {
    let ss = crate::truchet::SUPERSAMPLE as f64;
    let mut out = Vec::new();
    for t in pattern.hex_tile_instances() {
        let pts: Vec<(f64, f64)> = shape_points_inset(
            t.shape,
            t.shape_rotation,
            t.cx as f64,
            t.cy as f64,
            t.rx as f64,
            t.ry as f64,
            1.0,
        )
        .into_iter()
        .map(|(x, y)| (x * ss, y * ss))
        .collect();
        let color: [f32; 4] = if t.invert {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            out.push([
                a.0 as f32,
                a.1 as f32,
                b.0 as f32,
                b.1 as f32,
                color[0],
                color[1],
                color[2],
                color[3],
            ]);
        }
    }
    out
}
