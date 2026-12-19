use std::os::unix::io::{AsRawFd, OwnedFd};
use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::wlr_layer::{
        Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
        LayerSurfaceConfigure, SurfaceKind,
    },
    shell::WaylandSurface,
    shm::slot::{Buffer, SlotPool},
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::config::Settings;
use crate::dbus::GuiCommand;
use crate::gui::Gui;
use crate::timerfd::{arm_timerfd, drain_timerfd, make_gui_timerfd};
use crate::truchet::{Config, Pattern};

/// Namespace used by niri's `layer-rule` matching (e.g. for
/// `place-within-backdrop`).
const NAMESPACE: &str = "truchet-bg";
const GUI_NAMESPACE: &str = "truchet-settings";

#[derive(Clone, Copy, Debug, clap::ValueEnum, PartialEq, Eq)]
pub enum ScheduleTypeArg {
    /// Apply `*-rate` operations in one batch each second (default).
    Batch,
    /// Apply one operation at a time, spaced evenly.
    Continuous,
}

pub struct SurfaceState {
    layer: LayerSurface,
    output: wl_output::WlOutput,
    buffer: Option<Buffer>,
    width: usize,
    height: usize,
    pattern: Option<Pattern>,
    /// Shadow of the committed shm canvas (Argb8888 bytes) so we can update
    /// dirty rects without a full downsample each tick.
    canvas: Vec<u8>,
}

/// The Settings GUI layer surface (Bottom layer, above the pattern but below
/// application windows). It is full-output-sized and transparent outside the
/// egui window; only the window rect is in its input region.
struct GuiSurfaceState {
    layer: LayerSurface,
    output: wl_output::WlOutput,
    output_name: String,
    buffer: Option<Buffer>,
    width: usize,
    height: usize,
    canvas: Vec<u8>,
    ready: bool,
    last_rect: Option<(u32, u32, u32, u32)>,
}

pub struct App {
    pub registry_state: RegistryState,
    pub compositor_state: CompositorState,
    pub shm_state: Shm,
    pub output_state: OutputState,
    pub layer_shell: LayerShell,
    pub pool: SlotPool,
    seat_state: SeatState,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    qh: QueueHandle<App>,
    surfaces: Vec<SurfaceState>,
    cfg: Config,
    rate: usize,
    rotation_type: ScheduleTypeArg,
    mutation_rate: usize,
    mutation_type: ScheduleTypeArg,

    // Settings GUI state.
    settings: Settings,
    gui: Gui,
    gui_surface: Option<GuiSurfaceState>,
    gui_visible: bool,
    modifiers: Modifiers,
    keyboard_focus: Option<wl_surface::WlSurface>,
    gui_timer: Option<OwnedFd>,
    timers_dirty: bool,
    last_save: Instant,
}

