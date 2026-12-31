//! Screen warps for the pattern: the sampling LUT, the hyperbolic, gravity-well,
//! sinusoidal and Perlin-displacement coordinate maps, the box-filtered mip
//! chain and the per-pixel warp pass.

use crate::config::{
    Config, Mapping, MAX_SINUSOIDAL_AMPLITUDE, MIN_SINUSOIDAL_AMPLITUDE,
};

/// How often animation updates may refresh the warp. The warp touches the
/// whole canvas, so it is throttled rather than done per tick; this caps its
/// CPU use at roughly one warp every half second.
pub const WARP_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

/// Sampling LUT for the warped mappings: for nodes of a coarse output grid,
/// the corresponding source coordinate (output-resolution pixels) and the
/// local minification level (for mip filtering).
///
/// Hyperbolic: the conformal strip model of the hyperbolic plane,
/// `w = tanh(z / 2)` sends the strip `|Im z| < pi/2` to the unit disk. Grid
/// lines `Re z = const` and `Im z = const` become the two orthogonal families
/// of geodesics/horocycles seen in hyperbolic graph paper, shrinking toward
/// the two ideal points at `w = ±1`. The disk reaches the screen corners, so
/// the pattern fills the whole background.
///
/// Gravity: the arc-length map of a `1/R` potential funnel (see
/// [`GravityProfile`]).
///
/// Sinusoidal: concentric radial scaling about the screen centre (see
/// [`SinusoidalProfile`]).
///
/// Sinusoidal-angle: the same scaling, but with the distance measured along a
/// single direction (see [`SinusoidalProfile::with_angle`]).
///
/// Perlin-displacement: two independent Perlin noise fields displace the
/// coordinates (see [`PerlinProfile`]).
pub(crate) struct WarpLut {
    pub(crate) step: usize,
    pub(crate) cols: usize,
    pub(crate) rows: usize,
    pub(crate) sx: Vec<f32>,
    pub(crate) sy: Vec<f32>,
    pub(crate) level: Vec<f32>,
}

impl WarpLut {
    /// Every `LUT_STEP` output pixels, store the source coordinate.
    const LUT_STEP: usize = 8;

    pub(crate) fn new(w: usize, h: usize, period: (usize, usize), cfg: Config) -> Self {
        Self::new_with_animation(w, h, period, cfg, 0.0)
    }

    /// Like [`WarpLut::new`], with the elapsed animation time in seconds
    /// (drives each sinusoidal mapping's cycle and each gravity field's spin).
    pub(crate) fn new_with_animation(
        w: usize,
        h: usize,
        period: (usize, usize),
        cfg: Config,
        animation_time: f64,
    ) -> Self {
        let step = Self::LUT_STEP;
        let cols = w.div_ceil(step) + 1;
        let rows = h.div_ceil(step) + 1;
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        let eval = MappingChainEval::new_with_animation(w, h, &cfg, animation_time);

        let mut sx = Vec::with_capacity(cols * rows);
        let mut sy = Vec::with_capacity(cols * rows);
        let mut level = Vec::with_capacity(cols * rows);
        for j in 0..rows {
            let y = (j * step).min(h - 1) as f64;
            for i in 0..cols {
                let x = (i * step).min(w - 1) as f64;
                let (u, v, l) = eval.source(x, y, cx, cy, period);
                sx.push(u as f32);
                sy.push(v as f32);
                level.push(l);
            }
        }
        Self { step, cols, rows, sx, sy, level }
    }
}

/// Map an output pixel to source coordinates: disk -> strip -> wrapped source.
///
/// Returns `(source_x, source_y, mip_level)`. The local scale factor of the
/// conformal map is `|dz/dw| = 2/|1 - w^2|`; with `k = radius/2` the footprint
/// in source pixels per output pixel is `1/|1 - w^2|`, which is 1 at the
/// centre and grows without bound toward the boundary.
pub(crate) fn hyperbolic_map(dx: f64, dy: f64, radius: f64, k: f64) -> (f64, f64, f32) {
    let mut wx = dx / radius;
    let mut wy = dy / radius;
    // The corners lie exactly on the boundary, where the map is singular.
    let rr = (wx * wx + wy * wy).sqrt();
    const MAX_R: f64 = 0.999;
    if rr > MAX_R {
        wx *= MAX_R / rr;
        wy *= MAX_R / rr;
    }
    // q = (1 + w) / (1 - w) = e^z, with z = 2 atanh(w) = ln q.
    let den = (1.0 - wx) * (1.0 - wx) + wy * wy;
    let qx = ((1.0 + wx) * (1.0 - wx) - wy * wy) / den;
    let qy = 2.0 * wy / den;
    // z = ln q: Re z is the "radial" coordinate, Im z the angle-like one.
    let a = (qx * qx + qy * qy).sqrt().ln();
    let b = qy.atan2(qx);

    // |1 - w^2|^2 = ((1-wx)^2 + wy^2) * ((1+wx)^2 + wy^2)
    let d = ((1.0 - wx).powi(2) + wy * wy) * ((1.0 + wx).powi(2) + wy * wy);
    let footprint = 1.0 / d.sqrt().max(1e-6);
    let level = footprint.max(1.0).log2() as f32;
    (a * k, b * k, level)
}

