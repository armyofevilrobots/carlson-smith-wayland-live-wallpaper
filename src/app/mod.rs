//! Daemon application state: the Wayland layer-shell background surfaces,
//! tile animation, display-sleep handling, frame-callback throttling, DMS
//! theme following and config reloading.
//!
//! `App` lives here; its implementation is split by concern:
//!
//! * `app_animation`: [`AppAnimation`] — animation rates, timers and ticks;
//! * `app_settings`: [`AppSettings`] — config reloading and DMS theme following;
//! * `app_frames`: frame-callback throttling and shm commits;
//! * `app_surfaces`: background layer surface lifecycle and sleep handling;
//! * `app_input`: background-click shortcut glue;
//! * `gpu`: wgpu renderer (`GpuRenderer`, `GpuSurface`, `mapping.wgsl`);
//! * `wayland`: the Wayland protocol handlers (`capabilities`, `seat_handler`,
//!   `keyboard_handler`, `pointer_handler` and the rest).

pub mod args;
pub mod click;
pub mod gpu;
pub mod png;
pub mod timerfd;

mod app_animation;
mod app_frames;
mod app_input;
mod app_settings;
mod app_surfaces;
mod frame_budget;
mod wayland;

pub use app_animation::AppAnimation;
pub use app_settings::AppSettings;

use click::ClickShortcut;
use frame_budget::AnimationBudget;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::settings::{
    Config, ScheduleType, Settings, MAX_ANIMATION_RATE, MAX_SINUSOIDAL_CYCLE,
    MIN_SINUSOIDAL_CYCLE,
};
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    seat::SeatState,
    shell::wlr_layer::{LayerShell, LayerSurface},
    shm::slot::{Buffer, SlotPool},
    shm::Shm,
};
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer};
use wayland_client::QueueHandle;

use crate::integration::dbus::GuiCommand;
use crate::integration::dms::DmsWatcher;
use crate::integration::tray::TrayHandle;
use crate::truchet::{Pattern, Rect};
use gpu::{GpuRenderer, GpuSurface};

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
    /// wgpu surface state when the GPU renderer is active for this output.
    gpu: Option<GpuSurface>,
    /// A GPU redraw is pending until the poll loop finishes processing events.
    needs_redraw: bool,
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
    /// Sinusoidal wave cycle rate (Hz of 2π at the screen centre; negative
    /// reverses the direction).
    wave_rate: f64,
    /// Current sinusoidal wave phase in radians (0..2π).
    sinusoidal_phase: f64,
    /// When the wave phase was last advanced.
    last_wave_tick: Instant,
    /// When the CPU-fallback sinusoidal image was last refreshed.
    last_cpu_wave: Instant,
    /// Frame pacing for tile-changing animations (8 ms budget, one per frame).
    animation_budget: AnimationBudget,
    /// Time spent this frame blocked waiting for swapchain images.
    frame_blocked: Duration,
    /// Shift+Super+click detection on the background layer.
    click: ClickShortcut,
    /// The daemon's effective settings, shared with the D-Bus control service
    /// so the Settings GUI can start in sync (CLI overrides included).
    shared: Arc<Mutex<Settings>>,
    /// Commands for the settings-GUI manager thread (spawn/focus/close).
    gui_tx: Sender<GuiCommand>,
    /// Handle for showing/hiding the system tray icon.
    tray: TrayHandle,
    /// wgpu renderer, if GPU rendering is available.
    gpu: Option<GpuRenderer>,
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
        gpu: Option<GpuRenderer>,
    ) -> Result<Self, String> {
        let retry_delay = Duration::from_secs_f64(settings.retry_callback_delay.max(0.1));
        let cfg = settings.to_config()?;
        let rate = settings.rotation_rate.min(MAX_ANIMATION_RATE);
        let rotation_type = settings.rotation_schedule();
        let resorption_rate = settings.resorption_rate.min(MAX_ANIMATION_RATE);
        let resorption_type = settings.resorption_schedule();
        let mutation_rate = settings.mutation_rate.min(MAX_ANIMATION_RATE);
        let mutation_type = settings.mutation_schedule();
        let wave_rate = settings
            .sinusoidal_cycle
            .clamp(MIN_SINUSOIDAL_CYCLE, MAX_SINUSOIDAL_CYCLE);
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
            wave_rate,
            sinusoidal_phase: 0.0,
            last_wave_tick: Instant::now(),
            last_cpu_wave: Instant::now(),
            animation_budget: AnimationBudget::new(Instant::now()),
            frame_blocked: Duration::ZERO,
            click: ClickShortcut::default(),
            shared,
            gui_tx,
            tray,
            gpu,
            last_config_mtime: app_settings::config_mtime(),
            dms_watcher: None,
            asleep: false,
            retry_delay,
            timers_dirty: false,
        };
        app.sync_follow();
        Ok(app)
    }
}

/// Whether to log input decisions to stderr (the systemd journal) for
/// debugging modifier/click issues.
pub(crate) fn debug_input() -> bool {
    std::env::var_os("CSW_DEBUG_INPUT").is_some()
}

/// Whether to log animation pacing decisions (dropped changes) to stderr.
pub(crate) fn debug_animation() -> bool {
    std::env::var_os("CSW_DEBUG_ANIMATION").is_some()
}
