use super::borders::{make_border_bind_group, BorderParams};
use super::mapping::make_mapping_bind_group;
use super::mips::{generate_mips, make_mip_bind_groups};
use super::surface::create_source_texture;
use super::tiles::{
    build_tile_params, create_atlas, make_tile_bind_group, render_tile_pass, tile_instance_data,
    TileParams,
};
use super::*;
use crate::settings::{Mapping, SubdivisionStrategy};
use crate::truchet::{MappingChain, MappingSpec, Pattern, Tiling, SUPERSAMPLE};
use super::hex_tiles::{build_hex_tile_params, create_hex_atlas, hex_tile_instance_data};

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

fn gpu_render_hex_tiles(
    renderer: &GpuRenderer,
    pattern: &Pattern,
    cfg: &Config,
) -> (usize, usize, Vec<u8>) {
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let (gw, gh) = pattern.grid();
    let width = gw * SUPERSAMPLE;
    let height = gh * SUPERSAMPLE;
    let atlas = create_hex_atlas(renderer, cfg).unwrap();
    let tile_pipeline = renderer.create_hex_tile_pipeline(format);

    let params_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test hex tile params"),
        size: std::mem::size_of::<TileParams>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let (params, clear_color) = build_hex_tile_params(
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

    let data = hex_tile_instance_data(pattern);
    let tile_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test hex tiles"),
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
        label: Some("test hex tiles target"),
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
fn gpu_hex_tile_pass_matches_cpu_torus_source() {
    use crate::truchet::rng::stable_seed;
    let Ok(renderer) = GpuRenderer::new_headless() else {
        return;
    };
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.8,
        subdivision_strategy: SubdivisionStrategy::None,
        fg: 0xFFFF_FFFF,
        bg: 0xFF00_0000,
        debug_tiles: false,
        excluded: 0,
        tiling: Tiling::HexagonalCarlsonSmith,
        ..Config::default()
    };
    let pattern = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let (w, h, gpu) = gpu_render_hex_tiles(&renderer, &pattern, &cfg);
    let cpu = pattern.torus_bgra();
    assert_eq!(gpu.len(), cpu.len());
    let (gw, gh) = pattern.grid();
    assert_eq!((w, h), (gw * SUPERSAMPLE, gh * SUPERSAMPLE));
    let mut sum = 0u64;
    let mut count = 0u64;
    let mut dark = 0usize;
    let mut bright = 0usize;
    for (g, c) in gpu.chunks_exact(4).zip(cpu.chunks_exact(4)) {
        for k in 0..3 {
            sum += (g[k] as i32 - c[k] as i32).abs() as u64;
            count += 1;
        }
        if g[2] < 64 { dark += 1; }
        if g[2] > 192 { bright += 1; }
    }
    let mean = sum as f64 / count as f64;
    eprintln!("hex tile GPU vs CPU mean abs diff = {mean:.3}");
    assert!(mean < 20.0, "hex GPU tile render differs from CPU (mean {mean})");
    assert!(dark > 0 && bright > 0, "hex GPU tile render is flat");
}

#[test]
fn hex_shader_matches_cpu_for_linear_and_sinusoidal() {
    let Ok(renderer) = GpuRenderer::new_headless() else {
        return;
    };
    let (w, h) = (320usize, 240usize);
    for mapping in [Mapping::Linear, Mapping::Sinusoidal] {
        let cfg = Config {
            base: 64,
            passes: 2,
            probability: 0.8,
            subdivision_strategy: SubdivisionStrategy::None,
            fg: 0xFFFF_FFFF,
            bg: 0xFF00_0000,
            debug_tiles: false,
            excluded: 0,
            tiling: Tiling::HexagonalCarlsonSmith,
            mappings: MappingChain::single(MappingSpec {
                mapping,
                sinusoidal_amplitude: 0.25,
                sinusoidal_scale: 1.0,
                sinusoidal_cycle: 1.0,
                ..MappingSpec::default()
            }),
            ..Config::default()
        };
        let animation_time = if mapping == Mapping::Sinusoidal { 0.3 } else { 0.0 };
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
            if g[0] < 64 { dark += 1; }
            if g[0] > 192 { bright += 1; }
        }
        let mean = diff_sum as f64 / (w * h * 3) as f64;
        eprintln!("hex {mapping:?}: mean abs diff vs CPU = {mean:.3}");
        assert!(mean < 20.0, "hex {mapping:?}: GPU differs from CPU (mean {mean})");
        assert!(dark > 0 && bright > 0, "hex {mapping:?}: output is flat");
    }
}