fn hyperbolic_source(x: f64, y: f64, cx: f64, cy: f64, radius: f64, k: f64, period: (usize, usize)) -> (f64, f64, f32) {
    let (ox, oy, level) = hyperbolic_map(x - cx, y - cy, radius, k);
    // Coordinates stay *unwrapped* (continuous) here: the LUT is interpolated
    // between nodes, and wrapping now would jump from w-1 to 0 and tear the
    // image along that line. Sampling wraps at the very end instead.
    // The half-period phase shift moves the wrap line away from the centre.
    // `period` is the tile grid (the pattern's true period), not the screen
    // size: wrapping at the screen size would cut tiles mid-shape.
    (
        ox + period.0 as f64 / 2.0,
        oy + period.1 as f64 / 2.0,
        level,
    )
}

/// Radial profile of the gravity-well warp.
///
/// The well is the surface of revolution `Z(r) = -C/r` (the `1/R` potential
/// funnel derived in Mirenberg, *Gravity Wells*, Fig. 10), softened at the
/// throat `r_t` so it stays smooth at the centre. A point at screen radius
/// `r` shows the pattern at the surface arc length
///
/// ```text
/// rho(r) = integral_0^r sqrt(1 + (C / (r'^2 + r_t^2))^2) dr'
/// ```
///
/// which is exactly `sqrt(1 + C^2/r^4)` outside the throat. `rho` is
/// tabulated once per warp; the swirl is analytic.
pub struct GravityProfile {
    step: f64,
    rho: Vec<f64>,
    /// `C = depth * r_t^2`.
    pub(crate) c: f64,
    /// Throat radius `r_t` (output pixels).
    pub(crate) rt: f64,
    /// Swirl amplitude `Omega_0` (radians).
    swirl: f64,
}

impl GravityProfile {
    /// Table samples across `0..=radius`.
    pub const SAMPLES: usize = 4096;

    pub fn new(radius: f64, radius_frac: f64, depth: f64, swirl: f64, min_dim: f64) -> Self {
        let rt = (radius_frac.clamp(0.02, 1.0) * min_dim).max(1.0);
        let c = depth.clamp(0.0, 20.0) * rt * rt;
        let swirl = swirl.clamp(-std::f64::consts::PI, std::f64::consts::PI);
        let step = radius / Self::SAMPLES as f64;
        // Cumulative trapezoid of the surface slope.
        let slope = |r: f64| {
            let d = r * r + rt * rt;
            (1.0 + (c / d) * (c / d)).sqrt()
        };
        let mut rho = Vec::with_capacity(Self::SAMPLES + 1);
        rho.push(0.0);
        for i in 1..=Self::SAMPLES {
            let a = (i - 1) as f64 * step;
            let b = i as f64 * step;
            rho.push(rho[i - 1] + 0.5 * (slope(a) + slope(b)) * step);
        }
        Self {
            step,
            rho,
            c,
            rt,
            swirl,
        }
    }

    /// `(rho, d rho / dr)` at radius `r`.
    pub(crate) fn radial(&self, r: f64) -> (f64, f64) {
        let x = (r / self.step).clamp(0.0, Self::SAMPLES as f64);
        let i = (x.floor() as usize).min(Self::SAMPLES - 1);
        let f = x - i as f64;
        let rho = self.rho[i] + (self.rho[i + 1] - self.rho[i]) * f;
        let d = r * r + self.rt * self.rt;
        (rho, (1.0 + (self.c / d) * (self.c / d)).sqrt())
    }

    /// `(Omega, d Omega / dr)` at radius `r`.
    pub(crate) fn angular(&self, r: f64) -> (f64, f64) {
        let rt2 = self.rt * self.rt;
        let d = r * r + rt2;
        (self.swirl * rt2 / d, -2.0 * self.swirl * rt2 * r / (d * d))
    }

    /// The `SAMPLES + 1` cumulative arc-length values across `0..=radius`
    /// (for GPU implementations that sample the table in a shader).
    pub fn table(&self) -> &[f64] {
        &self.rho
    }

    /// Spacing between consecutive table samples (pixels).
    pub fn step(&self) -> f64 {
        self.step
    }

    /// Throat radius `r_t` (output pixels).
    pub fn throat_radius(&self) -> f64 {
        self.rt
    }

    /// Swirl amplitude `Omega_0` (radians).
    pub fn swirl(&self) -> f64 {
        self.swirl
    }
}

/// Map an output pixel to source coordinates for the gravity well.
///
/// Returns `(source_x, source_y, mip_level)`: `rho(r)` is the arc length
/// along the funnel surface and `Omega(r)` winds the pattern around it (an
/// orbiting body's angular velocity grows toward the centre).
fn gravity_sample(
    dx: f64,
    dy: f64,
    radius: f64,
    profile: &GravityProfile,
) -> (f64, f64, f64, f64, f64, f64) {
    let r = (dx * dx + dy * dy).sqrt().min(radius);
    let (rho, drho) = profile.radial(r);
    let (omega, domega) = profile.angular(r);
    let theta = dy.atan2(dx) + omega;
    let (sin, cos) = theta.sin_cos();
    (rho * cos, rho * sin, r, rho, drho, domega)
}

fn gravity_offset(dx: f64, dy: f64, radius: f64, profile: &GravityProfile) -> (f64, f64) {
    let (ox, oy, _, _, _, _) = gravity_sample(dx, dy, radius, profile);
    (ox, oy)
}

