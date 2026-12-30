//! Shared configuration and types used by **both** halves of this project:
//!
//! * the wallpaper daemon (`carlson-smith-wayland-live-wallpaper`), and
//! * the independent Settings GUI process (`carlson-smith-wallpaper-settings`).
//!
//! The two processes are otherwise independent: the GUI owns the config file
//! (it is the only one that writes it), and the daemon only reads it.
//!
//! Submodules: [`theme`] (theme names and their color palettes) and
//! [`theme_palette`] (the generated registry palettes).

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use self::theme::theme_from_name;

pub mod theme;
pub mod theme_palette;

/// Animation scheduling: everything per second in one batch, or spread evenly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleType {
    /// Apply `*-rate` operations in one batch each second (default).
    Batch,
    /// Apply one operation at a time, spaced evenly.
    Continuous,
}

/// Upper bound for the rotation, resorption and mutation rates (operations
/// per second). Higher values burn CPU without a visible improvement.
pub const MAX_ANIMATION_RATE: usize = 50;

/// Default sinusoidal wave cycle rate (cycles of 2π per second at the screen
/// centre; 0 = static).
pub const DEFAULT_SINUSOIDAL_CYCLE: f64 = 0.0;
/// Maximum absolute sinusoidal wave cycle rate (cycles of 2π per second at
/// the screen centre). Positive values move the waves outward, negative
/// values inward.
pub const MAX_SINUSOIDAL_CYCLE: f64 = 5.0;
/// Minimum sinusoidal wave cycle rate (negative reverses the wave direction).
pub const MIN_SINUSOIDAL_CYCLE: f64 = -MAX_SINUSOIDAL_CYCLE;

// Re-exported from the `truchet` library crate so `carlson_wallpaper::settings`
// stays the shared contract for both the daemon and the Settings GUI.
pub use truchet::config::{Config, Mapping, SubdivisionStrategy, DEFAULT_BG, DEFAULT_FG};
pub use truchet::motifs::{
    motif_display_order, motif_index, ALL_MOTIFS_MASK, BLANK_MOTIF_BIT, BLANK_MOTIF_INDEX,
    BLANK_MOTIF_NAME, CARLSON_MOTIF_GROUPS, CARLSON_MOTIF_NAMES, CARLSON_MOTIFS,
};

pub fn parse_color(s: &str) -> Result<u32, String> {
    let named = match s.to_ascii_lowercase().as_str() {
        "black" => Some(0x000000),
        "white" => Some(0xFFFFFF),
        "navy" => Some(0x22304F),
        "red" => Some(0xCC3333),
        "green" => Some(0x33AA55),
        "blue" => Some(0x3366CC),
        "yellow" => Some(0xDDCC33),
        "orange" => Some(0xDD8833),
        "purple" => Some(0x7744AA),
        "magenta" => Some(0xCC4499),
        "cyan" => Some(0x33AAAA),
        "teal" => Some(0x227777),
        "gray" | "grey" => Some(0x888888),
        "darkgray" | "darkgrey" => Some(0x444444),
        "lightgray" | "lightgrey" => Some(0xCCCCCC),
        "brown" => Some(0x885533),
        "pink" => Some(0xDD99AA),
        "maroon" => Some(0x662222),
        "olive" => Some(0x888833),
        "beige" => Some(0xD8D0B8),
        "cream" => Some(0xF0E8D0),
        "slate" => Some(0x445566),
        "indigo" => Some(0x334488),
        "coral" => Some(0xDD6655),
        "gold" => Some(0xCCAA44),
        _ => None,
    };
    let rgb = if let Some(v) = named {
        v
    } else {
        let hex = s.strip_prefix('#').unwrap_or(s);
        if hex.len() != 6 {
            return Err(format!(
                "unknown color '{s}' (use #rrggbb or a named color)"
            ));
        }
        u32::from_str_radix(hex, 16).map_err(|_| format!("invalid hex color '{s}'"))?
    };
    Ok(0xFF00_0000 | rgb)
}

/// Default Settings window size in logical pixels.
pub const DEFAULT_GUI_SIZE: [f32; 2] = [376.0, 852.0];

