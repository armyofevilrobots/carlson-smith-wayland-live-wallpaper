//! A Wayland background daemon: paints a multi-scale Truchet pattern
//! (Carlson-style tiles) on the `zwlr_layer_shell_v1` Background layer of
//! every output. Optionally animates by rotating random tiles over time.
//!
//! `LayerShellHandler::configure` (re)builds the pattern for the surface
//! size; a 1Hz timer drives `--rotation-rate` random quarter-turns per
//! second, with partial repaints committed back to the same shm buffer.

use clap::Parser;
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    shell::wlr_layer::LayerShell,
    shm::{slot::SlotPool, Shm},
};
use std::os::unix::io::{AsFd, AsRawFd};
use wayland_client::{globals::registry_queue_init, Connection};

mod app;
mod args;
mod png;
mod timerfd;
mod truchet;

use app::{App, ScheduleTypeArg};
use args::Args;
use timerfd::{drain_timerfd, make_timerfd};

/// Initial size of the shm slot pool; it grows on demand.
const POOL_SIZE: usize = 16 * 1024 * 1024;


fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let cfg = args.to_config()?;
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

    let mut app = App::new(
        registry_state,
        compositor_state,
        shm_state,
        output_state,
        layer_shell,
        pool,
        cfg,
        rate,
        rotation_type,
        mutation_rate,
        mutation_type,
    );

    // Initial roundtrip so outputs/layer surfaces are created before we enter
    // the steady-state loop.
    event_queue.roundtrip(&mut app)?;

    let rotation_timer = make_timerfd(app.rotation_rate(), app.rotation_type());
    let mutation_timer = make_timerfd(app.mutation_rate(), app.mutation_type());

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
                    match app.rotation_type() {
                        ScheduleTypeArg::Batch => {
                            app.tick(app.rotation_rate());
                        }
                        ScheduleTypeArg::Continuous => {
                            let n = (expirations as usize).min(app.rotation_rate().max(1)).min(1000);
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
                    match app.mutation_type() {
                        ScheduleTypeArg::Batch => {
                            app.tick_mutations(app.mutation_rate());
                        }
                        ScheduleTypeArg::Continuous => {
                            let n = (expirations as usize).min(app.mutation_rate().max(1)).min(1000);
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