fn gravity_source(
    x: f64,
    y: f64,
    cx: f64,
    cy: f64,
    radius: f64,
    period: (usize, usize),
    profile: &GravityProfile,
) -> (f64, f64, f32) {
    let (ox, oy, r, rho, drho, domega) = gravity_sample(x - cx, y - cy, radius, profile);

    // Polar Jacobian in an orthonormal screen basis, columns (radial,
    // tangential): [[drho, 0], [rho*domega, rho/r]]. Its largest singular
    // value bounds how many source pixels one output pixel covers (mip level).
    let tangential = if r > 0.0 { rho / r } else { drho };
    let (ja, jb, jc) = (drho, tangential, rho * domega);
    let (aa, bb, ab) = (ja * ja + jc * jc, jb * jb, jb * jc);
    let lambda = 0.5 * (aa + bb + ((aa - bb) * (aa - bb) + 4.0 * ab * ab).sqrt());
    let level = lambda.sqrt().max(1.0).log2() as f32;

    // Coordinates stay *unwrapped* (see `hyperbolic_source`); sampling wraps.
    // The half-period shift puts the well at the pattern's centre, away from
    // the wrap line.
    (
        period.0 as f64 / 2.0 + ox,
        period.1 as f64 / 2.0 + oy,
        level,
    )
}

/// Profile of the sinusoidal mappings.
///
/// The pattern is scaled about the screen centre by
///
/// ```text
/// f(d) = 1 + A * sin((d / b) * k)
/// ```
///
/// where `d` is the distance from the screen centre in output pixels, `b` is
/// the largest tile size (`Config::base`) so the phase advances by `k` radians
/// per tile, `A` is the amplitude and `k` the angular scale. Source
/// coordinates are `centre + (p - screen_centre) * f(d)`.
///
/// For `Mapping::Sinusoidal` the distance is radial (`hypot(dx, dy)`), giving
/// concentric rings. For `Mapping::SinusoidalAngle` it is one-dimensional:
/// the absolute projection of `(dx, dy)` onto the direction given by
/// `angle` (0 = X axis, 90 = Y axis), giving parallel bands.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SinusoidalProfile {
    /// Amplitude `A`, clamped to `-1..=1`.
    pub(crate) amplitude: f64,
    /// Angular scale `k`, in radians per largest tile.
    pub(crate) scale: f64,
    /// Largest tile size in pixels (phase is measured in tiles).
    pub(crate) base: f64,
    /// Direction of the 1-D distance in radians; `None` for the radial
    /// mapping.
    pub(crate) angle: Option<f64>,
    /// Wave phase in radians, subtracted from `(d / base) * scale`. A
    /// positive phase moves the crests outward when it increases over time.
    pub(crate) phase: f64,
}

impl SinusoidalProfile {
    /// Radial (`sinusoidal`) profile.
    pub(crate) fn new(amplitude: f64, scale: f64, base: usize) -> Self {
        Self {
            amplitude: amplitude.clamp(MIN_SINUSOIDAL_AMPLITUDE, MAX_SINUSOIDAL_AMPLITUDE),
            scale: scale.clamp(0.0, 100.0),
            base: base.max(1) as f64,
            angle: None,
            phase: 0.0,
        }
    }

    /// One-dimensional (`sinusoidal-angle`) profile; `angle_deg` is measured
    /// from the X axis (0 = X distance, 90 = Y distance).
    pub(crate) fn with_angle(
        amplitude: f64,
        scale: f64,
        base: usize,
        angle_deg: f64,
    ) -> Self {
        Self {
            angle: Some(angle_deg.to_radians()),
            ..Self::new(amplitude, scale, base)
        }
    }

    /// Set the wave phase in radians (the sine argument becomes
    /// `(d / base) * scale - phase`).
    pub(crate) fn with_phase(mut self, phase: f64) -> Self {
        self.phase = phase;
        self
    }

    /// Sine argument at distance `d` (pixels).
    fn argument_at(&self, d: f64) -> f64 {
        (d / self.base) * self.scale - self.phase
    }

    /// `f(d) = 1 + A * sin((d / base) * scale - phase)` at distance `d` (pixels).
    pub(crate) fn factor_at(&self, d: f64) -> f64 {
        1.0 + self.amplitude * self.argument_at(d).sin()
    }

    /// `df/dd` at distance `d` (pixels).
    fn derivative_at(&self, d: f64) -> f64 {
        self.amplitude * self.argument_at(d).cos() * self.scale / self.base
    }

    /// The distance used for the sine argument, and its unit gradient with
    /// respect to `(dx, dy)`.
    fn distance(&self, dx: f64, dy: f64) -> (f64, f64, f64) {
        match self.angle {
            None => {
                let r = (dx * dx + dy * dy).sqrt();
                if r > 0.0 {
                    (r, dx / r, dy / r)
                } else {
                    (0.0, 0.0, 0.0)
                }
            }
            Some(angle) => {
                let (sin, cos) = angle.sin_cos();
                let u = dx * cos + dy * sin;
                let sign = if u < 0.0 { -1.0 } else { 1.0 };
                (u.abs(), sign * cos, sign * sin)
            }
        }
    }

    /// Apply the sinusoidal scaling to an offset from the screen centre.
    pub(crate) fn offset(&self, dx: f64, dy: f64) -> (f64, f64) {
        let d = match self.angle {
            None => (dx * dx + dy * dy).sqrt(),
            Some(angle) => {
                let (sin, cos) = angle.sin_cos();
                (dx * cos + dy * sin).abs()
            }
        };
        let f = self.factor_at(d);
        (dx * f, dy * f)
    }