/// Where the Settings window was last placed, per output, plus last-used output.
///
/// Kept for compatibility with older config files; the client can no longer
/// position a normal (xdg_toplevel) window, so only the window size is applied.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuiSettings {
    #[serde(default)]
    pub last_output: Option<String>,
    #[serde(default)]
    pub positions: HashMap<String, [f32; 2]>,
    /// Last known window size in logical pixels.
    #[serde(default = "default_gui_size")]
    pub size: Option<[f32; 2]>,
}

impl Default for GuiSettings {
    fn default() -> Self {
        Self {
            last_output: None,
            positions: HashMap::new(),
            size: default_gui_size(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_theme")]
    pub theme: Option<String>,
    #[serde(default)]
    pub fg: Option<String>,
    #[serde(default)]
    pub bg: Option<String>,
    /// Subdivision strategy: how the subdivision probability varies across
    /// the screen (`none`, `left`, `right`, `radius`, `radius-inv`,
    /// `symmetric-in`, `symmetric-out`). Serialized as `subdivision_strategy`;
    /// the old `gradient` key is still accepted.
    #[serde(default = "default_subdivision_strategy", alias = "gradient")]
    pub subdivision_strategy: String,
    #[serde(default)]
    pub mapping: Mapping,
    /// Gravity mapping: throat radius as a fraction of `min(w, h)`.
    #[serde(default = "default_gravity_radius")]
    pub gravity_radius: f64,
    /// Gravity mapping: depth (slope multiplier at the throat).
    #[serde(default = "default_gravity_depth")]
    pub gravity_depth: f64,
    /// Gravity mapping: swirl angle at the well centre (radians).
    #[serde(default = "default_gravity_swirl")]
    pub gravity_swirl: f64,
    /// Sinusoidal mapping: amplitude of the coordinate scaling (-0.25..=0.25).
    #[serde(default = "default_sinusoidal_amplitude")]
    pub sinusoidal_amplitude: f64,
    /// Sinusoidal mapping: angular scale k (radians per largest tile).
    #[serde(default = "default_sinusoidal_scale")]
    pub sinusoidal_scale: f64,
    /// Sinusoidal-angle mapping: direction in degrees (0 = X axis, 90 = Y axis).
    #[serde(default = "default_sinusoidal_angle")]
    pub sinusoidal_angle: f64,
    /// Sinusoidal mappings: cycles of 2π per second at the screen centre
    /// (-5.0..=5.0; 0 = static, positive = waves move outward, negative = inward).
    #[serde(default = "default_sinusoidal_cycle")]
    pub sinusoidal_cycle: f64,
    /// Perlin-displacement mapping: number of noise octaves (1..=8).
    #[serde(default = "default_perlin_octaves")]
    pub perlin_octaves: usize,
    /// Perlin-displacement mapping: displacement amplitude in largest-tile widths.
    #[serde(default = "default_perlin_amplitude")]
    pub perlin_amplitude: f64,
    /// Perlin-displacement mapping: noise scale (noise cells per largest tile).
    #[serde(default = "default_perlin_scale")]
    pub perlin_scale: f64,
    #[serde(default = "default_probability")]
    pub probability: f64,
    #[serde(default = "default_tile_size")]
    pub tile_size: usize,
    #[serde(default = "default_passes")]
    pub passes: usize,
    #[serde(default = "default_rotation_rate")]
    pub rotation_rate: usize,
    #[serde(default = "default_schedule")]
    pub rotation_type: String,
    #[serde(default = "default_resorption_rate")]
    pub resorption_rate: usize,
    #[serde(default = "default_schedule")]
    pub resorption_type: String,
    /// Tile-shape mutation: random tiles replaced with a random different
    /// motif. (These keys used to mean the resorption animation; they mean
    /// tile-shape replacement again now, so old configs map onto it.)
    #[serde(default = "default_mutation_rate")]
    pub mutation_rate: usize,
    #[serde(default = "default_schedule")]
    pub mutation_type: String,
    /// Motifs excluded from the background. Defaults to `+` (index 9).
    #[serde(default = "default_exclude")]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub debug_tiles: bool,
    /// Follow the theme currently set in DMS/Dux (`~/.config/dms/settings.json`).
    #[serde(default)]
    pub follow_dux_theme: bool,
    /// Retry a stalled frame callback after this many seconds (the GPU can
    /// stall without the display actually sleeping). Retries are rate-limited
    /// to one per delay.
    #[serde(default = "default_retry_callback_delay")]
    pub retry_callback_delay: f64,
    /// Show the Settings window on Super+Shift+click on the background.
    #[serde(default = "default_true")]
    pub show_settings_on_bg_click: bool,
    /// Show the Settings icon in the system tray (taskbar).
    #[serde(default = "default_true")]
    pub show_taskbar_icon: bool,
    #[serde(default)]
    pub gui: GuiSettings,
    /// Open/closed state of the Settings window's collapsible sections,
    /// keyed by section id (e.g. "appearance"). Serialized as the
    /// `[accordions]` table.
    #[serde(default)]
    pub accordions: HashMap<String, bool>,
    /// Config schema version, used to migrate older config files (see
    /// `Settings::migrate`).
    #[serde(default)]
    pub config_version: u32,
}

fn default_theme() -> Option<String> {
    Some("nord-dark".into())
}
fn default_subdivision_strategy() -> String {
    "symmetric-out".into()
}
fn default_probability() -> f64 {
    0.9
}
fn default_tile_size() -> usize {
    180
}
fn default_passes() -> usize {
    3
}
fn default_rotation_rate() -> usize {
    5
}
fn default_resorption_rate() -> usize {
    3
}
fn default_mutation_rate() -> usize {
    5
}
fn default_schedule() -> String {
    "continuous".into()
}
fn default_exclude() -> Vec<String> {
    vec!["+".to_string()]
}
fn default_gui_size() -> Option<[f32; 2]> {
    Some(DEFAULT_GUI_SIZE)
}
fn default_retry_callback_delay() -> f64 {
    30.0
}
fn default_true() -> bool {
    true
}
fn default_gravity_radius() -> f64 {
    truchet::config::DEFAULT_GRAVITY_RADIUS
}
fn default_gravity_depth() -> f64 {
    truchet::config::DEFAULT_GRAVITY_DEPTH
}
fn default_gravity_swirl() -> f64 {
    truchet::config::DEFAULT_GRAVITY_SWIRL
}
fn default_sinusoidal_amplitude() -> f64 {
    truchet::config::DEFAULT_SINUSOIDAL_AMPLITUDE
}
fn default_sinusoidal_scale() -> f64 {
    truchet::config::DEFAULT_SINUSOIDAL_SCALE
}
fn default_sinusoidal_angle() -> f64 {
    truchet::config::DEFAULT_SINUSOIDAL_ANGLE
}
fn default_sinusoidal_cycle() -> f64 {
    DEFAULT_SINUSOIDAL_CYCLE
}
fn default_perlin_octaves() -> usize {
    truchet::config::DEFAULT_PERLIN_OCTAVES
}
fn default_perlin_amplitude() -> f64 {
    truchet::config::DEFAULT_PERLIN_AMPLITUDE
}
fn default_perlin_scale() -> f64 {
    truchet::config::DEFAULT_PERLIN_SCALE
}

/// Parse a duration like `30s`, `500ms`, `2m` (or a bare number of seconds)
/// into seconds.
pub fn parse_duration_secs(s: &str) -> Result<f64, String> {
    let t = s.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.'));
    let (num, unit) = match split {
        Some(i) => (&t[..i], t[i..].trim()),
        None => (t, "s"),
    };
    let value: f64 = num
        .parse()
        .map_err(|_| format!("invalid duration '{s}' (expected e.g. 30s, 500ms, 2m)"))?;
    let scale = match unit {
        "" | "s" | "sec" | "secs" => 1.0,
        "ms" => 0.001,
        "m" | "min" | "mins" => 60.0,
        "h" => 3600.0,
        _ => return Err(format!("unknown duration unit '{unit}' in '{s}'")),
    };
    Ok(value * scale)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            fg: None,
            bg: None,
            subdivision_strategy: default_subdivision_strategy(),
            mapping: Mapping::default(),
            gravity_radius: default_gravity_radius(),
            gravity_depth: default_gravity_depth(),
            gravity_swirl: default_gravity_swirl(),
            sinusoidal_amplitude: default_sinusoidal_amplitude(),
            sinusoidal_scale: default_sinusoidal_scale(),
            sinusoidal_angle: default_sinusoidal_angle(),
            sinusoidal_cycle: default_sinusoidal_cycle(),
            perlin_octaves: default_perlin_octaves(),
            perlin_amplitude: default_perlin_amplitude(),
            perlin_scale: default_perlin_scale(),
            probability: default_probability(),
            tile_size: default_tile_size(),
            passes: default_passes(),
            rotation_rate: default_rotation_rate(),
            rotation_type: default_schedule(),
            resorption_rate: default_resorption_rate(),
            resorption_type: default_schedule(),
            mutation_rate: default_mutation_rate(),
            mutation_type: default_schedule(),
            exclude: default_exclude(),
            debug_tiles: false,
            follow_dux_theme: false,
            retry_callback_delay: default_retry_callback_delay(),
            show_settings_on_bg_click: true,
            show_taskbar_icon: true,
            gui: GuiSettings::default(),
            accordions: HashMap::new(),
            config_version: Settings::CURRENT_VERSION,
        }
    }
}

/// Config directory: `$XDG_CONFIG_HOME/carlson-smith-wayland-live-wallpaper`
/// (i.e. `~/.config/...` by default).
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("carlson-smith-wayland-live-wallpaper"))
}

pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("config.toml"))
}

impl Settings {
    /// Current config schema version (see `Settings::migrate`).
    pub const CURRENT_VERSION: u32 = 1;

    /// Upgrade a deserialized config in memory. Version 1 added the blank
    /// `0` motif, which is opt-in: older configs get it added to `exclude` so
    /// it stays disabled until the user enables it. Animation rates are
    /// always clamped to [`MAX_ANIMATION_RATE`].
    fn migrate(mut self) -> Self {
        if self.config_version < 1 {
            if !self.exclude.iter().any(|e| e == BLANK_MOTIF_NAME) {
                self.exclude.push(BLANK_MOTIF_NAME.to_string());
            }
            self.config_version = 1;
        }
        self.clamp_values();
        self
    }

    /// Clamp the rotation, resorption and mutation rates to
    /// [`MAX_ANIMATION_RATE`].
    pub fn clamp_rates(&mut self) {
        self.rotation_rate = self.rotation_rate.min(MAX_ANIMATION_RATE);
        self.resorption_rate = self.resorption_rate.min(MAX_ANIMATION_RATE);
        self.mutation_rate = self.mutation_rate.min(MAX_ANIMATION_RATE);
    }

    /// Clamp all values with hard limits: animation rates, the sinusoidal
    /// amplitude (limited to `MIN/MAX_SINUSOIDAL_AMPLITUDE`, i.e. ±0.25) and
    /// the sinusoidal wave cycle rate (limited to ±5 Hz).
    pub fn clamp_values(&mut self) {
        self.clamp_rates();
        self.sinusoidal_amplitude = self.sinusoidal_amplitude.clamp(
            truchet::config::MIN_SINUSOIDAL_AMPLITUDE,
            truchet::config::MAX_SINUSOIDAL_AMPLITUDE,
        );
        self.sinusoidal_cycle = self
            .sinusoidal_cycle
            .clamp(MIN_SINUSOIDAL_CYCLE, MAX_SINUSOIDAL_CYCLE);
    }

