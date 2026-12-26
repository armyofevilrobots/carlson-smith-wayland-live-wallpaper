//! System tray icon (StatusNotifierItem) for the wallpaper daemon.
//!
//! The daemon publishes a StatusNotifierItem on the session bus using the
//! same application icon as the desktop entries. Clicking the icon calls
//! `Activate`, which sends `GuiCommand::Toggle` to open the Settings window
//! (or close it when it is already open).
//!
//! Protocol: <https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem/>

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::Connection;
use zbus::fdo::{NameOwnerChanged, RequestNameFlags};
use zbus::interface;

use crate::gui_manager::GuiCommand;

/// Well-known bus name owned by the tray connection.
pub const TRAY_BUS_NAME: &str = "org.carlsonsmith.Wallpaper.Tray";
/// Object path of the StatusNotifierItem.
pub const TRAY_OBJECT_PATH: &str = "/StatusNotifierItem";
/// Theme icon name, installed by `make install` (hicolor `apps`).
pub const TRAY_ICON_NAME: &str = "csw-wallpaper-settings";

const WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_OBJECT_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_INTERFACE: &str = "org.kde.StatusNotifierWatcher";

/// The generated settings icon, in ARGB32 network byte order, as required by
/// the SNI `IconPixmap` property. Embedded so the tray icon works even if the
/// icon theme has not been refreshed.
fn icon_pixmaps() -> Vec<(i32, i32, Vec<u8>)> {
    const PNGS: &[&[u8]] = &[
        include_bytes!("../../media/icons/csw-wallpaper-settings-32.png"),
        include_bytes!("../../media/icons/csw-wallpaper-settings-64.png"),
        include_bytes!("../../media/icons/csw-wallpaper-settings-128.png"),
        include_bytes!("../../media/icons/csw-wallpaper-settings.png"),
    ];
    PNGS.iter()
        .filter_map(|bytes| {
            let img = image::load_from_memory(bytes).ok()?.to_rgba8();
            let (w, h) = img.dimensions();
            let mut argb = Vec::with_capacity((w * h * 4) as usize);
            for px in img.pixels() {
                argb.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
            }
            Some((w as i32, h as i32, argb))
        })
        .collect()
}

