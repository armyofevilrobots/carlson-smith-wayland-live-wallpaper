//! Shared code for the two independent processes of this project:
//!
//! * `carlson-smith-wayland-live-wallpaper` — the Wayland layer-shell
//!   background daemon (pattern rendering, animation, control service).
//! * `carlson-smith-wallpaper-settings` — the Settings GUI, its own
//!   winit/eframe window process.
//!
//! Modules:
//!
//! * [`app`]: the daemon application ([`app::App`], plus `args`, `timerfd`
//!   and `png` helpers);
//! * [`integration`]: desktop-session integrations (D-Bus control service,
//!   DMS theme following, display-sleep monitoring);
//! * [`gui_manager`]: spawns and closes the Settings GUI process;
//! * [`settings`]: the configuration contract and theme palettes;
//! * [`truchet`]: the pattern engine, re-exported from its own library crate.
//!
//! The settings contract in [`settings`] is the main link: the GUI owns the
//! config file and writes it; the daemon reads it (and applies explicit CLI
//! overrides on top at startup). The daemon locates the GUI binary next to
//! itself (`--settings-bin` to override) and drives its lifecycle over D-Bus.

pub mod app;
pub mod gui_manager;
pub mod integration;
pub mod settings;
pub use app::png;
pub use truchet;
