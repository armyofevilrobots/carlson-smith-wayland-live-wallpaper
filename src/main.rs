//! A Wayland background daemon: paints a multi-scale Truchet pattern
//! (Carlson-style tiles) on the `zwlr_layer_shell_v1` Background layer of
//! every output. Optionally animates by rotating random tiles over time.
//!
//! `LayerShellHandler::configure` (re)builds the pattern for the surface
//! size; a 1Hz timer drives `--rotation-rate` random quarter-turns per
//! second, with partial repaints committed back to the same shm buffer.

use clap::{Parser, ValueEnum};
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
use std::os::unix::io::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
    Connection, Proxy, QueueHandle,
};

mod png;
mod truchet;

use truchet::{parse_color, Config, Gradient, Pattern};

/// Namespace used by niri's `layer-rule` matching (e.g. for
/// `place-within-backdrop`).
const NAMESPACE: &str = "truchet-bg";
/// Initial size of the shm slot pool; it grows on demand.
const POOL_SIZE: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum GradientArg {
    None,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
enum ScheduleTypeArg {
    /// Apply `*-rate` operations in one batch each second (default).
    Batch,
    /// Apply one operation at a time, spaced evenly to match `*-rate` per second.
    Continuous,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ThemeArg {
    Nord,
    NordDark,
    NordLight,
    CatppuccinMocha,
    CatppuccinMacchiato,
    CatppuccinFrappe,
    CatppuccinLatte,
    GruvboxDark,
    GruvboxLight,
}

impl From<GradientArg> for Gradient {
    fn from(g: GradientArg) -> Self {
        match g {
            GradientArg::None => Gradient::None,
            GradientArg::Left => Gradient::Left,
            GradientArg::Right => Gradient::Right,
        }
    }
}

#[derive(Parser, Debug)]
#[command(name = "carlson-smith-wayland-live-wallpaper")]
#[command(about = "Wayland layer-shell background with a Carlson multi-scale Truchet pattern")]
struct Args {
    /// Write a debug contact sheet of all tile motifs to this PNG and exit.
    #[arg(long)]
    sheet: Option<String>,

    /// Render a single static frame to this PNG and exit (uses --width/--height).
    #[arg(long)]
    dump: Option<String>,

    /// Width for --dump (pixels).
    #[arg(long, default_value_t = 1920)]
    width: usize,

    /// Height for --dump (pixels).
    #[arg(long, default_value_t = 1080)]
    height: usize,

    /// Horizontal gradient controlling subdivision probability.
    #[arg(long, value_enum, default_value_t = GradientArg::None)]
    gradient: GradientArg,

    /// Base subdivision probability (0.0-1.0), multiplied by gradient factor.
    #[arg(long, default_value_t = 0.5)]
    probability: f64,

    /// Size of the largest (level 0) tile in pixels.
    #[arg(long, default_value_t = 128)]
    tile_size: usize,

    /// Color theme (sets default fg/bg colors).
    #[arg(long, value_enum)]
    theme: Option<ThemeArg>,

    /// Foreground (ink/shape) color: #rrggbb or a named color. Overrides --theme.
    #[arg(long)]
    fg: Option<String>,

    /// Background color: #rrggbb or a named color. Overrides --theme.
    #[arg(long)]
    bg: Option<String>,

    /// Number of subdivision passes (levels added beyond the base grid).
    #[arg(long, default_value_t = 3)]
    passes: usize,

    /// Random tiles to rotate 90 degrees per second (0 = static).
    #[arg(long, default_value_t = 0)]
    rotation_rate: usize,

    /// How rotations are scheduled: `batch` (all per second at once) or
    /// `continuous` (one tile at a time, evenly spaced).
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Batch)]
    rotation_type: ScheduleTypeArg,

    /// Tiles to mutate per second (subdivide or rejoin; 0 = disabled).
    #[arg(long, default_value_t = 0)]
    mutation_rate: usize,

    /// How mutations are scheduled: `batch` or `continuous`.
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Batch)]
    mutation_type: ScheduleTypeArg,

    /// Draw a 1px red border around tiles that have been rotated.
    #[arg(long, default_value_t = false)]
    debug_tiles: bool,
}

