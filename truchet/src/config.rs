//! Pattern rendering configuration: screen mappings, subdivision
//! strategies, their defaults and the subdivision-probability factor.

/// Default TriMirrorRadius ring spacing in base tile widths.
pub const DEFAULT_TRI_MIRROR_RADIUS: f64 = 4.0;
/// Minimum TriMirrorRadius ring spacing.
pub const MIN_TRI_MIRROR_RADIUS: f64 = 0.25;
/// Maximum TriMirrorRadius ring spacing.
pub const MAX_TRI_MIRROR_RADIUS: f64 = 16.0;

/// Clamp a TriMirrorRadius ring spacing.
pub fn clamp_tri_mirror_radius(v: f64) -> f64 {
    if !v.is_finite() {
        DEFAULT_TRI_MIRROR_RADIUS
    } else {
        v.clamp(MIN_TRI_MIRROR_RADIUS, MAX_TRI_MIRROR_RADIUS)
    }
}

/// Default gravity-well throat radius (fraction of the shorter screen side).
pub const DEFAULT_GRAVITY_RADIUS: f64 = 0.2;
/// Default gravity-well depth (slope multiplier at the throat).
pub const DEFAULT_GRAVITY_DEPTH: f64 = 3.0;
/// Default gravity-well swirl at the well centre (radians).
pub const DEFAULT_GRAVITY_SWIRL: f64 = 1.2;
/// Default spin-mapping rate (full rotations per second; 0 = static).
pub const DEFAULT_SPIN_RATE: f64 = 0.0;
/// Minimum spin-mapping rate (full rotations per second).
pub const MIN_SPIN_RATE: f64 = 0.0;
/// Maximum spin-mapping rate (full rotations per second).
pub const MAX_SPIN_RATE: f64 = 0.25;

/// Clamp a spin rate to `MIN_SPIN_RATE..=MAX_SPIN_RATE` (0 = static).
pub fn clamp_spin_rate(rate: f64) -> f64 {
    if !rate.is_finite() {
        0.0
    } else {
        rate.clamp(MIN_SPIN_RATE, MAX_SPIN_RATE)
    }
}

/// Default hyperbolic-mapping pole-distance scale.
pub const DEFAULT_HYPERBOLIC_SCALE: f64 = 1.0;
/// Minimum hyperbolic-mapping pole-distance scale.
pub const MIN_HYPERBOLIC_SCALE: f64 = 0.1;
/// Maximum hyperbolic-mapping pole-distance scale.
pub const MAX_HYPERBOLIC_SCALE: f64 = 10.0;

/// Default zoom-mapping amplitude (zoom factor; 1.0 = no zoom).
pub const DEFAULT_ZOOM_AMPLITUDE: f64 = 1.5;
/// Minimum zoom-mapping amplitude.
pub const MIN_ZOOM_AMPLITUDE: f64 = 0.5;
/// Maximum zoom-mapping amplitude.
pub const MAX_ZOOM_AMPLITUDE: f64 = 2.0;
/// Default zoom-mapping oscillation rate in Hz (0 = apply the amplitude directly).
pub const DEFAULT_ZOOM_RATE: f64 = 0.0;
/// Minimum non-zero zoom-mapping oscillation rate in Hz.
pub const MIN_ZOOM_RATE: f64 = 0.05;
/// Maximum zoom-mapping oscillation rate in Hz.
pub const MAX_ZOOM_RATE: f64 = 1.0;

/// Clamp a zoom amplitude to `MIN_ZOOM_AMPLITUDE..=MAX_ZOOM_AMPLITUDE`.
pub fn clamp_zoom_amplitude(amplitude: f64) -> f64 {
    if !amplitude.is_finite() {
        DEFAULT_ZOOM_AMPLITUDE
    } else {
        amplitude.clamp(MIN_ZOOM_AMPLITUDE, MAX_ZOOM_AMPLITUDE)
    }
}