impl App {
    pub fn new(
        registry_state: RegistryState,
        compositor_state: CompositorState,
        shm_state: Shm,
        output_state: OutputState,
        layer_shell: LayerShell,
        pool: SlotPool,
        seat_state: SeatState,
        qh: QueueHandle<App>,
        settings: Settings,
    ) -> Result<Self, String> {
        let cfg = settings.to_config()?;
        let rate = settings.rotation_rate.min(1000);
        let rotation_type = settings.rotation_schedule();
        let mutation_rate = settings.mutation_rate.min(1000);
        let mutation_type = settings.mutation_schedule();
        Ok(Self {
            registry_state,
            compositor_state,
            shm_state,
            output_state,
            layer_shell,
            pool,
            seat_state,
            keyboard: None,
            pointer: None,
            qh,
            surfaces: Vec::new(),
            cfg,
            rate,
            rotation_type,
            mutation_rate,
            mutation_type,
            settings,
            gui: Gui::new(),
            gui_surface: None,
            gui_visible: false,
            modifiers: Modifiers::default(),
            keyboard_focus: None,
            gui_timer: make_gui_timerfd(),
            timers_dirty: false,
            last_save: Instant::now(),
        })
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
    pub fn gui_timer_fd(&self) -> Option<i32> {
        self.gui_timer.as_ref().map(|fd| fd.as_raw_fd())
    }
    pub fn take_timers_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.timers_dirty, false)
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            eprintln!("warning: could not save config: {e}");
        }
        self.last_save = Instant::now();
    }

    fn save_settings_throttled(&mut self) {
        if self.last_save.elapsed() >= Duration::from_millis(500) {
            self.save_settings();
        }
    }

    // ---- background animation --------------------------------------------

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
            Self::commit_surface_canvas(&mut self.pool, s, &rects);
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
            for &r in &rects {
                pattern.downsample_into(&mut s.canvas, r);
            }
            Self::commit_surface_canvas(&mut self.pool, s, &rects);
        }
    }

    /// Upload a background surface's shadow canvas, damaging the given rects.
    fn commit_surface_canvas(pool: &mut SlotPool, s: &mut SurfaceState, rects: &[crate::truchet::Rect]) {
        let stride = (s.width * 4) as i32;
        let (new_buf, canvas) = match pool.create_buffer(
            s.width as i32, s.height as i32, stride, wl_shm::Format::Argb8888,
        ) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("failed to create shm buffer: {e}");
                return;
            }
        };
        canvas.copy_from_slice(&s.canvas);
        if let Err(e) = new_buf.attach_to(s.layer.wl_surface()) {
            eprintln!("failed to attach buffer: {e}");
            return;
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

    // ---- GUI control -----------------------------------------------------

    pub fn handle_gui_command(&mut self, cmd: GuiCommand) {
        match cmd {
            GuiCommand::Show => self.show_gui(None),
            GuiCommand::Hide => self.hide_gui(),
            GuiCommand::Toggle => {
                if self.gui_visible {
                    self.hide_gui();
                } else {
                    self.show_gui(None);
                }
            }
        }
    }

    fn output_name(&self, output: &wl_output::WlOutput) -> String {
        self.output_state
            .info(output)
            .and_then(|i| i.name.clone())
            .unwrap_or_else(|| format!("output-{}", output.id().protocol_id()))
    }

    /// Pick the output to show the GUI on: an explicit one, else the last-used
    /// output, else the first available.
    fn pick_gui_output(&self, explicit: Option<wl_output::WlOutput>) -> Option<wl_output::WlOutput> {
        if let Some(o) = explicit {
            return Some(o);
        }
        if let Some(last) = &self.settings.gui.last_output {
            for s in &self.surfaces {
                if &self.output_name(&s.output) == last {
                    return Some(s.output.clone());
                }
            }
        }
        self.surfaces.first().map(|s| s.output.clone())
    }

    pub fn show_gui(&mut self, output: Option<wl_output::WlOutput>) {
        if !self.gui.renderer_available() {
            eprintln!("Settings GUI unavailable: no EGL/GLES renderer");
            return;
        }
        if self.gui_visible {
            return;
        }
        let Some(output) = self.pick_gui_output(output) else {
            eprintln!("Settings GUI: no output available");
            return;
        };
        let output_name = self.output_name(&output);

        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Bottom,
            Some(GUI_NAMESPACE),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        layer.set_size(0, 0);
        // Empty input region until the first frame locates the window.
        self.set_input_region(layer.wl_surface(), None);
        layer.wl_surface().commit();

        self.settings.gui.last_output = Some(output_name.clone());
        self.gui_surface = Some(GuiSurfaceState {
            layer,
            output,
            output_name,
            buffer: None,
            width: 0,
            height: 0,
            canvas: Vec::new(),
            ready: false,
            last_rect: None,
        });
        self.gui_visible = true;
    }

    pub fn hide_gui(&mut self) {
        if !self.gui_visible {
            return;
        }
        self.gui_visible = false;
        if let Some(gs) = self.gui_surface.take() {
            if let SurfaceKind::Wlr(wlr) = gs.layer.kind() {
                wlr.destroy();
            }
            gs.layer.wl_surface().destroy();
        }
        if let Some(fd) = &self.gui_timer {
            arm_timerfd(fd, Duration::from_secs(3600));
        }
        self.save_settings();
    }

    fn set_input_region(&self, surface: &wl_surface::WlSurface, rect: Option<(i32, i32, i32, i32)>) {
        let Ok(region) = Region::new(&self.compositor_state) else {
            return;
        };
        if let Some((x, y, w, h)) = rect {
            if w > 0 && h > 0 {
                region.add(x, y, w, h);
            }
        }
        surface.set_input_region(Some(region.wl_region()));
        // `region` is destroyed on drop.
    }

    /// Render one egui frame and upload it to the GUI surface.
    pub fn render_gui_frame(&mut self) {
        if !self.gui_visible {
            return;
        }
        let (w, h, name, ready) = match self.gui_surface.as_ref() {
            Some(gs) => (gs.width, gs.height, gs.output_name.clone(), gs.ready),
            None => return,
        };
        if !ready || w == 0 || h == 0 {
            return;
        }

        let Some(out) = self.gui.run_frame(&mut self.settings, &name, (w as u32, h as u32), 1.0)
        else {
            return;
        };

        let (rx, ry, rw, rh) = out.rect;
        // Blit into the shadow canvas, clearing the union of old + new rects.
        let gs = self.gui_surface.as_mut().unwrap();
        let union = union_rect(gs.last_rect, if rw > 0 && rh > 0 { Some(out.rect) } else { None });
        if let Some((ux, uy, uw, uh)) = union {
            zero_rect(&mut gs.canvas, w, h, ux, uy, uw, uh);
        }
        if rw > 0 && rh > 0 {
            let stride = w * 4;
            for row in 0..rh as usize {
                let src = &out.pixels[row * rw as usize * 4..(row + 1) * rw as usize * 4];
                let dst_off = (ry as usize + row) * stride + rx as usize * 4;
                gs.canvas[dst_off..dst_off + src.len()].copy_from_slice(src);
            }
        }
        gs.last_rect = if rw > 0 && rh > 0 { Some(out.rect) } else { None };

        // Upload + damage the union region.
        let stride = (w * 4) as i32;
        if let Ok((buf, canvas)) = self.pool.create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888) {
            canvas.copy_from_slice(&gs.canvas);
            if buf.attach_to(gs.layer.wl_surface()).is_ok() {
                if let Some((ux, uy, uw, uh)) = union {
                    gs.layer.wl_surface().damage_buffer(ux as i32, uy as i32, uw as i32, uh as i32);
                }
                // Input region follows the egui window.
                let input = self.gui.window_rect.map(|r| {
                    (
                        r.min.x.floor() as i32,
                        r.min.y.floor() as i32,
                        (r.max.x - r.min.x).ceil() as i32,
                        (r.max.y - r.min.y).ceil() as i32,
                    )
                });
                if let Ok(region) = Region::new(&self.compositor_state) {
                    if let Some((x, y, w, h)) = input {
                        if w > 0 && h > 0 {
                            region.add(x, y, w, h);
                        }
                    }
                    gs.layer.wl_surface().set_input_region(Some(region.wl_region()));
                }
                gs.layer.wl_surface().commit();
                gs.buffer = Some(buf);
            }
        }

        if self.gui.settings_changed {
            self.apply_settings();
        }
        if self.gui.close_requested {
            self.hide_gui();
            return;
        }
        if self.gui.position_dirty {
            self.save_settings_throttled();
        }
        if let Some(fd) = &self.gui_timer {
            arm_timerfd(fd, out.repaint_after);
        }
    }

    /// Apply edited settings: rebuild backgrounds, update animation rates, save.
    fn apply_settings(&mut self) {
        let Ok(cfg) = self.settings.to_config() else {
            return;
        };
        self.cfg = cfg;
        self.rate = self.settings.rotation_rate.min(1000);
        self.rotation_type = self.settings.rotation_schedule();
        self.mutation_rate = self.settings.mutation_rate.min(1000);
        self.mutation_type = self.settings.mutation_schedule();
        self.timers_dirty = true;

        for s in &mut self.surfaces {
            if s.width == 0 || s.height == 0 {
                continue;
            }
            let pattern = Pattern::new(s.width, s.height, cfg);
            let full = pattern.downsample_full();
            s.canvas = full;
            s.pattern = Some(pattern);
            let rects = [crate::truchet::Rect { x: 0, y: 0, w: s.width, h: s.height }];
            Self::commit_surface_canvas(&mut self.pool, s, &rects);
        }
        self.save_settings();
    }

    /// Called when the GUI repaint timer fires.
    pub fn gui_timer_fired(&mut self) {
        if let Some(fd) = &self.gui_timer {
            drain_timerfd(fd);
        }
        self.render_gui_frame();
    }
}

