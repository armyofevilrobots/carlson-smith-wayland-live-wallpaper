//! A Wayland background daemon: paints a multi-scale Truchet pattern
//! (Carlson-style tiles) on the `zwlr_layer_shell_v1` Background layer of
//! every output. Optionally animates by rotating/mutating random tiles over
//! time.
//!
//! The Settings window is a separate process (`carlson-smith-wallpaper-settings`,
//! a winit/eframe window). This daemon detects shift-super-click on the
//! desktop and shows/hides it on demand (see `gui_manager`), and live-reloads
//! the config file that the GUI edits.
//!
//! `--gui-show` / `--gui-hide` talk to a running instance over D-Bus and exit
//! without initializing any graphical code.

use clap::{CommandFactory, FromArgMatches};
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    seat::SeatState,
    shell::wlr_layer::LayerShell,
    shm::{slot::SlotPool, Shm},
};
use std::os::unix::io::AsRawFd;
use wayland_client::{globals::registry_queue_init, Connection};

use carlson_wallpaper::app::args::Args;
use carlson_wallpaper::app::timerfd::{drain_timerfd, make_poll_timerfd, make_timerfd};
use carlson_wallpaper::app::{gpu::GpuRenderer, App, AppAnimation, AppSettings};
use carlson_wallpaper::integration::dbus::GuiCommand;
use carlson_wallpaper::settings::{ScheduleType, Settings, MAX_ANIMATION_RATE};
use carlson_wallpaper::{gui_manager, integration, png, truchet};
use std::sync::{Arc, Mutex};

/// Initial size of the shm slot pool; it grows on demand.
const POOL_SIZE: usize = 16 * 1024 * 1024;

/// How often to notice config-file edits made by the Settings GUI.
const CONFIG_POLL_PERIOD: std::time::Duration = std::time::Duration::from_secs(1);

/// Timer rate for the sinusoidal wave animation (frames per second).
const WAVE_FPS: usize = 60;

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Wl,
    Rotation,
    Resorption,
    Mutation,
    Wave,
    Config,
    Dms,
    Power,
}

fn make_eventfd() -> Option<std::os::unix::io::OwnedFd> {
    use std::os::unix::io::FromRawFd;
    unsafe {
        let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
        if fd < 0 {
            eprintln!("eventfd failed: {}", std::io::Error::last_os_error());
            return None;
        }
        Some(std::os::unix::io::OwnedFd::from_raw_fd(fd))
    }
}