/// Clamp a zoom oscillation rate: 0 disables oscillation (the amplitude is
/// applied directly); positive values are limited to `MIN_ZOOM_RATE..=MAX_ZOOM_RATE`.
pub fn clamp_zoom_rate(rate: f64) -> f64 {
    if !rate.is_finite() || rate <= 0.0 {
        0.0
    } else {
        rate.clamp(MIN_ZOOM_RATE, MAX_ZOOM_RATE)
    }
}
/// Default sinusoidal-mapping amplitude of the coordinate scaling.
pub const DEFAULT_SINUSOIDAL_AMPLITUDE: f64 = MAX_SINUSOIDAL_AMPLITUDE;
/// Minimum sinusoidal-mapping amplitude.
pub const MIN_SINUSOIDAL_AMPLITUDE: f64 = -0.25;
/// Maximum sinusoidal-mapping amplitude.
pub const MAX_SINUSOIDAL_AMPLITUDE: f64 = 0.25;
/// Default sinusoidal-mapping angular scale (radians per largest tile).
pub const DEFAULT_SINUSOIDAL_SCALE: f64 = 1.0;
/// Default sinusoidal wave cycle rate (cycles of 2π per second; 0 = static).
pub const DEFAULT_SINUSOIDAL_CYCLE: f64 = 0.0;
/// Minimum sinusoidal wave cycle rate (negative reverses the wave direction).
pub const MIN_SINUSOIDAL_CYCLE: f64 = -5.0;
/// Maximum sinusoidal wave cycle rate.
pub const MAX_SINUSOIDAL_CYCLE: f64 = 5.0;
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
pub const MIN_PERLIN_AMPLITUDE: f64 = 0.0;
/// Maximum Perlin-displacement amplitude.
pub const MAX_PERLIN_AMPLITUDE: f64 = 1.0;
/// Default Perlin-displacement noise scale (noise cells per largest tile).
pub const DEFAULT_PERLIN_SCALE: f64 = 1.0;
/// Minimum Perlin-displacement noise scale.
pub const MIN_PERLIN_SCALE: f64 = 0.01;
/// Maximum Perlin-displacement noise scale.
pub const MAX_PERLIN_SCALE: f64 = 8.0;
/// Default Perlin-displacement z-plane rate (noise cells per second; 0 = static).
pub const DEFAULT_PERLIN_RATE: f64 = 0.0;
/// Minimum Perlin-displacement z-plane rate.
pub const MIN_PERLIN_RATE: f64 = 0.0;
/// Maximum Perlin-displacement z-plane rate.
pub const MAX_PERLIN_RATE: f64 = 5.0;

/// Which tiling the pattern is built from.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum Tiling {
    /// Carlson's square tiling (the original behaviour).
    #[default]
    CarlsonSmith,
    /// Hexagonal Carlson-Smith tiling: hexagons decompose into diamonds and
    /// triangles.
    HexagonalCarlsonSmith,
}

impl Tiling {
    /// Whether this is the hexagonal tiling.
    pub fn is_hexagonal(self) -> bool {
        matches!(self, Tiling::HexagonalCarlsonSmith)
    }

    /// Human-readable name used by the Settings GUI.
    pub fn display_name(self) -> &'static str {
        match self {
            Tiling::CarlsonSmith => "Carlson-Smith",
            Tiling::HexagonalCarlsonSmith => "Hexagonal Carlson-Smith",
        }
    }
}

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
    /// Pure rotation around the screen centre (no other distortion).
    Spin,
    /// Zoom around the screen centre: coordinates are divided by the zoom
    /// factor, which is either fixed or oscillates between 1.0 and the
    /// configured amplitude.
    Zoom,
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
                | Mapping::Spin
                | Mapping::Zoom
                | Mapping::Sinusoidal
                | Mapping::SinusoidalAngle
                | Mapping::PerlinDisplacement
        )
    }
}

/// Maximum number of mappings that can be chained together.
pub const MAX_MAPPINGS: usize = 8;

