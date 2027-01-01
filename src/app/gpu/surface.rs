//! Surface format selection and torus source texture creation.

use super::mips::create_mip_views;
use super::GpuRenderer;
use crate::truchet::Pattern;

/// Choose a surface format and a matching source texture format. The source
/// texture is always BGRA because `Pattern.buf` stores `0xAARRGGBB` (B, G, R,
/// A in memory on little-endian); non-sRGB surfaces preserve the CPU-rendered
/// colors directly, while sRGB surfaces use an sRGB source so colors still
/// round-trip.
pub(super) fn choose_formats(
    caps: &wgpu::SurfaceCapabilities,
) -> (wgpu::TextureFormat, wgpu::TextureFormat) {
    let source_for = |surface: wgpu::TextureFormat| {
        if surface.is_srgb() {
            wgpu::TextureFormat::Bgra8UnormSrgb
        } else {
            wgpu::TextureFormat::Bgra8Unorm
        }
    };
    for preferred in [
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        if caps.formats.contains(&preferred) {
            return (preferred, source_for(preferred));
        }
    }
    let format = caps
        .formats
        .first()
        .copied()
        .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
    (format, source_for(format))
}

pub(super) fn create_source_texture(
    renderer: &GpuRenderer,
    pattern: &Pattern,
    source_format: wgpu::TextureFormat,
) -> (wgpu::Texture, u32, wgpu::TextureView, Vec<wgpu::TextureView>) {
    let (gw, gh) = pattern.grid();
    let tw = (gw * crate::truchet::SUPERSAMPLE) as u32;
    let th = (gh * crate::truchet::SUPERSAMPLE) as u32;
    let mip_levels = 32 - tw.max(th).max(1).leading_zeros();
    let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("truchet torus source"),
        size: wgpu::Extent3d {
            width: tw,
            height: th,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: source_format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let sampling_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mip_views = create_mip_views(&texture, mip_levels);
    (texture, mip_levels, sampling_view, mip_views)
}
