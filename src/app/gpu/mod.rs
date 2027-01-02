//! wgpu renderer for the live wallpaper.
//!
//! `mapping.wgsl` computes the mapped source coordinate for every output pixel
//! and samples a GPU-rendered torus source texture; all warping and
//! presentation happen on the GPU. The core types ([`GpuRenderer`] and
//! [`GpuSurface`]) live here, with the implementation split into functional
//! submodules:
//!
//! * `pipelines`: shaders, bind-group layouts, samplers, pipeline factories and
//!   the shared Perlin permutation buffer;
//! * `tiles`: motif mask atlas, tile instance packing and the GPU tile pass;
//! * `borders`: the debug-border GPU pass;
//! * `mapping`: binding and drawing the full-screen mapping pass;
//! * `mips`: mip-chain views, bind groups and downsampling passes;
//! * `surface`: surface format selection and torus source textures;
//! * `uniforms`: mapping uniforms and CPU-side mapping parameters;
//! * `wgsl/`: the WGSL shaders (`mapping.wgsl`, `mip.wgsl`, `tiles.wgsl`,
//!   `border.wgsl`);
//! * `tests`: offscreen GPU tests.
//!
//! Each background layer surface gets its own [`GpuSurface`]. If wgpu cannot
//! be initialized the daemon falls back to the CPU/shm renderer.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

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
use crate::truchet::warp::GravityProfile;
use crate::truchet::{Pattern, Tiling, MAX_MAPPINGS};

pub mod uniforms;

mod borders;
mod hex_tiles;
mod mapping;
mod mips;
mod pipelines;
mod surface;
mod tiles;

#[cfg(test)]
mod tests;

use borders::{
    make_border_bind_group, make_outline_bind_group, render_border_pass, BorderParams,
    BORDER_DEFAULT_CAPACITY,
};
use hex_tiles::{
    build_hex_tile_params, create_hex_atlas, hex_outline_segments, hex_tile_instance_data,
    OUTLINE_DEFAULT_CAPACITY,
};
use mapping::{make_mapping_bind_group, render_mapping_pass};
use mips::{generate_mips, make_mip_bind_groups};
use surface::{choose_formats, create_source_texture};
use tiles::{
    build_tile_params, create_atlas, make_tile_bind_group, render_tile_pass, tile_instance_data,
    TileParams, TILE_DEFAULT_CAPACITY,
};
use uniforms::{MappingUniforms, Params};