/// One mapping in the screen-mapping chain, with its own parameter values.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MappingSpec {
    #[serde(default)]
    pub mapping: Mapping,
    /// Whether this mapping participates in the effective mapping chain.
    /// Disabled mappings keep all their settings and are ignored when the
    /// chain is built.
    #[serde(default = "default_mapping_enabled")]
    pub enabled: bool,
    #[serde(default = "default_hyperbolic_scale")]
    pub hyperbolic_scale: f64,
    #[serde(default = "default_gravity_radius")]
    pub gravity_radius: f64,
    #[serde(default = "default_gravity_depth")]
    pub gravity_depth: f64,
    #[serde(default = "default_gravity_swirl")]
    pub gravity_swirl: f64,
    #[serde(default = "default_spin_rate")]
    pub spin_rate: f64,
    #[serde(default = "default_zoom_amplitude")]
    pub zoom_amplitude: f64,
    #[serde(default = "default_zoom_rate")]
    pub zoom_rate: f64,
    #[serde(default = "default_sinusoidal_amplitude")]
    pub sinusoidal_amplitude: f64,
    #[serde(default = "default_sinusoidal_scale")]
    pub sinusoidal_scale: f64,
    #[serde(default = "default_sinusoidal_angle")]
    pub sinusoidal_angle: f64,
    #[serde(default = "default_sinusoidal_cycle")]
    pub sinusoidal_cycle: f64,
    #[serde(default = "default_perlin_octaves")]
    pub perlin_octaves: usize,
    #[serde(default = "default_perlin_amplitude")]
    pub perlin_amplitude: f64,
    #[serde(default = "default_perlin_scale")]
    pub perlin_scale: f64,
    #[serde(default = "default_perlin_rate")]
    pub perlin_rate: f64,
}

fn default_mapping_enabled() -> bool {
    true
}

impl Default for MappingSpec {
    fn default() -> Self {
        Self {
            mapping: Mapping::Linear,
            enabled: true,
            hyperbolic_scale: DEFAULT_HYPERBOLIC_SCALE,
            gravity_radius: DEFAULT_GRAVITY_RADIUS,
            gravity_depth: DEFAULT_GRAVITY_DEPTH,
            gravity_swirl: DEFAULT_GRAVITY_SWIRL,
            spin_rate: DEFAULT_SPIN_RATE,
            zoom_amplitude: DEFAULT_ZOOM_AMPLITUDE,
            zoom_rate: DEFAULT_ZOOM_RATE,
            sinusoidal_amplitude: DEFAULT_SINUSOIDAL_AMPLITUDE,
            sinusoidal_scale: DEFAULT_SINUSOIDAL_SCALE,
            sinusoidal_angle: DEFAULT_SINUSOIDAL_ANGLE,
            sinusoidal_cycle: DEFAULT_SINUSOIDAL_CYCLE,
            perlin_octaves: DEFAULT_PERLIN_OCTAVES,
            perlin_amplitude: DEFAULT_PERLIN_AMPLITUDE,
            perlin_scale: DEFAULT_PERLIN_SCALE,
            perlin_rate: DEFAULT_PERLIN_RATE,
        }
    }
}

impl MappingSpec {
    /// A mapping spec with `mapping` and all other parameters at their defaults.
    pub fn new(mapping: Mapping) -> Self {
        Self {
            mapping,
            ..Self::default()
        }
    }

    /// Whether this mapping is enabled in the effective chain.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Clamp parameters with hard limits.
    pub fn clamp(&mut self) {
        self.hyperbolic_scale = self
            .hyperbolic_scale
            .clamp(MIN_HYPERBOLIC_SCALE, MAX_HYPERBOLIC_SCALE);
        self.spin_rate = clamp_spin_rate(self.spin_rate);
        self.zoom_amplitude = clamp_zoom_amplitude(self.zoom_amplitude);
        self.zoom_rate = clamp_zoom_rate(self.zoom_rate);
        self.sinusoidal_cycle = self
            .sinusoidal_cycle
            .clamp(MIN_SINUSOIDAL_CYCLE, MAX_SINUSOIDAL_CYCLE);
        self.sinusoidal_amplitude = self
            .sinusoidal_amplitude
            .clamp(MIN_SINUSOIDAL_AMPLITUDE, MAX_SINUSOIDAL_AMPLITUDE);
        self.perlin_octaves = self
            .perlin_octaves
            .clamp(MIN_PERLIN_OCTAVES, MAX_PERLIN_OCTAVES);
        self.perlin_amplitude = self
            .perlin_amplitude
            .clamp(MIN_PERLIN_AMPLITUDE, MAX_PERLIN_AMPLITUDE);
        self.perlin_scale = self
            .perlin_scale
            .clamp(MIN_PERLIN_SCALE, MAX_PERLIN_SCALE);
        self.perlin_rate = if self.perlin_rate.is_finite() {
            self.perlin_rate.clamp(MIN_PERLIN_RATE, MAX_PERLIN_RATE)
        } else {
            DEFAULT_PERLIN_RATE
        };
    }

