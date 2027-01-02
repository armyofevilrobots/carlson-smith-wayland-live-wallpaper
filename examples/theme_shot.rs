//! Render a theme screenshot: the truchet pattern with the egui Settings UI
//! composited on top — the same media the README shows, regenerated offline.
//!
//! Usage: theme_shot <theme-name> <out.png> [pattern_w pattern_h] [ui_w ui_h]
//!
//! The pattern uses the theme's pattern colors (`ThemeArg::colors`), exactly
//! like `--dump`; the Settings UI uses the theme's full registry palette
//! (via `settings::theme::resolve_palette` + the real `ui::show` from the
//! settings binary), rendered headlessly with egui_glow.

#[path = "../src/bin/settings/ui.rs"]
mod ui;
#[path = "../src/bin/settings/visuals.rs"]
mod visuals;

use carlson_wallpaper::settings::theme::{resolve_palette, PaletteColors, ThemeArg};
use carlson_wallpaper::settings::Settings;
use carlson_wallpaper::truchet::rng::stable_seed;
use carlson_wallpaper::truchet::Pattern;
use carlson_wallpaper::{png, settings::Config};
use clap::ValueEnum;
use eframe::egui;
use egui_glow::glow;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!(
            "usage: theme_shot <theme> <out.png|frames_dir> [pattern_w pattern_h] [ui_w ui_h] [frames]"
        );
        std::process::exit(2);
    }
    let theme = &args[1];
    let out = &args[2];
    let num =
        |i: usize, default: usize| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(default);
    let (pw, ph) = (num(3, 1024), num(4, 768));
    let (uw, uh) = (num(5, 420), num(6, 620));
    let frames = num(7, 1);

    let mut pattern = make_pattern(theme, pw, ph)?;
    let panel = render_settings_ui(theme, uw, uh).expect("headless egui render failed");

    if frames <= 1 {
        let canvas = composite(&mut pattern, &panel, pw, ph, uw, uh);
        png::write(out, pw, ph, &canvas)?;
        eprintln!("wrote {out} ({pw}x{ph}, ui {uw}x{uh})");
    } else {
        // Write frameNNN.png with the pattern animating behind the static UI.
        std::fs::create_dir_all(out)?;
        for frame in 0..frames {
            let canvas = composite(&mut pattern, &panel, pw, ph, uw, uh);
            let path = format!("{out}/frame{frame:03}.png");
            png::write(&path, pw, ph, &canvas)?;
            // Advance the animation like the live daemon does.
            pattern.rotate(4);
            pattern.mutate(2);
        }
        eprintln!("wrote {frames} frames to {out} ({pw}x{ph}, ui {uw}x{uh})");
    }
    Ok(())
}

/// Composite the Settings UI panel into the top-right corner of a pattern frame.
fn composite(
    pattern: &mut Pattern,
    panel: &[u8],
    pw: usize,
    ph: usize,
    uw: usize,
    uh: usize,
) -> Vec<u8> {
    let mut canvas = png::from_shm(&pattern.downsample_full());
    let x0 = pw.saturating_sub(uw + 24);
    let y0 = 24usize;
    for row in 0..uh.min(ph.saturating_sub(y0)) {
        let src = &panel[row * uw * 4..(row + 1) * uw * 4];
        let dst_off = (y0 + row) * pw * 4 + x0 * 4;
        let dst = &mut canvas[dst_off..dst_off + src.len()];
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            // straight-alpha blend the UI over the pattern
            let a = s[3] as u32;
            for c in 0..3 {
                d[c] = ((s[c] as u32 * a + d[c] as u32 * (255 - a)) / 255) as u8;
            }
            d[3] = 255;
        }
    }
    canvas
}

fn make_pattern(theme: &str, w: usize, h: usize) -> Result<Pattern, String> {
    let Some(arg) = <ThemeArg as ValueEnum>::from_str(theme, true).ok() else {
        eprintln!("unknown theme '{theme}'");
        std::process::exit(2);
    };
    let (fg_s, bg_s) = arg.colors();
    let fg = carlson_wallpaper::settings::parse_color(fg_s)?;
    let bg = carlson_wallpaper::settings::parse_color(bg_s)?;
    let cfg = Config {
        base: 128,
        passes: 3,
        probability: 0.5,
        subdivision_strategy: carlson_wallpaper::settings::SubdivisionStrategy::None,
        fg,
        bg,
        debug_tiles: false,
        ..Config::default()
    };
    Ok(Pattern::with_seed(w, h, cfg, stable_seed(w, h)))
}

