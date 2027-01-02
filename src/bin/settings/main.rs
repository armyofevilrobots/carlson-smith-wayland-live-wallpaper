//! `carlson-smith-wallpaper-settings` — the Settings GUI.
//!
//! A normal winit/eframe application window (not part of the wallpaper's
//! background layer). It edits `~/.config/carlson-smith-wayland-live-wallpaper/config.toml`;
//! the wallpaper daemon watches that file and live-applies changes.
//!
//! The wallpaper daemon spawns this process on demand (shift-super-click on
//! the desktop, `--gui-show`, D-Bus `Show`) and asks it to close via D-Bus.
//! While it runs it owns `org.carlsonsmith.Wallpaper.Settings` with a `Close`
//! method; a second instance exits because the name is already taken.

mod dbus;
mod ui;
mod visuals;

use carlson_wallpaper::settings::{Settings, DEFAULT_GUI_SIZE};
use eframe::egui;
use visuals::visuals_for;

/// Name shown in the window list; also used to match niri window rules.
const APP_ID: &str = "carlson-smith-wallpaper-settings";

struct SettingsApp {
    settings: Settings,
    theme_names: Vec<String>,
    ctx: egui::Context,
    last_colors: Option<u32>,
    /// One thumbnail per Carlson motif, drawn in the current theme colors.
    tiles: Vec<egui::TextureHandle>,
    /// Inverted thumbnail per Carlson motif.
    inverse_tiles: Vec<egui::TextureHandle>,
    /// One thumbnail per hexagonal motif family, drawn in the current theme colors.
    hex_tiles: Vec<egui::TextureHandle>,
    /// Inverted thumbnail per hexagonal motif family.
    hex_inverse_tiles: Vec<egui::TextureHandle>,
    /// (fg, bg) the thumbnails were drawn with.
    tiles_colors: Option<(u32, u32)>,
    /// Window size seen this frame, persisted on exit.
    last_size: Option<[f32; 2]>,
    /// mtime of config.toml when we last read/wrote it; used to pick up
    /// changes the daemon makes (e.g. a followed DMS theme).
    last_config_mtime: Option<std::time::SystemTime>,
}

impl SettingsApp {
    fn apply_theme(&mut self) {
        // Match the egui colorscheme to the theme name, using the theme's full
        // registry palette (not just the pattern's fg/bg pair).
        let palette =
            carlson_wallpaper::settings::theme::resolve_palette(self.settings.theme.as_deref());
        if self.last_colors != Some(palette.surface) {
            self.last_colors = Some(palette.surface);
            self.ctx.set_visuals(visuals_for(&palette));
        }
    }

