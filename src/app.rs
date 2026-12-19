use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::wlr_layer::{
        Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
        LayerSurfaceConfigure,
    },
    shell::WaylandSurface,
    shm::slot::{Buffer, SlotPool},
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_output, wl_shm, wl_surface},
    Connection, QueueHandle,
};

use crate::truchet::{Config, Pattern};

/// Namespace used by niri's `layer-rule` matching (e.g. for
/// `place-within-backdrop`).
const NAMESPACE: &str = "truchet-bg";

#[derive(Clone, Copy, Debug, clap::ValueEnum, PartialEq, Eq)]
pub enum ScheduleTypeArg {
    /// Apply `*-rate` operations in one batch each second (default).
    Batch,
    /// Apply one operation at a time, spaced evenly to match `*-rate` per second.
    Continuous,
}

pub struct SurfaceState {
    layer: LayerSurface,
    buffer: Option<Buffer>,
    width: usize,
    height: usize,
    pattern: Option<Pattern>,
    /// Shadow of the committed shm canvas (Argb8888 bytes) so we can update
    /// dirty rects without a full downsample each tick.
    canvas: Vec<u8>,
}

pub struct App {
    pub registry_state: RegistryState,
    pub compositor_state: CompositorState,
    pub shm_state: Shm,
    pub output_state: OutputState,
    pub layer_shell: LayerShell,
    pub pool: SlotPool,
    surfaces: Vec<SurfaceState>,
    cfg: Config,
    rate: usize,
    rotation_type: ScheduleTypeArg,
    mutation_rate: usize,
    mutation_type: ScheduleTypeArg,
}

impl App {
    pub fn new(
        registry_state: RegistryState,
        compositor_state: CompositorState,
        shm_state: Shm,
        output_state: OutputState,
        layer_shell: LayerShell,
        pool: SlotPool,
        cfg: Config,
        rate: usize,
        rotation_type: ScheduleTypeArg,
        mutation_rate: usize,
        mutation_type: ScheduleTypeArg,
    ) -> Self {
        Self {
            registry_state,
            compositor_state,
            shm_state,
            output_state,
            layer_shell,
            pool,
            surfaces: Vec::new(),
            cfg,
            rate,
            rotation_type,
            mutation_rate,
            mutation_type,
        }
    }

    pub fn rotation_rate(&self) -> usize {
        self.rate
    }

    pub fn rotation_type(&self) -> ScheduleTypeArg {
        self.rotation_type
    }

    pub fn mutation_rate(&self) -> usize {
        self.mutation_rate
    }

    pub fn mutation_type(&self) -> ScheduleTypeArg {
        self.mutation_type
    }

    pub fn tick_mutations(&mut self, count: usize) {
        if count == 0 || self.mutation_rate == 0 {
            return;
        }
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else { continue; };
            if s.buffer.is_none() || s.canvas.is_empty() { continue; }
            let rects = pattern.mutate(count);
            if rects.is_empty() {
                continue;
            }

            for &r in &rects {
                pattern.downsample_into(&mut s.canvas, r);
            }

            let stride = (s.width * 4) as i32;
            let (new_buf, canvas) = match self
                .pool
                .create_buffer(s.width as i32, s.height as i32, stride, wl_shm::Format::Argb8888)
            {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("failed to create shm buffer: {e}");
                    continue;
                }
            };
            canvas.copy_from_slice(&s.canvas);

            if let Err(e) = new_buf.attach_to(s.layer.wl_surface()) {
                eprintln!("failed to attach buffer: {e}");
                continue;
            }
            for r in rects {
                let x = r.x.min(s.width) as i32;
                let y = r.y.min(s.height) as i32;
                let rw = r.w.min(s.width.saturating_sub(r.x.min(s.width))) as i32;
                let rh = r.h.min(s.height.saturating_sub(r.y.min(s.height))) as i32;
                if rw > 0 && rh > 0 {
                    s.layer.wl_surface().damage_buffer(x, y, rw, rh);
                }
            }
            s.layer.wl_surface().commit();
            s.buffer = Some(new_buf);
        }
    }

    pub fn tick(&mut self, count: usize) {
        if count == 0 || self.rate == 0 {
            return;
        }
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else { continue; };
            if s.buffer.is_none() || s.canvas.is_empty() { continue; }
            let rects = pattern.rotate(count);
            if rects.is_empty() {
                continue;
            }

            // Update shadow canvas for dirty rects, then copy to a fresh shm
            // buffer. create_buffer() is the only way sctk exposes pool memory;
            // the pool reuses released slots. A full-canvas memcpy per 1Hz tick
            // (e.g. ~29MB @ 5120x1440) is trivial.
            for &r in &rects {
                pattern.downsample_into(&mut s.canvas, r);
            }

            let stride = (s.width * 4) as i32;
            let (new_buf, canvas) = match self
                .pool
                .create_buffer(s.width as i32, s.height as i32, stride, wl_shm::Format::Argb8888)
            {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("failed to create shm buffer: {e}");
                    continue;
                }
            };
            canvas.copy_from_slice(&s.canvas);

            if let Err(e) = new_buf.attach_to(s.layer.wl_surface()) {
                eprintln!("failed to attach buffer: {e}");
                continue;
            }
            for r in rects {
                let x = r.x.min(s.width) as i32;
                let y = r.y.min(s.height) as i32;
                let rw = r.w.min(s.width.saturating_sub(r.x.min(s.width))) as i32;
                let rh = r.h.min(s.height.saturating_sub(r.y.min(s.height))) as i32;
                if rw > 0 && rh > 0 {
                    s.layer.wl_surface().damage_buffer(x, y, rw, rh);
                }
            }
            s.layer.wl_surface().commit();
            s.buffer = Some(new_buf);
        }
    }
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

        layer_surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        // -1: never move to accommodate other surfaces (full-bleed under bars),
        // which is also what niri's `place-within-backdrop` layer rule requires.
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer_surface.set_size(0, 0);

        // Protocol requires an initial commit without a buffer; the rasterised
        // bitmap is attached once the configure arrives.
        layer_surface.wl_surface().commit();

        self.surfaces.push(SurfaceState {
            layer: layer_surface,
            buffer: None,
            width: 0,
            height: 0,
            pattern: None,
            canvas: Vec::new(),
        });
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
        self.surfaces.retain(|_s| {
            // sctk LayerSurface doesn't expose its output; keep all surfaces.
            // A destroyed output will stop configuring; closed() handles cleanup.
            let _ = &output;
            true
        });
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces.retain(|s| s.layer.wl_surface() != layer.wl_surface());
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

        let stride = (w * 4) as i32;
        let (buffer, canvas) = match self
            .pool
            .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888)
        {
            Ok(v) => v,
            Err(e) => {
                eprintln!("failed to create shm buffer: {e}");
                return;
            }
        };

        let pattern = Pattern::new(w, h, self.cfg);
        let full = pattern.downsample_full();
        canvas.copy_from_slice(&full);

        if let Err(e) = buffer.attach_to(layer.wl_surface()) {
            eprintln!("failed to attach buffer: {e}");
            return;
        }
        layer.wl_surface().damage_buffer(0, 0, w as i32, h as i32);
        layer.wl_surface().commit();

        surface.buffer = Some(buffer);
        surface.width = w;
        surface.height = h;
        surface.canvas = full;
        surface.pattern = Some(pattern);
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);
