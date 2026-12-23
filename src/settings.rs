//! Shared configuration and types used by **both** halves of this project:
//!
//! * the wallpaper daemon (`carlson-smith-wayland-live-wallpaper`), and
//! * the independent Settings GUI process (`carlson-smith-wallpaper-settings`).
//!
//! The two processes are otherwise independent: the GUI owns the config file
//! (it is the only one that writes it), and the daemon only reads it.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::settings::theme::theme_from_name;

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

/// How the planar pattern is mapped onto the screen.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Mapping {
    /// Straight Euclidean tiling (default).
    #[default]
    Linear,
    /// Conformal hyperbolic warp: cells shrink toward two opposite ideal
    /// points, like hyperbolic graph paper in the Poincare disk.
    Hyperbolic,
    /// Gravity-well warp: the pattern is stretched along the surface of a
    /// 1/R potential funnel and wound around it by an orbital swirl.
    Gravity,
}

impl Mapping {
    /// Whether this mapping warps the pattern through a sampling LUT.
    pub fn is_warped(self) -> bool {
        matches!(self, Mapping::Hyperbolic | Mapping::Gravity)
    }
}

/// How the subdivision probability varies across the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubdivisionStrategy {
    /// Uniform probability.
    None,
    /// 1 at the left edge, 0 at the right edge.
    Left,
    /// 0 at the left edge, 1 at the right edge.
    Right,
    /// 0 at the centre of the screen, 1 at the four corners.
    Radius,
    /// 1 at the centre of the screen, 0 at the four corners.
    RadiusInv,
    /// 1 at the centre, 0 at the top-left corner; the top-left quarter is
    /// mirrored into the other three quarters.
    SymmetricIn,
    /// 0 at the centre, 1 at the top-left corner; the top-left quarter is
    /// mirrored into the other three quarters.
    SymmetricOut,
}

impl SubdivisionStrategy {
    /// Whether the pattern is built from the top-left quarter and mirrored.
    pub fn is_symmetric(self) -> bool {
        matches!(
            self,
            SubdivisionStrategy::SymmetricIn | SubdivisionStrategy::SymmetricOut
        )
    }
}

/// Default background: navy.
pub const DEFAULT_BG: u32 = 0xFF_22_30_4F;
/// Default foreground: black.
pub const DEFAULT_FG: u32 = 0xFF_00_00_00;

/// Pattern rendering configuration (shared contract between GUI and daemon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub base: usize,
    pub passes: usize,
    pub probability: f64,
    pub fg: u32,
    pub bg: u32,
    pub debug_tiles: bool,
    /// Bit i excludes `CARLSON_MOTIFS[i]` (and its colour inverse).
    pub excluded: u16,
    /// Screen mapping of the pattern.
    pub mapping: Mapping,
    /// How the subdivision probability varies across the screen.
    pub subdivision_strategy: SubdivisionStrategy,
    /// Gravity mapping: throat radius as a fraction of `min(w, h)`.
    pub gravity_radius: f64,
    /// Gravity mapping: depth (slope multiplier at the throat).
    pub gravity_depth: f64,
    /// Gravity mapping: swirl angle at the well centre (radians).
    pub gravity_swirl: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            base: 128,
            passes: 3,
            probability: 0.5,
            fg: DEFAULT_FG,
            bg: DEFAULT_BG,
            debug_tiles: false,
            excluded: 0,
            mapping: Mapping::Linear,
            subdivision_strategy: SubdivisionStrategy::None,
            gravity_radius: default_gravity_radius(),
            gravity_depth: default_gravity_depth(),
            gravity_swirl: default_gravity_swirl(),
        }
    }
}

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

