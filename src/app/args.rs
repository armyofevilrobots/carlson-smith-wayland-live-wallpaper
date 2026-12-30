//! Command line interface for the wallpaper daemon.

use std::path::PathBuf;

use crate::settings::theme::{theme_name, ThemeArg};
use crate::settings::{
    motif_index, schedule_name, subdivision_strategy_name, ScheduleType, SubdivisionStrategy,
    ALL_MOTIFS_MASK, CARLSON_MOTIF_NAMES, MAX_ANIMATION_RATE, MAX_SINUSOIDAL_CYCLE,
    MIN_SINUSOIDAL_CYCLE,
};
use crate::truchet::config::{
    MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_SCALE, MAX_SINUSOIDAL_AMPLITUDE,
    MIN_PERLIN_AMPLITUDE, MIN_PERLIN_OCTAVES, MIN_PERLIN_SCALE, MIN_SINUSOIDAL_AMPLITUDE,
};
use clap::{Parser, ValueEnum};

use crate::settings::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum SubdivisionStrategyArg {
    None,
    Left,
    Right,
    Radius,
    RadiusInv,
    SymmetricIn,
    SymmetricOut,
}

impl From<SubdivisionStrategyArg> for SubdivisionStrategy {
    fn from(g: SubdivisionStrategyArg) -> Self {
        match g {
            SubdivisionStrategyArg::None => SubdivisionStrategy::None,
            SubdivisionStrategyArg::Left => SubdivisionStrategy::Left,
            SubdivisionStrategyArg::Right => SubdivisionStrategy::Right,
            SubdivisionStrategyArg::Radius => SubdivisionStrategy::Radius,
            SubdivisionStrategyArg::RadiusInv => SubdivisionStrategy::RadiusInv,
            SubdivisionStrategyArg::SymmetricIn => SubdivisionStrategy::SymmetricIn,
            SubdivisionStrategyArg::SymmetricOut => SubdivisionStrategy::SymmetricOut,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ScheduleTypeArg {
    /// Apply `*-rate` operations in one batch each second.
    Batch,
    /// Apply one operation at a time, spaced evenly (default).
    Continuous,
}

impl From<ScheduleTypeArg> for ScheduleType {
    fn from(s: ScheduleTypeArg) -> Self {
        match s {
            ScheduleTypeArg::Batch => ScheduleType::Batch,
            ScheduleTypeArg::Continuous => ScheduleType::Continuous,
        }
    }
}

fn parse_retry_delay(s: &str) -> Result<f64, String> {
    crate::settings::parse_duration_secs(s).map(|secs| secs.max(0.1))
}

/// Parse an animation rate: an integer between 0 and
/// [`MAX_ANIMATION_RATE`] operations per second.
fn parse_rate(s: &str) -> Result<usize, String> {
    let value: usize = s.parse().map_err(|_| {
        format!("invalid rate '{s}' (expected an integer 0..={MAX_ANIMATION_RATE})")
    })?;
    if value > MAX_ANIMATION_RATE {
        return Err(format!(
            "rate {value} exceeds the maximum of {MAX_ANIMATION_RATE}/s"
        ));
    }
    Ok(value)
}

/// Parse the sinusoidal amplitude, limited to ±0.25.
fn parse_sinusoidal_amplitude(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid amplitude '{s}' (expected a number)"))?;
    if !(MIN_SINUSOIDAL_AMPLITUDE..=MAX_SINUSOIDAL_AMPLITUDE).contains(&value) {
        return Err(format!(
            "amplitude {value} must be between {MIN_SINUSOIDAL_AMPLITUDE} and {MAX_SINUSOIDAL_AMPLITUDE}"
        ));
    }
    Ok(value)
}

/// Parse the sinusoidal wave cycle rate, limited to ±5 Hz.
fn parse_sinusoidal_cycle(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid cycle rate '{s}' (expected a number)"))?;
    if !(MIN_SINUSOIDAL_CYCLE..=MAX_SINUSOIDAL_CYCLE).contains(&value) {
        return Err(format!(
            "cycle rate {value} must be between {MIN_SINUSOIDAL_CYCLE} and {MAX_SINUSOIDAL_CYCLE}"
        ));
    }
    Ok(value)
}

/// Parse the Perlin octave count, limited to [`MIN_PERLIN_OCTAVES`]..=[`MAX_PERLIN_OCTAVES`].
fn parse_perlin_octaves(s: &str) -> Result<usize, String> {
    let value: usize = s.parse().map_err(|_| {
        format!(
            "invalid octave count '{s}' (expected an integer {MIN_PERLIN_OCTAVES}..={MAX_PERLIN_OCTAVES})"
        )
    })?;
    if !(MIN_PERLIN_OCTAVES..=MAX_PERLIN_OCTAVES).contains(&value) {
        return Err(format!(
            "octaves {value} must be between {MIN_PERLIN_OCTAVES} and {MAX_PERLIN_OCTAVES}"
        ));
    }
    Ok(value)
}

/// Parse the Perlin displacement amplitude in largest-tile widths.
fn parse_perlin_amplitude(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid amplitude '{s}' (expected a number)"))?;
    if !(MIN_PERLIN_AMPLITUDE..=MAX_PERLIN_AMPLITUDE).contains(&value) {
        return Err(format!(
            "amplitude {value} must be between {MIN_PERLIN_AMPLITUDE} and {MAX_PERLIN_AMPLITUDE}"
        ));
    }
    Ok(value)
}

/// Parse the Perlin noise scale (noise cells per largest tile).
fn parse_perlin_scale(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid scale '{s}' (expected a number)"))?;
    if !(MIN_PERLIN_SCALE..=MAX_PERLIN_SCALE).contains(&value) {
        return Err(format!(
            "scale {value} must be between {MIN_PERLIN_SCALE} and {MAX_PERLIN_SCALE}"
        ));
    }
    Ok(value)
}

#[derive(Parser, Debug)]
#[command(name = "carlson-smith-wayland-live-wallpaper")]
#[command(about = "Wayland layer-shell background with a Carlson multi-scale Truchet pattern")]
pub struct Args {
    /// Write a debug contact sheet of the tile motifs (the 15 Carlson motifs plus the blank `0`) to this PNG and exit.
    #[arg(long)]
    pub sheet: Option<String>,

    /// Render a single static frame to this PNG and exit (uses --width/--height).
    #[arg(long)]
    pub dump: Option<String>,

    /// Width for --dump (pixels).
    #[arg(long, default_value_t = 1920)]
    pub width: usize,

    /// Height for --dump (pixels).
    #[arg(long, default_value_t = 1080)]
    pub height: usize,

    /// How the pattern is mapped onto the screen: linear, hyperbolic, gravity, sinusoidal,
    /// sinusoidal-angle or perlin-displacement.
    #[arg(long, value_enum, default_value_t = crate::settings::Mapping::Linear)]
    pub mapping: crate::settings::Mapping,

    /// Gravity mapping: throat radius as a fraction of the shorter screen side.
    #[arg(long, default_value_t = 0.2)]
    pub gravity_radius: f64,

    /// Gravity mapping: depth (slope multiplier at the throat).
    #[arg(long, default_value_t = 3.0)]
    pub gravity_depth: f64,

    /// Gravity mapping: swirl angle at the well centre, in radians.
    #[arg(long, default_value_t = 1.2, allow_negative_numbers = true)]
    pub gravity_swirl: f64,

    /// Sinusoidal mapping: amplitude of the coordinate scaling (-0.25 to 0.25).
    #[arg(long, default_value_t = 0.25, value_parser = parse_sinusoidal_amplitude, allow_negative_numbers = true)]
    pub sinusoidal_amplitude: f64,

    /// Sinusoidal mapping: angular scale k (radians per largest tile).
    #[arg(long, default_value_t = 1.0)]
    pub sinusoidal_scale: f64,

    /// Sinusoidal-angle mapping: direction in degrees (0 = X axis, 90 = Y axis).
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    pub sinusoidal_angle: f64,

    /// Sinusoidal mappings: cycles of 2π per second at the display centre
    /// (-5.0 to 5.0; 0 = static, positive moves waves outward, negative inward).
    #[arg(long, default_value_t = 0.0, value_parser = parse_sinusoidal_cycle, allow_negative_numbers = true)]
    pub sinusoidal_cycle: f64,

    /// Perlin-displacement mapping: number of noise octaves (1-8).
    #[arg(long, default_value_t = 4, value_parser = parse_perlin_octaves)]
    pub perlin_octaves: usize,

    /// Perlin-displacement mapping: displacement amplitude in largest-tile widths (-1.0 to 1.0).
    #[arg(long, default_value_t = 0.5, value_parser = parse_perlin_amplitude, allow_negative_numbers = true)]
    pub perlin_amplitude: f64,

    /// Perlin-displacement mapping: noise scale (noise cells per largest tile, 0.01-8.0).
    #[arg(long, default_value_t = 1.0, value_parser = parse_perlin_scale)]
    pub perlin_scale: f64,

    /// Subdivision strategy controlling how the subdivision probability varies across the
    /// screen: uniform (none), horizontal (left/right), radial (radius/radius-inv) or
    /// mirrored quadrants (symmetric-in/symmetric-out).
    #[arg(
        long,
        alias = "gradient",
        value_enum,
        default_value_t = SubdivisionStrategyArg::SymmetricOut
    )]
    pub subdivision_strategy: SubdivisionStrategyArg,

    /// Base subdivision probability (0.0-1.0), multiplied by the subdivision-strategy factor.
    #[arg(long, default_value_t = 0.9)]
    pub probability: f64,

    /// Size of the largest (level 0) tile in pixels.
    #[arg(long, default_value_t = 180)]
    pub tile_size: usize,

    /// Color theme (sets default fg/bg colors).
    #[arg(long, value_enum, default_value = "nord-dark")]
    pub theme: Option<ThemeArg>,

    /// Foreground (ink/shape) color: #rrggbb or a named color. Overrides --theme.
    #[arg(long)]
    pub fg: Option<String>,

    /// Background color: #rrggbb or a named color. Overrides --theme.
    #[arg(long)]
    pub bg: Option<String>,

    /// Number of subdivision passes (levels added beyond the base grid).
    #[arg(long, default_value_t = 3)]
    pub passes: usize,

    /// Random tiles to rotate 90 degrees per second (0-50; 0 = static).
    #[arg(long, default_value_t = 5, value_parser = parse_rate)]
    pub rotation_rate: usize,

    /// How rotations are scheduled: `batch` (all per second at once) or
    /// `continuous` (one tile at a time, evenly spaced).
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Continuous)]
    pub rotation_type: ScheduleTypeArg,

    /// Tiles to resorb per second (0-50; subdivide or rejoin; 0 = disabled).
    #[arg(long, default_value_t = 3, value_parser = parse_rate)]
    pub resorption_rate: usize,

    /// How resorption is scheduled: `batch` or `continuous`.
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Continuous)]
    pub resorption_type: ScheduleTypeArg,

    /// Tiles to mutate per second (0-50; each replaced with a random different
    /// motif; 0 = disabled). Works like --rotation-rate, but swaps the tile
    /// shape instead of rotating it.
    #[arg(long, default_value_t = 5, value_parser = parse_rate)]
    pub mutation_rate: usize,

    /// How mutations are scheduled: `batch` (all per second at once) or
    /// `continuous` (one tile at a time, evenly spaced).
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Continuous)]
    pub mutation_type: ScheduleTypeArg,

    /// Draw a 1px red border around tiles changed by rotation, mutation or resorption.
    #[arg(long, default_value_t = false)]
    pub debug_tiles: bool,

    /// Comma-separated tile names to exclude from the background (and their inverses).
    /// Default: `+`. A leading comma is ignored, so `--exclude ,-` excludes only the `-` tile.
    #[arg(long)]
    pub exclude: Option<String>,

    /// Follow the theme currently set in DMS/Dux (`~/.config/dms/settings.json`).
    #[arg(long, default_value_t = false)]
    pub follow_dux_theme: bool,

    /// Retry a stalled frame callback after this long (e.g. 30s, 500ms).
    /// Retries are rate-limited to one per delay.
    #[arg(long, default_value = "30s", value_parser = parse_retry_delay)]
    pub retry_callback_delay: f64,

    /// Show the Settings window on Super+Shift+click on the background
    /// (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set, default_value_t = true)]
    pub show_settings_on_bg_click: bool,

    /// Show the Settings icon in the system tray/taskbar (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set, default_value_t = true)]
    pub show_taskbar_icon: bool,

    /// Ask a running instance (via D-Bus) to show the Settings GUI, then exit.
    #[arg(long, conflicts_with = "gui_hide")]
    pub gui_show: bool,

    /// Ask a running instance (via D-Bus) to hide the Settings GUI, then exit.
    #[arg(long, conflicts_with = "gui_show")]
    pub gui_hide: bool,

    /// Path to the Settings GUI binary (defaults to the sibling of this binary).
    #[arg(long)]
    pub settings_bin: Option<PathBuf>,
}