    /// Whether this mapping warps the pattern through a sampling LUT.
    pub fn is_warped(&self) -> bool {
        self.mapping.is_warped()
    }

    /// Whether this mapping is one of the sinusoidal variants.
    pub fn is_sinusoidal(&self) -> bool {
        matches!(
            self.mapping,
            Mapping::Sinusoidal | Mapping::SinusoidalAngle
        )
    }
}

fn default_hyperbolic_scale() -> f64 {
    DEFAULT_HYPERBOLIC_SCALE
}
fn default_gravity_radius() -> f64 {
    DEFAULT_GRAVITY_RADIUS
}
fn default_gravity_depth() -> f64 {
    DEFAULT_GRAVITY_DEPTH
}
fn default_gravity_swirl() -> f64 {
    DEFAULT_GRAVITY_SWIRL
}
fn default_spin_rate() -> f64 {
    DEFAULT_SPIN_RATE
}
fn default_zoom_amplitude() -> f64 {
    DEFAULT_ZOOM_AMPLITUDE
}
fn default_zoom_rate() -> f64 {
    DEFAULT_ZOOM_RATE
}
fn default_sinusoidal_amplitude() -> f64 {
    DEFAULT_SINUSOIDAL_AMPLITUDE
}
fn default_sinusoidal_scale() -> f64 {
    DEFAULT_SINUSOIDAL_SCALE
}
fn default_sinusoidal_angle() -> f64 {
    DEFAULT_SINUSOIDAL_ANGLE
}
fn default_sinusoidal_cycle() -> f64 {
    DEFAULT_SINUSOIDAL_CYCLE
}
fn default_perlin_octaves() -> usize {
    DEFAULT_PERLIN_OCTAVES
}
fn default_perlin_amplitude() -> f64 {
    DEFAULT_PERLIN_AMPLITUDE
}
fn default_perlin_scale() -> f64 {
    DEFAULT_PERLIN_SCALE
}
fn default_perlin_rate() -> f64 {
    DEFAULT_PERLIN_RATE
}

/// Ordered chain of one or more screen mappings.
///
/// The list order is the order of visual operations: the first mapping is
/// applied to the tile source, the second to that output, and so on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MappingChain {
    entries: [MappingSpec; MAX_MAPPINGS],
    len: usize,
}

impl Default for MappingChain {
    fn default() -> Self {
        Self::single(MappingSpec::default())
    }
}

impl MappingChain {
    /// A chain containing one mapping.
    pub fn single(spec: MappingSpec) -> Self {
        let mut chain = Self {
            entries: [MappingSpec::default(); MAX_MAPPINGS],
            len: 1,
        };
        chain.entries[0] = spec;
        chain
    }

    /// Build a chain from a slice (1..=MAX_MAPPINGS entries).
    pub fn try_from_slice(specs: &[MappingSpec]) -> Result<Self, String> {
        if specs.is_empty() {
            return Err("at least one mapping is required".to_string());
        }
        if specs.len() > MAX_MAPPINGS {
            return Err(format!("at most {MAX_MAPPINGS} mappings are supported"));
        }
        let mut chain = Self {
            entries: [MappingSpec::default(); MAX_MAPPINGS],
            len: specs.len(),
        };
        chain.entries[..specs.len()].copy_from_slice(specs);
        Ok(chain)
    }