    fn config_mtime() -> Option<std::time::SystemTime> {
        carlson_wallpaper::settings::config_path()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok())
    }

    /// Reload config.toml when another process (the daemon) changed it, and
    /// force an egui repaint so the new theme is reflected immediately.
    fn reload_if_changed(&mut self, ctx: &egui::Context) {
        let mtime = Self::config_mtime();
        if mtime == self.last_config_mtime {
            return;
        }
        self.last_config_mtime = mtime;
        if mtime.is_some() {
            self.settings = Settings::load();
            // The theme may have changed under us: re-derive the visuals and
            // schedule a frame right away instead of waiting for input.
            self.last_colors = None;
            ctx.request_repaint();
        }
    }

    /// (Re)build the motif thumbnails when the theme's pattern colors change.
    fn update_tiles(&mut self) {
        let (fg, bg) = self.settings.resolve_colors().unwrap_or((
            carlson_wallpaper::settings::DEFAULT_FG,
            carlson_wallpaper::settings::DEFAULT_BG,
        ));
        if self.tiles_colors == Some((fg, bg))
            && !self.tiles.is_empty()
            && !self.inverse_tiles.is_empty()
            && !self.hex_tiles.is_empty()
            && !self.hex_inverse_tiles.is_empty()
        {
            return;
        }
        self.tiles_colors = Some((fg, bg));
        let make_square = |motif: usize, invert: bool, name: String| {
            let (w, h, shm) =
                carlson_wallpaper::truchet::tile_shm(motif, 40, fg, bg, invert);
            let rgba = carlson_wallpaper::png::from_shm(&shm);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            self.ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        self.tiles = (0..carlson_wallpaper::settings::CARLSON_MOTIF_NAMES.len())
            .map(|motif| make_square(motif, false, format!("motif-{motif}")))
            .collect();
        self.inverse_tiles = (0..carlson_wallpaper::settings::CARLSON_MOTIF_NAMES.len())
            .map(|motif| make_square(motif, true, format!("inverse-motif-{motif}")))
            .collect();
        let make_hex = |gi: usize, invert: bool, name: String| {
            let fam = &carlson_wallpaper::truchet::hex::motifs::families()[gi];
            let design = gi - carlson_wallpaper::truchet::hex::motifs::shape_base(fam.shape);
            let (w, h, shm) = carlson_wallpaper::truchet::media::hex_tile_shm(
                fam.shape, design, 20, fg, bg, invert, 0, 0,
            );
            let rgba = carlson_wallpaper::png::from_shm(&shm);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            self.ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        let count = carlson_wallpaper::truchet::hex::motifs::families().len();
        self.hex_tiles = (0..count)
            .map(|gi| make_hex(gi, false, format!("hex-motif-{gi}")))
            .collect();
        self.hex_inverse_tiles = (0..count)
            .map(|gi| make_hex(gi, true, format!("hex-inverse-motif-{gi}")))
            .collect();
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.reload_if_changed(ui.ctx());
        self.apply_theme();
        self.update_tiles();

        // While following DMS the daemon may rewrite config.toml at any time;
        // keep waking up so the mtime check above runs even when idle.
        if self.settings.follow_dux_theme {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }

        let (changed, close) = ui::show(
            ui,
            &mut self.settings,
            &self.theme_names,
            ui::MotifTiles {
                square: &self.tiles,
                square_inverse: &self.inverse_tiles,
                hex: &self.hex_tiles,
                hex_inverse: &self.hex_inverse_tiles,
            },
        );
        if changed {
            if let Err(e) = self.settings.save() {
                eprintln!("warning: could not save config: {e}");
            }
            self.last_config_mtime = Self::config_mtime();
        }

        if let Some(rect) = ui.input(|i| i.raw.screen_rect) {
            self.last_size = Some([rect.width(), rect.height()]);
        }

        if close {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(size) = self.last_size {
            if self.settings.gui.size != Some(size) {
                self.settings.gui.size = Some(size);
                if let Err(e) = self.settings.save() {
                    eprintln!("warning: could not save config: {e}");
                }
            }
        }
    }
}

fn main() -> eframe::Result {
    // Prefer the daemon's effective settings (it may have CLI overrides on top
    // of the config file); fall back to the file if the daemon isn't running.
    let settings = dbus::fetch_daemon_config().unwrap_or_else(Settings::load);

    // Single instance: own the D-Bus name for the lifetime of the window,
    // claimed before the window is created so a second launch exits without
    // opening another window and the daemon sees us as soon as we start.
    let bus_conn = match dbus::claim_instance() {
        dbus::ClaimResult::Owner(conn) => Some(conn),
        dbus::ClaimResult::AlreadyRunning => {
            eprintln!("settings window is already running");
            return Ok(());
        }
        dbus::ClaimResult::Unavailable(e) => {
            eprintln!("warning: could not check for a running settings window: {e}");
            None
        }
    };

    let theme_names = carlson_wallpaper::settings::theme::all_theme_names();
    let inner_size = settings.gui.size.unwrap_or(DEFAULT_GUI_SIZE);
    let app_settings = settings;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_title("Settings")
            .with_inner_size(inner_size)
            .with_min_inner_size([320.0, 240.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            if let Some(conn) = bus_conn {
                dbus::spawn_service(conn, ctx);
            }
            Ok(Box::new(SettingsApp {
                settings: app_settings,
                theme_names,
                ctx: cc.egui_ctx.clone(),
                last_colors: None,
                tiles: Vec::new(),
                inverse_tiles: Vec::new(),
                hex_tiles: Vec::new(),
                hex_inverse_tiles: Vec::new(),
                tiles_colors: None,
                last_size: None,
                last_config_mtime: SettingsApp::config_mtime(),
            }))
        }),
    )
}
