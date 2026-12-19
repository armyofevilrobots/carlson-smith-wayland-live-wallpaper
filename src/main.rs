//! A Wayland background daemon: paints a multi-scale Truchet pattern
//! (Carlson-style tiles) on the `zwlr_layer_shell_v1` Background layer of
//! every output. Optionally animates by rotating/mutating random tiles over
//! time, and exposes a Settings GUI (egui) on the Bottom layer.
//!
//! The GUI is shown by shift-super-clicking the desktop, or via D-Bus
//! (`--gui-show` / `--gui-hide` from a second invocation). Settings persist to
//! `~/.config/carlson-smith-wayland-live-wallpaper/config.toml`.

use clap::{CommandFactory, FromArgMatches};
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    seat::SeatState,
    shell::wlr_layer::LayerShell,
    shm::{slot::SlotPool, Shm},
};
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};
use wayland_client::{globals::registry_queue_init, Connection};

mod app;
mod args;
mod config;
mod dbus;
mod gui;
mod png;
mod timerfd;
mod truchet;

use app::App;
use args::Args;
use config::Settings;
use dbus::GuiCommand;
use timerfd::{drain_timerfd, make_timerfd};

/// Initial size of the shm slot pool; it grows on demand.
const POOL_SIZE: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Wl,
    Rotation,
    Mutation,
    Gui,
    Dbus,
}

fn make_eventfd() -> Option<OwnedFd> {
    unsafe {
        let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
        if fd < 0 {
            eprintln!("eventfd failed: {}", std::io::Error::last_os_error());
            return None;
        }
        Some(OwnedFd::from_raw_fd(fd))
    }
}

fn drain_eventfd(fd: &OwnedFd) {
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
        let cmd = if args.gui_show { GuiCommand::Show } else { GuiCommand::Hide };
        if let Err(e) = dbus::send_client(cmd) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Config file provides defaults; explicit CLI args override them.
    let mut settings = Settings::load();
    settings.apply_cli(&args, &matches);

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
    )?;

    // D-Bus service: a background thread wakes us via an eventfd.
    let (tx, rx) = std::sync::mpsc::channel::<GuiCommand>();
    let wake_fd = make_eventfd();
    if let Some(fd) = &wake_fd {
        dbus::spawn_service(tx, fd.as_raw_fd());
    }

    // Initial roundtrip so outputs/layer surfaces are created before we enter
    // the steady-state loop.
    event_queue.roundtrip(&mut app)?;

    let mut rotation_timer = make_timerfd(app.rotation_rate(), app.rotation_type());
    let mut mutation_timer = make_timerfd(app.mutation_rate(), app.mutation_type());

    loop {
        event_queue.dispatch_pending(&mut app)?;
        event_queue.flush()?;

        if app.take_timers_dirty() {
            rotation_timer = make_timerfd(app.rotation_rate(), app.rotation_type());
            mutation_timer = make_timerfd(app.mutation_rate(), app.mutation_type());
        }

        let Some(read_guard) = event_queue.prepare_read() else {
            continue;
        };

        let wl_fd = read_guard.connection_fd();
        let mut pollfds: Vec<libc::pollfd> = Vec::new();
        let mut roles: Vec<Role> = Vec::new();
        let mut push = |fd: i32, role: Role| {
            pollfds.push(libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
            roles.push(role);
        };
        push(wl_fd.as_raw_fd(), Role::Wl);
        if let Some(t) = &rotation_timer {
            push(t.as_raw_fd(), Role::Rotation);
        }
        if let Some(t) = &mutation_timer {
            push(t.as_raw_fd(), Role::Mutation);
        }
        if let Some(fd) = app.gui_timer_fd() {
            push(fd, Role::Gui);
        }
        if let Some(fd) = &wake_fd {
            push(fd.as_raw_fd(), Role::Dbus);
        }

        let poll_rc = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as _, -1) };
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
                                app::ScheduleTypeArg::Batch => app.rotation_rate(),
                                app::ScheduleTypeArg::Continuous => {
                                    (exp as usize).min(app.rotation_rate().max(1)).min(1000)
                                }
                            };
                            app.tick(n);
                        }
                    }
                }
                Role::Mutation => {
                    if let Some(t) = &mutation_timer {
                        let exp = drain_timerfd(t);
                        if exp > 0 {
                            let n = match app.mutation_type() {
                                app::ScheduleTypeArg::Batch => app.mutation_rate(),
                                app::ScheduleTypeArg::Continuous => {
                                    (exp as usize).min(app.mutation_rate().max(1)).min(1000)
                                }
                            };
                            app.tick_mutations(n);
                        }
                    }
                }
                Role::Gui => {
                    app.gui_timer_fired();
                }
                Role::Dbus => {
                    if let Some(fd) = &wake_fd {
                        drain_eventfd(fd);
                    }
                    while let Ok(cmd) = rx.try_recv() {
                        app.handle_gui_command(cmd);
                    }
                }
            }
        }

        if wl_revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            // Compositor hung up; next read will surface BrokenPipe/EOF.
        }
    }

    app.save_settings();
    Ok(())
}
