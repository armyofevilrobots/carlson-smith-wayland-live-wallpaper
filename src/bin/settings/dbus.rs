//! D-Bus service owned by the Settings GUI process.
//!
//! While the Settings window is open, its process owns
//! `org.carlsonsmith.Wallpaper.Settings` and exposes a single `Close` method.
//! The wallpaper daemon uses that to close the window (`--gui-hide`, toggling).
//! The close is graceful: it asks the winit event loop to close the viewport,
//! so eframe can exit normally.
//!
//! The name is claimed before the window is created ([`claim_instance`]) so a
//! second launch exits without opening a window.

use eframe::egui;
use zbus::blocking::fdo::DBusProxy;

use carlson_wallpaper::settings::Settings;

pub const GUI_BUS_NAME: &str = "org.carlsonsmith.Wallpaper.Settings";
pub const GUI_OBJECT_PATH: &str = "/org/carlsonsmith/Wallpaper/Settings";

/// The wallpaper daemon's control service (see the daemon's `dbus` module).
const DAEMON_BUS_NAME: &str = "org.carlsonsmith.Wallpaper";
const DAEMON_OBJECT_PATH: &str = "/org/carlsonsmith/Wallpaper";
const DAEMON_INTERFACE: &str = "org.carlsonsmith.Wallpaper.Control";

struct CloseInterface {
    ctx: egui::Context,
}

#[zbus::interface(name = "org.carlsonsmith.Wallpaper.Settings")]
impl CloseInterface {
    /// Close the Settings window (the process then exits).
    fn close(&self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Result of claiming the single-instance D-Bus name.
pub enum ClaimResult {
    /// This process owns the Settings bus name.
    Owner(zbus::blocking::Connection),
    /// Another Settings window already owns the name.
    AlreadyRunning,
    /// The session bus is unavailable; the window can still run, but the
    /// daemon cannot control it over D-Bus.
    Unavailable(String),
}

/// Claim the single-instance D-Bus name before the window is created, so a
/// second launch exits without opening a window and the daemon's
/// `gui_running()` check sees us as soon as we start.
pub fn claim_instance() -> ClaimResult {
    let conn = match zbus::blocking::Connection::session() {
        Ok(conn) => conn,
        Err(e) => return ClaimResult::Unavailable(e.to_string()),
    };
    match conn.request_name_with_flags(
        GUI_BUS_NAME,
        zbus::fdo::RequestNameFlags::DoNotQueue.into(),
    ) {
        Ok(_) => ClaimResult::Owner(conn),
        Err(zbus::Error::NameTaken) => ClaimResult::AlreadyRunning,
        Err(e) => ClaimResult::Unavailable(e.to_string()),
    }
}

/// Fetch the wallpaper daemon's effective settings (config file + its CLI
/// overrides) so the window starts with the same values it is editing.
/// Returns `None` if the daemon isn't running.
pub fn fetch_daemon_config() -> Option<Settings> {
    let conn = zbus::blocking::Connection::session().ok()?;
    if !owns_bus(&conn, DAEMON_BUS_NAME) {
        return None;
    }
    let proxy =
        zbus::blocking::Proxy::new(&conn, DAEMON_BUS_NAME, DAEMON_OBJECT_PATH, DAEMON_INTERFACE)
            .ok()?;
    let reply = proxy.call_method("GetEffectiveConfig", &()).ok()?;
    let body: String = reply.body().deserialize().ok()?;
    Settings::from_toml_str(&body)
        .inspect_err(|e| eprintln!("warning: could not parse daemon config: {e}"))
        .ok()
}

fn owns_bus(conn: &zbus::blocking::Connection, name: &str) -> bool {
    DBusProxy::new(conn).ok().and_then(|dbus| {
        zbus::names::WellKnownName::try_from(name)
            .ok()
            .and_then(|n| dbus.name_has_owner(n.into()).ok())
    }) == Some(true)
}

/// Serve the `Close` method on the connection that already owns the Settings
/// bus name (see [`claim_instance`]) for the lifetime of the process.
pub fn spawn_service(conn: zbus::blocking::Connection, ctx: egui::Context) {
    std::thread::spawn(move || {
        let result = (|| -> zbus::Result<()> {
            conn.object_server()
                .at(GUI_OBJECT_PATH, CloseInterface { ctx })?;
            // Keep the connection (and its internal executor) alive forever.
            loop {
                std::thread::park();
            }
        })();
        if let Err(e) = result {
            eprintln!("warning: settings window D-Bus service unavailable: {e}");
        }
    });
}