/// The exclusion-accordion thumbnails, drawn like the real Settings window.
fn hex_motif_tiles(
    ctx: &egui::Context,
    palette: &PaletteColors,
    invert: bool,
) -> Vec<egui::TextureHandle> {
    carlson_wallpaper::truchet::hex::motifs::families()
        .iter()
        .enumerate()
        .map(|(gi, fam)| {
            let design = gi - carlson_wallpaper::truchet::hex::motifs::shape_base(fam.shape);
            let (w, h, shm) = carlson_wallpaper::truchet::media::hex_tile_shm(
                fam.shape,
                design,
                20,
                palette.surface,
                palette.background,
                invert,
                0,
                0,
            );
            let rgba = carlson_wallpaper::png::from_shm(&shm);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            ctx.load_texture(
                format!("hex-motif-{gi}-{invert}"),
                image,
                egui::TextureOptions::LINEAR,
            )
        })
        .collect()
}

fn motif_tiles(
    ctx: &egui::Context,
    palette: &PaletteColors,
    invert: bool,
) -> Vec<egui::TextureHandle> {
    (0..carlson_wallpaper::settings::CARLSON_MOTIF_NAMES.len())
        .map(|motif| {
            let (w, h, shm) = carlson_wallpaper::truchet::tile_shm(
                motif,
                40,
                palette.surface,
                palette.background,
                invert,
            );
            let rgba = carlson_wallpaper::png::from_shm(&shm);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            ctx.load_texture(
                format!("motif-{motif}-{invert}"),
                image,
                egui::TextureOptions::LINEAR,
            )
        })
        .collect()
}

/// Headless egui: EGL/GLES context -> FBO -> glReadPixels -> RGBA (top-down).
fn render_settings_ui(theme: &str, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut renderer = HeadlessRenderer::new().ok_or("no EGL/GLES headless renderer")?;
    let ctx = egui::Context::default();

    // Theme the UI exactly like the real settings window does.
    let palette = resolve_palette(Some(theme));
    ctx.set_visuals(visuals::visuals_for(&palette));

    let mut settings = Settings::default();
    // Make the UI preview roughly match the animation: the pattern frames tick
    // rotate(4) + mutate(2) every 120 ms (~8.3 fps), and the shown theme is the
    // one actually rendered (its colors then fill the fg/bg swatches).
    settings.theme = Some(theme.to_string());
    settings.rotation_rate = 32;
    settings.rotation_type = "continuous".into();
    settings.mutation_rate = 16;
    settings.mutation_type = "continuous".into();
    let theme_names = carlson_wallpaper::settings::theme::all_theme_names();
    let mut rgba = vec![0u8; w * h * 4];

    // The first pass is an invisible sizing pass; egui paints from the second.
    for frame in 0..3u64 {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w as f32, h as f32),
            )),
            time: Some(frame as f64 * (1.0 / 60.0)),
            ..Default::default()
        };
        ctx.begin_pass(raw);
        let mut root = egui::Ui::new(
            ctx.clone(),
            egui::Id::unique("root"),
            egui::UiBuilder::new(),
        );
        let tiles = motif_tiles(&ctx, &palette, false);
        let inverse_tiles = motif_tiles(&ctx, &palette, true);
        let hex_tiles = hex_motif_tiles(&ctx, &palette, false);
        let hex_inverse_tiles = hex_motif_tiles(&ctx, &palette, true);
        let _ = ui::show(
            &mut root,
            &mut settings,
            &theme_names,
            ui::MotifTiles {
                square: &tiles,
                square_inverse: &inverse_tiles,
                hex: &hex_tiles,
                hex_inverse: &hex_inverse_tiles,
            },
        );
        let full = ctx.end_pass();
        let ppp = full.pixels_per_point;
        let clipped = ctx.tessellate(full.shapes, ppp);
        let mut textures_delta = full.textures_delta;
        renderer
            .paint(
                w as u32,
                h as u32,
                ppp,
                &clipped,
                &mut textures_delta,
                &mut rgba,
            )
            .ok_or("paint failed")?;
    }
    Ok(rgba)
}

struct HeadlessRenderer {
    egl: khronos_egl::DynamicInstance,
    display: khronos_egl::Display,
    _pbuffer: khronos_egl::Surface,
    context: khronos_egl::Context,
    gl: std::sync::Arc<egui_glow::glow::Context>,
    painter: egui_glow::Painter,
    fbo: egui_glow::glow::Framebuffer,
    tex: egui_glow::glow::Texture,
    size: (u32, u32),
}

