//! wgpu renderer for the live wallpaper.
//!
//! The CPU renders the tile pattern into a torus source texture at twice the
//! output resolution (with a GPU-generated mip chain); `mapping.wgsl` computes
//! the mapped source coordinate for every output pixel and samples that
//! texture. All warping and presentation happen on the GPU; the CPU only
//! draws tile pixels.
//!
//! Each background layer surface gets its own [`GpuSurface`]. If wgpu cannot
//! be initialized the daemon falls back to the CPU/shm renderer.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use futures_lite::future::block_on;
use bytemuck::{Pod, Zeroable};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, RawDisplayHandle, RawWindowHandle,
    WaylandDisplayHandle, WaylandWindowHandle,
};
use wayland_client::backend::Backend;
use wayland_client::protocol::wl_surface;
use wayland_client::Proxy;

use crate::settings::Config;
use crate::truchet::warp::{perlin_tables, GravityProfile};
use crate::truchet::{Pattern, MAX_MAPPINGS};

pub mod uniforms;
use uniforms::{MappingUniforms, Params};

const MAPPING_WGSL: &str = include_str!("mapping.wgsl");
const MIP_WGSL: &str = include_str!("mip.wgsl");
const BORDER_WGSL: &str = include_str!("border.wgsl");
const TILES_WGSL: &str = include_str!("tiles.wgsl");
/// Initial capacity (in changed tiles) of a surface's debug border buffer.
const BORDER_DEFAULT_CAPACITY: usize = 256;
/// Initial capacity (in tiles) of a surface's tile instance buffer.
const TILE_DEFAULT_CAPACITY: usize = 1024;
/// Number of gravity samples in the shader's table.
const GRAVITY_SAMPLES: usize = GravityProfile::SAMPLES + 1;
/// Number of entries in the Perlin permutation storage buffer: two 512-entry
/// tables (x displacement first, y displacement second).
const PERLIN_TABLE_LEN: usize = 1024;

/// A Wayland `wl_display` pointer that can be handed to wgpu (needed by the
/// GLES backend; Vulkan gets the display from the surface handle).
#[derive(Debug)]
struct WaylandDisplay(usize);

impl HasDisplayHandle for WaylandDisplay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let display = NonNull::new(self.0 as *mut c_void).ok_or(HandleError::Unavailable)?;
        let raw = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display));
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}

/// Uniform for the debug-border pass: the torus period in output pixels and
/// the border thickness in source texels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct BorderParams {
    period: [f32; 2],
    thickness: f32,
    _padding: f32,
}

/// Uniform for the GPU tile pass (matches `TileParams` in `tiles.wgsl`, 64 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct TileParams {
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
struct AtlasResources {
    sampling_view: wgpu::TextureView,
    cell: f32,
    body: f32,
    margin: f32,
    width: f32,
    height: f32,
}

/// Shared wgpu state: one instance, adapter, device and queue for all outputs.
pub struct GpuRenderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    mapping_bind_layout: wgpu::BindGroupLayout,
    mip_bind_layout: wgpu::BindGroupLayout,
    border_bind_layout: wgpu::BindGroupLayout,
    tile_bind_layout: wgpu::BindGroupLayout,
    mapping_shader: wgpu::ShaderModule,
    mip_shader: wgpu::ShaderModule,
    border_shader: wgpu::ShaderModule,
    tile_shader: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    mip_sampler: wgpu::Sampler,
    tile_sampler: wgpu::Sampler,
    /// The two Perlin permutation tables (x displacement, then y displacement).
    perlin_buffer: wgpu::Buffer,
    display: Option<usize>,
    _backend: Option<Backend>,
}