/// Carlson's fifteen winged tile motifs (Figure 7 of the Bridges 2018 paper),
/// in the package's `SquareTileNameMapping` order. Every other perfect matching
/// is deliberately excluded; colour inverses are produced at render time by
/// parity, not by extra motifs.
pub const CARLSON_MOTIFS: &[&[(usize, usize)]] = &[
    &[(1, 2), (3, 4), (5, 6), (7, 8)], // +.
    &[(1, 2), (3, 4), (5, 8), (6, 7)], // fnw
    &[(1, 2), (3, 6), (4, 5), (7, 8)], // fne
    &[(1, 2), (3, 8), (4, 5), (6, 7)], // tn
    &[(1, 2), (3, 8), (4, 7), (5, 6)], // -
    &[(1, 4), (2, 3), (5, 6), (7, 8)], // fse
    &[(1, 4), (2, 3), (5, 8), (6, 7)], // /
    &[(1, 6), (2, 3), (4, 5), (7, 8)], // te
    &[(1, 6), (2, 5), (3, 4), (7, 8)], // |
    &[(1, 6), (2, 5), (3, 8), (4, 7)], // +
    &[(1, 8), (2, 3), (4, 5), (6, 7)], // x.
    &[(1, 8), (2, 3), (4, 7), (5, 6)], // ts
    &[(1, 8), (2, 5), (3, 4), (6, 7)], // tw
    &[(1, 8), (2, 7), (3, 4), (5, 6)], // fsw
    &[(1, 8), (2, 7), (3, 6), (4, 5)], // \
];

/// The contact-sheet names, in the same order as `CARLSON_MOTIFS`.
pub const CARLSON_MOTIF_NAMES: [&str; 15] = [
    "+.", "fnw", "fne", "tn", "-", "fse", "/", "te", "|", "+", "x.", "ts", "tw", "fsw", "\\",
];

/// Index of a motif by its contact-sheet name.
pub fn motif_index(name: &str) -> Option<usize> {
    CARLSON_MOTIF_NAMES.iter().position(|&n| n == name)
}

/// Motif indices grouped by tile family for display, one group per row:
/// the four `fn*` frowns, the four `t*` T-junctions, `/` and `\`, `-` and `|`,
/// then the remaining `+.`, `+` and `x.`. Covers every motif exactly once.
pub const CARLSON_MOTIF_GROUPS: [&[usize]; 5] = [
    &[1, 2, 5, 13],  // fnw, fne, fse, fsw
    &[3, 7, 11, 12], // tn, te, ts, tw
    &[6, 14],        // /, \
    &[4, 8],         // -, |
    &[0, 9, 10],     // +., +, x.
];

/// Motif indices in display order (groups flattened).
pub fn motif_display_order() -> Vec<usize> {
    CARLSON_MOTIF_GROUPS
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect()
}

/// Where the Settings window was last placed, per output, plus last-used output.
///
/// Kept for compatibility with older config files; the client can no longer
/// position a normal (xdg_toplevel) window, so only the window size is applied.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GuiSettings {
    #[serde(default)]
    pub last_output: Option<String>,
    #[serde(default)]
    pub positions: HashMap<String, [f32; 2]>,
    /// Last known window size in logical pixels.
    #[serde(default)]
    pub size: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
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
    #[serde(default = "default_probability")]
    pub probability: f64,
    #[serde(default = "default_tile_size")]
    pub tile_size: usize,
    #[serde(default = "default_passes")]
    pub passes: usize,
    #[serde(default)]
    pub rotation_rate: usize,
    #[serde(default = "default_schedule")]
    pub rotation_type: String,
    #[serde(default)]
    pub resorption_rate: usize,
    #[serde(default = "default_schedule")]
    pub resorption_type: String,
    /// Tile-shape mutation: random tiles replaced with a random different
    /// motif. (These keys used to mean the resorption animation; they mean
    /// tile-shape replacement again now, so old configs map onto it.)
    #[serde(default)]
    pub mutation_rate: usize,
    #[serde(default = "default_schedule")]
    pub mutation_type: String,
    #[serde(default)]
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
    #[serde(default)]
    pub gui: GuiSettings,
    /// Open/closed state of the Settings window's collapsible sections,
    /// keyed by section id (e.g. "appearance"). Serialized as the
    /// `[accordions]` table.
    #[serde(default)]
    pub accordions: HashMap<String, bool>,
}