    /// Load from disk, falling back to defaults if missing or unreadable.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Settings>(&text) {
                Ok(s) => s.migrate(),
                Err(e) => {
                    eprintln!(
                        "warning: could not parse {}: {e}; using defaults",
                        path.display()
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Atomically write the settings to disk (temp file + rename).
    pub fn save(&self) -> std::io::Result<()> {
        let Some(dir) = config_dir() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no config dir",
            ));
        };
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("config.toml");
        let mut clamped = self.clone();
        clamped.clamp_values();
        let text = toml::to_string_pretty(&clamped)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = dir.join(".config.toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Serialize to TOML (used to share the daemon's effective settings with
    /// the Settings GUI over D-Bus).
    pub fn to_toml_string(&self) -> Result<String, String> {
        let mut clamped = self.clone();
        clamped.clamp_values();
        toml::to_string_pretty(&clamped).map_err(|e| e.to_string())
    }

    /// Parse from TOML (inverse of [`Self::to_toml_string`]).
    pub fn from_toml_str(text: &str) -> Result<Self, String> {
        toml::from_str::<Self>(text)
            .map(Settings::migrate)
            .map_err(|e| e.to_string())
    }

    pub fn rotation_schedule(&self) -> ScheduleType {
        schedule_from_name(&self.rotation_type)
    }
    pub fn resorption_schedule(&self) -> ScheduleType {
        schedule_from_name(&self.resorption_type)
    }
    pub fn mutation_schedule(&self) -> ScheduleType {
        schedule_from_name(&self.mutation_type)
    }

    /// Resolve the foreground/background colors from theme + explicit overrides.
    pub fn resolve_colors(&self) -> Result<(u32, u32), String> {
        let (default_fg, default_bg) = match self.theme.as_deref().and_then(theme_from_name) {
            Some(theme) => theme.colors(),
            None => ("black", "navy"),
        };
        let fg = parse_color(self.fg.as_deref().unwrap_or(default_fg))?;
        let bg = parse_color(self.bg.as_deref().unwrap_or(default_bg))?;
        Ok((fg, bg))
    }

    fn exclude_mask(&self) -> Result<u16, String> {
        let mut mask = 0u16;
        for name in &self.exclude {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let index = motif_index(name).ok_or_else(|| {
                format!(
                    "unknown tile name '{name}' in exclude (expected one of: {})",
                    CARLSON_MOTIF_NAMES.join(", ")
                )
            })?;
            mask |= 1u16 << index;
        }
        let all = ALL_MOTIFS_MASK;
        if mask == all {
            return Err("cannot exclude all tile motifs".to_string());
        }
        Ok(mask)
    }

    /// Build the render config used by the pattern engine.
    pub fn to_config(&self) -> Result<Config, String> {
        let (fg, bg) = self.resolve_colors()?;
        Ok(Config {
            base: self.tile_size.max(1),
            passes: self.passes,
            probability: self.probability.clamp(0.0, 1.0),
            subdivision_strategy: subdivision_strategy_from_name(&self.subdivision_strategy),
            fg,
            bg,
            debug_tiles: self.debug_tiles,
            excluded: self.exclude_mask()?,
            mapping: self.mapping,
            gravity_radius: self.gravity_radius,
            gravity_depth: self.gravity_depth,
            gravity_swirl: self.gravity_swirl,
            sinusoidal_amplitude: self.sinusoidal_amplitude.clamp(
                truchet::config::MIN_SINUSOIDAL_AMPLITUDE,
                truchet::config::MAX_SINUSOIDAL_AMPLITUDE,
            ),
            sinusoidal_scale: self.sinusoidal_scale,
            sinusoidal_angle: self.sinusoidal_angle,
            perlin_octaves: self.perlin_octaves.clamp(
                truchet::config::MIN_PERLIN_OCTAVES,
                truchet::config::MAX_PERLIN_OCTAVES,
            ),
            perlin_amplitude: self
                .perlin_amplitude
                .clamp(
                    truchet::config::MIN_PERLIN_AMPLITUDE,
                    truchet::config::MAX_PERLIN_AMPLITUDE,
                ),
            perlin_scale: self
                .perlin_scale
                .clamp(
                    truchet::config::MIN_PERLIN_SCALE,
                    truchet::config::MAX_PERLIN_SCALE,
                ),
        })
    }
}

pub fn subdivision_strategy_name(g: SubdivisionStrategy) -> String {
    match g {
        SubdivisionStrategy::None => "none",
        SubdivisionStrategy::Left => "left",
        SubdivisionStrategy::Right => "right",
        SubdivisionStrategy::Radius => "radius",
        SubdivisionStrategy::RadiusInv => "radius-inv",
        SubdivisionStrategy::SymmetricIn => "symmetric-in",
        SubdivisionStrategy::SymmetricOut => "symmetric-out",
    }
    .to_string()
}

pub fn subdivision_strategy_from_name(s: &str) -> SubdivisionStrategy {
    match s {
        "left" => SubdivisionStrategy::Left,
        "right" => SubdivisionStrategy::Right,
        "radius" => SubdivisionStrategy::Radius,
        "radius-inv" => SubdivisionStrategy::RadiusInv,
        "symmetric-in" => SubdivisionStrategy::SymmetricIn,
        "symmetric-out" => SubdivisionStrategy::SymmetricOut,
        _ => SubdivisionStrategy::None,
    }
}

pub fn schedule_name(s: ScheduleType) -> String {
    match s {
        ScheduleType::Batch => "batch",
        ScheduleType::Continuous => "continuous",
    }
    .to_string()
}

pub fn schedule_from_name(s: &str) -> ScheduleType {
    match s {
        "continuous" => ScheduleType::Continuous,
        _ => ScheduleType::Batch,
    }
}

#[cfg(test)]
mod tests;
