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

use carlson_wallpaper::settings::Settings;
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
    /// (fg, bg) the thumbnails were drawn with.
    tiles_colors: Option<(u32, u32)>,
    /// Window size seen this frame, persisted on exit.
    last_size: Option<[f32; 2]>,
}

impl SettingsApp {
    fn apply_theme(&mut self) {
        // Match the egui colorscheme to the theme name, using the theme's full
        // registry palette (not just the pattern's fg/bg pair).
        let palette = carlson_wallpaper::settings::theme::resolve_palette(
            self.settings.theme.as_deref(),
        );
        if self.last_colors != Some(palette.surface) {
            self.last_colors = Some(palette.surface);
            self.ctx.set_visuals(visuals_for(&palette));
        }
    }

    /// (Re)build the motif thumbnails when the theme's pattern colors change.
    fn update_tiles(&mut self) {
        let (fg, bg) = self
            .settings
            .resolve_colors()
            .unwrap_or((carlson_wallpaper::settings::DEFAULT_FG, carlson_wallpaper::settings::DEFAULT_BG));
        if self.tiles_colors == Some((fg, bg)) && !self.tiles.is_empty() {
            return;
        }
        self.tiles_colors = Some((fg, bg));
        self.tiles = (0..carlson_wallpaper::settings::CARLSON_MOTIF_NAMES.len())
            .map(|motif| {
                let (w, h, shm) = carlson_wallpaper::truchet::tile_shm(motif, 40, fg, bg, false);
                let rgba = carlson_wallpaper::png::from_shm(&shm);
                let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                self.ctx.load_texture(
                    format!("motif-{motif}"),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            })
            .collect();
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.apply_theme();
        self.update_tiles();

        let (changed, close) = ui::show(ui, &mut self.settings, &self.theme_names, &self.tiles);
        if changed {
            if let Err(e) = self.settings.save() {
                eprintln!("warning: could not save config: {e}");
            }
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

    // Single instance: the D-Bus name is owned while a Settings window runs.
    match dbus::already_running() {
        Ok(true) => {
            eprintln!("settings window is already running");
            return Ok(());
        }
        Ok(false) => {}
        Err(e) => eprintln!("warning: could not check for a running settings window: {e}"),
    }

    let theme_names = carlson_wallpaper::settings::theme::all_theme_names();
    let inner_size = settings.gui.size.unwrap_or([420.0, 620.0]);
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
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            dbus::spawn_service(ctx);
            Ok(Box::new(SettingsApp {
                settings: app_settings,
                theme_names,
                ctx: cc.egui_ctx.clone(),
                last_colors: None,
                tiles: Vec::new(),
                tiles_colors: None,
                last_size: None,
            }))
        }),
    )
}
