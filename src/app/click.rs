//! Shift+Super+click detection on the background layer.
//!
//! The background layer surface uses `KeyboardInteractivity::OnDemand`, so it
//! only receives `wl_keyboard.modifiers` events while it holds keyboard focus.
//! A click that gives the surface focus delivers the pointer press before (or
//! without) the modifier state, and the cached state must never outlive that
//! focus: a stale Shift+Super would make a plain click trigger the shortcut,
//! while an empty state would drop the first click.
//!
//! [`ClickShortcut`] is the compositor-independent state machine for this:
//! presses made before a fresh modifier state are held until the
//! focus-induced `wl_keyboard.modifiers` event arrives (bounded by
//! [`PENDING_TIMEOUT`]), and leaving the surface clears the modifier state.

use std::time::{Duration, Instant};

use smithay_client_toolkit::seat::keyboard::Modifiers;

/// How long a press may wait for the modifier state sent with a focus change.
pub const PENDING_TIMEOUT: Duration = Duration::from_millis(250);

/// State machine for the Shift+Super+left-click shortcut.
#[derive(Debug, Default)]
pub struct ClickShortcut {
    /// Whether the background layer currently has keyboard focus.
    focused: bool,
    /// Modifier state from the compositor.
    modifiers: Modifiers,
    /// Whether `modifiers` is fresh (received since the last focus change).
    modifiers_valid: bool,
    /// A press waiting for a fresh modifier state.
    pending_press: Option<Instant>,
}

impl ClickShortcut {
    /// The surface gained keyboard focus. Modifier state sent before this is
    /// stale (the compositor must send `wl_keyboard.modifiers` after enter).
    pub fn on_enter(&mut self) {
        self.focused = true;
        self.modifiers_valid = false;
    }

    /// The surface lost keyboard focus: the cached modifier state is no
    /// longer valid and is cleared, and any pending press is dropped.
    pub fn on_leave(&mut self) {
        self.focused = false;
        self.modifiers = Modifiers::default();
        self.modifiers_valid = false;
        self.pending_press = None;
    }

    /// Modifier state from the compositor. Returns true if this completes a
    /// pending click that matches the shortcut.
    pub fn on_modifiers(&mut self, modifiers: Modifiers, now: Instant) -> bool {
        self.modifiers = modifiers;
        self.modifiers_valid = true;
        match self.pending_press.take() {
            Some(at) if now.duration_since(at) <= PENDING_TIMEOUT => self.matches(),
            _ => false,
        }
    }

    /// A left-button press. Returns true if the shortcut triggers now; if the
    /// modifier state is not fresh yet, the press is held until the
    /// focus-induced modifier state arrives (see [`Self::on_modifiers`]).
    pub fn on_left_press(&mut self, now: Instant) -> bool {
        if self.modifiers_valid {
            return self.matches();
        }
        self.pending_press = Some(now);
        false
    }

    /// Drop a pending press that waited longer than [`PENDING_TIMEOUT`] for a
    /// modifier update (e.g. the click did not give the surface focus).
    pub fn expire(&mut self, now: Instant) {
        if let Some(at) = self.pending_press {
            if now.duration_since(at) > PENDING_TIMEOUT {
                self.pending_press = None;
            }
        }
    }

    /// Whether a press is waiting for the focus-induced modifier state.
    pub fn has_pending(&self) -> bool {
        self.pending_press.is_some()
    }

    /// Whether the surface currently has keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether the current modifier state matches the shortcut.
    pub fn matches(&self) -> bool {
        self.modifiers.shift && self.modifiers.logo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(shift: bool, logo: bool, alt: bool) -> Modifiers {
        Modifiers {
            shift,
            logo,
            alt,
            ..Modifiers::default()
        }
    }

    #[test]
    fn already_focused_click_fires_once() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        c.on_enter();
        assert!(!c.on_modifiers(mods(false, false, false), t));
        assert!(!c.on_left_press(t), "plain left click must not fire");
        assert!(!c.on_modifiers(mods(false, false, true), t));
        assert!(!c.on_left_press(t), "super+alt must not fire");
        assert!(!c.on_modifiers(mods(true, false, false), t));
        assert!(!c.on_left_press(t), "shift alone must not fire");
        assert!(!c.on_modifiers(mods(true, true, true), t));
        assert!(c.on_left_press(t), "shift+super must fire");
        assert!(!c.has_pending());
    }

