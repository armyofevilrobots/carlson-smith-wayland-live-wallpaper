use clap::{Parser, ValueEnum};

use crate::app::ScheduleTypeArg;
use crate::truchet::{
    motif_index, parse_color, Config, Gradient, CARLSON_MOTIF_NAMES,
};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum GradientArg {
    None,
    Left,
    Right,
    Radius,
    RadiusInv,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ThemeArg {
    Nord,
    NordDark,
    NordLight,
    CatppuccinMocha,
    CatppuccinMacchiato,
    CatppuccinFrappe,
    CatppuccinLatte,
    GruvboxDark,
    GruvboxLight,
}

impl From<GradientArg> for Gradient {
    fn from(g: GradientArg) -> Self {
        match g {
            GradientArg::None => Gradient::None,
            GradientArg::Left => Gradient::Left,
            GradientArg::Right => Gradient::Right,
            GradientArg::Radius => Gradient::Radius,
            GradientArg::RadiusInv => Gradient::RadiusInv,
        }
    }
}

impl ThemeArg {
    fn colors(self) -> (&'static str, &'static str) {
        match self {
            ThemeArg::Nord | ThemeArg::NordDark => ("#2e3440", "#3b4252"),
            ThemeArg::NordLight => ("#c2d0e7", "#e5e9f0"),
            ThemeArg::CatppuccinMocha => ("#181825", "#1e1e2e"),
            ThemeArg::CatppuccinMacchiato => ("#1e2030", "#24273a"),
            ThemeArg::CatppuccinFrappe => ("#292c3c", "#303446"),
            ThemeArg::CatppuccinLatte => ("#e6e9ef", "#eff1f5"),
            ThemeArg::GruvboxDark => ("#d7a657", "#1d2021"),
            ThemeArg::GruvboxLight => ("#f3eac7", "#f9f5d7"),
        }
    }
}

#[derive(Parser, Debug)]
#[command(name = "carlson-smith-wayland-live-wallpaper")]
#[command(about = "Wayland layer-shell background with a Carlson multi-scale Truchet pattern")]
pub struct Args {
    /// Write a debug contact sheet of Carlson's 15 tile motifs to this PNG and exit.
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

    /// Gradient controlling subdivision probability: horizontal (left/right) or radial (radius/radius-inv).
    #[arg(long, value_enum, default_value_t = GradientArg::None)]
    pub gradient: GradientArg,

    /// Base subdivision probability (0.0-1.0), multiplied by gradient factor.
    #[arg(long, default_value_t = 0.5)]
    pub probability: f64,

    /// Size of the largest (level 0) tile in pixels.
    #[arg(long, default_value_t = 128)]
    pub tile_size: usize,

    /// Color theme (sets default fg/bg colors).
    #[arg(long, value_enum)]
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

    /// Random tiles to rotate 90 degrees per second (0 = static).
    #[arg(long, default_value_t = 0)]
    pub rotation_rate: usize,

    /// How rotations are scheduled: `batch` (all per second at once) or
    /// `continuous` (one tile at a time, evenly spaced).
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Batch)]
    pub rotation_type: ScheduleTypeArg,

    /// Tiles to mutate per second (subdivide or rejoin; 0 = disabled).
    #[arg(long, default_value_t = 0)]
    pub mutation_rate: usize,

    /// How mutations are scheduled: `batch` or `continuous`.
    #[arg(long, value_enum, default_value_t = ScheduleTypeArg::Batch)]
    pub mutation_type: ScheduleTypeArg,

    /// Draw a 1px red border around tiles that have been rotated.
    #[arg(long, default_value_t = false)]
    pub debug_tiles: bool,

    /// Comma-separated tile names to exclude from the background (and their inverses).
    ///
    /// A leading comma is ignored, so `--exclude ,-` excludes only the `-` tile.
    #[arg(long)]
    pub exclude: Option<String>,
}

impl Args {
    pub fn resolve_colors(&self) -> Result<(u32, u32), String> {
        let (default_fg, default_bg) = match self.theme {
            Some(theme) => theme.colors(),
            None => ("black", "navy"),
        };
        let fg = parse_color(self.fg.as_deref().unwrap_or(default_fg))?;
        let bg = parse_color(self.bg.as_deref().unwrap_or(default_bg))?;
        Ok((fg, bg))
    }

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
        let all = (1u16 << CARLSON_MOTIF_NAMES.len()) - 1;
        if mask == all {
            return Err("cannot exclude all tile motifs".to_string());
        }
        Ok(mask)
    }

    pub fn to_config(&self) -> Result<Config, String> {
        let (fg, bg) = self.resolve_colors()?;
        Ok(Config {
            base: self.tile_size.max(1),
            passes: self.passes,
            probability: self.probability.clamp(0.0, 1.0),
            gradient: self.gradient.into(),
            fg,
            bg,
            debug_tiles: self.debug_tiles,
            excluded: self.resolve_excluded()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Args;
    use clap::Parser;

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
    fn exclude_rejects_unknown_names_and_excluding_everything() {
        let args = Args::parse_from(["prog", "--exclude", "bogus"]);
        assert!(args.resolve_excluded().is_err());

        let all = super::CARLSON_MOTIF_NAMES.join(",");
        let args = Args::parse_from(["prog", "--exclude", all.as_str()]);
        assert!(args.resolve_excluded().is_err());
    }
}