impl GpuRenderer {
    /// Initialize wgpu for the given Wayland connection, preferring Vulkan
    /// (with GLES as a fallback).
    pub fn new(conn: &wayland_client::Connection) -> Result<Self, String> {
        let backend = conn.backend();
        let display_ptr = backend.display_ptr();
        let display = NonNull::new(display_ptr.cast::<c_void>())
            .ok_or_else(|| "Wayland display pointer is null".to_string())?;

        let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
            WaylandDisplay(display.as_ptr() as usize),
        ));
        desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(desc);
        Self::create(instance, Some(display.as_ptr() as usize), Some(backend))
    }

    /// Create a renderer without a Wayland connection (offscreen tests).
    #[cfg(test)]
    fn new_headless() -> Result<Self, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Self::create(instance, None, None)
    }

    fn create(
        instance: wgpu::Instance,
        display: Option<usize>,
        backend: Option<Backend>,
    ) -> Result<Self, String> {
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no wgpu adapter: {e}"))?;
        let info = adapter.get_info();
        eprintln!(
            "renderer: wgpu {} ({:?}, {:?})",
            info.name, info.backend, info.device_type
        );
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("truchet"),
            // The 2x torus source can be wider than the default 8192 limit
            // (e.g. 11040px for a 5520px tile grid); ask for what the
            // adapter actually supports.
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("no wgpu device: {e}"))?;

        let mapping_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("truchet mapping"),
            source: wgpu::ShaderSource::Wgsl(MAPPING_WGSL.into()),
        });
        let mip_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("truchet mip"),
            source: wgpu::ShaderSource::Wgsl(MIP_WGSL.into()),
        });
        let border_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("truchet border"),
            source: wgpu::ShaderSource::Wgsl(BORDER_WGSL.into()),
        });
        let tile_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("truchet tiles"),
            source: wgpu::ShaderSource::Wgsl(TILES_WGSL.into()),
        });

        let mapping_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("truchet mapping"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                std::mem::size_of::<Params>() as u64,
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                (GRAVITY_SAMPLES * MAX_MAPPINGS * 4) as u64,
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                (PERLIN_TABLE_LEN * 4) as u64,
                            ),
                        },
                        count: None,
                    },
                ],
            });
        let mip_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("truchet mip"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let border_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("truchet debug borders"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                std::mem::size_of::<BorderParams>() as u64,
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(16),
                        },
                        count: None,
                    },
                ],
            });

        let tile_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("truchet tiles"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                std::mem::size_of::<TileParams>() as u64,
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(32),
                        },
                        count: None,
                    },
                ],
            });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("truchet source"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let mip_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("truchet mip"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let tile_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("truchet tile atlas"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        // The two Perlin fields have different seeds but identical parameters;
        // the shader reads them at offsets 0 and 512.
        let (perm_x, perm_y) = perlin_tables();
        let mut perlin_data = Vec::with_capacity(PERLIN_TABLE_LEN);
        perlin_data.extend(perm_x.iter().map(|&v| v as u32));
        perlin_data.extend(perm_y.iter().map(|&v| v as u32));
        let perlin_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet perlin tables"),
            size: (PERLIN_TABLE_LEN * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&perlin_buffer, 0, bytemuck::cast_slice(&perlin_data));

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            mapping_bind_layout,
            mip_bind_layout,
            border_bind_layout,
            tile_bind_layout,
            mapping_shader,
            mip_shader,
            border_shader,
            tile_shader,
            sampler,
            mip_sampler,
            tile_sampler,
            perlin_buffer,
            display,
            _backend: backend,
        })
    }

    /// Create a wgpu surface for one of the daemon's Wayland layer surfaces.
    fn create_surface(
        &self,
        wl_surface: &wl_surface::WlSurface,
    ) -> Result<wgpu::Surface<'static>, String> {
        let display_ptr = self
            .display
            .and_then(|display| NonNull::new(display as *mut c_void))
            .ok_or_else(|| "Wayland display pointer is null".to_string())?;
        let raw_display = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display_ptr));
        let surface_ptr = wl_surface.id().as_ptr();
        let surface_ptr = NonNull::new(surface_ptr.cast::<c_void>())
            .ok_or_else(|| "Wayland surface pointer is null".to_string())?;
        let raw_window = RawWindowHandle::Wayland(WaylandWindowHandle::new(surface_ptr));
        unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(raw_display),
                    raw_window_handle: raw_window,
                })
        }
        .map_err(|e| format!("could not create wgpu surface: {e}"))
    }

    fn create_mapping_pipeline(
        &self,
        surface_format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("truchet mapping"),
                bind_group_layouts: &[Some(&self.mapping_bind_layout)],
                immediate_size: 0,
            });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("truchet mapping"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.mapping_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.mapping_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn create_mip_pipeline(&self, source_format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("truchet mip"),
                bind_group_layouts: &[Some(&self.mip_bind_layout)],
                immediate_size: 0,
            });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("truchet mip"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.mip_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.mip_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: source_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn create_border_pipeline(&self, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("truchet border"),
            bind_group_layouts: &[Some(&self.border_bind_layout)],
            immediate_size: 0,
        });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("truchet border"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.border_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.border_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn create_tile_pipeline(&self, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("truchet tiles"),
            bind_group_layouts: &[Some(&self.tile_bind_layout)],
            immediate_size: 0,
        });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("truchet tiles"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.tile_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.tile_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

/// Choose a surface format and a matching source texture format. The source
/// texture is always BGRA because `Pattern.buf` stores `0xAARRGGBB` (B, G, R,
/// A in memory on little-endian); non-sRGB surfaces preserve the CPU-rendered
/// colors directly, while sRGB surfaces use an sRGB source so colors still
/// round-trip.
fn choose_formats(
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

/// One output's GPU state: swapchain surface, torus source texture (mip 0 is
/// `SUPERSAMPLE` times output resolution), and the bind groups for sampling
/// and mip generation.
pub struct GpuSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    width: usize,
    height: usize,
    grid: (usize, usize),
    source_format: wgpu::TextureFormat,
    source_texture: wgpu::Texture,
    mip_levels: u32,
    sampling_view: wgpu::TextureView,
    mip_views: Vec<wgpu::TextureView>,
    mip_bind_groups: Vec<wgpu::BindGroup>,
    params_buffer: wgpu::Buffer,
    /// The current uniform values (kept so a phase update only rewrites the
    /// params buffer, and rebuilds preserve the current phase).
    params: Params,
    gravity_buffer: wgpu::Buffer,
    mapping_bind_group: wgpu::BindGroup,
    mapping_pipeline: wgpu::RenderPipeline,
    mip_pipeline: wgpu::RenderPipeline,
    debug_tiles: bool,
    border_pipeline: wgpu::RenderPipeline,
    border_params_buffer: wgpu::Buffer,
    border_buffer: wgpu::Buffer,
    border_capacity: usize,
    border_bind_group: wgpu::BindGroup,
    /// The mip chain needs regenerating before the next draw.
    needs_mips: bool,
    tile_pipeline: wgpu::RenderPipeline,
    tile_params_buffer: wgpu::Buffer,
    tile_buffer: wgpu::Buffer,
    tile_capacity: usize,
    tile_bind_group: wgpu::BindGroup,
    atlas_sampling_view: wgpu::TextureView,
    /// (fg, bg, base) the motif atlas was built for.
    atlas_key: (u32, u32, usize),
    atlas_cell: f32,
    atlas_body: f32,
    atlas_margin: f32,
    atlas_width: f32,
    atlas_height: f32,
    clear_color: wgpu::Color,
}

impl GpuSurface {
    /// Create the wgpu state for a `w` x `h` output showing `pattern`.
    pub fn new(
        renderer: &GpuRenderer,
        wl_surface: &wl_surface::WlSurface,
        w: usize,
        h: usize,
        pattern: &Pattern,
        cfg: &Config,
    ) -> Result<Self, String> {
        let surface = renderer.create_surface(wl_surface)?;
        let caps = surface.get_capabilities(&renderer.adapter);
        if caps.formats.is_empty() {
            return Err("wgpu surface has no supported formats".into());
        }
        let (surface_format, source_format) = choose_formats(&caps);
        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::Opaque)
        {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::Fifo)
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: w as u32,
            height: h as u32,
            present_mode,
            alpha_mode,
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&renderer.device, &config);

        let mapping_pipeline = renderer.create_mapping_pipeline(surface_format);
        let mip_pipeline = renderer.create_mip_pipeline(source_format);
        let border_pipeline = renderer.create_border_pipeline(source_format);
        let tile_pipeline = renderer.create_tile_pipeline(source_format);

        let (source_texture, mip_levels, sampling_view, mip_views) =
            create_source_texture(renderer, pattern, source_format);
        let mip_bind_groups = make_mip_bind_groups(renderer, &mip_views);

        let params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gravity_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet gravity table"),
            size: (GRAVITY_SAMPLES * MAX_MAPPINGS * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mapping_bind_group = make_mapping_bind_group(
            renderer,
            &sampling_view,
            &params_buffer,
            &gravity_buffer,
        );

        let border_params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet border params"),
            size: std::mem::size_of::<BorderParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let border_params = BorderParams {
            period: [pattern.grid().0 as f32, pattern.grid().1 as f32],
            thickness: crate::truchet::SUPERSAMPLE as f32,
            _padding: 0.0,
        };
        renderer.queue.write_buffer(
            &border_params_buffer,
            0,
            bytemuck::bytes_of(&border_params),
        );
        let border_capacity = BORDER_DEFAULT_CAPACITY;
        let border_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet debug borders"),
            size: (border_capacity * std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let border_bind_group =
            make_border_bind_group(renderer, &border_params_buffer, &border_buffer);

        let tile_params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet tile params"),
            size: std::mem::size_of::<TileParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tile_capacity = TILE_DEFAULT_CAPACITY;
        let tile_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet tiles"),
            size: (tile_capacity * std::mem::size_of::<[f32; 8]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let atlas = create_atlas(renderer, &mip_pipeline, source_format, cfg)?;
        let atlas_key = (cfg.fg, cfg.bg, cfg.base.max(1));
        let tile_bind_group = make_tile_bind_group(
            renderer,
            &tile_params_buffer,
            &atlas.sampling_view,
            &tile_buffer,
        );

        let mut this = Self {
            surface,
            config,
            width: w,
            height: h,
            grid: pattern.grid(),
            source_format,
            source_texture,
            mip_levels,
            sampling_view,
            mip_views,
            mip_bind_groups,
            params_buffer,
            params: Params::zeroed(),
            gravity_buffer,
            mapping_bind_group,
            mapping_pipeline,
            mip_pipeline,
            debug_tiles: cfg.debug_tiles,
            border_pipeline,
            border_params_buffer,
            border_buffer,
            border_capacity,
            border_bind_group,
            needs_mips: false,
            tile_pipeline,
            tile_params_buffer,
            tile_buffer,
            tile_capacity,
            tile_bind_group,
            atlas_sampling_view: atlas.sampling_view,
            atlas_key,
            atlas_cell: atlas.cell,
            atlas_body: atlas.body,
            atlas_margin: atlas.margin,
            atlas_width: atlas.width,
            atlas_height: atlas.height,
            clear_color: wgpu::Color::BLACK,
        };
        this.update_tile_params(renderer, cfg);
        this.update_uniforms(renderer, pattern, cfg);
        this.render_tiles(renderer, pattern);
        Ok(this)
    }

    /// Replace the tile source with the pattern's current tiles (after a
    /// pattern/config rebuild or resize).
    pub fn rebuild(
        &mut self,
        renderer: &GpuRenderer,
        pattern: &Pattern,
        cfg: &Config,
    ) -> Result<(), String> {
        let (source_texture, mip_levels, sampling_view, mip_views) =
            create_source_texture(renderer, pattern, self.source_format);
        self.source_texture = source_texture;
        self.mip_levels = mip_levels;
        self.sampling_view = sampling_view;
        self.mip_views = mip_views;
        self.mip_bind_groups = make_mip_bind_groups(renderer, &self.mip_views);
        self.grid = pattern.grid();
        self.debug_tiles = cfg.debug_tiles;
        let border_params = BorderParams {
            period: [self.grid.0 as f32, self.grid.1 as f32],
            thickness: crate::truchet::SUPERSAMPLE as f32,
            _padding: 0.0,
        };
        renderer.queue.write_buffer(
            &self.border_params_buffer,
            0,
            bytemuck::bytes_of(&border_params),
        );
        self.mapping_bind_group = make_mapping_bind_group(
            renderer,
            &self.sampling_view,
            &self.params_buffer,
            &self.gravity_buffer,
        );
        let atlas_key = (cfg.fg, cfg.bg, cfg.base.max(1));
        if atlas_key != self.atlas_key {
            let atlas = create_atlas(renderer, &self.mip_pipeline, self.source_format, cfg)?;
            self.atlas_sampling_view = atlas.sampling_view;
            self.atlas_cell = atlas.cell;
            self.atlas_body = atlas.body;
            self.atlas_margin = atlas.margin;
            self.atlas_width = atlas.width;
            self.atlas_height = atlas.height;
            self.atlas_key = atlas_key;
        }
        self.tile_bind_group = make_tile_bind_group(
            renderer,
            &self.tile_params_buffer,
            &self.atlas_sampling_view,
            &self.tile_buffer,
        );
        self.update_tile_params(renderer, cfg);
        self.update_uniforms(renderer, pattern, cfg);
        self.render_tiles(renderer, pattern);
        Ok(())
    }

    /// Render all tiles from the pattern into mip 0 of the source texture on
    /// the GPU (and the debug borders when enabled). Returns true if rendered.
    pub fn render_tiles(&mut self, renderer: &GpuRenderer, pattern: &Pattern) -> bool {
        let data = tile_instance_data(pattern);
        if data.is_empty() {
            return false;
        }
        if data.len() > self.tile_capacity {
            let mut capacity = self.tile_capacity.max(1);
            while capacity < data.len() {
                capacity *= 2;
            }
            self.tile_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("truchet tiles"),
                size: (capacity * std::mem::size_of::<[f32; 8]>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.tile_capacity = capacity;
            self.tile_bind_group = make_tile_bind_group(
                renderer,
                &self.tile_params_buffer,
                &self.atlas_sampling_view,
                &self.tile_buffer,
            );
        }
        renderer
            .queue
            .write_buffer(&self.tile_buffer, 0, bytemuck::cast_slice(&data));
        render_tile_pass(
            renderer,
            &self.tile_pipeline,
            &self.tile_bind_group,
            &self.mip_views[0],
            self.clear_color,
            data.len() as u32,
        );
        if self.debug_tiles {
            self.draw_debug_borders(renderer, pattern);
        }
        self.needs_mips = true;
        true
    }

    fn update_tile_params(&mut self, renderer: &GpuRenderer, cfg: &Config) {
        let (params, clear_color) = build_tile_params(
            self.grid,
            self.atlas_cell,
            self.atlas_body,
            self.atlas_margin,
            self.atlas_width,
            self.atlas_height,
            cfg,
            self.source_format.is_srgb(),
        );
        self.clear_color = clear_color;
        renderer
            .queue
            .write_buffer(&self.tile_params_buffer, 0, bytemuck::bytes_of(&params));
    }

    /// Update only the mapping uniforms (mapping type and its parameters);
    /// the tile source texture and mip chain are left untouched.
    pub fn update_mapping(&mut self, renderer: &GpuRenderer, pattern: &Pattern, cfg: &Config) {
        self.update_uniforms(renderer, pattern, cfg);
    }

    /// Update the elapsed animation time (seconds), rewriting only the small
    /// uniform buffer. Call `draw` afterwards to present the frame.
    pub fn set_animation_time(&mut self, renderer: &GpuRenderer, animation_time: f32) {
        if self.params.animation_time == animation_time {
            return;
        }
        self.params.animation_time = animation_time;
        renderer
            .queue
            .write_buffer(&self.params_buffer, 0, bytemuck::bytes_of(&self.params));
    }

    /// Reconfigure the swapchain for a new output size.
    pub fn resize(&mut self, renderer: &GpuRenderer, w: usize, h: usize) {
        if self.width == w && self.height == h {
            return;
        }
        self.width = w;
        self.height = h;
        self.config.width = w as u32;
        self.config.height = h as u32;
        self.surface.configure(&renderer.device, &self.config);
    }

    /// Present one frame. Returns the time spent blocked waiting for a
    /// swapchain image (not counted against the animation frame budget).
    pub fn draw(&mut self, renderer: &GpuRenderer) -> Duration {
        if self.config.width == 0 || self.config.height == 0 {
            return Duration::ZERO;
        }
        if self.needs_mips {
            self.generate_mips(renderer);
            self.needs_mips = false;
        }
        let acquire_started = Instant::now();
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&renderer.device, &self.config);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    other => {
                        eprintln!("warning: could not acquire wgpu frame: {other:?}");
                        return acquire_started.elapsed();
                    }
                }
            }
            other => {
                eprintln!("warning: could not acquire wgpu frame: {other:?}");
                return acquire_started.elapsed();
            }
        };
        let blocked = acquire_started.elapsed();
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("truchet frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("truchet mapping"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            pass.set_pipeline(&self.mapping_pipeline);
            pass.set_bind_group(0, &self.mapping_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        renderer.queue.submit(std::iter::once(encoder.finish()));
        renderer.queue.present(frame);
        blocked
    }

    /// Current output size in pixels.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Draw the red debug borders for every changed tile directly into mip 0
    /// of the source texture (after the tile pass, before mip generation).
    fn draw_debug_borders(&mut self, renderer: &GpuRenderer, pattern: &Pattern) {
        let rects = pattern.changed_tile_rects();
        if rects.is_empty() {
            return;
        }
        let ss = crate::truchet::SUPERSAMPLE as f32;
        let data: Vec<[f32; 4]> = rects
            .iter()
            .map(|r| {
                [
                    r.x as f32 * ss,
                    r.y as f32 * ss,
                    (r.x + r.w) as f32 * ss,
                    (r.y + r.h) as f32 * ss,
                ]
            })
            .collect();
        if data.len() > self.border_capacity {
            let mut capacity = self.border_capacity.max(1);
            while capacity < data.len() {
                capacity *= 2;
            }
            self.border_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("truchet debug borders"),
                size: (capacity * std::mem::size_of::<[f32; 4]>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.border_capacity = capacity;
            self.border_bind_group =
                make_border_bind_group(renderer, &self.border_params_buffer, &self.border_buffer);
        }
        renderer
            .queue
            .write_buffer(&self.border_buffer, 0, bytemuck::cast_slice(&data));
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("truchet debug borders"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("truchet debug borders"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.mip_views[0],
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
            pass.set_pipeline(&self.border_pipeline);
            pass.set_bind_group(0, &self.border_bind_group, &[]);
            pass.draw(0..6, 0..(data.len() as u32 * 4));
        }
        renderer.queue.submit(std::iter::once(encoder.finish()));
        self.needs_mips = true;
    }

    fn update_uniforms(&mut self, renderer: &GpuRenderer, pattern: &Pattern, cfg: &Config) {
        let animation_time = self.params.animation_time;
        let mut uniforms =
            MappingUniforms::new(self.width, self.height, pattern.grid(), pattern.view(), cfg);
        uniforms.params.animation_time = animation_time;
        self.params = uniforms.params;
        renderer
            .queue
            .write_buffer(&self.params_buffer, 0, bytemuck::bytes_of(&self.params));
        renderer.queue.write_buffer(
            &self.gravity_buffer,
            0,
            bytemuck::cast_slice(&uniforms.gravity),
        );
    }

    fn generate_mips(&self, renderer: &GpuRenderer) {
        generate_mips(
            renderer,
            &self.mip_pipeline,
            self.mip_levels,
            &self.mip_views,
            &self.mip_bind_groups,
        );
    }
}

/// Generate mip levels 1..mip_levels from level 0.
fn generate_mips(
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

/// Build the uniform and clear color for the GPU tile pass.
#[allow(clippy::too_many_arguments)]
fn build_tile_params(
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
fn tile_instance_data(pattern: &Pattern) -> Vec<[f32; 8]> {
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

fn create_mip_views(texture: &wgpu::Texture, mip_levels: u32) -> Vec<wgpu::TextureView> {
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

fn create_source_texture(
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

/// Build the mask atlas texture (mipmapped) for the tile pass.
fn create_atlas(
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

fn make_tile_bind_group(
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
fn render_tile_pass(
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

fn rgb_components(color: u32, srgb: bool) -> [f32; 3] {
    [
        color_component(color >> 16, srgb),
        color_component(color >> 8, srgb),
        color_component(color, srgb),
    ]
}

fn make_mip_bind_groups(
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

fn make_border_bind_group(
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

fn make_mapping_bind_group(
    renderer: &GpuRenderer,
    source_view: &wgpu::TextureView,
    params_buffer: &wgpu::Buffer,
    gravity_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    renderer
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("truchet mapping"),
            layout: &renderer.mapping_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&renderer.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: gravity_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: renderer.perlin_buffer.as_entire_binding(),
                },
            ],
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Mapping, SubdivisionStrategy};
    use crate::truchet::{MappingChain, MappingSpec, Pattern, SUPERSAMPLE};

    fn readback_pixels(
        renderer: &GpuRenderer,
        target: &wgpu::Texture,
        w: usize,
        h: usize,
    ) -> Vec<u8> {
        let bytes_per_row = (w * 4) as u32;
        assert_eq!(bytes_per_row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
        let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bytes_per_row as usize * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h as u32),
                },
            },
            wgpu::Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
        );
        renderer.queue.submit(std::iter::once(encoder.finish()));
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        renderer
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let data = {
            let view = slice.get_mapped_range().unwrap();
            view.to_vec()
        };
        buffer.unmap();
        data
    }

    /// Render `pattern` through the mapping shader into an offscreen RGBA8
    /// texture and return the pixels.
    fn gpu_render(
        renderer: &GpuRenderer,
        pattern: &Pattern,
        cfg: &Config,
        w: usize,
        h: usize,
        animation_time: f32,
    ) -> Vec<u8> {
        let source_format = wgpu::TextureFormat::Bgra8Unorm;
        let target_format = wgpu::TextureFormat::Rgba8Unorm;
        let (source_texture, mip_levels, sampling_view, mip_views) =
            create_source_texture(renderer, pattern, source_format);
        let data = pattern.torus_bgra();
        let tw = (pattern.grid().0 * SUPERSAMPLE) as u32;
        let th = (pattern.grid().1 * SUPERSAMPLE) as u32;
        renderer.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &source_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(tw * 4),
                rows_per_image: Some(th),
            },
            wgpu::Extent3d {
                width: tw,
                height: th,
                depth_or_array_layers: 1,
            },
        );
        let mip_bind_groups = make_mip_bind_groups(renderer, &mip_views);
        let mip_pipeline = renderer.create_mip_pipeline(source_format);
        generate_mips(
            renderer,
            &mip_pipeline,
            mip_levels,
            &mip_views,
            &mip_bind_groups,
        );

        let params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gravity_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test gravity"),
            size: (GRAVITY_SAMPLES * MAX_MAPPINGS * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut uniforms = MappingUniforms::new(w, h, pattern.grid(), pattern.view(), cfg);
        uniforms.params.animation_time = animation_time;
        renderer
            .queue
            .write_buffer(&params_buffer, 0, bytemuck::bytes_of(&uniforms.params));
        renderer
            .queue
            .write_buffer(&gravity_buffer, 0, bytemuck::cast_slice(&uniforms.gravity));
        let mapping_bind_group =
            make_mapping_bind_group(renderer, &sampling_view, &params_buffer, &gravity_buffer);
        let pipeline = renderer.create_mapping_pipeline(target_format);

        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test target"),
            size: wgpu::Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("test mapping"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &mapping_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        renderer.queue.submit(std::iter::once(encoder.finish()));
        readback_pixels(renderer, &target, w, h)
    }

    /// The WGSL shader must reproduce the CPU mappings for every `Mapping`
    /// variant, and each non-linear mapping must differ from Linear.
    #[test]
    fn shader_matches_cpu_rendering_for_all_mappings() {
        let Ok(renderer) = GpuRenderer::new_headless() else {
            eprintln!("no wgpu adapter; skipping GPU shader test");
            return;
        };
        let (w, h) = (320usize, 240usize);
        let mut images: Vec<(Mapping, Vec<u8>)> = Vec::new();
        for mapping in [
            Mapping::Linear,
            Mapping::Hyperbolic,
            Mapping::Gravity,
            Mapping::Spin,
            Mapping::Zoom,
            Mapping::Sinusoidal,
            Mapping::SinusoidalAngle,
            Mapping::PerlinDisplacement,
        ] {
            let cfg = Config {
                base: 64,
                passes: 2,
                probability: 0.8,
                subdivision_strategy: SubdivisionStrategy::SymmetricIn,
                fg: 0xFFFF_FFFF,
                bg: 0xFF00_0000,
                debug_tiles: false,
                excluded: 0,
                mappings: MappingChain::single(MappingSpec {
                    mapping,
                    hyperbolic_scale: 1.5,
                    spin_rate: 0.2,
                    zoom_amplitude: 1.5,
                    zoom_rate: 1.0,
                    sinusoidal_amplitude: 0.25,
                    sinusoidal_scale: 1.0,
                    sinusoidal_angle: 45.0,
                    sinusoidal_cycle: 1.0,
                    // Two octaves keeps the CPU LUT (8px spacing) an accurate
                    // reference at this small test resolution.
                    perlin_octaves: 2,
                    perlin_rate: 0.6,
                    ..MappingSpec::default()
                }),
                ..Config::default()
            };
            let animation_time = if matches!(
                mapping,
                Mapping::Sinusoidal
                    | Mapping::SinusoidalAngle
                    | Mapping::Gravity
                    | Mapping::Spin
                    | Mapping::Zoom
                    | Mapping::PerlinDisplacement
            ) {
                0.3
            } else {
                0.0
            };
            let mut cpu_pattern = Pattern::with_seed(
                w,
                h,
                cfg,
                crate::truchet::rng::stable_seed(w, h),
            );
            if animation_time != 0.0 {
                cpu_pattern.set_animation_time(animation_time);
            }
            let cpu_shm = cpu_pattern.downsample_full();
            let cpu: Vec<u8> = cpu_shm
                .chunks_exact(4)
                .flat_map(|px| [px[2], px[1], px[0], px[3]])
                .collect();
            let gpu = gpu_render(&renderer, &cpu_pattern, &cfg, w, h, animation_time as f32);
            assert_eq!(gpu.len(), cpu.len());

            let mut diff_sum = 0u64;
            let mut dark = 0usize;
            let mut bright = 0usize;
            for (g, c) in gpu.chunks_exact(4).zip(cpu.chunks_exact(4)) {
                diff_sum += (0..3)
                    .map(|i| (g[i] as i32 - c[i] as i32).abs() as u64)
                    .sum::<u64>();
                assert_eq!(g[3], 0xFF);
                if g[0] < 64 {
                    dark += 1;
                }
                if g[0] > 192 {
                    bright += 1;
                }
            }
            let mean = diff_sum as f64 / (w * h * 3) as f64;
            eprintln!("{mapping:?}: mean abs diff vs CPU = {mean:.3}");
            assert!(
                mean < 20.0,
                "{mapping:?}: GPU differs from CPU (mean {mean})"
            );
            assert!(dark > 0 && bright > 0, "{mapping:?}: output is flat");
            images.push((mapping, gpu));
        }
        let linear = &images[0].1;
        for (mapping, gpu) in &images[1..] {
            let diff = gpu.iter().zip(linear).filter(|(a, b)| a != b).count();
            assert!(diff > 0, "{mapping:?} produced the linear image");
        }
    }

    #[test]
    fn gpu_sinusoidal_phase_moves_the_waves() {
        let Ok(renderer) = GpuRenderer::new_headless() else {
            return;
        };
        let (w, h) = (320usize, 240usize);
        let cfg = Config {
            base: 64,
            passes: 2,
            probability: 0.8,
            subdivision_strategy: SubdivisionStrategy::SymmetricIn,
            fg: 0xFFFF_FFFF,
            bg: 0xFF00_0000,
            mappings: MappingChain::single(MappingSpec {
                mapping: Mapping::Sinusoidal,
                sinusoidal_amplitude: 0.25,
                sinusoidal_cycle: 1.0,
                ..MappingSpec::default()
            }),
            ..Config::default()
        };
        let source = Pattern::with_seed(w, h, cfg, crate::truchet::rng::stable_seed(w, h));
        let still = gpu_render(&renderer, &source, &cfg, w, h, 0.0);
        let forward = gpu_render(&renderer, &source, &cfg, w, h, 0.25);
        let backward = gpu_render(&renderer, &source, &cfg, w, h, -0.25);
        let full = gpu_render(&renderer, &source, &cfg, w, h, 1.0);
        assert!(
            still.iter().zip(&forward).any(|(a, b)| a != b),
            "positive phase must change the image"
        );
        assert!(
            still.iter().zip(&backward).any(|(a, b)| a != b),
            "negative phase must change the image"
        );
        assert!(
            forward.iter().zip(&backward).any(|(a, b)| a != b),
            "positive and negative phase must differ"
        );
        let diff: u64 = still
            .iter()
            .zip(&full)
            .map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64)
            .sum();
        let mean = diff as f64 / still.len() as f64;
        assert!(mean < 1.0, "2π phase should equal 0, mean diff {mean}");
    }

    /// Render `pattern` with the production GPU tile pipeline into an
    /// offscreen texture and return BGRA bytes.
    fn gpu_render_tiles(
        renderer: &GpuRenderer,
        pattern: &Pattern,
        cfg: &Config,
    ) -> (usize, usize, Vec<u8>) {
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let (gw, gh) = pattern.grid();
        let width = gw * SUPERSAMPLE;
        let height = gh * SUPERSAMPLE;
        let mip_pipeline = renderer.create_mip_pipeline(format);
        let atlas = create_atlas(renderer, &mip_pipeline, format, cfg).unwrap();
        let tile_pipeline = renderer.create_tile_pipeline(format);

        let params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test tile params"),
            size: std::mem::size_of::<TileParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (params, clear_color) = build_tile_params(
            pattern.grid(),
            atlas.cell,
            atlas.body,
            atlas.margin,
            atlas.width,
            atlas.height,
            cfg,
            format.is_srgb(),
        );
        renderer
            .queue
            .write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

        let data = tile_instance_data(pattern);
        let tile_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test tiles"),
            size: (data.len().max(1) * 32) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        renderer
            .queue
            .write_buffer(&tile_buffer, 0, bytemuck::cast_slice(&data));
        let tile_bind_group = make_tile_bind_group(
            renderer,
            &params_buffer,
            &atlas.sampling_view,
            &tile_buffer,
        );

        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test tiles target"),
            size: wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        render_tile_pass(
            renderer,
            &tile_pipeline,
            &tile_bind_group,
            &view,
            clear_color,
            data.len() as u32,
        );
        let pixels = readback_pixels(renderer, &target, width, height);
        (width, height, pixels)
    }

    #[test]
    fn gpu_tile_pass_matches_cpu_torus_source() {
        use crate::truchet::rng::stable_seed;
        let Ok(renderer) = GpuRenderer::new_headless() else {
            return;
        };
        let cfg = Config {
            base: 64,
            passes: 2,
            probability: 0.8,
            subdivision_strategy: SubdivisionStrategy::SymmetricIn,
            fg: 0xFFFF_FFFF,
            bg: 0xFF00_0000,
            debug_tiles: false,
            excluded: 0,
            ..Config::default()
        };
        let pattern = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
        let (w, h, gpu) = gpu_render_tiles(&renderer, &pattern, &cfg);
        let cpu = pattern.torus_bgra();
        assert_eq!(gpu.len(), cpu.len());
        let (gw, gh) = pattern.grid();
        assert_eq!((w, h), (gw * SUPERSAMPLE, gh * SUPERSAMPLE));
        // Compare the interior (away from the torus seam where the GPU pass
        // clips overhangs rather than wrapping them).
        let margin = (cfg.base / 3 + 2) * SUPERSAMPLE;
        let mut sum = 0u64;
        let mut count = 0u64;
        let mut dark = 0usize;
        let mut bright = 0usize;
        for y in margin..h - margin {
            for x in margin..w - margin {
                let o = (y * w + x) * 4;
                for c in 0..3 {
                    let d = (gpu[o + c] as i32 - cpu[o + c] as i32).abs() as u64;
                    sum += d;
                    count += 1;
                }
                // BGRA: R is at byte offset 2.
                if gpu[o + 2] < 64 {
                    dark += 1;
                }
                if gpu[o + 2] > 192 {
                    bright += 1;
                }
            }
        }
        let mean = sum as f64 / count as f64;
        eprintln!("tile GPU vs CPU mean abs diff = {mean:.3}");
        assert!(mean < 20.0, "GPU tile render differs from CPU (mean {mean})");
        assert!(dark > 0 && bright > 0, "GPU tile render is flat");
    }

    #[test]
    fn main_pipeline_is_rebuilt_per_surface() {
        assert_eq!(std::mem::size_of::<TileParams>(), 64);
        assert_eq!(std::mem::size_of::<BorderParams>(), 16);
        // Param/layout sizes are checked in uniforms.rs; here just ensure the
        // shader sources parse when a GPU is available.
        let Ok(renderer) = GpuRenderer::new_headless() else {
            return;
        };
        let _ = renderer.create_mapping_pipeline(wgpu::TextureFormat::Rgba8Unorm);
        let _ = renderer.create_mip_pipeline(wgpu::TextureFormat::Rgba8Unorm);
        let _ = renderer.create_border_pipeline(wgpu::TextureFormat::Rgba8Unorm);
        let _ = renderer.create_tile_pipeline(wgpu::TextureFormat::Rgba8Unorm);
    }

    #[test]
    fn shader_matches_cpu_for_three_mapping_chain() {
        let Ok(renderer) = GpuRenderer::new_headless() else {
            return;
        };
        let (w, h) = (320usize, 240usize);
        let cfg = Config {
            base: 64,
            passes: 2,
            probability: 0.8,
            subdivision_strategy: SubdivisionStrategy::SymmetricIn,
            fg: 0xFFFF_FFFF,
            bg: 0xFF00_0000,
            debug_tiles: false,
            excluded: 0,
            mappings: MappingChain::try_from_slice(&[
                MappingSpec::new(Mapping::Hyperbolic),
                MappingSpec {
                    mapping: Mapping::PerlinDisplacement,
                    perlin_octaves: 2,
                    perlin_amplitude: 0.5,
                    perlin_scale: 1.0,
                    perlin_rate: 0.75,
                    ..MappingSpec::default()
                },
                MappingSpec {
                    mapping: Mapping::Sinusoidal,
                    sinusoidal_amplitude: 0.25,
                    sinusoidal_scale: 1.0,
                    sinusoidal_cycle: 1.0,
                    ..MappingSpec::default()
                },
            ])
            .unwrap(),
            ..Config::default()
        };
        let animation_time = 0.5f32;
        let mut cpu_pattern = Pattern::with_seed(
            w,
            h,
            cfg,
            crate::truchet::rng::stable_seed(w, h),
        );
        cpu_pattern.set_animation_time(animation_time as f64);
        let cpu_shm = cpu_pattern.downsample_full();
        let cpu: Vec<u8> = cpu_shm
            .chunks_exact(4)
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect();
        let gpu = gpu_render(&renderer, &cpu_pattern, &cfg, w, h, animation_time);
        assert_eq!(gpu.len(), cpu.len());
        let mut sum = 0u64;
        let mut dark = 0usize;
        let mut bright = 0usize;
        for (g, c) in gpu.chunks_exact(4).zip(cpu.chunks_exact(4)) {
            for i in 0..3 {
                sum += (g[i] as i32 - c[i] as i32).unsigned_abs() as u64;
            }
            if g[0] < 64 {
                dark += 1;
            }
            if g[0] > 192 {
                bright += 1;
            }
        }
        let mean = sum as f64 / (w * h * 3) as f64;
        eprintln!("3-mapping chain GPU vs CPU mean abs diff = {mean:.3}");
        assert!(
            mean < 20.0,
            "GPU 3-mapping chain differs from CPU (mean {mean})"
        );
        assert!(dark > 0 && bright > 0, "GPU 3-mapping chain is flat");
    }

    #[test]
    fn border_pass_draws_red_border_around_changed_tiles() {
        let Ok(renderer) = GpuRenderer::new_headless() else {
            return;
        };
        let (w, h) = (64usize, 64usize);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("border test target"),
            size: wgpu::Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());

        // Fill the target with a known colour.
        {
            let mut encoder = renderer
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fill"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0x11 as f64 / 255.0,
                                g: 0x22 as f64 / 255.0,
                                b: 0x33 as f64 / 255.0,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            renderer.queue.submit(std::iter::once(encoder.finish()));
        }

        let pipeline = renderer.create_border_pipeline(format);
        let params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("border params"),
            size: std::mem::size_of::<BorderParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // period * 2 = texture size (64), so period = 32 output pixels.
        let params = BorderParams {
            period: [32.0, 32.0],
            thickness: 2.0,
            _padding: 0.0,
        };
        renderer
            .queue
            .write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

        let changed: Vec<[f32; 4]> = vec![[8.0, 8.0, 24.0, 24.0], [36.0, 36.0, 56.0, 56.0]];
        let border_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("changed tiles"),
            size: (changed.len() * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        renderer
            .queue
            .write_buffer(&border_buffer, 0, bytemuck::cast_slice(&changed));
        let bind_group = make_border_bind_group(&renderer, &params_buffer, &border_buffer);

        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("border"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..6, 0..(changed.len() as u32 * 4));
        }
        renderer.queue.submit(std::iter::once(encoder.finish()));

        let pixels = readback_pixels(&renderer, &target, w, h);
        let px = |x: usize, y: usize| {
            let o = (y * w + x) * 4;
            [
                pixels[o],
                pixels[o + 1],
                pixels[o + 2],
                pixels[o + 3],
            ]
        };
        // First rect [8,8,24,24): 2-texel red border, interior/exterior unchanged.
        for (x, y) in [
            (8, 8),
            (9, 8),
            (23, 8),
            (8, 9),
            (23, 23),
            (8, 23),
            (23, 9),
            (9, 23),
        ] {
            assert_eq!(px(x, y), [255, 0, 0, 255], "border pixel ({x},{y})");
        }
        assert_eq!(px(16, 16), [0x11, 0x22, 0x33, 0xFF], "interior untouched");
        assert_eq!(px(0, 0), [0x11, 0x22, 0x33, 0xFF], "exterior untouched");
        // Second rect [36,36,56,56).
        assert_eq!(px(36, 36), [255, 0, 0, 255]);
        assert_eq!(px(55, 55), [255, 0, 0, 255]);
        assert_eq!(px(46, 46), [0x11, 0x22, 0x33, 0xFF]);
    }
}
