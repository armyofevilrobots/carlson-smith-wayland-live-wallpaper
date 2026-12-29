//! `PointerHandler` for [`App`]: detects the Shift+Super+left click that opens
//! the Settings window.

use std::time::Instant;

use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use wayland_client::protocol::wl_pointer;
use wayland_client::{Connection, QueueHandle};

use crate::app::{debug_input, App};

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        // Shift-super-left-click on the exposed desktop opens the Settings
        // window (a separate process; see gui_manager).
        for event in events {
            if let PointerEventKind::Press { button, .. } = event.kind {
                if button == 0x110 {
                    let fired = self.click.on_left_press(Instant::now());
                    if debug_input() {
                        eprintln!(
                            "input: left press (focused={}, pending={}, fired={fired})",
                            self.click.is_focused(),
                            self.click.has_pending()
                        );
                    }
                    if fired {
                        self.trigger_settings_shortcut();
                    }
                }
            }
        }
    }
}
