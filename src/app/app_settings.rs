//! Settings handling for [`App`]: config-file reloading and DMS/Dux theme
//! following.

use std::time::{Instant, SystemTime};

use crate::app::App;
use crate::integration::dms::{self, DmsWatcher};
use crate::settings::MAX_ANIMATION_RATE;
use crate::truchet::{Pattern, Rect};

/// Settings reload and DMS theme-following handlers.
pub trait AppSettings {
    /// Re-read the config file if it changed on disk. The Settings GUI owns
    /// the file, so this is how GUI edits reach the running wallpaper.
    fn check_config_changed(&mut self);

    /// The inotify fd for DMS's settings.json, if following is enabled.
    fn dms_fd(&self) -> Option<i32>;

    /// Called when the DMS settings.json changes: re-resolve and apply.
    fn poll_dms(&mut self);
}

impl AppSettings for App {
    fn check_config_changed(&mut self) {
        let mtime = config_mtime();
        if mtime == self.last_config_mtime {
            return;
        }
        self.last_config_mtime = mtime;
        self.settings = crate::settings::Settings::load();
        self.apply_settings();
        self.sync_follow();
    }

    fn dms_fd(&self) -> Option<i32> {
        self.dms_watcher.as_ref().map(|w| w.raw_fd())
    }

    fn poll_dms(&mut self) {
        let Some(watcher) = &self.dms_watcher else {
            return;
        };
        if !watcher.drain() {
            return;
        }
        if let Some(theme) = dms::followed_theme(self.settings.theme.as_deref()) {
            self.apply_followed_theme(theme);
        }
    }
}

impl App {
    /// Apply the current settings: rebuild backgrounds, update animation rates.
    pub(super) fn apply_settings(&mut self) {
        let Ok(cfg) = self.settings.to_config() else {
            return;
        };
        // Publish the effective settings for the D-Bus control service.
        *self.shared.lock().unwrap() = self.settings.clone();

        // Keep the tray icon in sync with `show_taskbar_icon` (may have been
        // toggled in the Settings GUI).
        self.tray.set_enabled(self.settings.show_taskbar_icon);

        // Only reset timers/pattern when their inputs changed: GUI-only keys
        // (window state, accordion state) must not restart the animation.
        let timers_changed = self.rate != self.settings.rotation_rate.min(MAX_ANIMATION_RATE)
            || self.rotation_type != self.settings.rotation_schedule()
            || self.resorption_rate != self.settings.resorption_rate.min(MAX_ANIMATION_RATE)
            || self.resorption_type != self.settings.resorption_schedule()
            || self.mutation_rate != self.settings.mutation_rate.min(MAX_ANIMATION_RATE)
            || self.mutation_type != self.settings.mutation_schedule()
            || self.cfg.mappings != cfg.mappings;
        let tile_changed = cfg.base != self.cfg.base
            || cfg.passes != self.cfg.passes
            || cfg.probability != self.cfg.probability
            || cfg.fg != self.cfg.fg
            || cfg.bg != self.cfg.bg
            || cfg.debug_tiles != self.cfg.debug_tiles
            || cfg.outline_hex_tiles != self.cfg.outline_hex_tiles
            || cfg.excluded != self.cfg.excluded
            || cfg.excluded_inverse != self.cfg.excluded_inverse
            || cfg.hex_excluded != self.cfg.hex_excluded
            || cfg.hex_excluded_inverse != self.cfg.hex_excluded_inverse
            || cfg.subdivision_strategy != self.cfg.subdivision_strategy
            || cfg.tri_mirror_radius != self.cfg.tri_mirror_radius
            || cfg.tiling != self.cfg.tiling;
        let pattern_changed = cfg != self.cfg;

        self.cfg = cfg;
        self.rate = self.settings.rotation_rate.min(MAX_ANIMATION_RATE);
        self.rotation_type = self.settings.rotation_schedule();
        self.resorption_rate = self.settings.resorption_rate.min(MAX_ANIMATION_RATE);
        self.resorption_type = self.settings.resorption_schedule();
        self.mutation_rate = self.settings.mutation_rate.min(MAX_ANIMATION_RATE);
        self.mutation_type = self.settings.mutation_schedule();
        if timers_changed {
            self.timers_dirty = true;
        }
        if !pattern_changed {
            return;
        }

        for s in &mut self.surfaces {
            if s.width == 0 || s.height == 0 {
                continue;
            }
            if s.gpu.is_some() {
                if tile_changed {
                    let source_cfg = crate::settings::Config {
                        mappings: crate::settings::MappingChain::default(),
                        debug_tiles: false,
                        ..cfg
                    };
                    let pattern = Pattern::new_gpu_source(s.width, s.height, source_cfg);
                    if let (Some(renderer), Some(gpu_surface)) = (&self.gpu, s.gpu.as_mut()) {
                        match gpu_surface.rebuild(renderer, &pattern, &cfg) {
                            Ok(()) => {
                                gpu_surface
                                    .set_animation_time(renderer, self.animation_time as f32);
                                let _ = gpu_surface.draw(renderer);
                            }
                            Err(e) => {
                                eprintln!("warning: could not update wgpu surface: {e}")
                            }
                        }
                    }
                    s.pattern = Some(pattern);
                } else if let (Some(renderer), Some(gpu_surface), Some(pattern)) =
                    (&self.gpu, s.gpu.as_mut(), s.pattern.as_ref())
                {
                    // Mapping-only change: update uniforms, keep the tile
                    // source texture and mip chain.
                    gpu_surface.update_mapping(renderer, pattern, &cfg);
                    gpu_surface.set_animation_time(renderer, self.animation_time as f32);
                    gpu_surface.draw(renderer);
                }
                continue;
            }
            let mut pattern = Pattern::new(s.width, s.height, cfg);
            if self.animation_time != 0.0 {
                pattern.set_animation_time(self.animation_time);
            }
            let full = pattern.downsample_full();
            s.canvas = full;
            s.pattern = Some(pattern);
            let rects = [Rect {
                x: 0,
                y: 0,
                w: s.width,
                h: s.height,
            }];
            Self::commit_surface_canvas(
                &mut self.pool,
                &self.qh,
                s,
                &rects,
                self.retry_delay,
                Instant::now(),
            );
        }
    }

    /// Arm/disarm the DMS watcher to match `follow_dux_theme`, applying the
    /// current DMS theme right away when it is (re)enabled.
    pub(super) fn sync_follow(&mut self) {
        if !self.settings.follow_dux_theme {
            self.dms_watcher = None;
            return;
        }
        if self.dms_watcher.is_none() {
            self.dms_watcher = DmsWatcher::new();
        }
        // Apply whatever DMS currently has (startup / re-enable).
        if let Some(theme) = dms::followed_theme(self.settings.theme.as_deref()) {
            self.apply_followed_theme(theme);
        }
    }

    fn apply_followed_theme(&mut self, theme: String) {
        eprintln!("follow-dux-theme: switching to '{theme}'");
        self.settings.theme = Some(theme);
        // Explicit color overrides would mask the followed theme.
        self.settings.fg = None;
        self.settings.bg = None;
        self.apply_settings();
        if let Err(e) = self.settings.save() {
            eprintln!("warning: could not save config: {e}");
        }
    }
}

/// mtime of the config file, used to notice external edits.
pub(super) fn config_mtime() -> Option<SystemTime> {
    crate::settings::config_path()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
}
