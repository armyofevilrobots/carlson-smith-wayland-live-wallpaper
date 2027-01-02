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

pub mod presets;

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

// Re-exported from the `truchet` library crate so `carlson_wallpaper::settings`
// stays the shared contract for both the daemon and the Settings GUI.
pub use truchet::config::{
    Config, Mapping, MappingChain, MappingSpec, SubdivisionStrategy, Tiling, DEFAULT_BG,
    DEFAULT_SINUSOIDAL_CYCLE, DEFAULT_TRI_MIRROR_RADIUS, DEFAULT_FG, MAX_MAPPINGS,
    MAX_SINUSOIDAL_CYCLE, MAX_TRI_MIRROR_RADIUS, MIN_SINUSOIDAL_CYCLE, MIN_TRI_MIRROR_RADIUS,
};
pub use truchet::motifs::{
    motif_display_order, motif_index, parse_square_motif_variant, square_variant_name,
    ALL_MOTIFS_MASK, BLANK_MOTIF_BIT, BLANK_MOTIF_INDEX, BLANK_MOTIF_NAME, CARLSON_MOTIF_GROUPS,
    CARLSON_MOTIF_NAMES, CARLSON_MOTIFS,
};
pub use truchet::hex::motifs::{
    hex_motif_display_order, hex_motif_index, hex_variant_name, parse_hex_motif_variant,
    ALL_HEX_MOTIFS_MASK, HEX_MOTIF_GROUPS, HEX_MOTIF_NAMES,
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
pub const DEFAULT_GUI_SIZE: [f32; 2] = [564.0, 852.0];
/// Previous default Settings window size, migrated to [`DEFAULT_GUI_SIZE`].
const OLD_GUI_SIZE: [f32; 2] = [376.0, 852.0];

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
    /// Tiling: `carlson-smith` (square, default) or
    /// `hexagonal-carlson-smith`.
    #[serde(default)]
    pub tiling: Tiling,
    /// Ring spacing (in base tile widths) for the `tri-mirror-radius`
    /// subdivision strategy.
    #[serde(default = "default_tri_mirror_radius")]
    pub tri_mirror_radius: f64,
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
    /// Square motifs excluded from the background. Names are motif names;
    /// append `!` for the inverse variant (e.g. `+`, `+!`). Defaults to `+`
    /// and `+!`.
    #[serde(default = "default_exclude")]
    pub exclude: Vec<String>,
    /// Hexagonal motif families excluded when Hexagonal Carlson-Smith tiling is
    /// active (names from `HEX_MOTIF_NAMES`; append `!` for the inverse).
    #[serde(default)]
    pub hex_exclude: Vec<String>,
    #[serde(default)]
    pub debug_tiles: bool,
    /// Draw a red outline around every hexagonal tile's notional boundary.
    /// Only applies to Hexagonal Carlson-Smith tiling.
    #[serde(default)]
    pub outline_hex_tiles: bool,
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
    /// Ordered screen mappings (visual pipeline order). The first mapping is
    /// applied to the tiles, the next to that output, etc.
    #[serde(default)]
    pub mappings: Vec<MappingSpec>,
    // Legacy single-mapping keys, accepted when `mappings` is absent and
    // rewritten as `[[mappings]]` on the next save.
    #[serde(default, rename = "mapping", skip_serializing)]
    legacy_mapping: Option<Mapping>,
    #[serde(default, rename = "gravity_radius", skip_serializing)]
    legacy_gravity_radius: Option<f64>,
    #[serde(default, rename = "gravity_depth", skip_serializing)]
    legacy_gravity_depth: Option<f64>,
    #[serde(default, rename = "gravity_swirl", skip_serializing)]
    legacy_gravity_swirl: Option<f64>,
    #[serde(default, rename = "hyperbolic_scale", skip_serializing)]
    legacy_hyperbolic_scale: Option<f64>,
    #[serde(default, rename = "spin_rate", skip_serializing)]
    legacy_spin_rate: Option<f64>,
    #[serde(default, rename = "zoom_amplitude", skip_serializing)]
    legacy_zoom_amplitude: Option<f64>,
    #[serde(default, rename = "zoom_rate", skip_serializing)]
    legacy_zoom_rate: Option<f64>,
    #[serde(default, rename = "sinusoidal_amplitude", skip_serializing)]
    legacy_sinusoidal_amplitude: Option<f64>,
    #[serde(default, rename = "sinusoidal_scale", skip_serializing)]
    legacy_sinusoidal_scale: Option<f64>,
    #[serde(default, rename = "sinusoidal_angle", skip_serializing)]
    legacy_sinusoidal_angle: Option<f64>,
    #[serde(default, rename = "sinusoidal_cycle", skip_serializing)]
    legacy_sinusoidal_cycle: Option<f64>,
    #[serde(default, rename = "perlin_octaves", skip_serializing)]
    legacy_perlin_octaves: Option<usize>,
    #[serde(default, rename = "perlin_amplitude", skip_serializing)]
    legacy_perlin_amplitude: Option<f64>,
    #[serde(default, rename = "perlin_scale", skip_serializing)]
    legacy_perlin_scale: Option<f64>,
    #[serde(default, rename = "perlin_rate", skip_serializing)]
    legacy_perlin_rate: Option<f64>,
}

