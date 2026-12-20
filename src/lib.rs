//! Shared code for the two independent processes of this project:
//!
//! * `carlson-smith-wayland-live-wallpaper` — the Wayland layer-shell
//!   background daemon (pattern rendering, animation, control service).
//! * `carlson-smith-wallpaper-settings` — the Settings GUI, its own
//!   winit/eframe window process.
//!
//! Shared beyond that: the pattern engine ([`truchet`]) and the dependency-free
//! PNG writer ([`png`]) used by the daemon's offline modes, so tooling and
//! examples can render the pattern too.
//!
//! The settings contract in [`settings`] is the main link: the GUI owns the
//! config file and writes it; the daemon reads it (and applies explicit CLI
//! overrides on top at startup). The daemon locates the GUI binary next to
//! itself (`--settings-bin` to override) and drives its lifecycle over D-Bus.

pub mod png;
pub mod settings;
pub mod truchet;
