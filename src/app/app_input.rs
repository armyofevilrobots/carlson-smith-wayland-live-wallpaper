//! Background-click shortcut glue for [`App`].

use std::time::Instant;

use crate::app::App;
use crate::integration::dbus::GuiCommand;

impl App {
    /// Whether a background click is waiting for the focus-induced modifier
    /// state (the main loop then polls with a short timeout to expire it).
    pub fn has_pending_click(&self) -> bool {
        self.click.has_pending()
    }

    /// Drop a pending click that waited too long for a modifier update.
    pub fn expire_pending_click(&mut self) {
        self.click.expire(Instant::now());
    }

    /// Send the command that opens the Settings window, if the
    /// `show_settings_on_bg_click` setting allows it.
    pub(super) fn trigger_settings_shortcut(&mut self) {
        if !self.settings.show_settings_on_bg_click {
            if crate::app::debug_input() {
                eprintln!("input: shift+super+click ignored (show-settings-on-bg-click is false)");
            }
            return;
        }
        if crate::app::debug_input() {
            eprintln!("input: shift+super+click -> show settings");
        }
        let _ = self.gui_tx.send(GuiCommand::Show);
    }
}
