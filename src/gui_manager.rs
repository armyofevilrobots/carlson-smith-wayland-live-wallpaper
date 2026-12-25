//! Lifecycle manager for the Settings GUI process.
//!
//! The wallpaper daemon and the Settings window are independent processes.
//! This thread is the daemon's only link to the GUI: it spawns the GUI binary
//! on demand and asks it to close (over its own D-Bus name). It never touches
//! the pattern, and nothing in the wallpaper loop blocks on it.
//!
//! The GUI binary is located next to the daemon binary (`--settings-bin` to
//! override) and must be installed together with the daemon.

use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use zbus::blocking::fdo::DBusProxy;

/// The D-Bus name the Settings GUI process owns while it is running.
pub const GUI_BUS_NAME: &str = "org.carlsonsmith.Wallpaper.Settings";
const GUI_OBJECT_PATH: &str = "/org/carlsonsmith/Wallpaper/Settings";
const GUI_INTERFACE: &str = "org.carlsonsmith.Wallpaper.Settings";

/// How long to wait for a freshly spawned GUI to own its D-Bus name.
const GUI_START_TIMEOUT: Duration = Duration::from_secs(2);

/// How long to wait for a closing GUI to release its D-Bus name.
const GUI_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuiCommand {
    Show,
    Hide,
    Toggle,
}

pub struct GuiManager {
    settings_bin: PathBuf,
    rx: Receiver<GuiCommand>,
    children: Vec<Child>,
}

impl GuiManager {
    pub fn spawn(settings_bin: PathBuf, rx: Receiver<GuiCommand>) {
        std::thread::spawn(move || {
            let mut manager = Self {
                settings_bin,
                rx,
                children: Vec::new(),
            };
            manager.run();
        });
    }

    fn run(&mut self) {
        loop {
            // Block until a command arrives; reap finished children meanwhile
            // (spawned GUI processes exit when their window closes, and would
            // otherwise linger as zombies in this daemon).
            match self.rx.recv_timeout(Duration::from_secs(1)) {
                Ok(cmd) => {
                    self.reap();
                    if let Err(e) = self.handle(cmd) {
                        eprintln!("settings window: {e}");
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => self.reap(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn handle(&mut self, cmd: GuiCommand) -> Result<(), String> {
        match cmd {
            // Show is idempotent: an open window is kept as it is. Closing and
            // respawning it here made a repeated (or stale-modifier) click look
            // like the window closed and a new one immediately launched.
            GuiCommand::Show => {
                if self.gui_running()? {
                    return Ok(());
                }
                self.spawn_gui()
            }
            GuiCommand::Hide => self.close_if_running(),
            GuiCommand::Toggle => {
                if self.gui_running()? {
                    self.close_if_running()
                } else {
                    self.spawn_gui()
                }
            }
        }
    }

    /// Close the Settings window if it is running, waiting for it to exit.
    fn close_if_running(&self) -> Result<(), String> {
        if self.gui_running()? {
            self.close_gui()?;
            self.wait_until_closed()?;
        }
        Ok(())
    }

    /// Whether a Settings GUI process currently owns its D-Bus name.
    fn gui_running(&self) -> Result<bool, String> {
        let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
        let dbus = DBusProxy::new(&conn).map_err(|e| e.to_string())?;
        let name = zbus::names::WellKnownName::try_from(GUI_BUS_NAME).map_err(|e| e.to_string())?;
        dbus.name_has_owner(name.into()).map_err(|e| e.to_string())
    }

    /// Ask the running GUI process to close (it exits, releasing its name).
    fn close_gui(&self) -> Result<(), String> {
        let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
        let proxy = zbus::blocking::Proxy::new(&conn, GUI_BUS_NAME, GUI_OBJECT_PATH, GUI_INTERFACE)
            .map_err(|e| e.to_string())?;
        proxy
            .call_method("Close", &())
            .map(|_reply| ())
            .map_err(|e| e.to_string())
    }

    /// Wait (bounded) for the GUI's D-Bus name to be released, so a freshly
    /// spawned process can claim it.
    fn wait_until_closed(&self) -> Result<(), String> {
        let deadline = Instant::now() + GUI_CLOSE_TIMEOUT;
        while Instant::now() < deadline {
            if !self.gui_running()? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("timed out waiting for the settings window to close".into())
    }

    /// Spawn the GUI and wait (bounded) for it to claim its D-Bus name, so a
    /// command that arrives while it is starting sees the correct state instead
    /// of spawning a second window.
    fn spawn_gui(&mut self) -> Result<(), String> {
        if self.gui_running()? {
            return Ok(());
        }
        let mut child = std::process::Command::new(&self.settings_bin)
            .spawn()
            .map_err(|e| format!("could not spawn {}: {e}", self.settings_bin.display()))?;
        let deadline = Instant::now() + GUI_START_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    // Exited during startup (e.g. another instance owns the
                    // name); try_wait already reaped it.
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(format!("settings window exited during startup: {status}"))
                    };
                }
                Ok(None) => {}
                Err(e) => {
                    self.children.push(child);
                    return Err(format!("could not check settings window: {e}"));
                }
            }
            match self.gui_running() {
                Ok(true) => {
                    self.children.push(child);
                    return Ok(());
                }
                Ok(false) => {}
                Err(e) => {
                    self.children.push(child);
                    return Err(e);
                }
            }
            if Instant::now() >= deadline {
                self.children.push(child);
                return Err("timed out waiting for the settings window to start".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Reap exited GUI processes so they don't linger as zombies.
    fn reap(&mut self) {
        self.children.retain_mut(|child| match child.try_wait() {
            Ok(None) => true,
            Ok(Some(_)) => false,
            Err(_) => false,
        });
    }
}