    /// Map an output pixel to source coordinates.
    ///
    /// Returns `(source_x, source_y, mip_level)`. With `F(p) = p * f(d)` and
    /// `g` the unit gradient of `d`, the Jacobian is
    /// `J = f * I + f' * p * g^T`; its largest singular value sets the mip
    /// level. (For the radial mapping `J` is symmetric with eigenvalues `f`
    /// and `f + r*f'`; for the 1-D mapping it is generally not symmetric, so
    /// the singular value is computed from `J^T J`.)
    pub(crate) fn source(
        &self,
        x: f64,
        y: f64,
        cx: f64,
        cy: f64,
        period: (usize, usize),
    ) -> (f64, f64, f32) {
        let dx = x - cx;
        let dy = y - cy;
        let (d, gx, gy) = self.distance(dx, dy);
        let f = self.factor_at(d);
        let df = self.derivative_at(d);

        // J = [[a, b], [c, e]]
        let a = f + df * dx * gx;
        let b = df * dx * gy;
        let c = df * dy * gx;
        let e = f + df * dy * gy;
        // Largest singular value squared = largest eigenvalue of J^T J.
        let trace = a * a + b * b + c * c + e * e;
        let det = a * e - b * c;
        let disc = (trace * trace - 4.0 * det * det).max(0.0);
        let lambda = 0.5 * (trace + disc.sqrt());
        let level = lambda.max(1.0).sqrt().log2() as f32;

        // Coordinates stay *unwrapped* (see `hyperbolic_source`); sampling
        // wraps at the end. The pattern centre is the torus centre.
        (
            period.0 as f64 / 2.0 + dx * f,
            period.1 as f64 / 2.0 + dy * f,
            level,
        )
    }
}

/// Seed for the x-displacement Perlin noise field.
pub const PERLIN_SEED_X: u64 = 0x1357_9BDF_2468_ACE0;
/// Seed for the y-displacement Perlin noise field.
pub const PERLIN_SEED_Y: u64 = 0x0FED_CBA9_8765_4321;

/// Build a 512-entry permutation table from an explicit seed.
fn perlin_permutation(seed: u64) -> [u8; 512] {
    let mut rng = crate::rng::Rng::from_seed(seed);
    let mut p: [u8; 256] = std::array::from_fn(|i| i as u8);
    for i in (1..256).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        p.swap(i, j);
    }
    let mut table = [0u8; 512];
    for i in 0..512 {
        table[i] = p[i & 255];
    }
    table
}

/// The two Perlin permutation tables: x displacement first, y displacement
/// second. They use different seeds but otherwise identical parameters. The
/// tables are generated once per process from a time-sourced nonce (so each
/// launch gets a fresh pair while the CPU warp and the GPU shader share the
/// same tables).
pub fn perlin_tables() -> ([u8; 512], [u8; 512]) {
    static TABLES: std::sync::OnceLock<([u8; 512], [u8; 512])> = std::sync::OnceLock::new();
    *TABLES.get_or_init(|| {
        let nonce = crate::rng::time_nonce();
        (
            perlin_permutation(nonce ^ PERLIN_SEED_X),
            perlin_permutation(nonce ^ PERLIN_SEED_Y),
        )
    })
}

fn perlin_fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Classic improved-Perlin 3D gradient dot product.
fn perlin_grad3(hash: u8, x: f64, y: f64, z: f64) -> f64 {
    let h = hash & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
}

/// Classic 3D Perlin gradient noise in roughly [-1, 1].
pub fn perlin3(x: f64, y: f64, z: f64, perm: &[u8; 512]) -> f64 {
    let x0 = x.floor();
    let y0 = y.floor();
    let z0 = z.floor();
    let xf = x - x0;
    let yf = y - y0;
    let zf = z - z0;
    let xi = (x0 as i32 & 255) as usize;
    let yi = (y0 as i32 & 255) as usize;
    let zi = (z0 as i32 & 255) as usize;
    let u = perlin_fade(xf);
    let v = perlin_fade(yf);
    let w = perlin_fade(zf);

    let a = perm[xi] as usize + yi;
    let aa = perm[a] as usize + zi;
    let ab = perm[a + 1] as usize + zi;
    let b = perm[xi + 1] as usize + yi;
    let ba = perm[b] as usize + zi;
    let bb = perm[b + 1] as usize + zi;

    let n000 = perlin_grad3(perm[aa], xf, yf, zf);
    let n100 = perlin_grad3(perm[ba], xf - 1.0, yf, zf);
    let n010 = perlin_grad3(perm[ab], xf, yf - 1.0, zf);
    let n110 = perlin_grad3(perm[bb], xf - 1.0, yf - 1.0, zf);
    let n001 = perlin_grad3(perm[aa + 1], xf, yf, zf - 1.0);
    let n101 = perlin_grad3(perm[ba + 1], xf - 1.0, yf, zf - 1.0);
    let n011 = perlin_grad3(perm[ab + 1], xf, yf - 1.0, zf - 1.0);
    let n111 = perlin_grad3(perm[bb + 1], xf - 1.0, yf - 1.0, zf - 1.0);

    let x00 = n000 + (n100 - n000) * u;
    let x10 = n010 + (n110 - n010) * u;
    let x01 = n001 + (n101 - n001) * u;
    let x11 = n011 + (n111 - n011) * u;
    let y0 = x00 + (x10 - x00) * v;
    let y1 = x01 + (x11 - x01) * v;
    y0 + (y1 - y0) * w
}