struct TrayItem {
    tx: Sender<GuiCommand>,
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl TrayItem {
    #[zbus(property)]
    fn category(&self) -> String {
        "ApplicationStatus".into()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "carlson-smith-wayland-live-wallpaper".into()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        "CSW-wallpaper".into()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "Active".into()
    }

    #[zbus(property)]
    fn window_id(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        TRAY_ICON_NAME.into()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        icon_pixmaps()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> zbus::zvariant::OwnedObjectPath {
        "/NO_DBUSMENU"
            .try_into()
            .expect("valid object path literal")
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) {
        (
            TRAY_ICON_NAME.into(),
            Vec::new(),
            "CSW-wallpaper".into(),
            "Carlson-Smith animated wallpaper (click to open or close Settings)".into(),
        )
    }

    /// Left click: toggle the Settings window (open it, or close it when it
    /// is already open).
    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.tx.send(GuiCommand::Toggle);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn provide_xdg_activation_token(&self, _token: String) {}

    fn scroll(&self, _delta: i32, _orientation: String) {}

    #[zbus(signal)]
    async fn new_title(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_attention_icon(
        emitter: &zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_overlay_icon(
        emitter: &zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(
        emitter: &zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Handle used by the daemon to show or hide the tray icon at runtime
/// (the `show_taskbar_icon` setting).
#[derive(Clone)]
pub struct TrayHandle {
    tx: Sender<bool>,
}

impl TrayHandle {
    /// Show or hide the tray icon.
    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(enabled);
    }
}

/// Spawn the tray icon on a background thread. `enabled` is the initial
/// `show_taskbar_icon` value. Failures only disable the icon (logged as a
/// warning); the wallpaper keeps running.
pub fn spawn_tray(gui_tx: Sender<GuiCommand>, enabled: bool) -> TrayHandle {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Err(e) = run(gui_tx, rx, enabled) {
            eprintln!("warning: system tray icon unavailable: {e}");
        }
    });
    TrayHandle { tx }
}

fn run(
    gui_tx: Sender<GuiCommand>,
    rx: Receiver<bool>,
    initial_enabled: bool,
) -> Result<(), String> {
    let conn = Connection::session().map_err(|e| e.to_string())?;
    conn.object_server()
        .at(TRAY_OBJECT_PATH, TrayItem { tx: gui_tx })
        .map_err(|e| e.to_string())?;

    let enabled = Arc::new(AtomicBool::new(initial_enabled));
    let mut current = initial_enabled;
    if current {
        enable(&conn)?;
    }

    // Re-register whenever the StatusNotifierWatcher appears or restarts
    // (e.g. the desktop shell reloads).
    {
        let conn = conn.clone();
        let enabled = enabled.clone();
        std::thread::spawn(move || watch_watcher(conn, enabled));
    }

    // Apply show/hide changes from the daemon; the `show_taskbar_icon`
    // setting can be toggled in the Settings GUI at runtime.
    while let Ok(want) = rx.recv() {
        if want == current {
            continue;
        }
        current = want;
        enabled.store(want, Ordering::SeqCst);
        let result = if want { enable(&conn) } else { disable(&conn) };
        if let Err(e) = result {
            eprintln!(
                "warning: could not {} the tray icon: {e}",
                if want { "show" } else { "hide" }
            );
        }
    }
    // Keep the connection (and its object server) alive so Activate keeps
    // working even if the command channel is gone.
    loop {
        std::thread::park();
    }
}

/// Watch for the StatusNotifierWatcher appearing/restarting and re-register
/// the tray item while it is enabled.
fn watch_watcher(conn: Connection, enabled: Arc<AtomicBool>) {
    let result = (|| -> Result<(), String> {
        let dbus = DBusProxy::new(&conn).map_err(|e| e.to_string())?;
        let signals = dbus
            .receive_name_owner_changed()
            .map_err(|e| e.to_string())?;
        for msg in signals {
            let Some(signal) = NameOwnerChanged::from_message(msg) else {
                continue;
            };
            let Ok(args) = signal.args() else {
                continue;
            };
            if args.name().as_str() == WATCHER_BUS_NAME
                && args.new_owner().is_some()
                && enabled.load(Ordering::SeqCst)
            {
                let _ = register(&conn);
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("warning: system tray watcher unavailable: {e}");
    }
}

/// Claim the tray bus name and ask the watcher to publish the item.
fn enable(conn: &Connection) -> Result<(), String> {
    conn.request_name_with_flags(TRAY_BUS_NAME, RequestNameFlags::DoNotQueue.into())
        .map_err(|e| match e {
            zbus::Error::NameTaken => {
                format!("{TRAY_BUS_NAME} is already owned by another process")
            }
            e => e.to_string(),
        })?;
    // Best effort: if the StatusNotifierWatcher is not running yet, the
    // watcher thread registers when it appears.
    match register(conn) {
        Ok(()) => Ok(()),
        Err(e) if watcher_running(conn) => Err(e),
        Err(_) => Ok(()),
    }
}

/// Release the tray bus name; the host drops the item when the service goes
/// away.
fn disable(conn: &Connection) -> Result<(), String> {
    conn.release_name(TRAY_BUS_NAME)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn watcher_running(conn: &Connection) -> bool {
    let Ok(name) = zbus::names::WellKnownName::try_from(WATCHER_BUS_NAME) else {
        return false;
    };
    DBusProxy::new(conn)
        .ok()
        .and_then(|dbus| dbus.name_has_owner(name.into()).ok())
        .unwrap_or(false)
}

/// Ask the StatusNotifierWatcher to publish our item.
fn register(conn: &Connection) -> Result<(), String> {
    let proxy =
        zbus::blocking::Proxy::new(conn, WATCHER_BUS_NAME, WATCHER_OBJECT_PATH, WATCHER_INTERFACE)
            .map_err(|e| e.to_string())?;
    proxy
        .call_method("RegisterStatusNotifierItem", &(TRAY_BUS_NAME,))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activate_toggles_the_settings_window() {
        let (tx, rx) = std::sync::mpsc::channel();
        let item = TrayItem { tx };
        item.activate(0, 0);
        assert_eq!(rx.try_recv().unwrap(), GuiCommand::Toggle);
    }

    #[test]
    fn icon_pixmaps_are_argb32() {
        let pixmaps = icon_pixmaps();
        assert_eq!(pixmaps.len(), 4);
        for (w, h, data) in &pixmaps {
            assert!(*w > 0 && *h > 0);
            assert_eq!(
                data.len(),
                (*w as usize) * (*h as usize) * 4,
                "{w}x{h} pixmap must have 4 bytes per pixel"
            );
            // The top-left pixel of the icon is the navy background 0xFF22304F,
            // stored as A, R, G, B (network byte order).
            assert_eq!(&data[0..4], &[0xFF, 0x22, 0x30, 0x4F]);
        }
    }
}