fn drain_eventfd(fd: &std::os::unix::io::OwnedFd) {
    use std::os::unix::io::AsRawFd;
    let mut buf = [0u8; 8];
    unsafe {
        libc::read(fd.as_raw_fd(), buf.as_mut_ptr() as *mut _, 8);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let matches = Args::command().get_matches();
    let args = Args::from_arg_matches(&matches)?;

    // D-Bus client mode: talk to a running instance and exit without any
    // graphical initialization.
    if args.gui_show || args.gui_hide {
        let cmd = if args.gui_show {
            GuiCommand::Show
        } else {
            GuiCommand::Hide
        };
        if let Err(e) = integration::dbus::send_client(cmd) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Config file provides defaults; explicit CLI args override them.
    let mut settings = Settings::load();
    args.apply_cli(&mut settings, &matches);

    if let Some(path) = args.sheet.as_deref() {
        let (w, h, rgba) = truchet::sheet();
        png::write(path, w, h, &png::from_shm(&rgba))?;
        eprintln!("wrote {path} ({w}x{h})");
        return Ok(());
    }
    if let Some(path) = args.dump.as_deref() {
        let w = args.width.max(1);
        let h = args.height.max(1);
        let cfg = settings.to_config()?;
        let rgba = truchet::render_with(w, h, cfg);
        png::write(path, w, h, &png::from_shm(&rgba))?;
        eprintln!("wrote {path} ({w}x{h})");
        return Ok(());
    }

    // Validate the merged config before connecting to the compositor.
    settings.to_config()?;

    let connection = Connection::connect_to_env()?;
    let (globals, mut event_queue) = registry_queue_init::<App>(&connection)?;
    let qh = event_queue.handle();

    let registry_state = RegistryState::new(&globals);
    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let shm_state = Shm::bind(&globals, &qh)?;
    let output_state = OutputState::new(&globals, &qh);
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let seat_state = SeatState::new(&globals, &qh);
    let pool = SlotPool::new(POOL_SIZE, &shm_state)?;

    // The daemon's effective settings (config file + CLI overrides), shared
    // with the D-Bus control service so the Settings GUI can start in sync.
    let shared = Arc::new(Mutex::new(settings.clone()));

    // The settings-window lifecycle lives on its own thread. The D-Bus control
    // service, the shift-super-click handler and `--gui-*` clients all feed it
    // commands over the same channel; it never blocks the wallpaper loop.
    let (gui_tx, gui_rx) = std::sync::mpsc::channel::<GuiCommand>();
    gui_manager::GuiManager::spawn(args.settings_bin(), gui_rx);
    integration::dbus::spawn_service(gui_tx.clone(), shared.clone());
    let tray = integration::tray::spawn_tray(gui_tx.clone(), settings.show_taskbar_icon);

    // Try the wgpu renderer; fall back to the CPU/shm path if unavailable.
    let gpu = match GpuRenderer::new(&connection) {
        Ok(gpu) => Some(gpu),
        Err(e) => {
            eprintln!("warning: wgpu renderer unavailable, using CPU rendering: {e}");
            None
        }
    };

    // Display/system sleep monitoring: signals from dms (`ActiveChanged`) and
    // logind (`PrepareForSleep`) are delivered to the main loop via an eventfd.
    let (power_tx, power_rx) = std::sync::mpsc::channel::<bool>();
    let power_fd = make_eventfd();
    if let Some(fd) = &power_fd {
        use std::os::unix::io::AsRawFd;
        integration::power::spawn_power_monitor(power_tx, fd.as_raw_fd());
    }

    let mut app = App::new(
        registry_state,
        compositor_state,
        shm_state,
        output_state,
        layer_shell,
        pool,
        seat_state,
        qh.clone(),
        settings,
        shared,
        gui_tx,
        tray,
        gpu,
    )?;

    // Initial roundtrip so outputs/layer surfaces are created before we enter
    // the steady-state loop.
    event_queue.roundtrip(&mut app)?;

    let mut rotation_timer = make_timerfd(app.rotation_rate(), app.rotation_type());
    let mut resorption_timer = make_timerfd(app.resorption_rate(), app.resorption_type());
    let mut mutation_timer = make_timerfd(app.mutation_rate(), app.mutation_type());
    let mut wave_timer = if app.wave_active() {
        make_timerfd(WAVE_FPS, ScheduleType::Continuous)
    } else {
        None
    };
    let config_timer = make_poll_timerfd(CONFIG_POLL_PERIOD);

    loop {
        event_queue.dispatch_pending(&mut app)?;
        event_queue.flush()?;
        app.expire_pending_click();

        if app.take_timers_dirty() {
            if app.is_asleep() {
                rotation_timer = None;
                resorption_timer = None;
                mutation_timer = None;
                wave_timer = None;
            } else {
                rotation_timer = make_timerfd(app.rotation_rate(), app.rotation_type());
                resorption_timer = make_timerfd(app.resorption_rate(), app.resorption_type());
                mutation_timer = make_timerfd(app.mutation_rate(), app.mutation_type());
                wave_timer = if app.wave_active() {
                    make_timerfd(WAVE_FPS, ScheduleType::Continuous)
                } else {
                    None
                };
            }
        }

        let Some(read_guard) = event_queue.prepare_read() else {
            continue;
        };

        let wl_fd = read_guard.connection_fd();
        let mut pollfds: Vec<libc::pollfd> = Vec::new();
        let mut roles: Vec<Role> = Vec::new();
        let mut push = |fd: i32, role: Role| {
            pollfds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
            roles.push(role);
        };
        push(wl_fd.as_raw_fd(), Role::Wl);
        if let Some(t) = &rotation_timer {
            push(t.as_raw_fd(), Role::Rotation);
        }
        if let Some(t) = &resorption_timer {
            push(t.as_raw_fd(), Role::Resorption);
        }
        if let Some(t) = &mutation_timer {
            push(t.as_raw_fd(), Role::Mutation);
        }
        if let Some(t) = &wave_timer {
            push(t.as_raw_fd(), Role::Wave);
        }
        if let Some(t) = &config_timer {
            push(t.as_raw_fd(), Role::Config);
        }
        if let Some(fd) = app.dms_fd() {
            push(fd, Role::Dms);
        }
        if let Some(fd) = &power_fd {
            use std::os::unix::io::AsRawFd;
            push(fd.as_raw_fd(), Role::Power);
        }

        // A pending background click is waiting for the focus-induced
        // modifier state: poll briefly so it can be expired if none arrives.
        let poll_timeout = if app.has_pending_click() { 50 } else { -1 };
        let poll_rc =
            unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as _, poll_timeout) };
        if poll_rc < 0 {
            let err = std::io::Error::last_os_error();
            drop(read_guard);
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err.into());
        }

        let wl_revents = pollfds[0].revents;
        if wl_revents != 0 {
            match read_guard.read() {
                Ok(_) => {
                    event_queue.dispatch_pending(&mut app)?;
                }
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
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
            drop(read_guard);
        }

        for (i, role) in roles.iter().enumerate() {
            if pollfds[i].revents & libc::POLLIN == 0 {
                continue;
            }
            match role {
                Role::Wl => {}
                Role::Rotation => {
                    if let Some(t) = &rotation_timer {
                        let exp = drain_timerfd(t);
                        if exp > 0 {
                            let n = match app.rotation_type() {
                                ScheduleType::Batch => app.rotation_rate(),
                                ScheduleType::Continuous => {
                                    (exp as usize).min(app.rotation_rate().max(1)).min(MAX_ANIMATION_RATE)
                                }
                            };
                            app.tick(n);
                        }
                    }
                }
                Role::Resorption => {
                    if let Some(t) = &resorption_timer {
                        let exp = drain_timerfd(t);
                        if exp > 0 {
                            let n = match app.resorption_type() {
                                ScheduleType::Batch => app.resorption_rate(),
                                ScheduleType::Continuous => {
                                    (exp as usize).min(app.resorption_rate().max(1)).min(MAX_ANIMATION_RATE)
                                }
                            };
                            app.tick_resorptions(n);
                        }
                    }
                }
                Role::Mutation => {
                    if let Some(t) = &mutation_timer {
                        let exp = drain_timerfd(t);
                        if exp > 0 {
                            let n = match app.mutation_type() {
                                ScheduleType::Batch => app.mutation_rate(),
                                ScheduleType::Continuous => {
                                    (exp as usize).min(app.mutation_rate().max(1)).min(MAX_ANIMATION_RATE)
                                }
                            };
                            app.tick_mutations(n);
                        }
                    }
                }
                Role::Wave => {
                    if let Some(t) = &wave_timer {
                        if drain_timerfd(t) > 0 {
                            app.tick_wave();
                        }
                    }
                }
                Role::Config => {
                    if let Some(t) = &config_timer {
                        drain_timerfd(t);
                    }
                    app.check_config_changed();
                    app.retry_stalled_frames();
                }
                Role::Dms => app.poll_dms(),
                Role::Power => {
                    if let Some(fd) = &power_fd {
                        drain_eventfd(fd);
                    }
                    let mut state = None;
                    while let Ok(asleep) = power_rx.try_recv() {
                        state = Some(asleep);
                    }
                    if let Some(asleep) = state {
                        app.set_asleep(asleep);
                    }
                }
            }
        }

        // Present at most one frame per surface for all timers that fired in
        // this poll iteration.
        app.flush_redraws();

        if wl_revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            // Compositor hung up; next read will surface BrokenPipe/EOF.
        }
    }

    Ok(())
}
