//! Tile pass: motif mask atlas, tile instance packing and the GPU tile render
//! pass.

use bytemuck::{Pod, Zeroable};

use super::mips::{create_mip_views, generate_mips, make_mip_bind_groups};
use super::GpuRenderer;
use crate::settings::Config;
use crate::truchet::Pattern;

/// Initial capacity (in tiles) of a surface's tile instance buffer.
pub(super) const TILE_DEFAULT_CAPACITY: usize = 1024;

/// Uniform for the GPU tile pass (matches `TileParams` in `tiles.wgsl`, 64 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct TileParams {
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

/// GPU resources for the motif mask atlas.
pub(super) struct AtlasResources {
    pub(super) sampling_view: wgpu::TextureView,
    pub(super) cell: f32,
    pub(super) body: f32,
    pub(super) margin: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

/// Build the uniform and clear color for the GPU tile pass.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_tile_params(
    grid: (usize, usize),
    atlas_cell: f32,
    atlas_body: f32,
    atlas_margin: f32,
    atlas_width: f32,
    atlas_height: f32,
    cfg: &Config,
    srgb: bool,
) -> (TileParams, wgpu::Color) {
    let fg = rgb_components(cfg.fg, srgb);
    let bg = rgb_components(cfg.bg, srgb);
    let params = TileParams {
        source_size: [
            (grid.0 * crate::truchet::SUPERSAMPLE) as f32,
            (grid.1 * crate::truchet::SUPERSAMPLE) as f32,
        ],
        atlas_cell,
        atlas_body,
        atlas_margin,
        atlas_width,
        atlas_height,
        atlas_cols: crate::truchet::MOTIF_ATLAS_COLS as f32,
        atlas_rows: crate::truchet::MOTIF_ATLAS_ROWS as f32,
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

/// Pack the pattern's tiles into `[x, y, size, 0, motif, rot, mirror, invert]`
/// rows for the GPU tile pass.
pub(super) fn tile_instance_data(pattern: &Pattern) -> Vec<[f32; 8]> {
    pattern
        .tile_instances()
        .iter()
        .map(|t| {
            [
                t.x as f32,
                t.y as f32,
                t.size as f32,
                0.0,
                t.motif as f32,
                t.rot as f32,
                t.mirror as f32,
                if t.invert { 1.0 } else { 0.0 },
            ]
        })
        .collect()
}

/// Build the mask atlas texture (mipmapped) for the tile pass.
pub(super) fn create_atlas(
    renderer: &GpuRenderer,
    mip_pipeline: &wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
    cfg: &Config,
) -> Result<AtlasResources, String> {
    let atlas = crate::truchet::motif_atlas(cfg.base.max(1));
    let width = atlas.width as u32;
    let height = atlas.height as u32;
    if width == 0 || height == 0 {
        return Err("empty motif atlas".into());
    }
    let mip_levels = 32 - width.max(height).leading_zeros();
    let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("truchet motif atlas"),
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
        &atlas.bgra,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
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
    generate_mips(
        renderer,
        mip_pipeline,
        mip_levels,
        &mip_views,
        &mip_bind_groups,
    );
    Ok(AtlasResources {
        sampling_view,
        cell: (atlas.body + 2 * atlas.margin) as f32,
        body: atlas.body as f32,
        margin: atlas.margin as f32,
        width: atlas.width as f32,
        height: atlas.height as f32,
    })
}

pub(super) fn make_tile_bind_group(
    renderer: &GpuRenderer,
    params_buffer: &wgpu::Buffer,
    atlas_view: &wgpu::TextureView,
    tile_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("truchet tiles"),
        layout: &renderer.tile_bind_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&renderer.tile_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: tile_buffer.as_entire_binding(),
            },
        ],
    })
}

/// Encode and submit the GPU tile pass into `target`, clearing to `clear_color`.
pub(super) fn render_tile_pass(
    renderer: &GpuRenderer,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    clear_color: wgpu::Color,
    instance_count: u32,
) {
    let mut encoder = renderer
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("truchet tiles"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("truchet tiles"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear_color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..6, 0..instance_count);
    }
    renderer.queue.submit(std::iter::once(encoder.finish()));
}

fn color_component(byte: u32, srgb: bool) -> f32 {
    let v = (byte & 0xFF) as f32 / 255.0;
    if !srgb {
        v
    } else if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn rgb_components(color: u32, srgb: bool) -> [f32; 3] {
    [
        color_component(color >> 16, srgb),
        color_component(color >> 8, srgb),
        color_component(color, srgb),
    ]
}