/// 2D convenience wrapper for [`perlin3`] at z = 0.
pub fn perlin2(x: f64, y: f64, perm: &[u8; 512]) -> f64 {
    perlin3(x, y, 0.0, perm)
}

/// Fractal Brownian motion over `octaves` octaves of [`perlin3`], normalised
/// by the sum of the octave amplitudes.
pub fn perlin_fbm3(x: f64, y: f64, z: f64, perm: &[u8; 512], octaves: usize) -> f64 {
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut freq = 1.0;
    let mut amp = 1.0;
    for _ in 0..octaves {
        sum += amp * perlin3(x * freq, y * freq, z * freq, perm);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    if norm > 0.0 {
        sum / norm
    } else {
        0.0
    }
}

/// 2D convenience wrapper for [`perlin_fbm3`] at z = 0.
pub fn perlin_fbm(x: f64, y: f64, perm: &[u8; 512], octaves: usize) -> f64 {
    perlin_fbm3(x, y, 0.0, perm, octaves)
}

/// Perlin-noise displacement profile for `Mapping::PerlinDisplacement`.
///
/// The noise is sampled at `((p - screen_centre) / base) * scale` in the XY
/// plane, with a third coordinate `z` (in noise cells) that can move with
/// animation time for a "crawling" effect. The x and y displacement fields use
/// the same parameters but different seeds ([`PERLIN_SEED_X`],
/// [`PERLIN_SEED_Y`]).
///
/// The displacement (in output pixels) is `amplitude * base * (fbm_x, fbm_y)`,
/// where the fBm is normalised by the sum of its octave amplitudes. Source
/// coordinates are `period/2 + (p - screen_centre) + displacement`.
#[derive(Clone)]
pub struct PerlinProfile {
    /// Number of fBm octaves (`MIN_PERLIN_OCTAVES..=MAX_PERLIN_OCTAVES`).
    pub octaves: usize,
    /// Displacement amplitude in largest-tile widths.
    pub amplitude: f64,
    /// Noise scale in noise cells per largest tile.
    pub scale: f64,
    /// Largest tile size in pixels.
    pub base: f64,
    perm_x: [u8; 512],
    perm_y: [u8; 512],
}

impl PerlinProfile {
    pub fn new(octaves: usize, amplitude: f64, scale: f64, base: usize) -> Self {
        let (perm_x, perm_y) = perlin_tables();
        Self {
            octaves: octaves.clamp(
                crate::config::MIN_PERLIN_OCTAVES,
                crate::config::MAX_PERLIN_OCTAVES,
            ),
            amplitude: amplitude.clamp(
                crate::config::MIN_PERLIN_AMPLITUDE,
                crate::config::MAX_PERLIN_AMPLITUDE,
            ),
            scale: scale.clamp(
                crate::config::MIN_PERLIN_SCALE,
                crate::config::MAX_PERLIN_SCALE,
            ),
            base: base.max(1) as f64,
            perm_x,
            perm_y,
        }
    }

    /// The two permutation tables (x displacement, y displacement).
    pub fn tables(&self) -> (&[u8; 512], &[u8; 512]) {
        (&self.perm_x, &self.perm_y)
    }

    /// Displacement in output pixels at `(x, y)` with the noise plane at z = 0.
    pub fn displacement(&self, x: f64, y: f64, cx: f64, cy: f64) -> (f64, f64) {
        self.displacement_at(x - cx, y - cy, 0.0)
    }

    /// Displacement in output pixels at offset `(dx, dy)` and noise plane `z`
    /// (both in noise-cell units for `z`).
    pub fn displacement_at(&self, dx: f64, dy: f64, z: f64) -> (f64, f64) {
        let nx = (dx / self.base) * self.scale;
        let ny = (dy / self.base) * self.scale;
        let ox = perlin_fbm3(nx, ny, z, &self.perm_x, self.octaves);
        let oy = perlin_fbm3(nx, ny, z, &self.perm_y, self.octaves);
        let amp = self.amplitude * self.base;
        (ox * amp, oy * amp)
    }

    /// Apply the Perlin displacement to an offset from the screen centre at
    /// noise-plane `z`.
    pub(crate) fn offset_at(&self, dx: f64, dy: f64, z: f64) -> (f64, f64) {
        let (ox, oy) = self.displacement_at(dx, dy, z);
        (dx + ox, dy + oy)
    }

    /// Map an output pixel to source coordinates with the noise plane at `z`.
    ///
    /// Returns `(source_x, source_y, mip_level)`. The mip level comes from the
    /// largest singular value of the displacement Jacobian, estimated with
    /// finite differences (the GPU uses the sampling derivatives instead).
    pub(crate) fn source_at(
        &self,
        x: f64,
        y: f64,
        cx: f64,
        cy: f64,
        period: (usize, usize),
        z: f64,
    ) -> (f64, f64, f32) {
        let dx = x - cx;
        let dy = y - cy;
        let (ox, oy) = self.displacement_at(dx, dy, z);
        let h = 1.0;
        let (oxx, oyx) = self.displacement_at(dx + h, dy, z);
        let (oxy, oyy) = self.displacement_at(dx, dy + h, z);
        let a = 1.0 + (oxx - ox) / h;
        let b = (oxy - ox) / h;
        let c = (oyx - oy) / h;
        let d = 1.0 + (oyy - oy) / h;
        let trace = a * a + b * b + c * c + d * d;
        let det = a * d - b * c;
        let disc = (trace * trace - 4.0 * det * det).max(0.0);
        let lambda = 0.5 * (trace + disc.sqrt());
        let level = lambda.max(1.0).sqrt().log2() as f32;
        (
            period.0 as f64 / 2.0 + dx + ox,
            period.1 as f64 / 2.0 + dy + oy,
            level,
        )
    }

}

/// Zoom factor for a zoom mapping at `animation_time` (seconds).
///
/// With `rate == 0` the amplitude is applied directly.
/// Otherwise the factor oscillates smoothly between 1.0 (at t = 0) and
/// `amplitude` at half-periods:
/// `1 + (amplitude - 1) * (1 - cos(2π · rate · t)) / 2`.
pub(crate) fn zoom_factor(amplitude: f64, rate: f64, animation_time: f64) -> f64 {
    let amplitude = crate::config::clamp_zoom_amplitude(amplitude);
    let rate = crate::config::clamp_zoom_rate(rate);
    if rate == 0.0 {
        amplitude
    } else {
        let phase = 1.0 - (std::f64::consts::TAU * rate * animation_time).cos();
        1.0 + (amplitude - 1.0) * 0.5 * phase
    }
}

/// One prepared layer of the CPU mapping chain.
enum Layer {
    Hyperbolic { radius: f64, k: f64 },
    Gravity(GravityProfile),
    Spin(f64),
    Zoom(f64),
    Sinusoidal(SinusoidalProfile),
    Perlin(PerlinProfile, f64),
}

/// Prepared mapping chain for the CPU warp LUT.
///
/// Layers are stored in sampling order: the visual pipeline applies the first
/// listed mapping to the tile source, the second to that output, etc., so the
/// sampling coordinate composes them in reverse
/// (`source = M_1(M_2(...M_n(p)))`). Linear entries are the identity in
/// centered coordinates and are omitted.
pub(crate) struct MappingChainEval {
    layers: Vec<Layer>,
    screen_radius: f64,
}

impl MappingChainEval {
    #[cfg(test)]
    pub(crate) fn new(w: usize, h: usize, cfg: &Config) -> Self {
        Self::new_with_animation(w, h, cfg, 0.0)
    }

    pub(crate) fn new_with_animation(
        w: usize,
        h: usize,
        cfg: &Config,
        animation_time: f64,
    ) -> Self {
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        let screen_radius = (cx * cx + cy * cy).sqrt();
        let base = cfg.base.max(1);
        let mut layers = Vec::new();
        for spec in cfg.mappings.as_slice().iter().rev() {
            let sinusoidal_cycle = spec
                .sinusoidal_cycle
                .clamp(crate::config::MIN_SINUSOIDAL_CYCLE, crate::config::MAX_SINUSOIDAL_CYCLE);
            let sinusoidal_phase = std::f64::consts::TAU * sinusoidal_cycle * animation_time;
            let spin_angle = std::f64::consts::TAU
                * crate::config::clamp_spin_rate(spec.spin_rate)
                * animation_time;
            let perlin_z = spec
                .perlin_rate
                .clamp(crate::config::MIN_PERLIN_RATE, crate::config::MAX_PERLIN_RATE)
                * animation_time;
            match spec.mapping {
                Mapping::Linear => {}
                Mapping::Hyperbolic => {
                    let scale = spec
                        .hyperbolic_scale
                        .clamp(crate::config::MIN_HYPERBOLIC_SCALE, crate::config::MAX_HYPERBOLIC_SCALE);
                    let radius = screen_radius * scale;
                    layers.push(Layer::Hyperbolic {
                        radius,
                        k: radius / 2.0,
                    });
                }
                Mapping::Gravity => layers.push(Layer::Gravity(GravityProfile::new(
                    screen_radius,
                    spec.gravity_radius,
                    spec.gravity_depth,
                    spec.gravity_swirl,
                    w.min(h) as f64,
                ))),
                Mapping::Spin => layers.push(Layer::Spin(spin_angle)),
                Mapping::Zoom => layers.push(Layer::Zoom(zoom_factor(
                    spec.zoom_amplitude,
                    spec.zoom_rate,
                    animation_time,
                ))),
                Mapping::Sinusoidal => layers.push(Layer::Sinusoidal(
                    SinusoidalProfile::new(spec.sinusoidal_amplitude, spec.sinusoidal_scale, base)
                        .with_phase(sinusoidal_phase),
                )),
                Mapping::SinusoidalAngle => layers.push(Layer::Sinusoidal(
                    SinusoidalProfile::with_angle(
                        spec.sinusoidal_amplitude,
                        spec.sinusoidal_scale,
                        base,
                        spec.sinusoidal_angle,
                    )
                    .with_phase(sinusoidal_phase),
                )),
                Mapping::PerlinDisplacement => layers.push(Layer::Perlin(
                    PerlinProfile::new(
                        spec.perlin_octaves,
                        spec.perlin_amplitude,
                        spec.perlin_scale,
                        base,
                    ),
                    perlin_z,
                )),
            }
        }
        Self { layers, screen_radius }
    }

    pub(crate) fn offset(&self, dx: f64, dy: f64) -> (f64, f64) {
        let mut x = dx;
        let mut y = dy;
        for layer in &self.layers {
            let (nx, ny) = match layer {
                Layer::Hyperbolic { radius, k } => {
                    let (ox, oy, _) = hyperbolic_map(x, y, *radius, *k);
                    (ox, oy)
                }
                Layer::Gravity(profile) => gravity_offset(x, y, self.screen_radius, profile),
                Layer::Spin(angle) => {
                    let (sin, cos) = angle.sin_cos();
                    (x * cos - y * sin, x * sin + y * cos)
                }
                Layer::Zoom(factor) => (x / factor, y / factor),
                Layer::Sinusoidal(profile) => profile.offset(x, y),
                Layer::Perlin(profile, z) => profile.offset_at(x, y, *z),
            };
            x = nx;
            y = ny;
        }
        (x, y)
    }

    pub(crate) fn source(
        &self,
        x: f64,
        y: f64,
        cx: f64,
        cy: f64,
        period: (usize, usize),
    ) -> (f64, f64, f32) {
        if self.layers.is_empty() {
            return (x, y, 0.0);
        }
        if self.layers.len() == 1 {
            return match &self.layers[0] {
                Layer::Hyperbolic { radius, k } => {
                    hyperbolic_source(x, y, cx, cy, *radius, *k, period)
                }
                Layer::Gravity(profile) => {
                    gravity_source(x, y, cx, cy, self.screen_radius, period, profile)
                }
                Layer::Spin(angle) => {
                    let dx = x - cx;
                    let dy = y - cy;
                    let (sin, cos) = angle.sin_cos();
                    (
                        period.0 as f64 / 2.0 + dx * cos - dy * sin,
                        period.1 as f64 / 2.0 + dx * sin + dy * cos,
                        0.0,
                    )
                }
                Layer::Zoom(factor) => {
                    let dx = x - cx;
                    let dy = y - cy;
                    let level = (1.0 / factor).max(1.0).log2() as f32;
                    (
                        period.0 as f64 / 2.0 + dx / factor,
                        period.1 as f64 / 2.0 + dy / factor,
                        level,
                    )
                }
                Layer::Sinusoidal(profile) => profile.source(x, y, cx, cy, period),
                Layer::Perlin(profile, z) => profile.source_at(x, y, cx, cy, period, *z),
            };
        }
        let dx = x - cx;
        let dy = y - cy;
        let (ox, oy) = self.offset(dx, dy);
        let h = 1.0;
        let (oxx, oyx) = self.offset(dx + h, dy);
        let (oxy, oyy) = self.offset(dx, dy + h);
        let a = (oxx - ox) / h;
        let b = (oxy - ox) / h;
        let c = (oyx - oy) / h;
        let d = (oyy - oy) / h;
        let trace = a * a + b * b + c * c + d * d;
        let det = a * d - b * c;
        let disc = (trace * trace - 4.0 * det * det).max(0.0);
        let lambda = 0.5 * (trace + disc.sqrt());
        let level = lambda.max(1.0).sqrt().log2() as f32;
        (
            period.0 as f64 / 2.0 + ox,
            period.1 as f64 / 2.0 + oy,
            level,
        )
    }
}

/// Box-filtered mip chain of the output-resolution pattern, used so that
/// strongly minified regions of the warp average instead of aliasing.
pub(crate) struct WarpMips {
    /// (width, height, pixels) per level; level 0 is output resolution.
    levels: Vec<(usize, usize, Vec<u32>)>,
}

impl WarpMips {
    pub(crate) fn from_ss(buf: &[u32], w: usize, h: usize) -> Self {
        // SS -> 1x: average each 2x2 block.
        let mut base = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = (y * 2) * (w * 2) + x * 2;
                let avg = |sh: u32| {
                    let sum = (buf[i] >> sh & 0xFF)
                        + (buf[i + 1] >> sh & 0xFF)
                        + (buf[i + w * 2] >> sh & 0xFF)
                        + (buf[i + w * 2 + 1] >> sh & 0xFF);
                    (sum / 4) & 0xFF
                };
                base[y * w + x] = 0xFF00_0000 | (avg(16) << 16) | (avg(8) << 8) | avg(0);
            }
        }
        let mut levels = vec![(w, h, base)];
        loop {
            let (pw, ph, prev) = levels.last().unwrap();
            if *pw <= 4 || *ph <= 4 {
                break;
            }
            let (nw, nh) = ((pw / 2).max(1), (ph / 2).max(1));
            let mut next = vec![0u32; nw * nh];
            for y in 0..nh {
                for x in 0..nw {
                    let mut acc = [0u32; 3];
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        // Wrap (don't clamp): every mip level must stay
                        // periodic like the source, or minified regions show
                        // a discontinuity at the wrap boundary.
                        let c = prev[((y * 2 + dy) % ph) * pw + ((x * 2 + dx) % pw)];
                        acc[0] += (c >> 16) & 0xFF;
                        acc[1] += (c >> 8) & 0xFF;
                        acc[2] += c & 0xFF;
                    }
                    next[y * nw + x] = 0xFF00_0000
                        | ((acc[0] / 4) << 16)
                        | ((acc[1] / 4) << 8)
                        | (acc[2] / 4);
                }
            }
            levels.push((nw, nh, next));
        }
        Self { levels }
    }

    /// Bilinear sample with wrapping at a fractional mip level.
    fn sample(&self, x: f32, y: f32, level: f32) -> u32 {
        // Nearest level: blending two mip levels doubled the per-pixel cost
        // for a difference that is invisible on a blurred minified image.
        let level = level.round().clamp(0.0, (self.levels.len() - 1) as f32) as usize;
        self.sample_level(level, x, y)
    }

    #[inline]
    fn sample_level(&self, level: usize, x: f32, y: f32) -> u32 {
        let (w, h, buf) = &self.levels[level];
        // `x`/`y` are already wrapped to one period at level 0 by the caller;
        // scale down and wrap the remainder with cheap compares (no fmod).
        let inv = 1.0 / (1usize << level) as f32;
        let mut x = x * inv;
        let mut y = y * inv;
        let (wf, hf) = (*w as f32, *h as f32);
        if x >= wf {
            x -= wf * (x / wf).floor();
        }
        if y >= hf {
            y -= hf * (y / hf).floor();
        }
        let xf = x.floor();
        let yf = y.floor();
        let x0 = (xf as usize).min(*w - 1);
        let y0 = (yf as usize).min(*h - 1);
        let x1 = if x0 + 1 == *w { 0 } else { x0 + 1 };
        let y1 = if y0 + 1 == *h { 0 } else { y0 + 1 };
        lerp_color(
            buf[y0 * w + x0],
            buf[y0 * w + x1],
            buf[y1 * w + x0],
            buf[y1 * w + x1],
            x - xf,
            y - yf,
        )
    }
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Positive modulo via a reciprocal multiply (cheaper than fmod/rem_euclid).
#[inline]
fn wrap_f32(x: f32, period: f32) -> f32 {
    let m = (x * (1.0 / period)).floor();
    x - m * period
}

