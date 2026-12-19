//! Headless EGL/GLES renderer for egui.
//!
//! egui is painted with `egui_glow` into an offscreen framebuffer, then read
//! back into a CPU buffer that is uploaded through the existing `wl_shm`
//! pipeline. This avoids needing a GPU window surface (and avoids switching the
//! app to the system Wayland backend). If EGL/GLES is unavailable the GUI is
//! disabled gracefully.

use std::sync::Arc;

use egui_glow::glow;
use egui_glow::glow::HasContext;
use khronos_egl as egl;

// Extension platform enums not exposed as constants by khronos-egl.
const PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;

pub struct GuiRenderer {
    egl: egl::DynamicInstance,
    display: egl::Display,
    _pbuffer: egl::Surface,
    context: egl::Context,
    gl: Arc<glow::Context>,
    painter: egui_glow::Painter,
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    size: (u32, u32),
    read_rgba: Vec<u8>,
    out_bgra: Vec<u8>,
}

impl GuiRenderer {
    pub fn new() -> Result<Self, String> {
        let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }
            .map_err(|e| format!("could not load libEGL: {e}"))?;

        let display = get_display(&egl)?;
        egl.initialize(display).map_err(|e| format!("eglInitialize: {e}"))?;
        egl.bind_api(egl::OPENGL_ES_API)
            .map_err(|e| format!("eglBindAPI(GLES): {e}"))?;

        let config_attribs = [
            egl::SURFACE_TYPE, egl::PBUFFER_BIT,
            egl::RENDERABLE_TYPE, egl::OPENGL_ES2_BIT,
            egl::RED_SIZE, 8,
            egl::GREEN_SIZE, 8,
            egl::BLUE_SIZE, 8,
            egl::ALPHA_SIZE, 8,
            egl::NONE,
        ];
        let config = egl
            .choose_first_config(display, &config_attribs)
            .map_err(|e| format!("eglChooseConfig: {e}"))?
            .ok_or("no suitable EGL config")?;

        let pbuffer = egl
            .create_pbuffer_surface(display, config, &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE])
            .map_err(|e| format!("eglCreatePbufferSurface: {e}"))?;

        let context = egl
            .create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 2, egl::NONE])
            .map_err(|e| format!("eglCreateContext: {e}"))?;

        egl.make_current(display, Some(pbuffer), Some(pbuffer), Some(context))
            .map_err(|e| format!("eglMakeCurrent: {e}"))?;

        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                egl.get_proc_address(name)
                    .map(|f| f as *const std::ffi::c_void)
                    .unwrap_or(std::ptr::null())
            })
        };
        let gl = Arc::new(gl);

        let painter = egui_glow::Painter::new(gl.clone(), "", None, false)
            .map_err(|e| format!("egui_glow painter: {e}"))?;

        let (fbo, tex) = unsafe { create_fbo(&gl, 1, 1) }?;

        Ok(Self {
            egl,
            display,
            _pbuffer: pbuffer,
            context,
            gl,
            painter,
            fbo,
            tex,
            size: (1, 1),
            read_rgba: Vec::new(),
            out_bgra: Vec::new(),
        })
    }

    fn ensure_size(&mut self, w: u32, h: u32) -> Result<(), String> {
        if self.size == (w, h) {
            return Ok(());
        }
        let gl = &self.gl;
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D, 0, glow::RGBA as i32,
                w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if status != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("framebuffer incomplete after resize: 0x{status:x}"));
            }
        }
        self.size = (w, h);
        Ok(())
    }

    /// Paint one egui frame and read back `read_rect` as premultiplied BGRA
    /// (top-down), suitable for `wl_shm` Argb8888. Returns the pixel bytes for
    /// that rect; the caller blits them into the surface canvas.
    pub fn paint(
        &mut self,
        screen_size_px: [u32; 2],
        pixels_per_point: f32,
        primitives: &[egui::ClippedPrimitive],
        textures_delta: &mut egui::TexturesDelta,
        read_rect: (u32, u32, u32, u32),
    ) -> Result<&[u8], String> {
        let (sw, sh) = (screen_size_px[0].max(1), screen_size_px[1].max(1));
        self.ensure_size(sw, sh)?;
        let gl = &self.gl;

        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.viewport(0, 0, sw as i32, sh as i32);
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }

        self.painter
            .paint_and_update_textures([sw, sh], pixels_per_point, primitives, textures_delta);

        // Read back only the requested rect (window + shadow margin).
        let (rx, ry, rw, rh) = read_rect;
        let rw = rw.min(sw.saturating_sub(rx));
        let rh = rh.min(sh.saturating_sub(ry));
        if rw == 0 || rh == 0 {
            self.out_bgra.clear();
            return Ok(&self.out_bgra);
        }
        let n = (rw * rh * 4) as usize;
        self.read_rgba.resize(n, 0);
        // read_pixels uses a bottom-left origin; read_rect is top-down, so flip Y.
        let gl_y = sh.saturating_sub(ry + rh);
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.read_pixels(
                rx as i32, gl_y as i32, rw as i32, rh as i32,
                glow::RGBA, glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut self.read_rgba)),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }

        // GL origin is bottom-left; flip vertically and swap R/B -> BGRA.
        self.out_bgra.resize(n, 0);
        let stride = (rw * 4) as usize;
        for row in 0..rh as usize {
            let src = &self.read_rgba[(rh as usize - 1 - row) * stride..][..stride];
            let dst = &mut self.out_bgra[row * stride..][..stride];
            for px in 0..rw as usize {
                let s = &src[px * 4..];
                let d = &mut dst[px * 4..];
                d[0] = s[2]; // B
                d[1] = s[1]; // G
                d[2] = s[0]; // R
                d[3] = s[3]; // A (premultiplied)
            }
        }
        Ok(&self.out_bgra)
    }
}

impl Drop for GuiRenderer {
    fn drop(&mut self) {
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

fn get_display(egl: &egl::DynamicInstance) -> Result<egl::Display, String> {
    // Prefer a surfaceless platform display (pure headless); fall back to the
    // default display, which Mesa can also use for offscreen rendering.
    if let Ok(d) = unsafe {
        egl.get_platform_display(PLATFORM_SURFACELESS_MESA, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE])
    } {
        if egl.initialize(d).is_ok() {
            return Ok(d);
        }
    }
    let d = unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }
        .ok_or("eglGetDisplay returned no display")?;
    Ok(d)
}

unsafe fn create_fbo(
    gl: &glow::Context,
    w: u32,
    h: u32,
) -> Result<(glow::Framebuffer, glow::Texture), String> {
    let tex = gl.create_texture().map_err(|e| format!("create_texture: {e}"))?;
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D, 0, glow::RGBA as i32,
        w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    gl.bind_texture(glow::TEXTURE_2D, None);

    let fbo = gl.create_framebuffer().map_err(|e| format!("create_framebuffer: {e}"))?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    if status != glow::FRAMEBUFFER_COMPLETE {
        return Err(format!("framebuffer incomplete: 0x{status:x}"));
    }
    Ok((fbo, tex))
}
