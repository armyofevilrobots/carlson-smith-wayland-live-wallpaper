//! Daemon application state: the Wayland layer-shell background surfaces,
//! tile animation, display-sleep handling, frame-callback throttling, DMS
//! theme following and config reloading.

pub mod args;
pub mod click;
pub mod png;
pub mod timerfd;

use click::ClickShortcut;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::settings::{Config, ScheduleType, Settings};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    dispatch2::Dispatch2,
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
        LayerSurfaceConfigure, SurfaceKind,
    },
    shell::WaylandSurface,
    shm::slot::{Buffer, SlotPool},
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::integration::dbus::GuiCommand;
use crate::integration::dms::{self, DmsWatcher};
use crate::integration::tray::TrayHandle;
use crate::truchet::{Pattern, Rect};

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
    /// Frame-callback throttle: true while waiting for the compositor's
    /// callback for the last commit. Further commits are deferred.
    awaiting_frame: bool,
    /// When the last buffer was committed (for the stalled-callback retry).
    committed_at: Option<Instant>,
    /// Damage accumulated while a commit was deferred.
    pending_damage: Vec<Rect>,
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
    settings: Settings,
    rate: usize,
    rotation_type: ScheduleType,
    resorption_rate: usize,
    resorption_type: ScheduleType,
    /// Tile-shape replacement animation: random tiles get a random different
    /// motif (works like rotation-rate).
    mutation_rate: usize,
    mutation_type: ScheduleType,
    /// Shift+Super+click detection on the background layer.
    click: ClickShortcut,
    /// The daemon's effective settings, shared with the D-Bus control service
    /// so the Settings GUI can start in sync (CLI overrides included).
    shared: Arc<Mutex<Settings>>,
    /// Commands for the settings-GUI manager thread (spawn/focus/close).
    gui_tx: Sender<GuiCommand>,
    /// Handle for showing/hiding the system tray icon.
    tray: TrayHandle,
    /// mtime of the config file at the last check, for live reloads.
    last_config_mtime: Option<SystemTime>,
    /// inotify watch on DMS's settings.json while `follow_dux_theme` is on.
    dms_watcher: Option<DmsWatcher>,
    /// Displays are asleep: surfaces are unmapped and drawing is paused.
    asleep: bool,
    /// Seconds without a frame callback before retrying one frame.
    retry_delay: Duration,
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
        qh: QueueHandle<App>,
        settings: Settings,
        shared: Arc<Mutex<Settings>>,
        gui_tx: Sender<GuiCommand>,
        tray: TrayHandle,
    ) -> Result<Self, String> {
        let retry_delay = Duration::from_secs_f64(settings.retry_callback_delay.max(0.1));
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
            qh,
            surfaces: Vec::new(),
            cfg,
            settings,
            rate,
            rotation_type,
            resorption_rate,
            resorption_type,
            mutation_rate,
            mutation_type,
            click: ClickShortcut::default(),
            shared,
            gui_tx,
            tray,
            last_config_mtime: config_mtime(),
            dms_watcher: None,
            asleep: false,
            retry_delay,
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

        // Keep the tray icon in sync with `show_taskbar_icon` (may have been
        // toggled in the Settings GUI).
        self.tray.set_enabled(self.settings.show_taskbar_icon);

        // Only reset timers/pattern when their inputs changed: GUI-only keys
        // (window state, accordion state) must not restart the animation.
        let timers_changed = self.rate != self.settings.rotation_rate.min(1000)
            || self.rotation_type != self.settings.rotation_schedule()
            || self.resorption_rate != self.settings.resorption_rate.min(1000)
            || self.resorption_type != self.settings.resorption_schedule()
            || self.mutation_rate != self.settings.mutation_rate.min(1000)
            || self.mutation_type != self.settings.mutation_schedule();
        let pattern_changed = cfg != self.cfg;

        self.cfg = cfg;
        self.rate = self.settings.rotation_rate.min(1000);
        self.rotation_type = self.settings.rotation_schedule();
        self.resorption_rate = self.settings.resorption_rate.min(1000);
        self.resorption_type = self.settings.resorption_schedule();
        self.mutation_rate = self.settings.mutation_rate.min(1000);
        self.mutation_type = self.settings.mutation_schedule();
        if timers_changed {
            self.timers_dirty = true;
        }
        if !pattern_changed {
            return;
        }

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
            Self::commit_surface_canvas(&mut self.pool, &self.qh, s, &rects, self.retry_delay, Instant::now());
        }
    }

    // ---- background animation --------------------------------------------

    pub fn tick_resorptions(&mut self, count: usize) {
        if count == 0 || self.resorption_rate == 0 || self.asleep {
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
            Self::commit_surface_canvas(&mut self.pool, &self.qh, s, &rects, self.retry_delay, Instant::now());
        }
    }

    /// Tile-shape mutation: `count` random tiles get a random different motif.
    pub fn tick_mutations(&mut self, count: usize) {
        if count == 0 || self.mutation_rate == 0 || self.asleep {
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
            Self::commit_surface_canvas(&mut self.pool, &self.qh, s, &rects, self.retry_delay, Instant::now());
        }
    }

    pub fn tick(&mut self, count: usize) {
        if count == 0 || self.rate == 0 || self.asleep {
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
            Self::commit_surface_canvas(&mut self.pool, &self.qh, s, &rects, self.retry_delay, Instant::now());
        }
    }

    /// Upload a background surface's shadow canvas, damaging the given rects.
    ///
    /// Throttled by `wl_surface` frame callbacks: while a callback is
    /// outstanding the damage is accumulated and committed when it arrives
    /// (see [`App::on_frame_done`]). If the GPU/compositor stalls, a retry is
    /// allowed once per `retry_delay` so we can never wedge forever.
    fn commit_surface_canvas(
        pool: &mut SlotPool,
        qh: &QueueHandle<App>,
        s: &mut SurfaceState,
        rects: &[Rect],
        retry_delay: Duration,
        now: Instant,
    ) {
        if s.width == 0 || s.height == 0 {
            return;
        }
        if s.awaiting_frame {
            let retry_due = s
                .committed_at
                .map_or(true, |t| now.duration_since(t) >= retry_delay);
            if !retry_due {
                s.pending_damage.extend_from_slice(rects);
                // Don't let the pending list grow without bound.
                if s.pending_damage.len() > 16 {
                    let union = s
                        .pending_damage
                        .iter()
                        .copied()
                        .reduce(|a, b| Rect {
                            x: a.x.min(b.x),
                            y: a.y.min(b.y),
                            w: (a.x + a.w).max(b.x + b.w) - a.x.min(b.x),
                            h: (a.y + a.h).max(b.y + b.h) - a.y.min(b.y),
                        })
                        .unwrap();
                    s.pending_damage.clear();
                    s.pending_damage.push(union);
                }
                return;
            }
        }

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
        let all_rects: Vec<Rect> = rects
            .iter()
            .copied()
            .chain(s.pending_damage.drain(..))
            .collect();
        for r in &all_rects {
            let x = r.x.min(s.width) as i32;
            let y = r.y.min(s.height) as i32;
            let rw = r.w.min(s.width.saturating_sub(r.x.min(s.width))) as i32;
            let rh = r.h.min(s.height.saturating_sub(r.y.min(s.height))) as i32;
            if rw > 0 && rh > 0 {
                s.layer.wl_surface().damage_buffer(x, y, rw, rh);
            }
        }
        // Ask the compositor to tell us when this frame is on screen; the next
        // commit waits for that callback.
        let callback_data = s.layer.wl_surface().id().protocol_id() as u64;
        s.layer.wl_surface().frame(qh, callback_data);
        s.layer.wl_surface().commit();
        s.buffer = Some(new_buf);
        s.awaiting_frame = true;
        s.committed_at = Some(now);
    }

    /// A frame callback arrived for the surface with this protocol id.
    pub fn on_frame_done(&mut self, surface_id: u32) {
        let Some(idx) = self
            .surfaces
            .iter()
            .position(|s| s.layer.wl_surface().id().protocol_id() == surface_id)
        else {
            return;
        };
        let s = &mut self.surfaces[idx];
        s.awaiting_frame = false;
        s.committed_at = None;
        if !s.pending_damage.is_empty() && !self.asleep {
            let pending: Vec<Rect> = s.pending_damage.clone();
            Self::commit_surface_canvas(
                &mut self.pool,
                &self.qh,
                s,
                &pending,
                self.retry_delay,
                Instant::now(),
            );
        }
    }

    /// Retry frames whose callbacks never arrived (GPU stall), at most once
    /// per `retry_delay`.
    pub fn retry_stalled_frames(&mut self) {
        if self.asleep {
            return;
        }
        let now = Instant::now();
        for s in &mut self.surfaces {
            if s.awaiting_frame
                && !s.pending_damage.is_empty()
                && s.committed_at.map_or(true, |t| now.duration_since(t) >= self.retry_delay)
            {
                let pending: Vec<Rect> = s.pending_damage.clone();
                Self::commit_surface_canvas(
                    &mut self.pool,
                    &self.qh,
                    s,
                    &pending,
                    self.retry_delay,
                    now,
                );
            }
        }
    }
}