    #[test]
    fn press_before_focus_modifiers_fires_when_modifiers_arrive() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        // The pointer press arrives first (surface unfocused), then the
        // focus-induced modifier state in the same batch.
        assert!(!c.on_left_press(t));
        assert!(c.has_pending());
        c.on_enter();
        assert!(c.on_modifiers(mods(true, true, false), t + Duration::from_millis(5)));
        assert!(!c.has_pending());
    }

    #[test]
    fn enter_press_modifiers_order_also_fires() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        c.on_enter();
        assert!(!c.on_left_press(t), "modifiers not received yet");
        assert!(c.has_pending());
        assert!(c.on_modifiers(mods(true, true, false), t + Duration::from_millis(5)));
    }

    #[test]
    fn press_without_focus_modifiers_is_dropped_after_timeout() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        assert!(!c.on_left_press(t));
        c.expire(t + Duration::from_millis(100));
        assert!(c.has_pending(), "still within the timeout");
        c.expire(t + PENDING_TIMEOUT + Duration::from_millis(1));
        assert!(!c.has_pending());
        // Late modifiers do not resurrect the expired press...
        assert!(!c.on_modifiers(
            mods(true, true, false),
            t + PENDING_TIMEOUT + Duration::from_millis(10)
        ));
        // ...but the fresh modifier state applies to the next press.
        assert!(c.on_left_press(t + PENDING_TIMEOUT + Duration::from_millis(20)));
    }

    #[test]
    fn late_modifiers_do_not_complete_an_expired_press() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        assert!(!c.on_left_press(t));
        // The modifiers event arrives after the timeout: the press is stale.
        assert!(!c.on_modifiers(
            mods(true, true, false),
            t + PENDING_TIMEOUT + Duration::from_millis(1)
        ));
        assert!(!c.has_pending());
    }

    #[test]
    fn leave_clears_stale_modifiers() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        c.on_enter();
        c.on_modifiers(mods(true, true, false), t);
        // The Settings window takes focus: the background gets leave.
        c.on_leave();
        // A plain click on the desktop must not be seen as Shift+Super.
        assert!(!c.on_left_press(t + Duration::from_millis(100)));
        assert!(!c.on_modifiers(mods(false, false, false), t + Duration::from_millis(101)));
        assert!(!c.on_left_press(t + Duration::from_millis(200)));
    }

    #[test]
    fn leave_drops_a_pending_press() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        assert!(!c.on_left_press(t));
        assert!(c.has_pending());
        c.on_leave();
        assert!(!c.has_pending());
        assert!(!c.on_modifiers(mods(true, true, false), t + Duration::from_millis(5)));
    }

    #[test]
    fn each_press_fires_at_most_once() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        c.on_enter();
        c.on_modifiers(mods(true, true, false), t);
        for i in 0..5 {
            assert!(c.on_left_press(t + Duration::from_millis(i)));
        }
        // Extra modifier updates (no pending press) never fire.
        for i in 0..5 {
            assert!(!c.on_modifiers(mods(true, true, false), t + Duration::from_millis(100 + i)));
        }
    }

    #[test]
    fn pending_press_is_refreshed_by_a_newer_press() {
        let mut c = ClickShortcut::default();
        let t = Instant::now();
        assert!(!c.on_left_press(t));
        assert!(!c.on_left_press(t + Duration::from_millis(100)));
        c.expire(t + Duration::from_millis(300)); // the first would have expired
        assert!(c.has_pending(), "the second press is still fresh");
        assert!(c.on_modifiers(mods(true, true, false), t + Duration::from_millis(320)));
    }
}
