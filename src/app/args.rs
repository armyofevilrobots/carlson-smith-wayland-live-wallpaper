//! Command line interface for the wallpaper daemon.

use std::path::PathBuf;

use crate::settings::theme::{theme_name, ThemeArg};
use crate::settings::{
    parse_square_motif_variant, schedule_name, subdivision_strategy_name, Mapping, MappingSpec,
    ScheduleType, SubdivisionStrategy, Tiling, ALL_MOTIFS_MASK, CARLSON_MOTIF_NAMES,
    MAX_ANIMATION_RATE, MAX_MAPPINGS, MAX_SINUSOIDAL_CYCLE, MIN_SINUSOIDAL_CYCLE,
};
use crate::truchet::config::{
    clamp_tri_mirror_radius, DEFAULT_TRI_MIRROR_RADIUS, MAX_HYPERBOLIC_SCALE,
    MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_RATE, MAX_PERLIN_SCALE,
    MAX_SINUSOIDAL_AMPLITUDE, MAX_SPIN_RATE, MAX_TRI_MIRROR_RADIUS, MAX_ZOOM_AMPLITUDE,
    MAX_ZOOM_RATE, MIN_HYPERBOLIC_SCALE, MIN_PERLIN_AMPLITUDE, MIN_PERLIN_OCTAVES,
    MIN_PERLIN_RATE, MIN_PERLIN_SCALE, MIN_SINUSOIDAL_AMPLITUDE, MIN_SPIN_RATE,
    MIN_TRI_MIRROR_RADIUS, MIN_ZOOM_AMPLITUDE, MIN_ZOOM_RATE,
};
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};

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
    TriMirror,
    TriMirrorRadius,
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
            SubdivisionStrategyArg::TriMirror => SubdivisionStrategy::TriMirror,
            SubdivisionStrategyArg::TriMirrorRadius => SubdivisionStrategy::TriMirrorRadius,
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

/// Parse the spin rate, limited to 0.0..=0.25 full rotations per second.
fn parse_spin_rate(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid spin rate '{s}' (expected a number)"))?;
    if !(MIN_SPIN_RATE..=MAX_SPIN_RATE).contains(&value) {
        return Err(format!(
            "spin rate {value} must be between {MIN_SPIN_RATE} and {MAX_SPIN_RATE}"
        ));
    }
    Ok(value)
}

/// Parse the hyperbolic pole-distance scale, limited to 0.1..=10.0.
fn parse_hyperbolic_scale(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid hyperbolic scale '{s}' (expected a number)"))?;
    if !(MIN_HYPERBOLIC_SCALE..=MAX_HYPERBOLIC_SCALE).contains(&value) {
        return Err(format!(
            "hyperbolic scale {value} must be between {MIN_HYPERBOLIC_SCALE} and {MAX_HYPERBOLIC_SCALE}"
        ));
    }
    Ok(value)
}

/// Parse the TriMirrorRadius ring spacing, limited to
/// `MIN_TRI_MIRROR_RADIUS..=MAX_TRI_MIRROR_RADIUS`.
fn parse_tri_mirror_radius(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid tri-mirror radius '{s}' (expected a number)"))?;
    if !(MIN_TRI_MIRROR_RADIUS..=MAX_TRI_MIRROR_RADIUS).contains(&value) {
        return Err(format!(
            "tri-mirror radius {value} must be between {MIN_TRI_MIRROR_RADIUS} and {MAX_TRI_MIRROR_RADIUS}"
        ));
    }
    Ok(value)
}

/// Parse the zoom amplitude, limited to 0.5..=2.0.
fn parse_zoom_amplitude(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid zoom amplitude '{s}' (expected a number)"))?;
    if !(MIN_ZOOM_AMPLITUDE..=MAX_ZOOM_AMPLITUDE).contains(&value) {
        return Err(format!(
            "zoom amplitude {value} must be between {MIN_ZOOM_AMPLITUDE} and {MAX_ZOOM_AMPLITUDE}"
        ));
    }
    Ok(value)
}