impl App {
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// Create (or recreate) the pattern surface for one output.
    fn add_background_surface(&mut self, qh: &QueueHandle<App>, output: wl_output::WlOutput) {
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
            awaiting_frame: false,
            committed_at: None,
            pending_damage: Vec::new(),
        });
    }

    /// Release the background surfaces while the displays are asleep and
    /// recreate them when they wake. Repeated states are ignored.
    ///
    /// The layer surfaces are torn down completely (a null-buffer commit is
    /// rejected by niri when the surface is re-used), so nothing of ours stays
    /// mapped on the output while it is off.
    pub fn set_asleep(&mut self, asleep: bool) {
        if self.asleep == asleep {
            return;
        }
        self.asleep = asleep;
        if asleep {
            for s in &self.surfaces {
                if let SurfaceKind::Wlr(wlr) = s.layer.kind() {
                    wlr.destroy();
                }
                s.layer.wl_surface().destroy();
            }
            self.surfaces.clear();
            eprintln!("displays asleep: releasing background surfaces");
        } else {
            let qh = self.qh.clone();
            let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
            for output in outputs {
                self.add_background_surface(&qh, output);
            }
            eprintln!("displays awake: restoring background surfaces");
        }
        // Animation timers are paused while asleep and rebuilt on wake.
        self.timers_dirty = true;
    }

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
    crate::settings::config_path()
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
            surface.canvas = vec![0u8; w * h * 4];
            surface.pattern = Some(Pattern::new(w, h, self.cfg));
            return;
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
        let pattern = Pattern::new(w, h, self.cfg);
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