/// Number of gravity samples in the shader's table.
const GRAVITY_SAMPLES: usize = GravityProfile::SAMPLES + 1;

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
    border_bind_layout: wgpu::BindGroupLayout,
    outline_bind_layout: wgpu::BindGroupLayout,
    tile_bind_layout: wgpu::BindGroupLayout,
    mapping_shader: wgpu::ShaderModule,
    mip_shader: wgpu::ShaderModule,
    border_shader: wgpu::ShaderModule,
    tile_shader: wgpu::ShaderModule,
    hex_tile_shader: wgpu::ShaderModule,
    outline_shader: wgpu::ShaderModule,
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

        let resources = pipelines::create_renderer_resources(&device, &queue);

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            mapping_bind_layout: resources.mapping_bind_layout,
            mip_bind_layout: resources.mip_bind_layout,
            border_bind_layout: resources.border_bind_layout,
            outline_bind_layout: resources.outline_bind_layout,
            tile_bind_layout: resources.tile_bind_layout,
            mapping_shader: resources.mapping_shader,
            mip_shader: resources.mip_shader,
            border_shader: resources.border_shader,
            tile_shader: resources.tile_shader,
            hex_tile_shader: resources.hex_tile_shader,
            outline_shader: resources.outline_shader,
            sampler: resources.sampler,
            mip_sampler: resources.mip_sampler,
            tile_sampler: resources.tile_sampler,
            perlin_buffer: resources.perlin_buffer,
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
    outline_pipeline: wgpu::RenderPipeline,
    outline_buffer: wgpu::Buffer,
    outline_capacity: usize,
    outline_bind_group: wgpu::BindGroup,
    outline_hex_tiles: bool,
    /// The mip chain needs regenerating before the next draw.
    needs_mips: bool,
    tile_pipeline: wgpu::RenderPipeline,
    tile_tiling: Tiling,
    tile_params_buffer: wgpu::Buffer,
    tile_buffer: wgpu::Buffer,
    tile_capacity: usize,
    tile_bind_group: wgpu::BindGroup,
    atlas_sampling_view: wgpu::TextureView,
    /// (fg, bg, base, tiling) the motif atlas was built for.
    atlas_key: (u32, u32, usize, Tiling),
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
        let tile_pipeline = if cfg.tiling.is_hexagonal() {
            renderer.create_hex_tile_pipeline(source_format)
        } else {
            renderer.create_tile_pipeline(source_format)
        };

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
        let outline_pipeline = renderer.create_outline_pipeline(source_format);
        let outline_capacity = OUTLINE_DEFAULT_CAPACITY;
        let outline_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("truchet hex outlines"),
            size: (outline_capacity * std::mem::size_of::<[f32; 8]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let outline_bind_group =
            make_outline_bind_group(renderer, &border_params_buffer, &outline_buffer);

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

        let atlas = if cfg.tiling.is_hexagonal() {
            create_hex_atlas(renderer, cfg)?
        } else {
            create_atlas(renderer, &mip_pipeline, source_format, cfg)?
        };
        let atlas_key = (cfg.fg, cfg.bg, cfg.base.max(1), cfg.tiling);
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
            outline_pipeline,
            outline_buffer,
            outline_capacity,
            outline_bind_group,
            outline_hex_tiles: cfg.outline_hex_tiles,
            needs_mips: false,
            tile_pipeline,
            tile_tiling: cfg.tiling,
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
        self.outline_hex_tiles = cfg.outline_hex_tiles;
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
        if self.tile_tiling != cfg.tiling {
            self.tile_pipeline = if cfg.tiling.is_hexagonal() {
                renderer.create_hex_tile_pipeline(self.source_format)
            } else {
                renderer.create_tile_pipeline(self.source_format)
            };
            self.tile_tiling = cfg.tiling;
        }
        let atlas_key = (cfg.fg, cfg.bg, cfg.base.max(1), cfg.tiling);
        if atlas_key != self.atlas_key {
            let atlas = if cfg.tiling.is_hexagonal() {
                create_hex_atlas(renderer, cfg)?
            } else {
                create_atlas(renderer, &self.mip_pipeline, self.source_format, cfg)?
            };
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
        let data = if pattern.tiling().is_hexagonal() {
            hex_tile_instance_data(pattern)
        } else {
            tile_instance_data(pattern)
        };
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
        if self.outline_hex_tiles && pattern.tiling().is_hexagonal() {
            self.draw_hex_outlines(renderer, pattern);
        }
        if self.debug_tiles {
            self.draw_debug_borders(renderer, pattern);
        }
        self.needs_mips = true;
        true
    }

    /// Draw the red notional-boundary outline for every hexagonal tile.
    fn draw_hex_outlines(&mut self, renderer: &GpuRenderer, pattern: &Pattern) {
        let data = hex_outline_segments(pattern);
        if data.is_empty() {
            return;
        }
        if data.len() > self.outline_capacity {
            let mut capacity = self.outline_capacity.max(1);
            while capacity < data.len() {
                capacity *= 2;
            }
            self.outline_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("truchet hex outlines"),
                size: (capacity * std::mem::size_of::<[f32; 8]>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.outline_capacity = capacity;
            self.outline_bind_group =
                make_outline_bind_group(renderer, &self.border_params_buffer, &self.outline_buffer);
        }
        renderer
            .queue
            .write_buffer(&self.outline_buffer, 0, bytemuck::cast_slice(&data));
        render_border_pass(
            renderer,
            &self.outline_pipeline,
            &self.outline_bind_group,
            &self.mip_views[0],
            data.len() as u32,
        );
        self.needs_mips = true;
    }

    fn update_tile_params(&mut self, renderer: &GpuRenderer, cfg: &Config) {
        if cfg.tiling.is_hexagonal() {
            let (params, clear_color) = build_hex_tile_params(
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
        } else {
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
        render_mapping_pass(
            renderer,
            &self.mapping_pipeline,
            &self.mapping_bind_group,
            &view,
        );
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
        render_border_pass(
            renderer,
            &self.border_pipeline,
            &self.border_bind_group,
            &self.mip_views[0],
            data.len() as u32 * 4,
        );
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