struct SurfaceState {
    layer: LayerSurface,
    buffer: Option<Buffer>,
    width: usize,
    height: usize,
    pattern: Option<Pattern>,
    /// Shadow of the committed shm canvas (Argb8888 bytes) so we can update
    /// dirty rects without a full downsample each tick.
    canvas: Vec<u8>,
}

struct App {
    registry_state: RegistryState,
    compositor_state: CompositorState,
    shm_state: Shm,
    output_state: OutputState,
    layer_shell: LayerShell,
    pool: SlotPool,
    surfaces: Vec<SurfaceState>,
    cfg: Config,
    rate: usize,
    rotation_type: ScheduleTypeArg,
    mutation_rate: usize,
    mutation_type: ScheduleTypeArg,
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

impl App {
    fn tick_mutations(&mut self, count: usize) {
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

    fn tick(&mut self, count: usize) {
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

delegate_registry!(App);
delegate_dispatch2!(App);

fn make_timerfd(rate: usize, mode: ScheduleTypeArg) -> Option<OwnedFd> {
    if rate == 0 {
        return None;
    }
    unsafe {
        let fd = libc::timerfd_create(libc::CLOCK_MONOTONIC, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK);
        if fd < 0 {
            eprintln!("timerfd_create failed: {}", std::io::Error::last_os_error());
            return None;
        }
        let interval = match mode {
            ScheduleTypeArg::Batch => libc::timespec { tv_sec: 1, tv_nsec: 0 },
            ScheduleTypeArg::Continuous => {
                // Space rotations evenly: one tile every 1/rate seconds.
                let ns = (1_000_000_000u64 / rate as u64).max(1);
                libc::timespec {
                    tv_sec: (ns / 1_000_000_000) as libc::time_t,
                    tv_nsec: (ns % 1_000_000_000) as libc::c_long,
                }
            }
        };
        let spec = libc::itimerspec {
            it_interval: interval,
            it_value: interval,
        };
        if libc::timerfd_settime(fd, 0, &spec, std::ptr::null_mut()) < 0 {
            eprintln!("timerfd_settime failed: {}", std::io::Error::last_os_error());
            libc::close(fd);
            return None;
        }
        Some(OwnedFd::from_raw_fd(fd))
    }
}

fn drain_timerfd(fd: &OwnedFd) -> u64 {
    let mut buf = [0u8; 8];
    let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr() as *mut _, 8) };
    if n == 8 {
        u64::from_ne_bytes(buf)
    } else {
        0
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let (default_fg, default_bg) = match args.theme {
        Some(ThemeArg::Nord) | Some(ThemeArg::NordDark) => ("#2e3440", "#3b4252"),
        Some(ThemeArg::NordLight) => ("#c2d0e7", "#e5e9f0"),
        Some(ThemeArg::CatppuccinMocha) => ("#181825", "#1e1e2e"),
        Some(ThemeArg::CatppuccinMacchiato) => ("#1e2030", "#24273a"),
        Some(ThemeArg::CatppuccinFrappe) => ("#292c3c", "#303446"),
        Some(ThemeArg::CatppuccinLatte) => ("#e6e9ef", "#eff1f5"),
        Some(ThemeArg::GruvboxDark) => ("#d7a657", "#1d2021"),
        Some(ThemeArg::GruvboxLight) => ("#f3eac7", "#f9f5d7"),
        None => ("black", "navy"),
    };
    let fg = parse_color(args.fg.as_deref().unwrap_or(default_fg))?;
    let bg = parse_color(args.bg.as_deref().unwrap_or(default_bg))?;

    let cfg = Config {
        base: args.tile_size.max(1),
        passes: args.passes,
        probability: args.probability.clamp(0.0, 1.0),
        gradient: args.gradient.into(),
        fg,
        bg,
        debug_tiles: args.debug_tiles,
    };
    let rate = args.rotation_rate.min(1000);
    let rotation_type = args.rotation_type;
    let mutation_rate = args.mutation_rate.min(1000);
    let mutation_type = args.mutation_type;

    if let Some(path) = args.sheet.as_deref() {
        let (w, h, rgba) = truchet::sheet();
        png::write(path, w, h, &png::from_shm(&rgba))?;
        eprintln!("wrote {path} ({w}x{h})");
        return Ok(());
    }
    if let Some(path) = args.dump.as_deref() {
        let w = args.width.max(1);
        let h = args.height.max(1);
        let rgba = truchet::render_with(w, h, cfg);
        png::write(path, w, h, &png::from_shm(&rgba))?;
        eprintln!("wrote {path} ({w}x{h})");
        return Ok(());
    }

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
        cfg,
        rate,
        rotation_type,
        mutation_rate,
        mutation_type,
    };

    // Initial roundtrip so outputs/layer surfaces are created before we enter
    // the steady-state loop.
    event_queue.roundtrip(&mut app)?;

    let rotation_timer = make_timerfd(rate, rotation_type);
    let mutation_timer = make_timerfd(mutation_rate, mutation_type);

    // Event loop: mirror blocking_dispatch ordering (dispatch pending -> flush ->
    // prepare_read -> block -> read -> dispatch). The timerfd wakes us once per
    // second to rotate tiles when rate > 0.
    loop {
        event_queue.dispatch_pending(&mut app)?;
        event_queue.flush()?;

        let Some(read_guard) = event_queue.prepare_read() else {
            // Events were queued while preparing; loop to dispatch them.
            continue;
        };

        let wl_fd = read_guard.connection_fd();
        let mut pollfds: Vec<libc::pollfd> = vec![libc::pollfd {
            fd: wl_fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        if let Some(ref t) = rotation_timer {
            pollfds.push(libc::pollfd {
                fd: t.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        if let Some(ref t) = mutation_timer {
            pollfds.push(libc::pollfd {
                fd: t.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }

        let poll_rc = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as _, -1) };
        if poll_rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                // Drop read_guard to cancel the prepared read, then retry.
                drop(read_guard);
                continue;
            }
            drop(read_guard);
            return Err(err.into());
        }

        let wl_revents = pollfds[0].revents;
        let mut idx = 1usize;
        let rotation_revents = if rotation_timer.is_some() {
            let r = pollfds[idx].revents;
            idx += 1;
            r
        } else {
            0
        };
        let mutation_revents = if mutation_timer.is_some() {
            pollfds[idx].revents
        } else {
            0
        };

        if wl_revents != 0 {
            // Wayland socket readable/hup/err: perform the prepared read.
            match read_guard.read() {
                Ok(_) => {
                    // Dispatch everything the read just enqueued.
                    event_queue.dispatch_pending(&mut app)?;
                }
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {
                        // Spurious readiness; just loop.
                    }
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::BrokenPipe
                        || e.kind() == std::io::ErrorKind::ConnectionReset
                        || e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    break;
                }
                Err(e) => return Err(e.into()),
            }
        } else {
            // Timer woke us; cancel the prepared read before dispatching.
            drop(read_guard);
        }

        if rotation_revents & libc::POLLIN != 0 {
            if let Some(ref t) = rotation_timer {
                let expirations = drain_timerfd(t);
                if expirations > 0 {
                    match rotation_type {
                        ScheduleTypeArg::Batch => {
                            app.tick(rate);
                        }
                        ScheduleTypeArg::Continuous => {
                            let n = (expirations as usize).min(rate.max(1)).min(1000);
                            app.tick(n);
                        }
                    }
                }
            }
        }
        if mutation_revents & libc::POLLIN != 0 {
            if let Some(ref t) = mutation_timer {
                let expirations = drain_timerfd(t);
                if expirations > 0 {
                    match mutation_type {
                        ScheduleTypeArg::Batch => {
                            app.tick_mutations(mutation_rate);
                        }
                        ScheduleTypeArg::Continuous => {
                            let n = (expirations as usize).min(mutation_rate.max(1)).min(1000);
                            app.tick_mutations(n);
                        }
                    }
                }
            }
        }

        // If compositor hung up without surfacing as read error.
        if wl_revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            // We already attempted read above when wl_revents != 0; if we get
            // here via a lingering flag after a successful read, next loop will
            // see BrokenPipe/EOF. Nothing to do.
        }
    }

    Ok(())
}
