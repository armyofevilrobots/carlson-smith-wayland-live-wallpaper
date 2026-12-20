//! Shared code for the two independent processes of this project:
//!
//! * `carlson-smith-wayland-live-wallpaper` — the Wayland layer-shell
//!   background daemon (pattern rendering, animation, control service).
//! * `carlson-smith-wallpaper-settings` — the Settings GUI, its own
//!   winit/eframe window process.
//!
//! The only thing the two share is the settings contract in [`settings`]:
//! the GUI owns the config file and writes it; the daemon reads it (and
//! applies explicit CLI overrides on top at startup). The daemon locates the
//! GUI binary next to itself (`--settings-bin` to override) and drives its
//! lifecycle over D-Bus.

pub mod settings;