impl Args {
    /// Parse `--exclude` into a motif bitmask. Kept as the canonical parser for
    /// the leading-comma form; exercised by the unit tests below.
    #[allow(dead_code)]
    pub fn resolve_excluded(&self) -> Result<u16, String> {
        let Some(list) = self.exclude.as_deref() else {
            return Ok(0);
        };
        let mut mask = 0u16;
        for raw in list.split(',') {
            let name = raw.trim();
            if name.is_empty() {
                // Allows `--exclude ,-` so the `-` tile is not parsed as a flag.
                continue;
            }
            let index = motif_index(name).ok_or_else(|| {
                format!(
                    "unknown tile name '{name}' in --exclude (expected one of: {})",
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

    /// Path of the Settings GUI binary to spawn on demand.
    pub fn settings_bin(&self) -> PathBuf {
        if let Some(p) = &self.settings_bin {
            return p.clone();
        }
        // Default: a sibling of this daemon binary (both are installed together).
        std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent()
                    .map(|d| d.join("carlson-smith-wallpaper-settings"))
            })
            .unwrap_or_else(|| PathBuf::from("carlson-smith-wallpaper-settings"))
    }

    /// Override only the CLI options that were explicitly provided on the
    /// command line (so CLI *defaults* don't clobber the config file).
    pub fn apply_cli(&self, s: &mut Settings, matches: &clap::ArgMatches) {
        use clap::parser::ValueSource;
        // Argument ids are the struct field names (underscored), not the
        // long flag spellings.
        let explicit = |name: &str| matches.value_source(name) == Some(ValueSource::CommandLine);

        if explicit("theme") {
            s.theme = self.theme.map(theme_name);
        }
        if explicit("fg") {
            s.fg = self.fg.clone();
        }
        if explicit("bg") {
            s.bg = self.bg.clone();
        }
        if explicit("mapping") {
            s.mapping = self.mapping;
        }
        if explicit("gravity_radius") {
            s.gravity_radius = self.gravity_radius;
        }
        if explicit("gravity_depth") {
            s.gravity_depth = self.gravity_depth;
        }
        if explicit("gravity_swirl") {
            s.gravity_swirl = self.gravity_swirl;
        }
        if explicit("sinusoidal_amplitude") {
            s.sinusoidal_amplitude = self.sinusoidal_amplitude;
        }
        if explicit("sinusoidal_scale") {
            s.sinusoidal_scale = self.sinusoidal_scale;
        }
        if explicit("sinusoidal_angle") {
            s.sinusoidal_angle = self.sinusoidal_angle;
        }
        if explicit("sinusoidal_cycle") {
            s.sinusoidal_cycle = self.sinusoidal_cycle;
        }
        if explicit("perlin_octaves") {
            s.perlin_octaves = self.perlin_octaves;
        }
        if explicit("perlin_amplitude") {
            s.perlin_amplitude = self.perlin_amplitude;
        }
        if explicit("perlin_scale") {
            s.perlin_scale = self.perlin_scale;
        }
        if explicit("subdivision_strategy") {
            s.subdivision_strategy = subdivision_strategy_name(self.subdivision_strategy.into());
        }
        if explicit("probability") {
            s.probability = self.probability;
        }
        if explicit("tile_size") {
            s.tile_size = self.tile_size;
        }
        if explicit("passes") {
            s.passes = self.passes;
        }
        if explicit("rotation_rate") {
            s.rotation_rate = self.rotation_rate;
        }
        if explicit("rotation_type") {
            s.rotation_type = schedule_name(self.rotation_type.into());
        }
        if explicit("resorption_rate") {
            s.resorption_rate = self.resorption_rate;
        }
        if explicit("resorption_type") {
            s.resorption_type = schedule_name(self.resorption_type.into());
        }
        if explicit("mutation_rate") {
            s.mutation_rate = self.mutation_rate;
        }
        if explicit("mutation_type") {
            s.mutation_type = schedule_name(self.mutation_type.into());
        }
        if explicit("exclude") {
            s.exclude = self
                .exclude
                .as_deref()
                .unwrap_or("")
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect();
        }
        if explicit("debug_tiles") {
            s.debug_tiles = self.debug_tiles;
        }
        if explicit("follow_dux_theme") {
            s.follow_dux_theme = self.follow_dux_theme;
        }
        if explicit("retry_callback_delay") {
            s.retry_callback_delay = self.retry_callback_delay;
        }
        if explicit("show_settings_on_bg_click") {
            s.show_settings_on_bg_click = self.show_settings_on_bg_click;
        }
        if explicit("show_taskbar_icon") {
            s.show_taskbar_icon = self.show_taskbar_icon;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Args;
    use crate::settings::Settings;
    use clap::{CommandFactory, FromArgMatches, Parser};

    #[test]
    fn exclude_supports_lists_and_a_leading_comma() {
        let args = Args::parse_from(["prog", "--exclude", ",-"]);
        assert_eq!(args.resolve_excluded().unwrap(), 1u16 << 4); // "-"

        let args = Args::parse_from(["prog", "--exclude", "+,-"]);
        assert_eq!(args.resolve_excluded().unwrap(), (1u16 << 9) | (1u16 << 4));

        let args = Args::parse_from(["prog", "--exclude", "fnw,,fse,"]);
        assert_eq!(args.resolve_excluded().unwrap(), (1u16 << 1) | (1u16 << 5));
    }

    #[test]
    fn blank_motif_defaults_and_cli_overrides() {
        use crate::settings::{BLANK_MOTIF_BIT, BLANK_MOTIF_NAME};
        assert_eq!(BLANK_MOTIF_NAME, "0");
        let s = Settings::default();
        assert_eq!(s.exclude, vec!["+".to_string()]);
        assert_eq!(s.to_config().unwrap().excluded, 1u16 << 9);

        // Explicit --exclude replaces the default list, so `--exclude 0`
        // disables the blank motif.
        let matches = Args::command().get_matches_from(["prog", "--exclude", "0"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        let mut s = Settings::default();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.exclude, vec!["0".to_string()]);
        assert_eq!(
            s.to_config().unwrap().excluded & BLANK_MOTIF_BIT,
            BLANK_MOTIF_BIT
        );

        // Excluding "0" explicitly works too (leading comma form).
        let args = Args::parse_from(["prog", "--exclude", ",0"]);
        assert_eq!(args.resolve_excluded().unwrap(), BLANK_MOTIF_BIT);
    }

    #[test]
    fn cli_defaults_match_captured_settings() {
        use super::{ScheduleTypeArg, SubdivisionStrategyArg};
        use crate::settings::theme::theme_name;
        let args = Args::parse_from(["prog"]);
        assert_eq!(
            args.subdivision_strategy,
            SubdivisionStrategyArg::SymmetricOut
        );
        assert_eq!(args.probability, 0.9);
        assert_eq!(args.tile_size, 180);
        assert_eq!(args.passes, 3);
        assert_eq!(args.rotation_rate, 5);
        assert_eq!(args.rotation_type, ScheduleTypeArg::Continuous);
        assert_eq!(args.resorption_rate, 3);
        assert_eq!(args.resorption_type, ScheduleTypeArg::Continuous);
        assert_eq!(args.mutation_rate, 5);
        assert_eq!(args.mutation_type, ScheduleTypeArg::Continuous);
        assert_eq!(args.theme.map(theme_name).as_deref(), Some("nord-dark"));
        assert_eq!(args.mapping, crate::settings::Mapping::Linear);
        assert_eq!(args.gravity_radius, 0.2);
        assert_eq!(args.gravity_depth, 3.0);
        assert_eq!(args.gravity_swirl, 1.2);
        assert_eq!(args.sinusoidal_amplitude, 0.25);
        assert_eq!(args.sinusoidal_scale, 1.0);
        assert_eq!(args.sinusoidal_angle, 0.0);
        assert_eq!(args.sinusoidal_cycle, 0.0);
        assert_eq!(args.perlin_octaves, 4);
        assert_eq!(args.perlin_amplitude, 0.5);
        assert_eq!(args.perlin_scale, 1.0);
        assert!(!args.debug_tiles);
        assert!(!args.follow_dux_theme);
        assert!(args.show_settings_on_bg_click);
        assert!(args.show_taskbar_icon);
    }

    #[test]
    fn exclude_rejects_unknown_names_and_excluding_everything() {
        let args = Args::parse_from(["prog", "--exclude", "bogus"]);
        assert!(args.resolve_excluded().is_err());

        let all = crate::settings::CARLSON_MOTIF_NAMES.join(",");
        let args = Args::parse_from(["prog", "--exclude", all.as_str()]);
        assert!(args.resolve_excluded().is_err());
    }

    /// CLI defaults must never clobber the config file; only explicit args do.
    #[test]
    fn cli_overrides_only_explicit_args() {
        let mut s = Settings::default();
        s.probability = 0.9;
        let matches =
            Args::command().get_matches_from(["prog", "--passes", "5", "--tile-size", "64"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.passes, 5);
        assert_eq!(s.tile_size, 64, "multi-word flags must override too");
        assert_eq!(s.probability, 0.9, "CLI default must not clobber config");
    }

    /// Gravity parameters follow the same defaults < config < explicit CLI
    /// precedence as every other setting.
    #[test]
    fn gravity_args_override_only_when_explicit() {
        let mut s = Settings::default();
        s.gravity_depth = 9.0;
        let matches = Args::command().get_matches_from(["prog", "--gravity-swirl", "0.5"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.gravity_swirl, 0.5);
        assert_eq!(s.gravity_depth, 9.0, "CLI default must not clobber config");
        assert_eq!(s.gravity_radius, 0.2);
    }

    #[test]
    fn subdivision_strategy_args_override_only_when_explicit_and_accept_legacy_flag() {
        let mut s = Settings::default();
        s.subdivision_strategy = "radius".into();
        let matches =
            Args::command().get_matches_from(["prog", "--subdivision-strategy", "symmetric-in"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.subdivision_strategy, "symmetric-in");

        // The old --gradient flag still works, and defaults never clobber config.
        let mut s = Settings::default();
        s.subdivision_strategy = "left".into();
        let matches = Args::command().get_matches_from(["prog", "--gradient", "symmetric-out"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.subdivision_strategy, "symmetric-out");

        let mut s = Settings::default();
        s.subdivision_strategy = "left".into();
        let matches = Args::command().get_matches_from(["prog"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.subdivision_strategy, "left");
    }

    #[test]
    fn show_toggles_take_true_false_and_default_true() {
        let args = Args::parse_from(["prog"]);
        assert!(args.show_settings_on_bg_click);
        assert!(args.show_taskbar_icon);

        let args = Args::parse_from([
            "prog",
            "--show-settings-on-bg-click",
            "false",
            "--show-taskbar-icon",
            "false",
        ]);
        assert!(!args.show_settings_on_bg_click);
        assert!(!args.show_taskbar_icon);

        let args = Args::parse_from([
            "prog",
            "--show-settings-on-bg-click=true",
            "--show-taskbar-icon=false",
        ]);
        assert!(args.show_settings_on_bg_click);
        assert!(!args.show_taskbar_icon);

        assert!(
            Args::try_parse_from(["prog", "--show-taskbar-icon", "maybe"]).is_err(),
            "only true/false are accepted"
        );
    }

    #[test]
    fn show_toggles_override_only_when_explicit() {
        let mut s = Settings::default();
        s.show_settings_on_bg_click = false;
        s.show_taskbar_icon = false;
        let matches = Args::command().get_matches_from(["prog", "--show-taskbar-icon", "true"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert!(s.show_taskbar_icon);
        assert!(
            !s.show_settings_on_bg_click,
            "CLI default must not clobber config"
        );
    }

    #[test]
    fn sinusoidal_args_override_only_when_explicit() {
        let mut s = Settings::default();
        s.sinusoidal_amplitude = 0.2;
        s.sinusoidal_scale = 3.0;
        s.sinusoidal_angle = 45.0;
        let matches = Args::command().get_matches_from([
            "prog",
            "--sinusoidal-amplitude",
            "0.15",
            "--sinusoidal-angle",
            "90",
        ]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.sinusoidal_amplitude, 0.15);
        assert_eq!(s.sinusoidal_angle, 90.0);
        assert_eq!(s.sinusoidal_scale, 3.0, "CLI default must not clobber config");

        let args = Args::parse_from(["prog"]);
        assert_eq!(args.sinusoidal_amplitude, 0.25);
        assert_eq!(args.sinusoidal_scale, 1.0);
        assert_eq!(args.sinusoidal_angle, 0.0);

        let args = Args::parse_from(["prog", "--mapping", "sinusoidal"]);
        assert_eq!(args.mapping, crate::settings::Mapping::Sinusoidal);
        let args = Args::parse_from(["prog", "--mapping", "sinusoidal-angle"]);
        assert_eq!(args.mapping, crate::settings::Mapping::SinusoidalAngle);
        let args = Args::parse_from(["prog", "--mapping", "perlin-displacement"]);
        assert_eq!(args.mapping, crate::settings::Mapping::PerlinDisplacement);
    }

    #[test]
    fn sinusoidal_amplitude_is_limited_to_a_quarter() {
        for ok in ["0.25", "-0.25", "0", "0.1"] {
            assert!(
                Args::try_parse_from(["prog", "--sinusoidal-amplitude", ok]).is_ok(),
                "amplitude {ok} should be accepted"
            );
        }
        for bad in ["0.5", "-0.5", "1.0", "-1.0", "abc"] {
            assert!(
                Args::try_parse_from(["prog", "--sinusoidal-amplitude", bad]).is_err(),
                "amplitude {bad} should be rejected"
            );
        }
    }

    #[test]
    fn sinusoidal_cycle_args_parse_and_override_only_when_explicit() {
        for ok in ["-5.0", "-0.25", "0", "0.5", "5.0"] {
            assert!(
                Args::try_parse_from(["prog", "--sinusoidal-cycle", ok]).is_ok(),
                "cycle {ok} should be accepted"
            );
        }
        for bad in ["-5.1", "5.1", "abc", "nan"] {
            assert!(
                Args::try_parse_from(["prog", "--sinusoidal-cycle", bad]).is_err(),
                "cycle {bad} should be rejected"
            );
        }

        let mut s = Settings::default();
        s.sinusoidal_cycle = 0.25;
        let matches = Args::command().get_matches_from(["prog", "--sinusoidal-cycle", "-0.5"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.sinusoidal_cycle, -0.5);

        let mut s = Settings::default();
        s.sinusoidal_cycle = 1.5;
        let matches = Args::command().get_matches_from(["prog"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.sinusoidal_cycle, 1.5, "CLI default must not clobber config");
    }

    #[test]
    fn perlin_args_parse_and_override_only_when_explicit() {
        let args = Args::parse_from(["prog"]);
        assert_eq!(args.perlin_octaves, 4);
        assert_eq!(args.perlin_amplitude, 0.5);
        assert_eq!(args.perlin_scale, 1.0);

        for ok in [
            ["--perlin-octaves", "1"],
            ["--perlin-octaves", "8"],
            ["--perlin-amplitude", "-1.0"],
            ["--perlin-amplitude", "1.0"],
            ["--perlin-scale", "0.01"],
            ["--perlin-scale", "8.0"],
        ] {
            assert!(
                Args::try_parse_from(["prog", ok[0], ok[1]]).is_ok(),
                "{ok:?} should be accepted"
            );
        }
        for bad in [
            ["--perlin-octaves", "0"],
            ["--perlin-octaves", "9"],
            ["--perlin-amplitude", "1.1"],
            ["--perlin-amplitude", "-1.1"],
            ["--perlin-scale", "0"],
            ["--perlin-scale", "9"],
        ] {
            assert!(
                Args::try_parse_from(["prog", bad[0], bad[1]]).is_err(),
                "{bad:?} should be rejected"
            );
        }

        let mut s = Settings::default();
        s.perlin_octaves = 2;
        s.perlin_amplitude = 0.1;
        s.perlin_scale = 0.5;
        let matches = Args::command().get_matches_from([
            "prog",
            "--perlin-octaves",
            "6",
            "--perlin-scale",
            "2.5",
        ]);
        let args = Args::from_arg_matches(&matches).unwrap();
        args.apply_cli(&mut s, &matches);
        assert_eq!(s.perlin_octaves, 6);
        assert_eq!(s.perlin_scale, 2.5);
        assert_eq!(s.perlin_amplitude, 0.1, "CLI default must not clobber config");
    }

    #[test]
    fn animation_rates_are_limited_to_50_per_second() {
        for flag in ["--rotation-rate", "--resorption-rate", "--mutation-rate"] {
            assert!(
                Args::try_parse_from(["prog", flag, "50"]).is_ok(),
                "{flag} 50 should be accepted"
            );
            assert!(
                Args::try_parse_from(["prog", flag, "51"]).is_err(),
                "{flag} 51 should be rejected"
            );
            assert!(
                Args::try_parse_from(["prog", flag, "1000"]).is_err(),
                "{flag} 1000 should be rejected"
            );
        }
    }

    #[test]
    fn settings_bin_defaults_to_sibling() {
        let args = Args::parse_from(["prog"]);
        let p = args.settings_bin();
        assert!(p.ends_with("carlson-smith-wallpaper-settings"));
    }
}
