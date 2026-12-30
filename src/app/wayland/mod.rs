//! Wayland protocol handlers for [`App`].
//!
//! Submodules hold the handlers split by protocol concern:
//!
//! * [`capabilities`]: seat capability handling (keyboard/pointer proxies);
//! * [`seat_handler`]: `SeatHandler`;
//! * [`keyboard_handler`]: `KeyboardHandler` (modifiers and focus);
//! * [`pointer_handler`]: `PointerHandler` (Shift+Super+left click).
//!
//! The remaining handlers (registry, shm, compositor, output, layer shell and
//! frame callbacks) live in this file.

mod capabilities;
mod keyboard_handler;
mod pointer_handler;
mod seat_handler;

use std::time::Instant;

use smithay_client_toolkit::{
    compositor::CompositorHandler,
    delegate_dispatch2, delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::SeatState,
    shell::wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
    shell::WaylandSurface,
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_callback, wl_output, wl_shm, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::app::gpu::GpuSurface;
use crate::app::App;
use crate::truchet::Pattern;

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers!(OutputState, SeatState);
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm_state
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_factor: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }
    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if self.asleep {
            // Surfaces are recreated for all outputs on wake.
            return;
        }
        self.add_background_surface(qh, output);
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.surfaces.retain(|s| s.output != output);
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces
            .retain(|s| s.layer.wl_surface() != layer.wl_surface());
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let (w, h) = configure.new_size;
        if w == 0 || h == 0 {
            return;
        }
        let (w, h) = (w as usize, h as usize);

        let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|s| s.layer.wl_surface() == layer.wl_surface())
        else {
            return;
        };
        if self.asleep {
            // Remember the size; the pattern is rebuilt when we wake.
            surface.width = w;
            surface.height = h;
            surface.gpu = None;
            surface.canvas = vec![0u8; w * h * 4];
            surface.pattern = Some(Pattern::new(w, h, self.cfg));
            return;
        }
        // Prefer GPU rendering: the CPU only renders the tile source, and the
        // shader applies the mapping and presents the frame.
        if let Some(renderer) = &self.gpu {
            surface.gpu = None;
            let source_cfg = crate::settings::Config {
                mappings: crate::settings::MappingChain::default(),
                debug_tiles: false,
                ..self.cfg
            };
            let pattern = Pattern::new_gpu_source(w, h, source_cfg);
            match GpuSurface::new(renderer, layer.wl_surface(), w, h, &pattern, &self.cfg) {
                Ok(gpu_surface) => {
                    surface.gpu = Some(gpu_surface);
                    surface.pattern = Some(pattern);
                    surface.width = w;
                    surface.height = h;
                    surface.buffer = None;
                    surface.canvas.clear();
                    surface.awaiting_frame = false;
                    surface.committed_at = None;
                    surface.pending_damage.clear();
                    if let Some(gpu_surface) = surface.gpu.as_mut() {
                        gpu_surface.set_sinusoidal_phase(renderer, self.sinusoidal_phase as f32);
                        let _ = gpu_surface.draw(renderer);
                    }
                    return;
                }
                Err(e) => {
                    eprintln!(
                        "warning: wgpu surface unavailable, falling back to CPU rendering: {e}"
                    );
                }
            }
        }
        let stride = (w * 4) as i32;
        let (buffer, canvas) =
            match self
                .pool
                .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888)
            {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("failed to create shm buffer: {e}");
                    return;
                }
            };
        let mut pattern = Pattern::new(w, h, self.cfg);
        if self.sinusoidal_phase != 0.0 {
            pattern.set_sinusoidal_phase(self.sinusoidal_phase);
        }
        let full = pattern.downsample_full();
        canvas.copy_from_slice(&full);
        if let Err(e) = buffer.attach_to(layer.wl_surface()) {
            eprintln!("failed to attach buffer: {e}");
            return;
        }
        layer.wl_surface().damage_buffer(0, 0, w as i32, h as i32);
        let callback_data = layer.wl_surface().id().protocol_id() as u64;
        layer.wl_surface().frame(&self.qh, callback_data);
        layer.wl_surface().commit();
        surface.buffer = Some(buffer);
        surface.width = w;
        surface.height = h;
        surface.canvas = full;
        surface.pattern = Some(pattern);
        surface.awaiting_frame = true;
        surface.committed_at = Some(Instant::now());
    }
}

/// wl_callback user data: frame callbacks are keyed by their surface's
/// protocol id (the user data passed to `wl_surface.frame`), so the Done event
/// can be routed back to the right surface. (`callback_data` in the event is
/// the compositor's frame timestamp, not client data.)
impl Dispatch2<wl_callback::WlCallback, App> for u64 {
    fn event(
        &self,
        state: &mut App,
        _proxy: &wl_callback::WlCallback,
        _event: wl_callback::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
        state.on_frame_done(*self as u32);
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);
