//! D-Bus control of the Settings GUI.
//!
//! A running wallpaper instance owns a session-bus name and exposes `Show`,
//! `Hide` and `Toggle` methods. A second invocation started with `--gui-show`
//! or `--gui-hide` acts as a client, calls the method, and exits without
//! initializing any graphical code.

use std::os::unix::io::RawFd;
use std::sync::mpsc::Sender;

pub const BUS_NAME: &str = "org.carlsonsmith.Wallpaper";
pub const OBJECT_PATH: &str = "/org/carlsonsmith/Wallpaper";
pub const INTERFACE: &str = "org.carlsonsmith.Wallpaper.GUI";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuiCommand {
    Show,
    Hide,
    Toggle,
}

/// The D-Bus interface implementation. Method bodies run on the connection's
/// internal executor thread, so they only do non-blocking work: push a command
/// onto a channel and poke an eventfd to wake the main loop.
struct GuiInterface {
    tx: Sender<GuiCommand>,
    wake_fd: RawFd,
}

impl GuiInterface {
    fn send(&self, cmd: GuiCommand) {
        let _ = self.tx.send(cmd);
        let val: u64 = 1;
        unsafe {
            libc::write(
                self.wake_fd,
                &val as *const u64 as *const libc::c_void,
                std::mem::size_of::<u64>(),
            );
        }
    }
}

#[zbus::interface(name = "org.carlsonsmith.Wallpaper.GUI")]
impl GuiInterface {
    /// Show the Settings GUI.
    fn show(&self) {
        self.send(GuiCommand::Show);
    }

    /// Hide the Settings GUI.
    fn hide(&self) {
        self.send(GuiCommand::Hide);
    }

    /// Toggle the Settings GUI.
    fn toggle(&self) {
        self.send(GuiCommand::Toggle);
    }
}

/// Spawn the D-Bus service on a background thread. The main loop is woken via
/// `wake_fd` whenever a command arrives; commands are read from the channel
/// paired with `tx`.
pub fn spawn_service(tx: Sender<GuiCommand>, wake_fd: RawFd) {
    std::thread::spawn(move || {
        let result = (|| -> zbus::Result<()> {
            let conn = zbus::blocking::Connection::session()?;
            conn.request_name(BUS_NAME)?;
            conn.object_server()
                .at(OBJECT_PATH, GuiInterface { tx, wake_fd })?;
            // Keep the connection (and its internal executor) alive forever so
            // incoming method calls keep being dispatched.
            loop {
                std::thread::park();
            }
        })();
        if let Err(e) = result {
            eprintln!("warning: D-Bus GUI service unavailable: {e}");
        }
    });
}

/// Client side: ask the running instance to show/hide/toggle the GUI.
/// Returns an error if no running instance owns the bus name.
pub fn send_client(cmd: GuiCommand) -> Result<(), Box<dyn std::error::Error>> {
    let conn = zbus::blocking::Connection::session()?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
    let name: zbus::names::WellKnownName = BUS_NAME.try_into()?;
    if !dbus.name_has_owner(name.into())? {
        return Err(format!(
            "no running instance of the wallpaper owns {BUS_NAME}; start it first"
        )
        .into());
    }

    let proxy = zbus::blocking::Proxy::new(&conn, BUS_NAME, OBJECT_PATH, INTERFACE)?;
    let method = match cmd {
        GuiCommand::Show => "Show",
        GuiCommand::Hide => "Hide",
        GuiCommand::Toggle => "Toggle",
    };
    proxy.call_method(method, &())?;
    Ok(())
}
