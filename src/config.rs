//! Persistent configuration for the wallpaper and its Settings GUI.
//!
//! Stored as TOML at `~/.config/carlson-smith-wayland-live-wallpaper/config.toml`.
//! Precedence at startup is: built-in defaults < config file < explicit CLI args.
//! The Settings GUI edits these values and writes them back, so they become the
//! new defaults for future invocations.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::args::{theme_from_name, theme_name, Args, ScheduleTypeArg};
use crate::truchet::{motif_index, parse_color, Config, Gradient, CARLSON_MOTIF_NAMES};

/// Where the GUI window was last placed, per output, plus the last-used output.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GuiSettings {
    /// Output name (e.g. "DP-1") the GUI was last shown on.
    #[serde(default)]
    pub last_output: Option<String>,
    /// Per-output top-left window position in logical pixels.
    #[serde(default)]
    pub positions: HashMap<String, [f32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub fg: Option<String>,
    #[serde(default)]
    pub bg: Option<String>,
    #[serde(default = "default_gradient")]
    pub gradient: String,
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
    pub mutation_rate: usize,
    #[serde(default = "default_schedule")]
    pub mutation_type: String,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub debug_tiles: bool,
    #[serde(default)]
    pub gui: GuiSettings,
}

fn default_gradient() -> String {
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

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: None,
            fg: None,
            bg: None,
            gradient: default_gradient(),
            probability: default_probability(),
            tile_size: default_tile_size(),
            passes: default_passes(),
            rotation_rate: 0,
            rotation_type: default_schedule(),
            mutation_rate: 0,
            mutation_type: default_schedule(),
            exclude: Vec::new(),
            debug_tiles: false,
            gui: GuiSettings::default(),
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
                    eprintln!("warning: could not parse {}: {e}; using defaults", path.display());
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Atomically write the settings to disk (temp file + rename).
    pub fn save(&self) -> std::io::Result<()> {
        let Some(dir) = config_dir() else {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no config dir"));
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

    /// Override only the CLI options that were explicitly provided on the
    /// command line (so CLI *defaults* don't clobber the config file).
    pub fn apply_cli(&mut self, args: &Args, matches: &clap::ArgMatches) {
        use clap::parser::ValueSource;
        let explicit = |name: &str| matches.value_source(name) == Some(ValueSource::CommandLine);

        if explicit("theme") {
            self.theme = args.theme.map(theme_name);
        }
        if explicit("fg") {
            self.fg = args.fg.clone();
        }
        if explicit("bg") {
            self.bg = args.bg.clone();
        }
        if explicit("gradient") {
            self.gradient = gradient_name(args.gradient);
        }
        if explicit("probability") {
            self.probability = args.probability;
        }
        if explicit("tile-size") {
            self.tile_size = args.tile_size;
        }
        if explicit("passes") {
            self.passes = args.passes;
        }
        if explicit("rotation-rate") {
            self.rotation_rate = args.rotation_rate;
        }
        if explicit("rotation-type") {
            self.rotation_type = schedule_name(args.rotation_type);
        }
        if explicit("mutation-rate") {
            self.mutation_rate = args.mutation_rate;
        }
        if explicit("mutation-type") {
            self.mutation_type = schedule_name(args.mutation_type);
        }
        if explicit("exclude") {
            self.exclude = args
                .exclude
                .as_deref()
                .unwrap_or("")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if explicit("debug-tiles") {
            self.debug_tiles = args.debug_tiles;
        }
    }

    pub fn rotation_schedule(&self) -> ScheduleTypeArg {
        schedule_from_name(&self.rotation_type)
    }
    pub fn mutation_schedule(&self) -> ScheduleTypeArg {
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
            gradient: gradient_from_name(&self.gradient),
            fg,
            bg,
            debug_tiles: self.debug_tiles,
            excluded: self.exclude_mask()?,
        })
    }
}

pub fn gradient_name(g: crate::args::GradientArg) -> String {
    use crate::args::GradientArg;
    match g {
        GradientArg::None => "none",
        GradientArg::Left => "left",
        GradientArg::Right => "right",
        GradientArg::Radius => "radius",
        GradientArg::RadiusInv => "radius-inv",
    }
    .to_string()
}

pub fn gradient_from_name(s: &str) -> Gradient {
    match s {
        "left" => Gradient::Left,
        "right" => Gradient::Right,
        "radius" => Gradient::Radius,
        "radius-inv" => Gradient::RadiusInv,
        _ => Gradient::None,
    }
}

pub fn schedule_name(s: ScheduleTypeArg) -> String {
    match s {
        ScheduleTypeArg::Batch => "batch",
        ScheduleTypeArg::Continuous => "continuous",
    }
    .to_string()
}

pub fn schedule_from_name(s: &str) -> ScheduleTypeArg {
    match s {
        "continuous" => ScheduleTypeArg::Continuous,
        _ => ScheduleTypeArg::Batch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    #[test]
    fn settings_toml_round_trip() {
        let mut s = Settings::default();
        s.theme = Some("nord".into());
        s.probability = 0.75;
        s.exclude = vec!["+".into(), "-".into()];
        s.gui.last_output = Some("DP-1".into());
        s.gui.positions.insert("DP-1".into(), [10.0, 20.0]);
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.theme.as_deref(), Some("nord"));
        assert_eq!(back.probability, 0.75);
        assert_eq!(back.exclude, vec!["+", "-"]);
        assert_eq!(back.gui.positions.get("DP-1"), Some(&[10.0, 20.0]));
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Settings = toml::from_str("probability = 0.2\n").unwrap();
        assert_eq!(s.probability, 0.2);
        assert_eq!(s.tile_size, 128);
        assert_eq!(s.gradient, "none");
    }

    #[test]
    fn cli_overrides_only_explicit_args() {
        // Config file says probability 0.9; CLI only sets --passes 5.
        let mut s = Settings::default();
        s.probability = 0.9;
        let matches = Args::command().get_matches_from(["prog", "--passes", "5"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        s.apply_cli(&args, &matches);
        assert_eq!(s.passes, 5);
        assert_eq!(s.probability, 0.9, "CLI default must not clobber config");
    }

    #[test]
    fn to_config_resolves_theme_and_exclude() {
        let mut s = Settings::default();
        s.theme = Some("nord".into());
        s.exclude = vec!["+".into()];
        let cfg = s.to_config().unwrap();
        assert_eq!(cfg.excluded, 1u16 << 9); // "+"
        let (fg, bg) = s.resolve_colors().unwrap();
        assert_eq!((fg, bg), (0xFF2E3440, 0xFF3B4252));
    }
}