fn default_theme() -> Option<String> {
    Some("nord-dark".into())
}
fn default_subdivision_strategy() -> String {
    "symmetric-out".into()
}
fn default_tri_mirror_radius() -> f64 {
    DEFAULT_TRI_MIRROR_RADIUS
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
    vec!["+".to_string(), "+!".to_string()]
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
            tiling: Tiling::CarlsonSmith,
            tri_mirror_radius: default_tri_mirror_radius(),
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
            hex_exclude: Vec::new(),
            debug_tiles: false,
            outline_hex_tiles: false,
            follow_dux_theme: false,
            retry_callback_delay: default_retry_callback_delay(),
            show_settings_on_bg_click: true,
            show_taskbar_icon: true,
            gui: GuiSettings::default(),
            accordions: HashMap::new(),
            config_version: Settings::CURRENT_VERSION,
            mappings: vec![MappingSpec::default()],
            legacy_mapping: None,
            legacy_gravity_radius: None,
            legacy_gravity_depth: None,
            legacy_gravity_swirl: None,
            legacy_hyperbolic_scale: None,
            legacy_spin_rate: None,
            legacy_zoom_amplitude: None,
            legacy_zoom_rate: None,
            legacy_sinusoidal_amplitude: None,
            legacy_sinusoidal_scale: None,
            legacy_sinusoidal_angle: None,
            legacy_sinusoidal_cycle: None,
            legacy_perlin_octaves: None,
            legacy_perlin_amplitude: None,
            legacy_perlin_scale: None,
            legacy_perlin_rate: None,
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
    pub const CURRENT_VERSION: u32 = 6;

    /// Upgrade a deserialized config in memory. Version 1 added the blank
    /// `0` motif, which is opt-in: older configs get it added to `exclude` so
    /// it stays disabled until the user enables it. Version 2 replaced the
    /// flat single-mapping keys with `mappings: Vec<MappingSpec>`; older
    /// flat keys are migrated into a one-element chain. Version 4 widened the
    /// default Settings window. Version 5 added the `tiling` key, which
    /// defaults to `CarlsonSmith` for older files. Version 6 split exclude
    /// entries into regular and inverse variants (`name` vs `name!`); older
    /// family-level exclusions get their inverse names added so the previous
    /// look is preserved. Animation rates are always clamped to
    /// [`MAX_ANIMATION_RATE`].
    fn migrate(mut self) -> Self {
        if self.config_version < 1 {
            if !self.exclude.iter().any(|e| e == BLANK_MOTIF_NAME) {
                self.exclude.push(BLANK_MOTIF_NAME.to_string());
            }
        }
        if self.config_version < 6 {
            let add_square: Vec<String> = self
                .exclude
                .iter()
                .filter_map(|name| {
                    let name = name.trim();
                    if name.is_empty() || name.contains('!') {
                        None
                    } else {
                        Some(format!("{name}!"))
                    }
                })
                .collect();
            for name in add_square {
                if !self.exclude.iter().any(|e| e == &name) {
                    self.exclude.push(name);
                }
            }
            let add_hex: Vec<String> = self
                .hex_exclude
                .iter()
                .filter_map(|name| {
                    let name = name.trim();
                    if name.is_empty() || name.contains('!') {
                        None
                    } else {
                        Some(format!("{name}!"))
                    }
                })
                .collect();
            for name in add_hex {
                if !self.hex_exclude.iter().any(|e| e == &name) {
                    self.hex_exclude.push(name);
                }
            }
        }
        if self.mappings.is_empty() {
            self.mappings.push(self.legacy_mapping_spec());
        }
        // A legacy top-level sinusoidal_cycle applied to all sinusoidal
        // mappings; new configs carry it per mapping.
        if let Some(cycle) = self.legacy_sinusoidal_cycle {
            for spec in &mut self.mappings {
                if spec.is_sinusoidal() {
                    spec.sinusoidal_cycle = cycle;
                }
            }
        }
        // Version 3 widened the default Settings window by 50%.
        if self.config_version < 3 && self.gui.size == Some(OLD_GUI_SIZE) {
            self.gui.size = Some(DEFAULT_GUI_SIZE);
        }
        self.legacy_mapping = None;
        self.legacy_gravity_radius = None;
        self.legacy_gravity_depth = None;
        self.legacy_gravity_swirl = None;
        self.legacy_hyperbolic_scale = None;
        self.legacy_spin_rate = None;
        self.legacy_zoom_amplitude = None;
        self.legacy_zoom_rate = None;
        self.legacy_sinusoidal_amplitude = None;
        self.legacy_sinusoidal_scale = None;
        self.legacy_sinusoidal_angle = None;
        self.legacy_sinusoidal_cycle = None;
        self.legacy_perlin_octaves = None;
        self.legacy_perlin_amplitude = None;
        self.legacy_perlin_scale = None;
        self.legacy_perlin_rate = None;
        if self.config_version < Self::CURRENT_VERSION {
            self.config_version = Self::CURRENT_VERSION;
        }
        self.clamp_values();
        self
    }

    /// Build a mapping spec from the legacy flat config keys.
    fn legacy_mapping_spec(&self) -> MappingSpec {
        let mut spec = MappingSpec::default();
        if let Some(v) = self.legacy_mapping {
            spec.mapping = v;
        }
        if let Some(v) = self.legacy_gravity_radius {
            spec.gravity_radius = v;
        }
        if let Some(v) = self.legacy_gravity_depth {
            spec.gravity_depth = v;
        }
        if let Some(v) = self.legacy_gravity_swirl {
            spec.gravity_swirl = v;
        }
        if let Some(v) = self.legacy_hyperbolic_scale {
            spec.hyperbolic_scale = v;
        }
        if let Some(v) = self.legacy_spin_rate {
            spec.spin_rate = v;
        }
        if let Some(v) = self.legacy_zoom_amplitude {
            spec.zoom_amplitude = v;
        }
        if let Some(v) = self.legacy_zoom_rate {
            spec.zoom_rate = v;
        }
        if let Some(v) = self.legacy_sinusoidal_amplitude {
            spec.sinusoidal_amplitude = v;
        }
        if let Some(v) = self.legacy_sinusoidal_scale {
            spec.sinusoidal_scale = v;
        }
        if let Some(v) = self.legacy_sinusoidal_angle {
            spec.sinusoidal_angle = v;
        }
        if let Some(v) = self.legacy_sinusoidal_cycle {
            spec.sinusoidal_cycle = v;
        }
        if let Some(v) = self.legacy_perlin_octaves {
            spec.perlin_octaves = v;
        }
        if let Some(v) = self.legacy_perlin_amplitude {
            spec.perlin_amplitude = v;
        }
        if let Some(v) = self.legacy_perlin_scale {
            spec.perlin_scale = v;
        }
        if let Some(v) = self.legacy_perlin_rate {
            spec.perlin_rate = v;
        }
        spec
    }

    /// Clamp the rotation, resorption and mutation rates to
    /// [`MAX_ANIMATION_RATE`].
    pub fn clamp_rates(&mut self) {
        self.rotation_rate = self.rotation_rate.min(MAX_ANIMATION_RATE);
        self.resorption_rate = self.resorption_rate.min(MAX_ANIMATION_RATE);
        self.mutation_rate = self.mutation_rate.min(MAX_ANIMATION_RATE);
    }

    /// Clamp all values with hard limits: animation rates, each mapping's
    /// parameters (sinusoidal amplitude ±0.25, Perlin ranges) and the
    /// sinusoidal wave cycle rate (limited to ±5 Hz).
    pub fn clamp_values(&mut self) {
        self.clamp_rates();
        for spec in &mut self.mappings {
            spec.clamp();
        }
        self.tri_mirror_radius = crate::truchet::config::clamp_tri_mirror_radius(self.tri_mirror_radius);
        // TriMirror strategies only exist for Hexagonal Carlson-Smith tiling.
        // Switching back to the square tiling falls back to symmetric-in.
        if self.tiling == Tiling::CarlsonSmith
            && matches!(
                self.subdivision_strategy.as_str(),
                "tri-mirror" | "tri-mirror-radius"
            )
        {
            self.subdivision_strategy = "symmetric-in".to_string();
        }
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

    fn exclude_masks(&self) -> Result<(u16, u16), String> {
        let mut regular = 0u16;
        let mut inverse = 0u16;
        for raw in &self.exclude {
            let name = raw.trim();
            if name.is_empty() {
                continue;
            }
            let (index, invert) = parse_square_motif_variant(name).ok_or_else(|| {
                format!(
                    "unknown tile name '{name}' in exclude (expected one of: {}; append '!' for the inverse)",
                    CARLSON_MOTIF_NAMES.join(", ")
                )
            })?;
            if invert {
                inverse |= 1u16 << index;
            } else {
                regular |= 1u16 << index;
            }
        }
        if regular == ALL_MOTIFS_MASK {
            return Err("cannot exclude all tile motifs".to_string());
        }
        if inverse == ALL_MOTIFS_MASK {
            return Err("cannot exclude all inverted tile motifs".to_string());
        }
        Ok((regular, inverse))
    }

    fn hex_exclude_masks(&self) -> Result<(u16, u16), String> {
        let mut regular = 0u16;
        let mut inverse = 0u16;
        for raw in &self.hex_exclude {
            let name = raw.trim();
            if name.is_empty() {
                continue;
            }
            let (index, invert) = parse_hex_motif_variant(name).ok_or_else(|| {
                format!(
                    "unknown hex tile name '{name}' in hex_exclude (expected one of: {}; append '!' for the inverse)",
                    HEX_MOTIF_NAMES.join(", ")
                )
            })?;
            if invert {
                inverse |= 1u16 << index;
            } else {
                regular |= 1u16 << index;
            }
        }
        if regular == ALL_HEX_MOTIFS_MASK {
            return Err("cannot exclude all hex tile motifs".to_string());
        }
        if inverse == ALL_HEX_MOTIFS_MASK {
            return Err("cannot exclude all inverted hex tile motifs".to_string());
        }
        Ok((regular, inverse))
    }

    /// Build the render config used by the pattern engine.
    pub fn to_config(&self) -> Result<Config, String> {
        let (fg, bg) = self.resolve_colors()?;
        let mut specs: Vec<MappingSpec> = self
            .mappings
            .iter()
            .filter(|spec| spec.enabled)
            .cloned()
            .collect();
        for spec in &mut specs {
            spec.clamp();
        }
        if specs.is_empty() {
            // All mappings disabled: fall back to a single Linear mapping.
            specs.push(MappingSpec::default());
        }
        let strategy_name = if self.tiling == Tiling::CarlsonSmith
            && matches!(
                self.subdivision_strategy.as_str(),
                "tri-mirror" | "tri-mirror-radius"
            )
        {
            "symmetric-in"
        } else {
            self.subdivision_strategy.as_str()
        };
        let (excluded, excluded_inverse) = self.exclude_masks()?;
        let (hex_excluded, hex_excluded_inverse) = self.hex_exclude_masks()?;
        Ok(Config {
            base: self.tile_size.max(1),
            passes: self.passes,
            probability: self.probability.clamp(0.0, 1.0),
            subdivision_strategy: subdivision_strategy_from_name(strategy_name),
            tri_mirror_radius: crate::truchet::config::clamp_tri_mirror_radius(self.tri_mirror_radius),
            tiling: self.tiling,
            fg,
            bg,
            debug_tiles: self.debug_tiles,
            outline_hex_tiles: self.outline_hex_tiles,
            excluded,
            excluded_inverse,
            hex_excluded,
            hex_excluded_inverse,
            mappings: MappingChain::try_from_slice(&specs)?,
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
        SubdivisionStrategy::TriMirror => "tri-mirror",
        SubdivisionStrategy::TriMirrorRadius => "tri-mirror-radius",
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
        "tri-mirror" => SubdivisionStrategy::TriMirror,
        "tri-mirror-radius" => SubdivisionStrategy::TriMirrorRadius,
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
