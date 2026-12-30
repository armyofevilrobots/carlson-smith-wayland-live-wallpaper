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

use futures_lite::future::block_on;
use bytemuck::Zeroable;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, RawDisplayHandle, RawWindowHandle,
    WaylandDisplayHandle, WaylandWindowHandle,
};
use wayland_client::backend::Backend;
use wayland_client::protocol::wl_surface;
use wayland_client::Proxy;

use crate::settings::Config;
use crate::truchet::warp::{perlin_tables, GravityProfile};
use crate::truchet::{Pattern, Rect};

pub mod uniforms;
use uniforms::{MappingUniforms, Params};

const MAPPING_WGSL: &str = include_str!("mapping.wgsl");
const MIP_WGSL: &str = include_str!("mip.wgsl");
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

/// Shared wgpu state: one instance, adapter, device and queue for all outputs.
pub struct GpuRenderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    mapping_bind_layout: wgpu::BindGroupLayout,
    mip_bind_layout: wgpu::BindGroupLayout,
    mapping_shader: wgpu::ShaderModule,
    mip_shader: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    mip_sampler: wgpu::Sampler,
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
                                (GRAVITY_SAMPLES * 4) as u64,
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
            mapping_shader,
            mip_shader,
            sampler,
            mip_sampler,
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
            size: (GRAVITY_SAMPLES * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mapping_bind_group = make_mapping_bind_group(
            renderer,
            &sampling_view,
            &params_buffer,
            &gravity_buffer,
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
        };
        this.upload_full(renderer, pattern);
        this.update_uniforms(renderer, pattern, cfg);
        this.generate_mips(renderer);
        Ok(this)
    }

    /// Replace the torus source with the pattern's current full image (after a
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
        self.mapping_bind_group = make_mapping_bind_group(
            renderer,
            &self.sampling_view,
            &self.params_buffer,
            &self.gravity_buffer,
        );
        self.upload_full(renderer, pattern);
        self.update_uniforms(renderer, pattern, cfg);
        self.generate_mips(renderer);
        Ok(())
    }

    /// Upload the pattern's dirty torus rects (after animation ticks).
    /// Returns true if anything was uploaded.
    pub fn upload_dirty(&mut self, renderer: &GpuRenderer, pattern: &mut Pattern) -> bool {
        let dirty: Vec<Rect> = pattern.take_torus_dirty();
        if dirty.is_empty() {
            return false;
        }
        let ss = crate::truchet::SUPERSAMPLE as u32;
        for rect in dirty {
            if rect.w == 0 || rect.h == 0 {
                continue;
            }
            let w = rect.w as u32 * ss;
            let h = rect.h as u32 * ss;
            // Prefer the already-rasterized torus buffer (zero-copy, BGRA)
            // instead of drawing the tiles a second time; only seam-touching
            // rects need wrapped tile copies rendered from scratch.
            let wrapped = pattern.torus_rect_needs_wrap(rect);
            let owned = if wrapped {
                pattern.torus_bgra_rect(rect)
            } else {
                Vec::new()
            };
            let stride = pattern.torus_buffer_stride();
            let start = (rect.y * ss as usize) * stride + (rect.x * ss as usize) * 4;
            let buf = pattern.torus_buffer_bgra();
            if start >= buf.len() {
                continue;
            }
            let data: &[u8] = if wrapped { &owned } else { &buf[start..] };
            if data.is_empty() {
                continue;
            }
            let bytes_per_row = if wrapped { w * 4 } else { stride as u32 };
            renderer.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.source_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: rect.x as u32 * ss,
                        y: rect.y as u32 * ss,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.generate_mips(renderer);
        true
    }

    /// Update only the mapping uniforms (mapping type and its parameters);
    /// the tile source texture and mip chain are left untouched.
    pub fn update_mapping(&mut self, renderer: &GpuRenderer, pattern: &Pattern, cfg: &Config) {
        self.update_uniforms(renderer, pattern, cfg);
    }

    /// Update the sinusoidal mapping's wave phase (radians) and rewrite only
    /// the small uniform buffer. Call `draw` afterwards to present the frame.
    pub fn set_sinusoidal_phase(&mut self, renderer: &GpuRenderer, phase: f32) {
        if self.params.sinusoidal_phase == phase {
            return;
        }
        self.params.sinusoidal_phase = phase;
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

    /// Present one frame.
    pub fn draw(&mut self, renderer: &GpuRenderer) {
        if self.config.width == 0 || self.config.height == 0 {
            return;
        }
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
                        return;
                    }
                }
            }
            other => {
                eprintln!("warning: could not acquire wgpu frame: {other:?}");
                return;
            }
        };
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
    }

    /// Current output size in pixels.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn upload_full(&self, renderer: &GpuRenderer, pattern: &Pattern) {
        let data = pattern.torus_bgra();
        let (gw, gh) = pattern.grid();
        let w = (gw * crate::truchet::SUPERSAMPLE) as u32;
        let h = (gh * crate::truchet::SUPERSAMPLE) as u32;
        renderer.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.source_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }

    fn update_uniforms(&mut self, renderer: &GpuRenderer, pattern: &Pattern, cfg: &Config) {
        let phase = self.params.sinusoidal_phase;
        let mut uniforms =
            MappingUniforms::new(self.width, self.height, pattern.grid(), pattern.view(), cfg);
        uniforms.params.sinusoidal_phase = phase;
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
    let mut mip_views = Vec::with_capacity(mip_levels as usize);
    for level in 0..mip_levels {
        mip_views.push(texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("truchet mip"),
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        }));
    }
    (texture, mip_levels, sampling_view, mip_views)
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
    use crate::truchet::{Pattern, SUPERSAMPLE};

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
        sinusoidal_phase: f32,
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
            size: (GRAVITY_SAMPLES * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut uniforms = MappingUniforms::new(w, h, pattern.grid(), pattern.view(), cfg);
        uniforms.params.sinusoidal_phase = sinusoidal_phase;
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
                mapping,
                sinusoidal_amplitude: 0.25,
                sinusoidal_scale: 1.0,
                sinusoidal_angle: 45.0,
                // Two octaves keeps the CPU LUT (8px spacing) an accurate
                // reference at this small test resolution.
                perlin_octaves: 2,
                ..Config::default()
            };
            let phase = if matches!(mapping, Mapping::Sinusoidal | Mapping::SinusoidalAngle) {
                0.7
            } else {
                0.0
            };
            let mut cpu_pattern = Pattern::with_seed(
                w,
                h,
                cfg,
                crate::truchet::rng::stable_seed(w, h),
            );
            if phase != 0.0 {
                cpu_pattern.set_sinusoidal_phase(phase);
            }
            let cpu_shm = cpu_pattern.downsample_full();
            let cpu: Vec<u8> = cpu_shm
                .chunks_exact(4)
                .flat_map(|px| [px[2], px[1], px[0], px[3]])
                .collect();
            let gpu = gpu_render(&renderer, &cpu_pattern, &cfg, w, h, phase as f32);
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
                mean < 12.0,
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
            mapping: Mapping::Sinusoidal,
            sinusoidal_amplitude: 0.25,
            ..Config::default()
        };
        let source = Pattern::with_seed(
            w,
            h,
            Config { mapping: Mapping::Linear, ..cfg },
            crate::truchet::rng::stable_seed(w, h),
        );
        let still = gpu_render(&renderer, &source, &cfg, w, h, 0.0);
        let forward = gpu_render(
            &renderer,
            &source,
            &cfg,
            w,
            h,
            std::f32::consts::FRAC_PI_2,
        );
        let backward = gpu_render(
            &renderer,
            &source,
            &cfg,
            w,
            h,
            -std::f32::consts::FRAC_PI_2,
        );
        let full = gpu_render(&renderer, &source, &cfg, w, h, std::f32::consts::TAU);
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

    #[test]
    fn main_pipeline_is_rebuilt_per_surface() {
        // Param/layout sizes are checked in uniforms.rs; here just ensure the
        // shader sources parse when a GPU is available.
        let Ok(renderer) = GpuRenderer::new_headless() else {
            return;
        };
        let _ = renderer.create_mapping_pipeline(wgpu::TextureFormat::Rgba8Unorm);
        let _ = renderer.create_mip_pipeline(wgpu::TextureFormat::Rgba8Unorm);
    }
}
