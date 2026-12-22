//! Watch D-Bus for display/system sleep so the wallpaper can release its
//! surfaces while the screens are off.
//!
//! Subscribed signals (either `true` means "asleep"):
//! * `org.gnome.ScreenSaver.ActiveChanged(bool)` on the session bus (dms) —
//!   the display is blanked/locked.
//! * `org.freedesktop.login1.Manager.PrepareForSleep(bool)` on the system bus
//!   (logind) — the system is about to suspend / has resumed.
//!
//! The initial screen-saver state is queried at startup. Signal handling
//! pushes the state onto a channel and pokes an eventfd so the main loop can
//! react without polling.

use std::os::unix::io::RawFd;
use std::sync::mpsc::Sender;

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::MatchRule;

const SESSION_NAME: &str = "org.gnome.ScreenSaver";
const SESSION_PATH: &str = "/org/gnome/ScreenSaver";
const SESSION_INTERFACE: &str = "org.gnome.ScreenSaver";

const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_INTERFACE: &str = "org.freedesktop.login1.Manager";

/// Push a state onto the channel and wake the main loop.
fn send(tx: &Sender<bool>, wake_fd: RawFd, asleep: bool) {
    let _ = tx.send(asleep);
    let val: u64 = 1;
    unsafe {
        libc::write(wake_fd, &val as *const u64 as *const libc::c_void, std::mem::size_of::<u64>());
    }
}

/// Spawn the session-bus (screen saver) and system-bus (logind) watchers.
pub fn spawn_power_monitor(tx: Sender<bool>, wake_fd: RawFd) {
    // Session bus: dms's org.gnome.ScreenSaver.ActiveChanged + initial state.
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let result = (|| -> zbus::Result<()> {
                let conn = Connection::session()?;
                let proxy = zbus::blocking::Proxy::new(
                    &conn, SESSION_NAME, SESSION_PATH, SESSION_INTERFACE,
                )?;
                if let Ok(reply) = proxy.call_method("GetActive", &()) {
                    let reply = reply.body();
                    if let Ok(active) = reply.deserialize::<bool>() {
                        send(&tx, wake_fd, active);
                    }
                }
                let rule = MatchRule::builder()
                    .msg_type(Type::Signal)
                    .interface(SESSION_INTERFACE)?
                    .path(SESSION_PATH)?
                    .member("ActiveChanged")?
                    .build();
                let mut iter = MessageIterator::for_match_rule(rule, &conn, None)?;
                for msg in iter.by_ref() {
                    let msg = msg?;
                    let active: bool = msg.body().deserialize()?;
                    send(&tx, wake_fd, active);
                }
                Ok(())
            })();
            if let Err(e) = result {
                eprintln!("warning: screen-saver power monitor unavailable: {e}");
            }
        });
    }

    // System bus: logind PrepareForSleep.
    std::thread::spawn(move || {
        let result = (|| -> zbus::Result<()> {
            let conn = Connection::system()?;
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .interface(LOGIN1_INTERFACE)?
                .path(LOGIN1_PATH)?
                .member("PrepareForSleep")?
                .build();
            let mut iter = MessageIterator::for_match_rule(rule, &conn, None)?;
            for msg in iter.by_ref() {
                let msg = msg?;
                let about_to_sleep: bool = msg.body().deserialize()?;
                send(&tx, wake_fd, about_to_sleep);
            }
            Ok(())
        })();
        if let Err(e) = result {
            eprintln!("warning: logind power monitor unavailable: {e}");
        }
    });
}
