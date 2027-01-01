//! Mip-chain helpers: level views, bind groups and GPU downsampling passes.

use super::GpuRenderer;

pub(super) fn create_mip_views(texture: &wgpu::Texture, mip_levels: u32) -> Vec<wgpu::TextureView> {
    (0..mip_levels)
        .map(|level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("truchet mip"),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        })
        .collect()
}

pub(super) fn make_mip_bind_groups(
    renderer: &GpuRenderer,
    mip_views: &[wgpu::TextureView],
) -> Vec<wgpu::BindGroup> {
    (0..mip_views.len().saturating_sub(1))
        .map(|level| {
            renderer
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("truchet mip"),
                    layout: &renderer.mip_bind_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&mip_views[level]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&renderer.mip_sampler),
                        },
                    ],
                })
        })
        .collect()
}

/// Generate mip levels 1..mip_levels from level 0.
pub(super) fn generate_mips(
    renderer: &GpuRenderer,
    mip_pipeline: &wgpu::RenderPipeline,
    mip_levels: u32,
    mip_views: &[wgpu::TextureView],
    mip_bind_groups: &[wgpu::BindGroup],
) {
    if mip_levels <= 1 {
        return;
    }
    let mut encoder = renderer
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("truchet mips"),
        });
    for level in 0..(mip_levels as usize - 1) {
        let view = &mip_views[level + 1];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("truchet mip"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(mip_pipeline);
        pass.set_bind_group(0, &mip_bind_groups[level], &[]);
        pass.draw(0..3, 0..1);
    }
    renderer.queue.submit(std::iter::once(encoder.finish()));
}