    pub fn as_slice(&self) -> &[MappingSpec] {
        &self.entries[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether any mapping in the chain needs the warp LUT/shader.
    pub fn is_warped(&self) -> bool {
        self.as_slice().iter().any(|s| s.is_warped())
    }

    /// Whether any mapping in the chain is sinusoidal.
    pub fn has_sinusoidal(&self) -> bool {
        self.as_slice().iter().any(|s| s.is_sinusoidal())
    }

    /// Whether any sinusoidal mapping in the chain has a non-zero cycle rate.
    pub fn has_sinusoidal_cycle(&self) -> bool {
        self.as_slice()
            .iter()
            .any(|s| s.is_sinusoidal() && s.sinusoidal_cycle != 0.0)
    }

    /// Whether any mapping in the chain is a Spin mapping with a non-zero rate.
    pub fn has_spin_rate(&self) -> bool {
        self.as_slice().iter().any(|s| {
            matches!(s.mapping, Mapping::Spin) && s.spin_rate > 0.0
        })
    }

    /// Whether any mapping in the chain is a Perlin field moving through z.
    pub fn has_perlin_rate(&self) -> bool {
        self.as_slice().iter().any(|s| {
            matches!(s.mapping, Mapping::PerlinDisplacement) && s.perlin_rate > 0.0
        })
    }

    /// Whether any mapping in the chain is a zoom that oscillates.
    pub fn has_zoom_rate(&self) -> bool {
        self.as_slice().iter().any(|s| {
            matches!(s.mapping, Mapping::Zoom)
                && s.zoom_rate > 0.0
                && (s.zoom_amplitude - 1.0).abs() > 1e-12
        })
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
    /// Hexagonal tiling only: one 60° triangle of a hexagon centred on the
    /// screen is decomposed at the base probability, then mirrored and rotated
    /// to fill the hexagon.
    TriMirror,
    /// Hexagonal tiling only: like `tri-mirror`, but every tile is decomposed
    /// `passes` times and then repeatedly decomposed in rings at distances
    /// `tri_mirror_radius * tile_size * k` from the screen centre.
    TriMirrorRadius,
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
/// Default excluded inverse motifs bitmask: `+!` (index 9).
pub const DEFAULT_EXCLUDED_INVERSE: u16 = 1u16 << 9;

/// Pattern rendering configuration (shared contract between GUI and daemon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub base: usize,
    pub passes: usize,
    pub probability: f64,
    pub fg: u32,
    pub bg: u32,
    pub debug_tiles: bool,
    /// Draw a red outline around every hexagonal tile's notional boundary
    /// (hexagon, diamond or triangle), excluding motif overhang. Hexagonal
    /// tiling only.
    pub outline_hex_tiles: bool,
    /// Bit i excludes the regular (non-inverted) `CARLSON_MOTIFS[i]`.
    /// Defaults to excluding `+` (bit 9).
    pub excluded: u16,
    /// Bit i excludes the inverted `CARLSON_MOTIFS[i]`. Defaults to excluding
    /// `+!` (bit 9).
    pub excluded_inverse: u16,
    /// Bit i excludes the regular hexagonal motif family `HEX_MOTIF_NAMES[i]`.
    pub hex_excluded: u16,
    /// Bit i excludes the inverted hexagonal motif family `HEX_MOTIF_NAMES[i]`.
    pub hex_excluded_inverse: u16,
    /// Ordered chain of screen mappings (visual pipeline order).
    pub mappings: MappingChain,
    /// How the subdivision probability varies across the screen.
    pub subdivision_strategy: SubdivisionStrategy,
    /// Ring spacing (in base tile widths) for `TriMirrorRadius`.
    pub tri_mirror_radius: f64,
    /// Square Carlson-Smith or hexagonal Carlson-Smith tiling.
    pub tiling: Tiling,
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
            outline_hex_tiles: false,
            excluded: DEFAULT_EXCLUDED,
            excluded_inverse: DEFAULT_EXCLUDED_INVERSE,
            hex_excluded: 0,
            hex_excluded_inverse: 0,
            mappings: MappingChain::default(),
            subdivision_strategy: SubdivisionStrategy::SymmetricOut,
            tri_mirror_radius: DEFAULT_TRI_MIRROR_RADIUS,
            tiling: Tiling::CarlsonSmith,
        }
    }
}

impl Config {
    /// A config with a single mapping of the given kind and all other values at defaults.
    pub fn with_mapping(mapping: Mapping) -> Self {
        Self {
            mappings: MappingChain::single(MappingSpec::new(mapping)),
            ..Self::default()
        }
    }

    /// A config with an explicit mapping chain and all other values at defaults.
    pub fn with_mappings(mappings: &[MappingSpec]) -> Result<Self, String> {
        Ok(Self {
            mappings: MappingChain::try_from_slice(mappings)?,
            ..Self::default()
        })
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
        SubdivisionStrategy::None
        | SubdivisionStrategy::TriMirror
        | SubdivisionStrategy::TriMirrorRadius => 1.0,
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
