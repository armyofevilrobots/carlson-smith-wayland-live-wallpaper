use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use carlson_wallpaper::settings::{Config, ScheduleType, Settings};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::wlr_layer::{
        Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
        LayerSurfaceConfigure,
    },
    shell::WaylandSurface,
    shm::slot::{Buffer, SlotPool},
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};

use crate::dbus::GuiCommand;
use crate::dms::{self, DmsWatcher};
use carlson_wallpaper::truchet::{Pattern, Rect};

/// Namespace used by niri's `layer-rule` matching (e.g. for
/// `place-within-backdrop`).
const NAMESPACE: &str = "truchet-bg";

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
    surfaces: Vec<SurfaceState>,
    cfg: Config,
    settings: Settings,
    rate: usize,
    rotation_type: ScheduleType,
    resorption_rate: usize,
    resorption_type: ScheduleType,
    /// Tile-shape replacement animation: random tiles get a random different
    /// motif (works like rotation-rate).
    mutation_rate: usize,
    mutation_type: ScheduleType,
    /// Modifier state used for the shift-super-click shortcut.
    modifiers: Modifiers,
    /// The daemon's effective settings, shared with the D-Bus control service
    /// so the Settings GUI can start in sync (CLI overrides included).
    shared: Arc<Mutex<Settings>>,
    /// Commands for the settings-GUI manager thread (spawn/focus/close).
    gui_tx: Sender<GuiCommand>,
    /// mtime of the config file at the last check, for live reloads.
    last_config_mtime: Option<SystemTime>,
    /// inotify watch on DMS's settings.json while `follow_dux_theme` is on.
    dms_watcher: Option<DmsWatcher>,
    timers_dirty: bool,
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
        settings: Settings,
        shared: Arc<Mutex<Settings>>,
        gui_tx: Sender<GuiCommand>,
    ) -> Result<Self, String> {
        let cfg = settings.to_config()?;
        let rate = settings.rotation_rate.min(1000);
        let rotation_type = settings.rotation_schedule();
        let resorption_rate = settings.resorption_rate.min(1000);
        let resorption_type = settings.resorption_schedule();
        let mutation_rate = settings.mutation_rate.min(1000);
        let mutation_type = settings.mutation_schedule();
        let mut app = Self {
            registry_state,
            compositor_state,
            shm_state,
            output_state,
            layer_shell,
            pool,
            seat_state,
            keyboard: None,
            pointer: None,
            surfaces: Vec::new(),
            cfg,
            settings,
            rate,
            rotation_type,
            resorption_rate,
            resorption_type,
            mutation_rate,
            mutation_type,
            modifiers: Modifiers::default(),
            shared,
            gui_tx,
            last_config_mtime: config_mtime(),
            dms_watcher: None,
            timers_dirty: false,
        };
        app.sync_follow();
        Ok(app)
    }

    pub fn rotation_rate(&self) -> usize {
        self.rate
    }
    pub fn rotation_type(&self) -> ScheduleType {
        self.rotation_type
    }
    pub fn resorption_rate(&self) -> usize {
        self.resorption_rate
    }
    pub fn resorption_type(&self) -> ScheduleType {
        self.resorption_type
    }
    pub fn mutation_rate(&self) -> usize {
        self.mutation_rate
    }
    pub fn mutation_type(&self) -> ScheduleType {
        self.mutation_type
    }
    pub fn take_timers_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.timers_dirty, false)
    }

    /// Re-read the config file if it changed on disk. The Settings GUI owns the
    /// file, so this is how GUI edits reach the running wallpaper.
    pub fn check_config_changed(&mut self) {
        let mtime = config_mtime();
        if mtime == self.last_config_mtime {
            return;
        }
        self.last_config_mtime = mtime;
        self.settings = Settings::load();
        self.apply_settings();
        self.sync_follow();
    }

    /// Apply the current settings: rebuild backgrounds, update animation rates.
    fn apply_settings(&mut self) {
        let Ok(cfg) = self.settings.to_config() else {
            return;
        };
        // Publish the effective settings for the D-Bus control service.
        *self.shared.lock().unwrap() = self.settings.clone();
        self.cfg = cfg;
        self.rate = self.settings.rotation_rate.min(1000);
        self.rotation_type = self.settings.rotation_schedule();
        self.resorption_rate = self.settings.resorption_rate.min(1000);
        self.resorption_type = self.settings.resorption_schedule();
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
            let rects = [Rect {
                x: 0,
                y: 0,
                w: s.width,
                h: s.height,
            }];
            Self::commit_surface_canvas(&mut self.pool, s, &rects);
        }
    }

    // ---- background animation --------------------------------------------

    pub fn tick_resorptions(&mut self, count: usize) {
        if count == 0 || self.resorption_rate == 0 {
            return;
        }
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
            let rects = pattern.resorb(count);
            if rects.is_empty() {
                continue;
            }
            for &r in &rects {
                pattern.downsample_into(&mut s.canvas, r);
            }
            Self::commit_surface_canvas(&mut self.pool, s, &rects);
        }
    }

    /// Tile-shape mutation: `count` random tiles get a random different motif.
    pub fn tick_mutations(&mut self, count: usize) {
        if count == 0 || self.mutation_rate == 0 {
            return;
        }
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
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
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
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
    fn commit_surface_canvas(pool: &mut SlotPool, s: &mut SurfaceState, rects: &[Rect]) {
        let stride = (s.width * 4) as i32;
        let (new_buf, canvas) = match pool.create_buffer(
            s.width as i32,
            s.height as i32,
            stride,
            wl_shm::Format::Argb8888,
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
}

impl App {
    /// The inotify fd for DMS's settings.json, if following is enabled.
    pub fn dms_fd(&self) -> Option<i32> {
        self.dms_watcher.as_ref().map(|w| w.raw_fd())
    }

    /// Arm/disarm the DMS watcher to match `follow_dux_theme`, applying the
    /// current DMS theme right away when it is (re)enabled.
    fn sync_follow(&mut self) {
        if !self.settings.follow_dux_theme {
            self.dms_watcher = None;
            return;
        }
        if self.dms_watcher.is_none() {
            self.dms_watcher = DmsWatcher::new();
        }
        // Apply whatever DMS currently has (startup / re-enable).
        if let Some(theme) = dms::followed_theme(self.settings.theme.as_deref()) {
            self.apply_followed_theme(theme);
        }
    }

    /// Called when the DMS settings.json changes: re-resolve and apply.
    pub fn poll_dms(&mut self) {
        let Some(watcher) = &self.dms_watcher else { return };
        if !watcher.drain() {
            return;
        }
        if let Some(theme) = dms::followed_theme(self.settings.theme.as_deref()) {
            self.apply_followed_theme(theme);
        }
    }

    fn apply_followed_theme(&mut self, theme: String) {
        eprintln!("follow-dux-theme: switching to '{theme}'");
        self.settings.theme = Some(theme);
        // Explicit color overrides would mask the followed theme.
        self.settings.fg = None;
        self.settings.bg = None;
        self.apply_settings();
        if let Err(e) = self.settings.save() {
            eprintln!("warning: could not save config: {e}");
        }
    }
}

fn config_mtime() -> Option<SystemTime> {
    carlson_wallpaper::settings::config_path()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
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
    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[smithay_client_toolkit::seat::keyboard::Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
    }
    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
    }
    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
    }
    fn repeat_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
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
        // Shift-super-left-click on the exposed desktop opens the Settings
        // window (a separate process; see gui_manager).
        for event in events {
            if let PointerEventKind::Press { button, .. } = event.kind {
                if button == 0x110 && self.modifiers.shift && self.modifiers.logo {
                    let _ = self.gui_tx.send(GuiCommand::Show);
                }
            }
        }
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);
