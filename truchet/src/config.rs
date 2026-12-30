//! Pattern rendering configuration: screen mappings, subdivision
//! strategies, their defaults and the subdivision-probability factor.

/// Default gravity-well throat radius (fraction of the shorter screen side).
pub const DEFAULT_GRAVITY_RADIUS: f64 = 0.2;
/// Default gravity-well depth (slope multiplier at the throat).
pub const DEFAULT_GRAVITY_DEPTH: f64 = 3.0;
/// Default gravity-well swirl at the well centre (radians).
pub const DEFAULT_GRAVITY_SWIRL: f64 = 1.2;
/// Default sinusoidal-mapping amplitude of the coordinate scaling.
pub const DEFAULT_SINUSOIDAL_AMPLITUDE: f64 = MAX_SINUSOIDAL_AMPLITUDE;
/// Minimum sinusoidal-mapping amplitude.
pub const MIN_SINUSOIDAL_AMPLITUDE: f64 = -0.25;
/// Maximum sinusoidal-mapping amplitude.
pub const MAX_SINUSOIDAL_AMPLITUDE: f64 = 0.25;
/// Default sinusoidal-mapping angular scale (radians per largest tile).
pub const DEFAULT_SINUSOIDAL_SCALE: f64 = 1.0;
/// Default sinusoidal-angle mapping direction, in degrees (0 = X axis).
pub const DEFAULT_SINUSOIDAL_ANGLE: f64 = 0.0;

/// Default Perlin-displacement octave count.
pub const DEFAULT_PERLIN_OCTAVES: usize = 4;
/// Minimum Perlin-displacement octave count.
pub const MIN_PERLIN_OCTAVES: usize = 1;
/// Maximum Perlin-displacement octave count.
pub const MAX_PERLIN_OCTAVES: usize = 8;
/// Default Perlin-displacement amplitude (in largest-tile widths).
pub const DEFAULT_PERLIN_AMPLITUDE: f64 = 0.5;
/// Minimum Perlin-displacement amplitude.
pub const MIN_PERLIN_AMPLITUDE: f64 = -1.0;
/// Maximum Perlin-displacement amplitude.
pub const MAX_PERLIN_AMPLITUDE: f64 = 1.0;
/// Default Perlin-displacement noise scale (noise cells per largest tile).
pub const DEFAULT_PERLIN_SCALE: f64 = 1.0;
/// Minimum Perlin-displacement noise scale.
pub const MIN_PERLIN_SCALE: f64 = 0.01;
/// Maximum Perlin-displacement noise scale.
pub const MAX_PERLIN_SCALE: f64 = 8.0;

/// How the planar pattern is mapped onto the screen.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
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
    /// Sinusoidal radial ripple: coordinates are scaled about the screen
    /// centre by `1 + amplitude * sin(distance in tiles * scale)`.
    Sinusoidal,
    /// One-dimensional sinusoidal ripple: like `Sinusoidal`, but the distance
    /// is measured along the direction given by `sinusoidal_angle` (0 degrees
    /// = X axis, 90 degrees = Y axis) instead of radially.
    SinusoidalAngle,
    /// Perlin-noise displacement: coordinates are displaced by two independent
    /// Perlin noise fields (one for x, one for y) with different seeds.
    PerlinDisplacement,
}