impl App {
    /// Whether a background click is waiting for the focus-induced modifier
    /// state (the main loop then polls with a short timeout to expire it).
    pub fn has_pending_click(&self) -> bool {
        self.click.has_pending()
    }

    /// Drop a pending click that waited too long for a modifier update.
    pub fn expire_pending_click(&mut self) {
        self.click.expire(Instant::now());
    }

    /// Send the command that opens the Settings window, if the
    /// `show_settings_on_bg_click` setting allows it.
    fn trigger_settings_shortcut(&mut self) {
        if !self.settings.show_settings_on_bg_click {
            if debug_input() {
                eprintln!("input: shift+super+click ignored (show-settings-on-bg-click is false)");
            }
            return;
        }
        if debug_input() {
            eprintln!("input: shift+super+click -> show settings");
        }
        let _ = self.gui_tx.send(GuiCommand::Show);
    }
}

/// Whether to log input decisions to stderr (the systemd journal) for
/// debugging modifier/click issues.
fn debug_input() -> bool {
    std::env::var_os("CSW_DEBUG_INPUT").is_some()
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
        self.click.on_enter();
        if debug_input() {
            eprintln!("input: keyboard focus gained");
        }
    }
    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
        self.click.on_leave();
        if debug_input() {
            eprintln!("input: keyboard focus lost");
        }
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
        let fired = self.click.on_modifiers(modifiers, Instant::now());
        if debug_input() {
            eprintln!(
                "input: modifiers shift={} logo={} alt={} -> fired={fired}",
                modifiers.shift, modifiers.logo, modifiers.alt
            );
        }
        if fired {
            self.trigger_settings_shortcut();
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
        // Shift-super-left-click on the exposed desktop opens the Settings
        // window (a separate process; see gui_manager).
        for event in events {
            if let PointerEventKind::Press { button, .. } = event.kind {
                if button == 0x110 {
                    let fired = self.click.on_left_press(Instant::now());
                    if debug_input() {
                        eprintln!(
                            "input: left press (focused={}, pending={}, fired={fired})",
                            self.click.is_focused(),
                            self.click.has_pending()
                        );
                    }
                    if fired {
                        self.trigger_settings_shortcut();
                    }
                }
            }
        }
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);