#[inline]
fn lerp_color(a: u32, b: u32, c: u32, d: u32, tx: f32, ty: f32) -> u32 {
    // Colors are 0xAARRGGBB. Fixed-point bilinear: weights sum to 256, so each
    // blend is two multiplies and a shift per channel (no f32 round/clamp).
    let tx = (tx * 256.0) as u32;
    let ty = (ty * 256.0) as u32;
    let (itx, ity) = (256 - tx, 256 - ty);
    let mut out = 0xFF00_0000u32;
    for sh in [0u32, 8, 16] {
        let top = (((a >> sh) & 0xFF) * itx + ((b >> sh) & 0xFF) * tx + 128) >> 8;
        let bot = (((c >> sh) & 0xFF) * itx + ((d >> sh) & 0xFF) * tx + 128) >> 8;
        let v = (top * ity + bot * ty + 128) >> 8;
        out |= (v & 0xFF) << sh;
    }
    out
}



/// Warp the source into the output-resolution image through the LUT,
/// interpolating coordinates and mip level between nodes.
pub(crate) fn warp_image(mips: &WarpMips, lut: &WarpLut, out: &mut [u32], w: usize, h: usize) {
    // Rows are independent: split the canvas across cores when it is big
    // enough to be worth it.
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8);
    if threads <= 1 || h < 64 {
        warp_rows(mips, lut, out, w, 0);
        return;
    }
    let band = h.div_ceil(threads);
    std::thread::scope(|scope| {
        for (i, chunk) in out.chunks_mut(band * w).enumerate() {
            let y0 = i * band;
            scope.spawn(move || warp_rows(mips, lut, chunk, w, y0));
        }
    });
}