impl HeadlessRenderer {
    fn new() -> Option<Self> {
        let egl =
            unsafe { khronos_egl::DynamicInstance::<khronos_egl::EGL1_5>::load_required() }.ok()?;
        let display = match unsafe {
            egl.get_platform_display(
                0x31DD, /* SURFACELESS_MESA */
                khronos_egl::DEFAULT_DISPLAY,
                &[khronos_egl::ATTRIB_NONE],
            )
        } {
            Ok(d) => d,
            Err(_) => unsafe { egl.get_display(khronos_egl::DEFAULT_DISPLAY) }?,
        };
        egl.initialize(display).ok()?;
        egl.bind_api(khronos_egl::OPENGL_ES_API).ok()?;
        let config = egl
            .choose_first_config(
                display,
                &[
                    khronos_egl::SURFACE_TYPE,
                    khronos_egl::PBUFFER_BIT,
                    khronos_egl::RENDERABLE_TYPE,
                    khronos_egl::OPENGL_ES2_BIT,
                    khronos_egl::RED_SIZE,
                    8,
                    khronos_egl::GREEN_SIZE,
                    8,
                    khronos_egl::BLUE_SIZE,
                    8,
                    khronos_egl::ALPHA_SIZE,
                    8,
                    khronos_egl::NONE,
                ],
            )
            .ok()
            .flatten()?;
        let pbuffer = egl
            .create_pbuffer_surface(
                display,
                config,
                &[
                    khronos_egl::WIDTH,
                    1,
                    khronos_egl::HEIGHT,
                    1,
                    khronos_egl::NONE,
                ],
            )
            .ok()?;
        let context = egl
            .create_context(
                display,
                config,
                None,
                &[khronos_egl::CONTEXT_CLIENT_VERSION, 2, khronos_egl::NONE],
            )
            .ok()?;
        egl.make_current(display, Some(pbuffer), Some(pbuffer), Some(context))
            .ok()?;

        let gl = std::sync::Arc::new(unsafe {
            egui_glow::glow::Context::from_loader_function(|name| {
                egl.get_proc_address(name)
                    .map(|f| f as *const std::ffi::c_void)
                    .unwrap_or(std::ptr::null())
            })
        });
        let painter = egui_glow::Painter::new(gl.clone(), "", None, false).ok()?;
        let (fbo, tex) = unsafe { create_fbo(&gl, 1, 1) }?;
        Some(Self {
            egl,
            display,
            _pbuffer: pbuffer,
            context,
            gl,
            painter,
            fbo,
            tex,
            size: (1, 1),
        })
    }

    fn paint(
        &mut self,
        w: u32,
        h: u32,
        ppp: f32,
        primitives: &[egui::ClippedPrimitive],
        textures_delta: &mut egui::TexturesDelta,
        out: &mut [u8],
    ) -> Option<()> {
        use egui_glow::glow::HasContext as _;
        if self.size != (w, h) {
            let gl = &self.gl;
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA as i32,
                    w as i32,
                    h as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    egui_glow::glow::PixelUnpackData::Slice(None),
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.size = (w, h);
        }
        let gl = &self.gl;
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.viewport(0, 0, w as i32, h as i32);
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.painter
            .paint_and_update_textures([w, h], ppp, primitives, textures_delta);

        let mut raw = vec![0u8; (w * h * 4) as usize];
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.read_pixels(
                0,
                0,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut raw)),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        // GL is bottom-left; flip Y and un-premultiply for PNG.
        let stride = (w * 4) as usize;
        for row in 0..h as usize {
            let src = &raw[(h as usize - 1 - row) * stride..][..stride];
            let dst = &mut out[row * stride..][..stride];
            for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let a = s[3];
                if a == 255 {
                    d[..4].copy_from_slice(s);
                } else if a == 0 {
                    d[..4].fill(0);
                } else {
                    let ai = a as u32;
                    d[0] = ((s[0] as u32 * 255) / ai) as u8;
                    d[1] = ((s[1] as u32 * 255) / ai) as u8;
                    d[2] = ((s[2] as u32 * 255) / ai) as u8;
                    d[3] = a;
                }
            }
        }
        Some(())
    }
}

impl Drop for HeadlessRenderer {
    fn drop(&mut self) {
        use egui_glow::glow::HasContext as _;
        unsafe {
            let _ = self.egl.make_current(self.display, None, None, None);
            self.painter.destroy();
            self.gl.delete_framebuffer(self.fbo);
            self.gl.delete_texture(self.tex);
            let _ = self.egl.destroy_context(self.display, self.context);
            let _ = self.egl.destroy_surface(self.display, self._pbuffer);
            let _ = self.egl.terminate(self.display);
        }
    }
}

unsafe fn create_fbo(
    gl: &egui_glow::glow::Context,
    w: u32,
    h: u32,
) -> Option<(egui_glow::glow::Framebuffer, egui_glow::glow::Texture)> {
    use egui_glow::glow::HasContext as _;
    let tex = gl.create_texture().ok()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA as i32,
        w as i32,
        h as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        egui_glow::glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.bind_texture(glow::TEXTURE_2D, None);

    let fbo = gl.create_framebuffer().ok()?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::TEXTURE_2D,
        Some(tex),
        0,
    );
    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    if status != glow::FRAMEBUFFER_COMPLETE {
        return None;
    }
    Some((fbo, tex))
}