impl Mapping {
    /// Whether this mapping warps the pattern through a sampling LUT.
    pub fn is_warped(self) -> bool {
        matches!(
            self,
            Mapping::Hyperbolic
                | Mapping::Gravity
                | Mapping::Sinusoidal
                | Mapping::SinusoidalAngle
                | Mapping::PerlinDisplacement
        )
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

/// Default background: Nord dark surface (`#3B4252`, matching the default
/// `nord-dark` theme).
pub const DEFAULT_BG: u32 = 0xFF_3B_42_52;
/// Default foreground: Nord dark background (`#2E3440`, the ink color of the
/// default `nord-dark` theme).
pub const DEFAULT_FG: u32 = 0xFF_2E_34_40;
/// Default excluded motifs bitmask: `+` (index 9).
pub const DEFAULT_EXCLUDED: u16 = 1u16 << 9;

/// Pattern rendering configuration (shared contract between GUI and daemon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub base: usize,
    pub passes: usize,
    pub probability: f64,
    pub fg: u32,
    pub bg: u32,
    pub debug_tiles: bool,
    /// Bit i excludes `CARLSON_MOTIFS[i]` (and its colour inverse). Defaults
    /// to excluding `+` (bit 9).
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
    /// Sinusoidal mapping: amplitude of the coordinate scaling (-0.25..=0.25).
    pub sinusoidal_amplitude: f64,
    /// Sinusoidal mapping: angular scale k (radians per largest tile).
    pub sinusoidal_scale: f64,
    /// Sinusoidal-angle mapping: direction in degrees (0 = X axis, 90 = Y axis).
    pub sinusoidal_angle: f64,
    /// Perlin-displacement mapping: number of noise octaves (1..=8).
    pub perlin_octaves: usize,
    /// Perlin-displacement mapping: displacement amplitude in largest-tile widths.
    pub perlin_amplitude: f64,
    /// Perlin-displacement mapping: noise scale (noise cells per largest tile).
    pub perlin_scale: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            base: 180,
            passes: 3,
            probability: 0.9,
            fg: DEFAULT_FG,
            bg: DEFAULT_BG,
            debug_tiles: false,
            excluded: DEFAULT_EXCLUDED,
            mapping: Mapping::Linear,
            subdivision_strategy: SubdivisionStrategy::SymmetricOut,
            gravity_radius: DEFAULT_GRAVITY_RADIUS,
            gravity_depth: DEFAULT_GRAVITY_DEPTH,
            gravity_swirl: DEFAULT_GRAVITY_SWIRL,
            sinusoidal_amplitude: DEFAULT_SINUSOIDAL_AMPLITUDE,
            sinusoidal_scale: DEFAULT_SINUSOIDAL_SCALE,
            sinusoidal_angle: DEFAULT_SINUSOIDAL_ANGLE,
            perlin_octaves: DEFAULT_PERLIN_OCTAVES,
            perlin_amplitude: DEFAULT_PERLIN_AMPLITUDE,
            perlin_scale: DEFAULT_PERLIN_SCALE,
        }
    }
}

pub(crate) fn subdivision_factor(
    strategy: SubdivisionStrategy,
    tile_center_x: f64,
    tile_center_y: f64,
    total_w: f64,
    screen_w: f64,
    screen_h: f64,
) -> f64 {
    match strategy {
        SubdivisionStrategy::None => 1.0,
        SubdivisionStrategy::Left | SubdivisionStrategy::Right => {
            let t = if total_w <= 0.0 {
                0.5
            } else {
                (tile_center_x / total_w).clamp(0.0, 1.0)
            };
            if strategy == SubdivisionStrategy::Left {
                1.0 - t
            } else {
                t
            }
        }
        SubdivisionStrategy::Radius
        | SubdivisionStrategy::RadiusInv
        | SubdivisionStrategy::SymmetricIn
        | SubdivisionStrategy::SymmetricOut => {
            // Ramp linearly with distance from screen centre, normalised so the
            // four corners reach 1.0 (and the centre is 0.0). `RadiusInv` and
            // `SymmetricIn` invert this: 1.0 at the centre, 0.0 at the
            // corners (the top-left corner for the symmetric ones).
            let cx = screen_w / 2.0;
            let cy = screen_h / 2.0;
            let dx = tile_center_x - cx;
            let dy = tile_center_y - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let corner = (cx * cx + cy * cy).sqrt();
            let t = if corner <= 0.0 {
                0.0
            } else {
                (dist / corner).clamp(0.0, 1.0)
            };
            match strategy {
                SubdivisionStrategy::Radius | SubdivisionStrategy::SymmetricOut => t,
                _ => 1.0 - t,
            }
        }
    }
}
