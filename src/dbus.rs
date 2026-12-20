//! Daemon-side D-Bus control service.
//!
//! A running wallpaper instance owns `org.carlsonsmith.Wallpaper` and exposes
//! `Show` / `Hide` / `Toggle`. A second invocation started with `--gui-show` or
//! `--gui-hide` acts as a client, calls the method, and exits without
//! initializing any graphical code.
//!
//! The methods only push commands onto a channel; the actual settings-window
//! lifecycle lives in [`crate::gui_manager`], which may block freely (D-Bus
//! lookups, process spawning) without stalling the wallpaper loop.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub use crate::gui_manager::GuiCommand;
use carlson_wallpaper::settings::Settings;

pub const DAEMON_BUS_NAME: &str = "org.carlsonsmith.Wallpaper";
pub const DAEMON_OBJECT_PATH: &str = "/org/carlsonsmith/Wallpaper";
pub const DAEMON_INTERFACE: &str = "org.carlsonsmith.Wallpaper.Control";

pub use {
    DAEMON_BUS_NAME as BUS_NAME, DAEMON_INTERFACE as INTERFACE, DAEMON_OBJECT_PATH as OBJECT_PATH,
};

struct ControlInterface {
    tx: Sender<GuiCommand>,
    shared: Arc<Mutex<Settings>>,
}

impl ControlInterface {
    fn send(&self, cmd: GuiCommand) {
        let _ = self.tx.send(cmd);
    }
}

#[zbus::interface(name = "org.carlsonsmith.Wallpaper.Control")]
impl ControlInterface {
    /// Show the Settings window.
    fn show(&self) {
        self.send(GuiCommand::Show);
    }

    /// Hide (close) the Settings window.
    fn hide(&self) {
        self.send(GuiCommand::Hide);
    }

    /// Toggle the Settings window.
    fn toggle(&self) {
        self.send(GuiCommand::Toggle);
    }

    /// The daemon's effective settings (config file + CLI overrides) as TOML,
    /// so the Settings GUI can start with the same values it is editing.
    fn get_effective_config(&self) -> String {
        self.shared
            .lock()
            .unwrap()
            .to_toml_string()
            .unwrap_or_default()
    }
}

/// Spawn the D-Bus control service on a background thread. Commands are read
/// from the channel paired with `tx`.
pub fn spawn_service(tx: Sender<GuiCommand>, shared: Arc<Mutex<Settings>>) {
    std::thread::spawn(move || {
        let result = (|| -> zbus::Result<()> {
            let conn = zbus::blocking::Connection::session()?;
            conn.request_name(BUS_NAME)?;
            conn.object_server()
                .at(OBJECT_PATH, ControlInterface { tx, shared })?;
            // Keep the connection (and its internal executor) alive forever so
            // incoming method calls keep being dispatched.
            loop {
                std::thread::park();
            }
        })();
        if let Err(e) = result {
            eprintln!("warning: D-Bus control service unavailable: {e}");
        }
    });
}

/// Client side: ask the running instance to show/hide/toggle the Settings
/// window. Returns an error if no running instance owns the bus name.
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
