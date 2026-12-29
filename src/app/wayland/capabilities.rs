//! Seat capability handling for [`App`]: creating and releasing the keyboard
//! and pointer proxies.

use smithay_client_toolkit::seat::Capability;
use wayland_client::protocol::wl_seat;
use wayland_client::QueueHandle;

use crate::app::App;

impl App {
    /// A seat capability was announced: create the keyboard or pointer proxy.
    pub(super) fn add_seat_capability(
        &mut self,
        qh: &QueueHandle<App>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }

    /// A seat capability was removed: release the keyboard or pointer proxy.
    pub(super) fn remove_seat_capability(&mut self, capability: Capability) {
        if capability == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
        if capability == Capability::Pointer {
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
    }
}
