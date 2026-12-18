//! A Wayland background provider: paints a multi-scale Truchet pattern
//! (Carlson-style tiles, two scale levels) on the `zwlr_layer_shell_v1`
//! Background layer of every output.
//!
//! This is the first step towards an animated background service for niri:
//! the pattern generation lives in `truchet.rs` and the per-surface redraw
//! hook is `LayerShellHandler::configure`, where a timed redraw loop can be
//! plugged in later.

use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
    Connection, QueueHandle,
};
use smithay_client_toolkit::{
    delegate_dispatch2, delegate_registry, registry_handlers,
    compositor::{CompositorHandler, CompositorState},
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    shell::wlr_layer::{
        Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
        LayerSurfaceConfigure,
    },
    shell::WaylandSurface,
    shm::slot::SlotPool,
    shm::{Shm, ShmHandler},
};

mod png;
mod truchet;

use truchet::render;

/// Namespace used by niri's `layer-rule` matching (e.g. for
/// `place-within-backdrop`).
const NAMESPACE: &str = "truchet-bg";
/// Initial size of the shm slot pool; it grows on demand.
const POOL_SIZE: usize = 16 * 1024 * 1024;

struct App {
    registry_state: RegistryState,
    compositor_state: CompositorState,
    shm_state: Shm,
    output_state: OutputState,
    layer_shell: LayerShell,
    pool: SlotPool,
    surfaces: Vec<LayerSurface>,
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers!(OutputState);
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

    /// Called once per output (initial enumeration and hotplug), after the
    /// output has advertised its geometry. Create the background surface here.
    fn new_output(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let wl_surface = self.compositor_state.create_surface(qh);
        let layer_surface = self.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Background,
            Some(NAMESPACE),
            Some(&output),
        );

        // Anchor to all edges so the compositor stretches the surface to the
        // full output; size 0x0 lets it pick the size (reported in configure).
        layer_surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        // -1: never move to accommodate other surfaces (full-bleed under bars),
        // which is also what niri's `place-within-backdrop` layer rule requires.
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer_surface.set_size(0, 0);

        // Protocol requires an initial commit without a buffer; the rasterised
        // bitmap is attached once the configure arrives.
        layer_surface.wl_surface().commit();

        self.surfaces.push(layer_surface);
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        // Geometry/scale changes do not require action: niri re-sends the layer
        // surface configure when the output geometry changes.
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _layer: &LayerSurface) {}

    /// The compositor has sized the surface (initial size, or a resize).
    /// Rasterise the text at that size and attach it.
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

        // sctk has already acked the configure serial at this point.
        let stride = (w * 4) as i32; // Argb8888: 4 bytes per pixel
        let (buffer, canvas) = match self
            .pool
            .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888)
        {
            Ok(v) => v,
            Err(e) => {
                eprintln!("failed to create shm buffer: {}", e);
                return;
            }
        };

        canvas.copy_from_slice(&render(w as usize, h as usize));

        if let Err(e) = buffer.attach_to(layer.wl_surface()) {
            eprintln!("failed to attach buffer: {}", e);
            return;
        }
        layer.wl_surface().commit();
    }
}

// Use the toolkit's macros to handle registry and dispatch
delegate_registry!(App);
delegate_dispatch2!(App);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Debug modes that render without a Wayland connection:
    //   --sheet OUT.png          contact sheet of every tile motif
    //   --dump OUT.png WxH       the full pattern at WxH (default 1920x1080)
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--sheet") => {
            let path = args.get(2).ok_or("--sheet needs an output path")?;
            let (w, h, rgba) = truchet::sheet();
            png::write(path, w, h, &png::from_shm(&rgba))?;
            eprintln!("wrote {path} ({w}x{h})");
            return Ok(());
        }
        Some("--dump") => {
            let path = args.get(2).ok_or("--dump needs an output path")?;
            let (w, h) = match args.get(3) {
                Some(s) => {
                    let mut parts = s.split('x');
                    let w: usize = parts
                        .next()
                        .and_then(|v| v.parse().ok())
                        .ok_or("bad size, expected WxH")?;
                    let h: usize = parts
                        .next()
                        .and_then(|v| v.parse().ok())
                        .ok_or("bad size, expected WxH")?;
                    (w, h)
                }
                None => (1920, 1080),
            };
            let rgba = render(w, h);
            png::write(path, w, h, &png::from_shm(&rgba))?;
            eprintln!("wrote {path} ({w}x{h})");
            return Ok(());
        }
        _ => {}
    }

    // Connect to the session compositor (niri sets WAYLAND_DISPLAY).
    let connection = Connection::connect_to_env()?;
    let (globals, mut event_queue) = registry_queue_init::<App>(&connection)?;
    let qh = event_queue.handle();

    let registry_state = RegistryState::new(&globals);
    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let shm_state = Shm::bind(&globals, &qh)?;
    let output_state = OutputState::new(&globals, &qh);
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let pool = SlotPool::new(POOL_SIZE, &shm_state)?;

    let mut app = App {
        registry_state,
        compositor_state,
        shm_state,
        output_state,
        layer_shell,
        pool,
        surfaces: Vec::new(),
    };

    // Daemon-style loop: block on the wayland socket and dispatch. When the
    // compositor exits, dispatch fails and we shut down.
    while event_queue.blocking_dispatch(&mut app).is_ok() {}

    Ok(())
}