/// Parse the zoom oscillation rate: 0 (apply amplitude directly) or 0.05..=1.0 Hz.
fn parse_zoom_rate(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid zoom rate '{s}' (expected a number)"))?;
    if value == 0.0 {
        return Ok(0.0);
    }
    if !(MIN_ZOOM_RATE..=MAX_ZOOM_RATE).contains(&value) {
        return Err(format!(
            "zoom rate {value} must be 0 or between {MIN_ZOOM_RATE} and {MAX_ZOOM_RATE}"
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

/// Parse the Perlin z-plane rate, limited to 0.0..=5.0 noise cells per second.
fn parse_perlin_rate(s: &str) -> Result<f64, String> {
    let value: f64 = s
        .parse()
        .map_err(|_| format!("invalid rate '{s}' (expected a number)"))?;
    if !(MIN_PERLIN_RATE..=MAX_PERLIN_RATE).contains(&value) {
        return Err(format!(
            "rate {value} must be between {MIN_PERLIN_RATE} and {MAX_PERLIN_RATE}"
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
    /// Write a debug contact sheet of the active tiling's tile motifs (square Carlson motifs, or the hexagonal motif families) to this PNG and exit.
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

    /// Mapping to apply to the tiles: linear, hyperbolic, gravity, spin, zoom,
    /// sinusoidal, sinusoidal-angle or perlin-displacement (default: linear).
    /// Use `--next-mapping` to start another mapping in the chain.
    #[arg(long, value_enum)]
    pub mapping: Vec<Mapping>,

    /// Hyperbolic mapping: scales the pole distance (1.0 = current default;
    /// 2.0 is like a screen twice as wide, 0.1-10.0).
    #[arg(long, value_name = "SCALE", value_parser = parse_hyperbolic_scale)]
    pub hyperbolic_scale: Vec<f64>,

    /// Gravity mapping: throat radius as a fraction of the shorter screen side (default: 0.2).
    #[arg(long, value_name = "FACTOR")]
    pub gravity_radius: Vec<f64>,

    /// Gravity mapping: depth (slope multiplier at the throat) (default: 3.0).
    #[arg(long, value_name = "DEPTH")]
    pub gravity_depth: Vec<f64>,

    /// Gravity mapping: swirl angle at the well centre, in radians (default: 1.2).
    #[arg(long, value_name = "RADIANS", allow_negative_numbers = true)]
    pub gravity_swirl: Vec<f64>,

    /// Spin mapping: full rotations per second (0.0-0.25, default: 0 = static).
    #[arg(long, value_name = "ROTATIONS", value_parser = parse_spin_rate, allow_negative_numbers = true)]
    pub spin_rate: Vec<f64>,

    /// Zoom mapping: zoom factor (0.5-2.0, default: 1.5).
    #[arg(long, value_name = "FACTOR", value_parser = parse_zoom_amplitude)]
    pub zoom_amplitude: Vec<f64>,

    /// Zoom mapping: oscillation rate in Hz between 1.0 and the amplitude (0 = apply amplitude directly, 0.05-1.0, default: 0).
    #[arg(long, value_name = "HZ", value_parser = parse_zoom_rate)]
    pub zoom_rate: Vec<f64>,

    /// Sinusoidal mapping: amplitude of the coordinate scaling (-0.25 to 0.25, default: 0.25).
    #[arg(long, value_name = "AMPLITUDE", value_parser = parse_sinusoidal_amplitude, allow_negative_numbers = true)]
    pub sinusoidal_amplitude: Vec<f64>,

    /// Sinusoidal mapping: angular scale k in radians per largest tile (default: 1.0).
    #[arg(long, value_name = "K")]
    pub sinusoidal_scale: Vec<f64>,

    /// Sinusoidal-angle mapping: direction in degrees, 0 = X axis, 90 = Y axis (default: 0).
    #[arg(long, value_name = "DEGREES", allow_negative_numbers = true)]
    pub sinusoidal_angle: Vec<f64>,

    /// Start another mapping in the chain; mapping options after it belong to
    /// that mapping.
    #[arg(long, action = clap::ArgAction::Count)]
    pub next_mapping: u8,

    /// Sinusoidal mapping: cycles of 2π per second at the display centre
    /// (-5.0 to 5.0, default: 0 = static; positive moves waves outward,
    /// negative inward).
    #[arg(long, value_name = "HZ", value_parser = parse_sinusoidal_cycle, allow_negative_numbers = true)]
    pub sinusoidal_cycle: Vec<f64>,

    /// Perlin-displacement mapping: number of noise octaves (1-8, default: 4).
    #[arg(long, value_name = "N", value_parser = parse_perlin_octaves)]
    pub perlin_octaves: Vec<usize>,

    /// Perlin-displacement mapping: displacement amplitude in largest-tile widths (0.0 to 1.0, default: 0.5).
    #[arg(long, value_name = "WIDTHS", value_parser = parse_perlin_amplitude, allow_negative_numbers = true)]
    pub perlin_amplitude: Vec<f64>,

    /// Perlin-displacement mapping: noise scale in noise cells per largest tile (0.01-8.0, default: 1.0).
    #[arg(long, value_name = "SCALE", value_parser = parse_perlin_scale)]
    pub perlin_scale: Vec<f64>,

    /// Perlin-displacement mapping: z-plane movement in noise cells per second (0.0-5.0, default: 0 = static).
    #[arg(long, value_name = "RATE", value_parser = parse_perlin_rate)]
    pub perlin_rate: Vec<f64>,

    /// Subdivision strategy controlling how the subdivision probability varies across the
    /// screen: uniform (none), horizontal (left/right), radial (radius/radius-inv), mirrored
    /// quadrants (symmetric-in/symmetric-out) or hexagonal TriMirror/TriMirrorRadius
    /// (tri-mirror/tri-mirror-radius; Hexagonal Carlson-Smith only).
    #[arg(
        long,
        alias = "gradient",
        value_enum,
        default_value_t = SubdivisionStrategyArg::SymmetricOut
    )]
    pub subdivision_strategy: SubdivisionStrategyArg,

    /// Tiling geometry: `carlson-smith` (square, default) or `hexagonal-carlson-smith`.
    #[arg(long, value_enum, default_value_t = Tiling::CarlsonSmith)]
    pub tiling: Tiling,

    /// TriMirrorRadius ring spacing in base tile widths (0.25-16.0, default: 4.0).
    #[arg(long, default_value_t = DEFAULT_TRI_MIRROR_RADIUS, value_parser = parse_tri_mirror_radius)]
    pub tri_mirror_radius: f64,

    /// Base subdivision probability (0.0-1.0), multiplied by the subdivision-strategy factor.
    #[arg(long, default_value_t = 0.9)]
    pub probability: f64,

    /// Size of the largest (level 0) tile in pixels (square side for Carlson-Smith,
    /// hex width for Hexagonal Carlson-Smith).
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

    /// Random tiles to rotate per second (90 degrees for Carlson-Smith, 60 degrees for
    /// Hexagonal Carlson-Smith; 0-50; 0 = static).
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

    /// Draw a red outline around every hexagonal tile's notional boundary
    /// (hexagon, diamond or triangle), excluding motif overhang.
    #[arg(long, default_value_t = false)]
    pub outline_hex_tiles: bool,

    /// Comma-separated square tile names to exclude from the background; append `!` for
    /// the inverse variant (e.g. `+!` or `!-`). Defaults to `+` and `+!`. A leading comma
    /// is ignored, so `--exclude ,-` excludes only the regular `-` tile.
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
    /// Parse `--exclude` into regular and inverse motif bitmasks. Kept as the
    /// canonical parser for the leading-comma form; exercised by the unit tests
    /// below. Inverse names use a trailing `!` (a leading `!` is accepted too).
    #[allow(dead_code)]
    pub fn resolve_excluded(&self) -> Result<(u16, u16), String> {
        let Some(list) = self.exclude.as_deref() else {
            return Ok((0, 0));
        };
        let mut regular = 0u16;
        let mut inverse = 0u16;
        for raw in list.split(',') {
            let name = raw.trim();
            if name.is_empty() {
                // Allows `--exclude ,-` so the `-` tile is not parsed as a flag.
                continue;
            }
            let (index, invert) = parse_square_motif_variant(name).ok_or_else(|| {
                format!(
                    "unknown tile name '{name}' in --exclude (expected one of: {}; append '!' for the inverse)",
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

    /// Whether any mapping-related option was set in this parsed segment.
    fn has_mapping_fields(&self) -> bool {
        !self.mapping.is_empty()
            || !self.hyperbolic_scale.is_empty()
            || !self.gravity_radius.is_empty()
            || !self.gravity_depth.is_empty()
            || !self.gravity_swirl.is_empty()
            || !self.spin_rate.is_empty()
            || !self.zoom_amplitude.is_empty()
            || !self.zoom_rate.is_empty()
            || !self.sinusoidal_amplitude.is_empty()
            || !self.sinusoidal_scale.is_empty()
            || !self.sinusoidal_angle.is_empty()
            || !self.sinusoidal_cycle.is_empty()
            || !self.perlin_octaves.is_empty()
            || !self.perlin_amplitude.is_empty()
            || !self.perlin_scale.is_empty()
            || !self.perlin_rate.is_empty()
    }

    /// Build one `MappingSpec` from a single parsed command-line segment.
    fn mapping_spec(&self) -> Result<MappingSpec, clap::Error> {
        fn one<T: Copy>(values: &[T], flag: &str) -> Result<Option<T>, clap::Error> {
            match values {
                [] => Ok(None),
                [v] => Ok(Some(*v)),
                _ => Err(clap::Error::raw(
                    clap::error::ErrorKind::ArgumentConflict,
                    format!(
                        "--{flag} appears more than once in the same mapping; separate mappings with --next-mapping"
                    ),
                )),
            }
        }
        let mut spec = MappingSpec::default();
        if let Some(v) = one(&self.mapping, "mapping")? {
            spec.mapping = v;
        }
        if let Some(v) = one(&self.hyperbolic_scale, "hyperbolic-scale")? {
            spec.hyperbolic_scale = v;
        }
        if let Some(v) = one(&self.gravity_radius, "gravity-radius")? {
            spec.gravity_radius = v;
        }
        if let Some(v) = one(&self.gravity_depth, "gravity-depth")? {
            spec.gravity_depth = v;
        }
        if let Some(v) = one(&self.gravity_swirl, "gravity-swirl")? {
            spec.gravity_swirl = v;
        }
        if let Some(v) = one(&self.spin_rate, "spin-rate")? {
            spec.spin_rate = v;
        }
        if let Some(v) = one(&self.zoom_amplitude, "zoom-amplitude")? {
            spec.zoom_amplitude = v;
        }
        if let Some(v) = one(&self.zoom_rate, "zoom-rate")? {
            spec.zoom_rate = v;
        }
        if let Some(v) = one(&self.sinusoidal_amplitude, "sinusoidal-amplitude")? {
            spec.sinusoidal_amplitude = v;
        }
        if let Some(v) = one(&self.sinusoidal_scale, "sinusoidal-scale")? {
            spec.sinusoidal_scale = v;
        }
        if let Some(v) = one(&self.sinusoidal_angle, "sinusoidal-angle")? {
            spec.sinusoidal_angle = v;
        }
        if let Some(v) = one(&self.sinusoidal_cycle, "sinusoidal-cycle")? {
            spec.sinusoidal_cycle = v;
        }
        if let Some(v) = one(&self.perlin_octaves, "perlin-octaves")? {
            spec.perlin_octaves = v;
        }
        if let Some(v) = one(&self.perlin_amplitude, "perlin-amplitude")? {
            spec.perlin_amplitude = v;
        }
        if let Some(v) = one(&self.perlin_scale, "perlin-scale")? {
            spec.perlin_scale = v;
        }
        if let Some(v) = one(&self.perlin_rate, "perlin-rate")? {
            spec.perlin_rate = v;
        }
        Ok(spec)
    }

    /// Parse the daemon command line, splitting mapping options into segments at
    /// each `--next-mapping`.
    ///
    /// Returns `(args, first_segment_matches, cli_chain)`. `cli_chain` is
    /// `None` when no mapping-related option was passed (the config's
    /// mappings apply). When any mapping option is present, the chain replaces
    /// the configured mappings, and every segment starts from
    /// `MappingSpec::default()` (Linear).
    pub fn parse_with_mappings_from<I, T>(
        itr: I,
    ) -> Result<(Self, clap::ArgMatches, Option<Vec<MappingSpec>>), clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString>,
    {
        let raw: Vec<std::ffi::OsString> = itr.into_iter().map(Into::into).collect();
        // Parse the whole command line once so global options are accepted
        // anywhere and help/errors cover every option.
        let matches = Args::command().try_get_matches_from(&raw)?;
        let args = Args::from_arg_matches(&matches)?;

        let argv0 = raw
            .first()
            .cloned()
            .unwrap_or_else(|| "carlson-smith-wayland-live-wallpaper".into());
        let mut segments: Vec<Vec<std::ffi::OsString>> = vec![Vec::new()];
        for token in raw.iter().skip(1) {
            if token == "--next-mapping" {
                segments.push(Vec::new());
            } else {
                segments.last_mut().unwrap().push(token.clone());
            }
        }
        let build = |seg: &[std::ffi::OsString]| -> Vec<std::ffi::OsString> {
            let mut argv = Vec::with_capacity(seg.len() + 1);
            argv.push(argv0.clone());
            argv.extend(seg.iter().cloned());
            argv
        };

        let mut specs: Vec<MappingSpec> = Vec::new();
        if segments.len() == 1 {
            if args.has_mapping_fields() {
                specs.push(args.mapping_spec()?);
            }
        } else {
            for (i, seg) in segments.iter().enumerate() {
                let seg_args = Args::try_parse_from(build(seg))?;
                if !seg_args.has_mapping_fields() {
                    return Err(clap::Error::raw(
                        clap::error::ErrorKind::InvalidValue,
                        format!(
                            "mapping {} has no mapping options; add --mapping or a mapping parameter (and separate mappings with --next-mapping)",
                            i + 1
                        ),
                    ));
                }
                specs.push(seg_args.mapping_spec()?);
            }
        }
        if specs.len() > MAX_MAPPINGS {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::InvalidValue,
                format!(
                    "too many mappings ({}); at most {MAX_MAPPINGS} are supported",
                    specs.len()
                ),
            ));
        }
        let chain = if specs.is_empty() {
            None
        } else {
            Some(specs)
        };
        Ok((args, matches, chain))
    }

    /// Parse the process command line (see [`Self::parse_with_mappings_from`]).
    pub fn parse_with_mappings(
    ) -> Result<(Self, clap::ArgMatches, Option<Vec<MappingSpec>>), clap::Error> {
        Self::parse_with_mappings_from(std::env::args_os())
    }

    /// Override only the CLI options that were explicitly provided on the
    /// command line (so CLI *defaults* don't clobber the config file).
    pub fn apply_cli(
        &self,
        s: &mut Settings,
        matches: &clap::ArgMatches,
        cli_mappings: Option<&[MappingSpec]>,
    ) -> Result<(), String> {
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
        if let Some(mappings) = cli_mappings {
            s.mappings = mappings.to_vec();
        }
        if explicit("subdivision_strategy") {
            s.subdivision_strategy = subdivision_strategy_name(self.subdivision_strategy.into());
        }
        if explicit("tiling") {
            s.tiling = self.tiling;
        }
        if explicit("tri_mirror_radius") {
            s.tri_mirror_radius = clamp_tri_mirror_radius(self.tri_mirror_radius);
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
        if explicit("outline_hex_tiles") {
            s.outline_hex_tiles = self.outline_hex_tiles;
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
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Args;
    use crate::settings::{Mapping, MappingSpec, Settings};
    use clap::{CommandFactory, FromArgMatches, Parser};

    fn apply_plain(args: &Args, s: &mut Settings, matches: &clap::ArgMatches) -> Result<(), String> {
        args.apply_cli(s, matches, None)
    }

    fn parse_apply(argv: &[&str], s: &mut Settings) -> Result<(), String> {
        let (args, matches, chain) =
            Args::parse_with_mappings_from(argv).map_err(|e| e.to_string())?;
        args.apply_cli(s, &matches, chain.as_deref())
    }

    #[test]
    fn exclude_supports_lists_and_a_leading_comma() {
        let args = Args::parse_from(["prog", "--exclude", ",-"]);
        assert_eq!(args.resolve_excluded().unwrap(), (1u16 << 4, 0)); // "-"

        let args = Args::parse_from(["prog", "--exclude", "+,-"]);
        assert_eq!(args.resolve_excluded().unwrap(), ((1u16 << 9) | (1u16 << 4), 0));

        let args = Args::parse_from(["prog", "--exclude", "fnw,,fse,"]);
        assert_eq!(args.resolve_excluded().unwrap(), ((1u16 << 1) | (1u16 << 5), 0));

        let args = Args::parse_from(["prog", "--exclude", "+!,!-"]);
        assert_eq!(args.resolve_excluded().unwrap(), (0, (1u16 << 9) | (1u16 << 4)));
    }

    #[test]
    fn blank_motif_defaults_and_cli_overrides() {
        use crate::settings::{BLANK_MOTIF_BIT, BLANK_MOTIF_NAME};
        assert_eq!(BLANK_MOTIF_NAME, "0");
        let s = Settings::default();
        assert_eq!(s.exclude, vec!["+".to_string(), "+!".to_string()]);
        assert_eq!(s.to_config().unwrap().excluded, 1u16 << 9);
        assert_eq!(s.to_config().unwrap().excluded_inverse, 1u16 << 9);

        // Explicit --exclude replaces the default list, so `--exclude 0`
        // disables the blank motif.
        let matches = Args::command().get_matches_from(["prog", "--exclude", "0"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        let mut s = Settings::default();
        apply_plain(&args, &mut s, &matches).unwrap();
        assert_eq!(s.exclude, vec!["0".to_string()]);
        assert_eq!(
            s.to_config().unwrap().excluded & BLANK_MOTIF_BIT,
            BLANK_MOTIF_BIT
        );

        // Excluding "0" explicitly works too (leading comma form).
        let args = Args::parse_from(["prog", "--exclude", ",0"]);
        assert_eq!(args.resolve_excluded().unwrap(), (BLANK_MOTIF_BIT, 0));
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
        assert_eq!(args.tiling, crate::settings::Tiling::CarlsonSmith);
        assert_eq!(args.tri_mirror_radius, 4.0);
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
        // Mapping options have no clap defaults: omitted means "use the config".
        assert!(args.mapping.is_empty());
        assert!(args.gravity_radius.is_empty());
        assert!(args.gravity_depth.is_empty());
        assert!(args.gravity_swirl.is_empty());
        assert!(args.sinusoidal_amplitude.is_empty());
        assert!(args.sinusoidal_scale.is_empty());
        assert!(args.sinusoidal_angle.is_empty());
        assert!(args.zoom_amplitude.is_empty());
        assert!(args.zoom_rate.is_empty());
        assert!(args.perlin_octaves.is_empty());
        assert!(args.perlin_amplitude.is_empty());
        assert!(args.perlin_scale.is_empty());
        assert_eq!(args.next_mapping, 0);
        assert!(args.sinusoidal_cycle.is_empty());
        assert!(!args.debug_tiles);
        assert!(!args.outline_hex_tiles);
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
        let all_inverse = crate::settings::CARLSON_MOTIF_NAMES
            .iter()
            .map(|n| format!("{n}!"))
            .collect::<Vec<_>>()
            .join(",");
        let args = Args::parse_from(["prog", "--exclude", all_inverse.as_str()]);
        assert!(args.resolve_excluded().is_err());
    }

    #[test]
    fn tiling_cli_overrides_config_only_when_explicit() {
        use crate::settings::Tiling;
        let mut s = Settings::default();
        s.tiling = Tiling::HexagonalCarlsonSmith;
        let matches = Args::command().get_matches_from(["prog"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        apply_plain(&args, &mut s, &matches).unwrap();
        assert_eq!(s.tiling, Tiling::HexagonalCarlsonSmith);

        let mut s = Settings::default();
        s.tiling = Tiling::HexagonalCarlsonSmith;
        let matches =
            Args::command().get_matches_from(["prog", "--tiling", "carlson-smith"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        apply_plain(&args, &mut s, &matches).unwrap();
        assert_eq!(s.tiling, Tiling::CarlsonSmith);

        let mut s = Settings::default();
        parse_apply(&["prog", "--tiling", "hexagonal-carlson-smith"], &mut s).unwrap();
        assert_eq!(s.tiling, Tiling::HexagonalCarlsonSmith);
    }

    #[test]
    fn tri_mirror_cli_value_requires_hexagonal_in_effective_config() {
        use crate::settings::{SubdivisionStrategy, Tiling};
        let mut s = Settings::default();
        s.tiling = Tiling::HexagonalCarlsonSmith;
        parse_apply(&["prog", "--subdivision-strategy", "tri-mirror"], &mut s).unwrap();
        assert_eq!(s.subdivision_strategy, "tri-mirror");
        assert_eq!(
            s.to_config().unwrap().subdivision_strategy,
            SubdivisionStrategy::TriMirror
        );

        let mut s = Settings::default();
        s.tiling = Tiling::CarlsonSmith;
        parse_apply(&["prog", "--subdivision-strategy", "tri-mirror"], &mut s).unwrap();
        assert_eq!(s.subdivision_strategy, "tri-mirror");
        assert_eq!(
            s.to_config().unwrap().subdivision_strategy,
            SubdivisionStrategy::SymmetricIn
        );
    }

    #[test]
    fn tri_mirror_radius_cli_value_parses_and_clamps() {
        use crate::settings::{SubdivisionStrategy, Tiling};
        let mut s = Settings::default();
        s.tiling = Tiling::HexagonalCarlsonSmith;
        parse_apply(
            &[
                "prog",
                "--subdivision-strategy",
                "tri-mirror-radius",
                "--tri-mirror-radius",
                "2.5",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.subdivision_strategy, "tri-mirror-radius");
        assert_eq!(s.tri_mirror_radius, 2.5);
        assert_eq!(
            s.to_config().unwrap().subdivision_strategy,
            SubdivisionStrategy::TriMirrorRadius
        );
        assert!(parse_apply(&["prog", "--tri-mirror-radius", "0.1"], &mut s).is_err());
        assert!(parse_apply(&["prog", "--tri-mirror-radius", "99"], &mut s).is_err());
    }

    #[test]
    fn outline_hex_tiles_cli_overrides_config_only_when_explicit() {
        let mut s = Settings::default();
        s.outline_hex_tiles = true;
        let matches = Args::command().get_matches_from(["prog"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        apply_plain(&args, &mut s, &matches).unwrap();
        assert!(s.outline_hex_tiles);

        let mut s = Settings::default();
        parse_apply(&["prog", "--outline-hex-tiles"], &mut s).unwrap();
        assert!(s.outline_hex_tiles);

        let mut s = Settings::default();
        s.outline_hex_tiles = true;
        let matches = Args::command().get_matches_from(["prog", "--debug-tiles"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        apply_plain(&args, &mut s, &matches).unwrap();
        assert!(s.outline_hex_tiles, "unrelated explicit flag must not clobber config");
    }

    /// CLI defaults must never clobber the config file; only explicit args do.
    #[test]
    fn cli_overrides_only_explicit_args() {
        let mut s = Settings::default();
        s.probability = 0.9;
        let matches =
            Args::command().get_matches_from(["prog", "--passes", "5", "--tile-size", "64"]);
        let args = Args::from_arg_matches(&matches).unwrap();
        apply_plain(&args, &mut s, &matches).unwrap();
        assert_eq!(s.passes, 5);
        assert_eq!(s.tile_size, 64, "multi-word flags must override too");
        assert_eq!(s.probability, 0.9, "CLI default must not clobber config");
    }

    /// Parameter flags with no `--mapping` build a new chain (single Linear
    /// mapping) and do not touch the configured chain.
    #[test]
    fn mapping_parameter_flags_build_a_new_chain() {
        let mut s = Settings::default();
        s.mappings = vec![MappingSpec {
            mapping: Mapping::Hyperbolic,
            gravity_depth: 9.0,
            ..MappingSpec::default()
        }];
        parse_apply(&["prog", "--gravity-swirl", "0.5"], &mut s).unwrap();
        assert_eq!(s.mappings.len(), 1);
        assert_eq!(s.mappings[0].mapping, Mapping::Linear);
        assert_eq!(s.mappings[0].gravity_swirl, 0.5);
        assert_eq!(s.mappings[0].gravity_depth, 3.0);

        // With no mapping-related flags the configured chain is untouched.
        let mut s = Settings::default();
        s.mappings = vec![MappingSpec::new(Mapping::Hyperbolic)];
        parse_apply(&["prog"], &mut s).unwrap();
        assert_eq!(s.mappings, vec![MappingSpec::new(Mapping::Hyperbolic)]);
    }

    #[test]
    fn sinusoidal_args_build_a_mapping_spec() {
        let mut s = Settings::default();
        s.mappings = vec![MappingSpec::new(Mapping::Gravity)];
        parse_apply(
            &[
                "prog",
                "--mapping",
                "sinusoidal",
                "--sinusoidal-amplitude",
                "0.15",
                "--sinusoidal-angle",
                "90",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.mappings.len(), 1);
        assert_eq!(s.mappings[0].mapping, Mapping::Sinusoidal);
        assert_eq!(s.mappings[0].sinusoidal_amplitude, 0.15);
        assert_eq!(s.mappings[0].sinusoidal_angle, 90.0);
        assert_eq!(s.mappings[0].sinusoidal_scale, 1.0);

        let (_, _, chain) =
            Args::parse_with_mappings_from(["prog", "--mapping", "sinusoidal"]).unwrap();
        assert_eq!(chain.unwrap()[0].mapping, Mapping::Sinusoidal);
        let (_, _, chain) =
            Args::parse_with_mappings_from(["prog", "--mapping", "sinusoidal-angle"]).unwrap();
        assert_eq!(chain.unwrap()[0].mapping, Mapping::SinusoidalAngle);
        let (_, _, chain) =
            Args::parse_with_mappings_from(["prog", "--mapping", "perlin-displacement"]).unwrap();
        assert_eq!(chain.unwrap()[0].mapping, Mapping::PerlinDisplacement);
    }

    #[test]
    fn spin_rate_and_hyperbolic_scale_args_parse_and_are_per_segment() {
        for ok in ["0", "0.001", "0.125", "0.25"] {
            assert!(
                Args::try_parse_from(["prog", "--spin-rate", ok]).is_ok(),
                "spin {ok} should be accepted"
            );
        }
        for bad in ["-0.01", "0.26", "1.0", "abc"] {
            assert!(
                Args::try_parse_from(["prog", "--spin-rate", bad]).is_err(),
                "spin {bad} should be rejected"
            );
        }
        for ok in ["0.1", "1.0", "2.0", "10.0"] {
            assert!(
                Args::try_parse_from(["prog", "--hyperbolic-scale", ok]).is_ok(),
                "scale {ok} should be accepted"
            );
        }
        for bad in ["0.09", "10.1", "0", "abc"] {
            assert!(
                Args::try_parse_from(["prog", "--hyperbolic-scale", bad]).is_err(),
                "scale {bad} should be rejected"
            );
        }

        let mut s = Settings::default();
        parse_apply(
            &[
                "prog",
                "--mapping",
                "spin",
                "--spin-rate",
                "0.125",
                "--next-mapping",
                "--mapping",
                "hyperbolic",
                "--hyperbolic-scale",
                "2.0",
                "--next-mapping",
                "--mapping",
                "spin",
                "--spin-rate",
                "0.25",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.mappings.len(), 3);
        assert_eq!(s.mappings[0].mapping, Mapping::Spin);
        assert_eq!(s.mappings[0].spin_rate, 0.125);
        assert_eq!(s.mappings[1].mapping, Mapping::Hyperbolic);
        assert_eq!(s.mappings[1].hyperbolic_scale, 2.0);
        assert_eq!(s.mappings[2].spin_rate, 0.25);

        // Defaults: spin rate 0 (static), hyperbolic scale 1.
        let mut s = Settings::default();
        parse_apply(&["prog", "--mapping", "spin"], &mut s).unwrap();
        assert_eq!(s.mappings[0].spin_rate, 0.0);
        let mut s = Settings::default();
        parse_apply(&["prog", "--mapping", "hyperbolic"], &mut s).unwrap();
        assert_eq!(s.mappings[0].hyperbolic_scale, 1.0);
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
    fn sinusoidal_cycle_args_parse_and_are_per_segment() {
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
        parse_apply(
            &[
                "prog",
                "--mapping",
                "sinusoidal",
                "--sinusoidal-cycle",
                "-0.5",
                "--next-mapping",
                "--mapping",
                "sinusoidal",
                "--sinusoidal-cycle",
                "1.5",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.mappings.len(), 2);
        assert_eq!(s.mappings[0].sinusoidal_cycle, -0.5);
        assert_eq!(s.mappings[1].sinusoidal_cycle, 1.5);

        // Default cycle is 0 (static).
        let mut s = Settings::default();
        parse_apply(&["prog", "--mapping", "sinusoidal"], &mut s).unwrap();
        assert_eq!(s.mappings[0].sinusoidal_cycle, 0.0);
    }

    #[test]
    fn zoom_args_parse_and_are_per_segment() {
        for ok in ["0.5", "1.0", "1.5", "2.0"] {
            assert!(
                Args::try_parse_from(["prog", "--zoom-amplitude", ok]).is_ok(),
                "zoom amplitude {ok} should be accepted"
            );
        }
        for bad in ["0.49", "2.01", "abc"] {
            assert!(
                Args::try_parse_from(["prog", "--zoom-amplitude", bad]).is_err(),
                "zoom amplitude {bad} should be rejected"
            );
        }
        for ok in ["0", "0.05", "0.5", "1.0"] {
            assert!(
                Args::try_parse_from(["prog", "--zoom-rate", ok]).is_ok(),
                "zoom rate {ok} should be accepted"
            );
        }
        for bad in ["-0.1", "0.01", "1.01", "abc"] {
            assert!(
                Args::try_parse_from(["prog", "--zoom-rate", bad]).is_err(),
                "zoom rate {bad} should be rejected"
            );
        }

        let mut s = Settings::default();
        parse_apply(
            &[
                "prog",
                "--mapping",
                "zoom",
                "--zoom-amplitude",
                "2.0",
                "--zoom-rate",
                "0.5",
                "--next-mapping",
                "--mapping",
                "zoom",
                "--zoom-amplitude",
                "0.5",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.mappings.len(), 2);
        assert_eq!(s.mappings[0].mapping, Mapping::Zoom);
        assert_eq!(s.mappings[0].zoom_amplitude, 2.0);
        assert_eq!(s.mappings[0].zoom_rate, 0.5);
        assert_eq!(s.mappings[1].zoom_amplitude, 0.5);
        assert_eq!(s.mappings[1].zoom_rate, 0.0);
    }

    #[test]
    fn perlin_args_parse_and_override_only_when_explicit() {
        let args = Args::parse_from(["prog"]);
        assert!(args.perlin_octaves.is_empty());
        assert!(args.perlin_amplitude.is_empty());
        assert!(args.perlin_scale.is_empty());
        assert!(args.perlin_rate.is_empty());

        for ok in [
            ["--perlin-octaves", "1"],
            ["--perlin-octaves", "8"],
            ["--perlin-amplitude", "0.0"],
            ["--perlin-amplitude", "1.0"],
            ["--perlin-scale", "0.01"],
            ["--perlin-scale", "8.0"],
            ["--perlin-rate", "0"],
            ["--perlin-rate", "5.0"],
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
            ["--perlin-amplitude", "-0.1"],
            ["--perlin-amplitude", "-1.1"],
            ["--perlin-scale", "0"],
            ["--perlin-scale", "9"],
            ["--perlin-rate", "-0.1"],
            ["--perlin-rate", "5.1"],
        ] {
            assert!(
                Args::try_parse_from(["prog", bad[0], bad[1]]).is_err(),
                "{bad:?} should be rejected"
            );
        }

        let mut s = Settings::default();
        parse_apply(
            &[
                "prog",
                "--mapping",
                "perlin-displacement",
                "--perlin-octaves",
                "6",
                "--perlin-scale",
                "2.5",
                "--perlin-rate",
                "1.25",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.mappings[0].mapping, Mapping::PerlinDisplacement);
        assert_eq!(s.mappings[0].perlin_octaves, 6);
        assert_eq!(s.mappings[0].perlin_scale, 2.5);
        assert_eq!(s.mappings[0].perlin_amplitude, 0.5);
        assert_eq!(s.mappings[0].perlin_rate, 1.25);
    }

    #[test]
    fn multiple_mappings_are_separated_by_next_mapping() {
        let mut s = Settings::default();
        parse_apply(
            &[
                "prog",
                "--mapping",
                "hyperbolic",
                "--next-mapping",
                "--mapping",
                "perlin-displacement",
                "--perlin-octaves",
                "6",
                "--perlin-amplitude",
                "0.75",
                "--next-mapping",
                "--mapping",
                "sinusoidal",
                "--sinusoidal-amplitude",
                "0.2",
                "--sinusoidal-scale",
                "1.5",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.mappings.len(), 3);
        assert_eq!(s.mappings[0].mapping, Mapping::Hyperbolic);
        assert_eq!(s.mappings[0].gravity_radius, 0.2);
        assert_eq!(s.mappings[1].mapping, Mapping::PerlinDisplacement);
        assert_eq!(s.mappings[1].perlin_octaves, 6);
        assert_eq!(s.mappings[1].perlin_amplitude, 0.75);
        assert_eq!(s.mappings[2].mapping, Mapping::Sinusoidal);
        assert_eq!(s.mappings[2].sinusoidal_amplitude, 0.2);
        assert_eq!(s.mappings[2].sinusoidal_scale, 1.5);

        // Repeating a mapping option within one segment is an error.
        let err = Args::parse_with_mappings_from([
            "prog",
            "--mapping",
            "hyperbolic",
            "--mapping",
            "gravity",
        ])
        .unwrap_err();
        assert!(
            err.to_string().contains("--next-mapping"),
            "unexpected error: {err}"
        );

        // Too many mappings are rejected (MAX_MAPPINGS = 8).
        let mut argv = vec!["prog", "--mapping", "linear"];
        for _ in 1..crate::settings::MAX_MAPPINGS {
            argv.extend(["--next-mapping", "--mapping", "linear"]);
        }
        assert!(Args::parse_with_mappings_from(&argv).is_ok(), "8 mappings should be allowed");
        argv.extend(["--next-mapping", "--mapping", "linear"]);
        assert!(Args::parse_with_mappings_from(&argv).is_err(), "9 mappings should be rejected");

        // An empty segment is rejected.
        assert!(Args::parse_with_mappings_from(["prog", "--mapping", "linear", "--next-mapping"]).is_err());
        assert!(Args::parse_with_mappings_from(["prog", "--next-mapping", "--mapping", "linear"]).is_err());
    }

    #[test]
    fn global_options_can_follow_next_mapping() {
        let mut s = Settings::default();
        parse_apply(
            &[
                "prog",
                "--mapping",
                "hyperbolic",
                "--next-mapping",
                "--mapping",
                "sinusoidal",
                "--probability",
                "0.42",
            ],
            &mut s,
        )
        .unwrap();
        assert_eq!(s.probability, 0.42);
        assert_eq!(s.mappings.len(), 2);
        assert_eq!(s.mappings[0].mapping, Mapping::Hyperbolic);
        assert_eq!(s.mappings[1].mapping, Mapping::Sinusoidal);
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