/// Warp rows `y0..y0 + out.len()/w` of the image into `out`.
fn warp_rows(mips: &WarpMips, lut: &WarpLut, out: &mut [u32], w: usize, y0: usize) {
    let step = lut.step;
    let (period_w, period_h) = (mips.levels[0].0 as f32, mips.levels[0].1 as f32);
    // Vertical LUT interpolation, computed once per row.
    let mut row_sx = vec![0f32; lut.cols];
    let mut row_sy = vec![0f32; lut.cols];
    let mut row_l = vec![0f32; lut.cols];
    for (row, out_row) in out.chunks_mut(w).enumerate() {
        let y = y0 + row;
        let gy = (y / step).min(lut.rows.saturating_sub(2));
        let fy = (y - gy * step) as f32 / step as f32;
        let row0 = gy * lut.cols;
        let row1 = row0 + lut.cols;
        for i in 0..lut.cols {
            row_sx[i] = lerp_f32(lut.sx[row0 + i], lut.sx[row1 + i], fy);
            row_sy[i] = lerp_f32(lut.sy[row0 + i], lut.sy[row1 + i], fy);
            row_l[i] = lerp_f32(lut.level[row0 + i], lut.level[row1 + i], fy);
        }
        for (x, px) in out_row.iter_mut().enumerate() {
            let gx = (x / step).min(lut.cols.saturating_sub(2));
            let fx = (x - gx * step) as f32 / step as f32;
            let sx = wrap_f32(lerp_f32(row_sx[gx], row_sx[gx + 1], fx), period_w);
            let sy = wrap_f32(lerp_f32(row_sy[gx], row_sy[gx + 1], fx), period_h);
            let level = lerp_f32(row_l[gx], row_l[gx + 1], fx);
            *px = mips.sample(sx, sy, level);
        }
    }
}