fn default_subdivision_strategy() -> String {
    "none".into()
}
fn default_probability() -> f64 {
    0.5
}
fn default_tile_size() -> usize {
    128
}
fn default_passes() -> usize {
    3
}
fn default_schedule() -> String {
    "batch".into()
}
fn default_retry_callback_delay() -> f64 {
    30.0
}
fn default_gravity_radius() -> f64 {
    0.2
}
fn default_gravity_depth() -> f64 {
    3.0
}
fn default_gravity_swirl() -> f64 {
    1.2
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
            theme: None,
            fg: None,
            bg: None,
            subdivision_strategy: default_subdivision_strategy(),
            mapping: Mapping::default(),
            gravity_radius: default_gravity_radius(),
            gravity_depth: default_gravity_depth(),
            gravity_swirl: default_gravity_swirl(),
            probability: default_probability(),
            tile_size: default_tile_size(),
            passes: default_passes(),
            rotation_rate: 0,
            rotation_type: default_schedule(),
            resorption_rate: 0,
            resorption_type: default_schedule(),
            mutation_rate: 0,
            mutation_type: default_schedule(),
            exclude: Vec::new(),
            debug_tiles: false,
            follow_dux_theme: false,
            retry_callback_delay: default_retry_callback_delay(),
            gui: GuiSettings::default(),
            accordions: HashMap::new(),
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
    /// Load from disk, falling back to defaults if missing or unreadable.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Settings>(&text) {
                Ok(s) => s,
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
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = dir.join(".config.toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Serialize to TOML (used to share the daemon's effective settings with
    /// the Settings GUI over D-Bus).
    pub fn to_toml_string(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Parse from TOML (inverse of [`Self::to_toml_string`]).
    pub fn from_toml_str(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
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
        let all = (1u16 << CARLSON_MOTIF_NAMES.len()) - 1;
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
mod tests {
    use super::*;

    #[test]
    fn settings_toml_round_trip() {
        let mut s = Settings::default();
        s.theme = Some("nord-dark".into());
        s.probability = 0.75;
        s.exclude = vec!["+".into(), "-".into()];
        s.gui.size = Some([420.0, 620.0]);
        s.gui.positions.insert("DP-1".into(), [10.0, 20.0]);
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.theme.as_deref(), Some("nord-dark"));
        assert_eq!(back.probability, 0.75);
        assert_eq!(back.exclude, vec!["+", "-"]);
        assert_eq!(back.gui.size, Some([420.0, 620.0]));
        assert_eq!(back.gui.positions.get("DP-1"), Some(&[10.0, 20.0]));
    }

    #[test]
    fn accordion_state_round_trips_as_its_own_section() {
        let mut s = Settings::default();
        s.accordions.insert("appearance".into(), true);
        s.accordions.insert("advanced".into(), false);
        let text = toml::to_string_pretty(&s).unwrap();
        assert!(text.contains("[accordions]"), "expected an [accordions] table:\n{text}");
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.accordions.get("appearance"), Some(&true));
        assert_eq!(back.accordions.get("advanced"), Some(&false));
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Settings = toml::from_str("probability = 0.2\n").unwrap();
        assert_eq!(s.probability, 0.2);
        assert_eq!(s.tile_size, 128);
        assert_eq!(s.subdivision_strategy, "none");
    }

    /// `subdivision_strategy` round-trips, and the old `gradient` key is still
    /// accepted (the daemon used to be launched with `--gradient`).
    #[test]
    fn subdivision_strategy_round_trips_and_accepts_legacy_gradient_key() {
        let s: Settings = toml::from_str("subdivision_strategy = \"symmetric-in\"\n").unwrap();
        assert_eq!(s.subdivision_strategy, "symmetric-in");
        let s: Settings = toml::from_str("gradient = \"radius\"\n").unwrap();
        assert_eq!(s.subdivision_strategy, "radius");
        let text = toml::to_string_pretty(&s).unwrap();
        assert!(text.contains("subdivision_strategy"), "expected the new key:\n{text}");
        assert!(!text.contains("gradient"), "the old key must not be written:\n{text}");
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.subdivision_strategy, "radius");
    }

    #[test]
    fn symmetric_subdivision_strategies_parse() {
        for name in ["symmetric-in", "symmetric-out"] {
            let s = subdivision_strategy_from_name(name);
            assert!(s.is_symmetric());
            assert_eq!(subdivision_strategy_name(s), name);
        }
        assert!(!subdivision_strategy_from_name("radius-inv").is_symmetric());
        assert!(!subdivision_strategy_from_name("none").is_symmetric());
    }

    #[test]
    fn gravity_parameters_round_trip_and_default() {
        let s: Settings = toml::from_str("mapping = \"gravity\"\n").unwrap();
        assert_eq!(s.mapping, Mapping::Gravity);
        assert_eq!(s.gravity_radius, 0.2);
        assert_eq!(s.gravity_depth, 3.0);
        assert_eq!(s.gravity_swirl, 1.2);

        let mut s = Settings::default();
        s.gravity_radius = 0.35;
        s.gravity_depth = 5.5;
        s.gravity_swirl = -0.8;
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(
            (back.gravity_radius, back.gravity_depth, back.gravity_swirl),
            (0.35, 5.5, -0.8)
        );
    }

    #[test]
    fn old_position_fields_are_ignored_gracefully() {
        let s: Settings =
            toml::from_str("[gui]\nlast_output = \"DP-1\"\n\n[gui.positions]\nDP-1 = [1.0, 2.0]\n")
                .unwrap();
        assert_eq!(s.gui.last_output.as_deref(), Some("DP-1"));
        assert_eq!(s.gui.size, None);
    }

    /// The mutation_* keys mean tile-shape replacement again; they are
    /// independent of the resorption_* fields.
    #[test]
    fn mutation_keys_map_to_tile_shape_mutation() {
        let s: Settings = toml::from_str(
            "resorption_rate = 3\nresorption_type = \"continuous\"\nmutation_rate = 7\nmutation_type = \"batch\"\n",
        )
        .unwrap();
        assert_eq!(s.resorption_rate, 3);
        assert_eq!(s.resorption_type, "continuous");
        assert_eq!(s.mutation_rate, 7);
        assert_eq!(s.mutation_type, "batch");

        // Defaults: both animations off.
        let s = Settings::default();
        assert_eq!(s.resorption_rate, 0);
        assert_eq!(s.mutation_rate, 0);
    }

    #[test]
    fn motif_groups_cover_every_motif_once() {
        let mut seen: Vec<usize> = motif_display_order();
        seen.sort_unstable();
        assert_eq!(seen, (0..CARLSON_MOTIF_NAMES.len()).collect::<Vec<_>>());
        // Related tiles share a group.
        for group in CARLSON_MOTIF_GROUPS {
            let names: Vec<&str> = group.iter().map(|&i| CARLSON_MOTIF_NAMES[i]).collect();
            assert!(
                names.iter().all(|n| n.starts_with('f'))
                    || names.iter().all(|n| n.starts_with('t'))
                    || names.iter().all(|n| *n == "/" || *n == "\\")
                    || names.iter().all(|n| *n == "-" || *n == "|")
                    || names.iter().all(|n| ["+.", "+", "x."].contains(n)),
                "mixed family in group {names:?}"
            );
        }
    }

    #[test]
    fn durations_parse() {
        assert_eq!(parse_duration_secs("30s").unwrap(), 30.0);
        assert_eq!(parse_duration_secs("500ms").unwrap(), 0.5);
        assert_eq!(parse_duration_secs("2m").unwrap(), 120.0);
        assert_eq!(parse_duration_secs("12").unwrap(), 12.0);
        assert!(parse_duration_secs("30x").is_err());
        assert!(parse_duration_secs("abc").is_err());
    }

    #[test]
    fn to_config_resolves_theme_and_exclude() {
        let mut s = Settings::default();
        s.theme = Some("nord-dark".into());
        s.exclude = vec!["+".into()];
        let cfg = s.to_config().unwrap();
        assert_eq!(cfg.excluded, 1u16 << 9); // "+"
        let (fg, bg) = s.resolve_colors().unwrap();
        assert_eq!((fg, bg), (0xFF2E3440, 0xFF3B4252));
    }
}
