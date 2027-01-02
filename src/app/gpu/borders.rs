//! Debug-border GPU pass: red 1px outlines for changed tiles.

use bytemuck::{Pod, Zeroable};

use super::GpuRenderer;

/// Initial capacity (in changed tiles) of a surface's debug border buffer.
pub(super) const BORDER_DEFAULT_CAPACITY: usize = 256;

/// Uniform for the debug-border pass: the torus period in output pixels and
/// the border thickness in source texels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct BorderParams {
    pub(super) period: [f32; 2],
    pub(super) thickness: f32,
    pub(super) _padding: f32,
}

pub(super) fn make_border_bind_group(
    renderer: &GpuRenderer,
    params_buffer: &wgpu::Buffer,
    border_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    renderer
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("truchet debug borders"),
            layout: &renderer.border_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: border_buffer.as_entire_binding(),
                },
            ],
        })
}

pub(super) fn make_outline_bind_group(
    renderer: &GpuRenderer,
    params_buffer: &wgpu::Buffer,
    segment_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    renderer
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("truchet hex outlines"),
            layout: &renderer.outline_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: segment_buffer.as_entire_binding(),
                },
            ],
        })
}

/// Encode and submit the debug-border pass into `target`.
pub(super) fn render_border_pass(
    renderer: &GpuRenderer,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    instance_count: u32,
) {
    let mut encoder = renderer
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("truchet debug borders"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("truchet debug borders"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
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