fn union_rect(a: Option<(u32, u32, u32, u32)>, b: Option<(u32, u32, u32, u32)>) -> Option<(u32, u32, u32, u32)> {
    match (a, b) {
        (None, None) => None,
        (Some(r), None) | (None, Some(r)) => Some(r),
        (Some((ax, ay, aw, ah)), Some((bx, by, bw, bh))) => {
            let x0 = ax.min(bx);
            let y0 = ay.min(by);
            let x1 = (ax + aw).max(bx + bw);
            let y1 = (ay + ah).max(by + bh);
            Some((x0, y0, x1 - x0, y1 - y0))
        }
    }
}

fn zero_rect(canvas: &mut [u8], w: usize, h: usize, x: u32, y: u32, rw: u32, rh: u32) {
    let x1 = ((x + rw) as usize).min(w);
    let y1 = ((y + rh) as usize).min(h);
    for row in y as usize..y1 {
        let off = row * w * 4 + x as usize * 4;
        let len = (x1 - x as usize) * 4;
        canvas[off..off + len].fill(0);
    }
}

// ---- Wayland handlers -----------------------------------------------------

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
        // OnDemand so a shift-super-click can focus us and report modifiers.
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        layer_surface.set_size(0, 0);
        layer_surface.wl_surface().commit();

        self.surfaces.push(SurfaceState {
            layer: layer_surface,
            output,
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
        self.surfaces.retain(|s| s.output != output);
        if let Some(gs) = &self.gui_surface {
            if gs.output == output {
                self.gui_visible = false;
                self.gui_surface = None;
            }
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(gs) = &self.gui_surface {
            if gs.layer.wl_surface() == layer.wl_surface() {
                self.gui_visible = false;
                self.gui_surface = None;
                return;
            }
        }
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

        // GUI surface configure.
        if let Some(gs) = self.gui_surface.as_mut() {
            if gs.layer.wl_surface() == layer.wl_surface() {
                gs.width = w;
                gs.height = h;
                gs.canvas = vec![0u8; w * h * 4];
                gs.ready = true;
                self.render_gui_frame();
                return;
            }
        }

        // Background surface configure.
        let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|s| s.layer.wl_surface() == layer.wl_surface())
        else {
            return;
        };
        let stride = (w * 4) as i32;
        let (buffer, canvas) = match self.pool.create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888) {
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

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
        if capability == Capability::Pointer {
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
    }
    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[smithay_client_toolkit::seat::keyboard::Keysym],
    ) {
        self.keyboard_focus = Some(surface.clone());
    }
    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
        if self.keyboard_focus.as_ref() == Some(surface) {
            self.keyboard_focus = None;
        }
        if self.gui_visible {
            self.gui.focus_lost();
        }
    }
    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        if self.gui_visible && self.gui_focused() {
            self.gui.key_press(&event);
            self.render_gui_frame();
        }
    }
    fn repeat_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        if self.gui_visible && self.gui_focused() {
            self.gui.key_press(&event);
            self.render_gui_frame();
        }
    }
    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        if self.gui_visible && self.gui_focused() {
            self.gui.key_release(&event);
            self.render_gui_frame();
        }
    }
    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _raw_modifiers: RawModifiers,
        _layout: u32,
    ) {
        self.modifiers = modifiers;
        if self.gui_visible && self.gui_focused() {
            self.gui.update_modifiers(modifiers);
        }
    }
}

impl App {
    fn gui_focused(&self) -> bool {
        match (&self.keyboard_focus, &self.gui_surface) {
            (Some(focus), Some(gs)) => focus == gs.layer.wl_surface(),
            _ => false,
        }
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let gui_surface = self.gui_surface.as_ref().map(|gs| gs.layer.wl_surface().clone());
        let mut show_on: Option<wl_output::WlOutput> = None;
        let mut gui_input = false;

        for event in events {
            if Some(&event.surface) == gui_surface.as_ref() {
                self.gui.pointer_event(event);
                gui_input = true;
                continue;
            }
            // Background: detect shift-super-left-click to open the GUI.
            if let smithay_client_toolkit::seat::pointer::PointerEventKind::Press { button, .. } = event.kind {
                if button == 0x110 && self.modifiers.shift && self.modifiers.logo {
                    if let Some(s) = self.surfaces.iter().find(|s| s.layer.wl_surface() == &event.surface) {
                        show_on = Some(s.output.clone());
                    }
                }
            }
        }

        if let Some(output) = show_on {
            self.show_gui(Some(output));
        }
        if gui_input && self.gui_visible {
            self.render_gui_frame();
        }
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);
