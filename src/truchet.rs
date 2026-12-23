//! Multi-scale Truchet pattern generator, after Christopher Carlson's
//! "Multi-Scale Truchet Patterns" (bridges 2018) and his reference package
//! `MultiScaleTruchetPatterns.wl`.
//!
//! The screen is covered with a grid of tiles. Then, for a number of passes,
//! candidate tiles are subdivided (each into four) with a probability that is
//! the product of a subdivision-strategy factor and `--probability`. The
//! strategy may be uniform (`none`), horizontal (`left`/`right`), radial
//! (`radius`: 0 at the screen centre, 100% at the corners; `radius-inv` the
//! reverse) or mirrored (`symmetric-in`/`symmetric-out`: the top-left quarter
//! is drawn and mirrored into the bottom-left quarter, then horizontally into
//! the right half). Following the paper's recipe:
//!
//! * larger tiles are drawn first, smaller tiles on top of them;
//! * tiles one subdivision deeper have their colours swapped
//!   (ink curves <-> background);
//! * every tile is assigned one of Carlson's fifteen motifs and randomly
//!   rotated by 0, 90, 180 or 270 degrees around its centre (the edge
//!   connection geometry is invariant under these, so curves still join
//!   across tile boundaries). Motifs are dealt from a shuffled deck so all
//!   allowed motifs appear before any repeats; `--exclude` can remove named
//!   motifs (and their colour inverses) from that deck.
//!
//! Tile geometry (from the reference package): each tile edge carries two
//! connection points at 1/3 and 2/3 of the edge. Points are numbered
//! 1,2 (top, left-to-right), 3,4 (right), 5,6 (bottom), 7,8 (left). A
//! motif is a perfect matching of the 8 points ("internal connections");
//! the remaining consecutive pairings form the "external connections".
//! Alternating internal/external walks around the points produce closed
//! circuits; each circuit is a closed polygon of arcs. Circuits starting
//! at an even-numbered point are filled with the ink colour, the rest are
//! background colour.
//!
//! Only Carlson's fifteen Figure 7 motifs are used (`CARLSON_MOTIFS`, shared
//! with the Settings GUI via `settings`). The package can
//! generate 24 matchings and there are 105 perfect matchings in all, but the
//! paper deliberately restricts itself to the fourteen whose internal
//! connections do not cross, plus the `+` tile. Quarter-turn rotations of the
//! fifteen stay inside the set; colour inverses come from subdivision parity.

/// Supersampling factor for antialiasing.
const SS: usize = 2;
// The reference figure uses black ink on white tiles, surrounded by gray.
const SHEET_FG: u32 = 0xFF_00_00_00;
const SHEET_TILE_BG: u32 = 0xFF_FF_FF_FF;
const SHEET_CANVAS_BG: u32 = 0xFF_80_80_80;

use crate::settings::{Config, Mapping, SubdivisionStrategy, CARLSON_MOTIFS};

type Pt = (f64, f64);

/// Mirror flag: reflect the tile across the pattern's vertical axis.
const MIRROR_X: u8 = 1;
/// Mirror flag: reflect the tile across the pattern's horizontal axis.
const MIRROR_Y: u8 = 2;

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

#[derive(Clone, Copy)]
struct TileState {
    x: usize,
    y: usize,
    depth: usize,
    /// Index into `CARLSON_MOTIFS` / `Pattern::polys`.
    motif: u8,
    rot: u8,
    /// Reflection applied after the rotation (see [`MIRROR_X`]/[`MIRROR_Y`]):
    /// non-zero only in the mirrored copies of the top-left quarter.
    mirror: u8,
    /// Set when rotation-rate animation has rotated this tile.
    rotated: bool,
}

impl TileState {
    fn size(&self, base: usize) -> usize {
        base >> self.depth
    }
    fn rect(&self, base: usize) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.size(base),
            h: self.size(base),
        }
    }
}

/// Expand the top-left quarter of the tile list into the full mirrored
/// pattern: mirror into the bottom-left quarter, then mirror the left half
/// horizontally into the right half. The top-left quarter is the source of
/// truth; mirrored copies share its depth, motif and rotation.
fn mirror_quarter(quarter: &[TileState], base: usize, grid: (usize, usize)) -> Vec<TileState> {
    let mut out = Vec::with_capacity(quarter.len() * 4);
    for t in quarter {
        let s = t.size(base);
        let mx = grid.0 - t.x - s;
        let my = grid.1 - t.y - s;
        out.push(*t);
        out.push(TileState {
            x: t.x,
            y: my,
            mirror: t.mirror | MIRROR_Y,
            ..*t
        });
        out.push(TileState {
            x: mx,
            y: t.y,
            mirror: t.mirror | MIRROR_X,
            ..*t
        });
        out.push(TileState {
            x: mx,
            y: my,
            mirror: t.mirror | MIRROR_X | MIRROR_Y,
            ..*t
        });
    }
    out
}

/// The 8 edge connection points: (x, y, inward tangent x, inward tangent y)
/// in unit-square coordinates, for points 1..8.
const POINTS: [(f64, f64, f64, f64); 8] = [
    (1.0 / 3.0, 0.0, 0.0, 1.0),  // 1 top
    (2.0 / 3.0, 0.0, 0.0, 1.0),  // 2 top
    (1.0, 1.0 / 3.0, -1.0, 0.0), // 3 right
    (1.0, 2.0 / 3.0, -1.0, 0.0), // 4 right
    (2.0 / 3.0, 1.0, 0.0, -1.0), // 5 bottom
    (1.0 / 3.0, 1.0, 0.0, -1.0), // 6 bottom
    (0.0, 2.0 / 3.0, 1.0, 0.0),  // 7 left
    (0.0, 1.0 / 3.0, 1.0, 0.0),  // 8 left
];

/// Deterministic PRNG (splitmix64) so the pattern is stable per resolution.
#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn next_f64(&mut self) -> f64 {
        // [0, 1)
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

/// Deals motif indices from a shuffled deck. Each pass through the deck
/// contains every non-excluded Carlson motif exactly once, so a live tiling
/// uses all allowed motifs before any of them repeats.
struct MotifPicker {
    /// Motif indices that are still allowed to be drawn.
    allowed: Vec<u8>,
    deck: Vec<u8>,
    pos: usize,
}

impl MotifPicker {
    fn new(excluded: u16) -> Self {
        let allowed: Vec<u8> = (0..CARLSON_MOTIFS.len() as u8)
            .filter(|&i| excluded & (1u16 << i) == 0)
            .collect();
        assert!(!allowed.is_empty(), "all Carlson motifs were excluded");
        Self {
            allowed,
            deck: Vec::new(),
            pos: 0,
        }
    }

    /// A random allowed motif other than `current`, uniform over the allowed
    /// set (returns `current` unchanged if it is the only allowed motif).
    fn random_other(&self, rng: &mut Rng, current: u8) -> u8 {
        let choices: Vec<u8> = self
            .allowed
            .iter()
            .copied()
            .filter(|&m| m != current)
            .collect();
        if choices.is_empty() {
            return current;
        }
        choices[(rng.next_u64() as usize) % choices.len()]
    }

    fn next(&mut self, rng: &mut Rng) -> u8 {
        if self.pos >= self.deck.len() {
            self.deck = self.allowed.clone();
            for i in (1..self.deck.len()).rev() {
                let j = (rng.next_u64() as usize) % (i + 1);
                self.deck.swap(i, j);
            }
            self.pos = 0;
        }
        let motif = self.deck[self.pos];
        self.pos += 1;
        motif
    }
}

/// Compute the closed circuits of a motif, as (ink?, circuit points).
///
/// Mirrors `SquareConnectionCircuits` in the reference package: start at
/// each point, take the internal connection first, then alternate between
/// internal and external connections until the circuit closes. Duplicate
/// circuits (same point set reached from a different start) are dropped,
/// keeping the first-generated representative — its starting point parity
/// decides the colour (even -> ink).
fn circuits(motif: &[(usize, usize)]) -> Vec<(bool, Vec<usize>)> {
    let mut internal = [0usize; 9];
    for &(a, b) in motif {
        internal[a] = b;
        internal[b] = a;
    }
    let external = |n: usize| n % 8 + 1;

    let mut out = Vec::new();
    let mut seen: Vec<Vec<usize>> = Vec::new();
    for s in 1..=8 {
        let mut circuit = vec![s, internal[s]];
        let mut internal_step = false;
        while *circuit.last().unwrap() != s {
            let last = *circuit.last().unwrap();
            circuit.push(if internal_step {
                internal[last]
            } else {
                external(last)
            });
            internal_step = !internal_step;
        }
        circuit.pop(); // drop the closing repeat
        let mut key = circuit.clone();
        key.sort_unstable();
        if !seen.contains(&key) {
            seen.push(key);
            out.push((s % 2 == 0, circuit));
        }
    }
    out
}

/// One vertex of a circuit polygon: position and tangent. Tangents
/// alternate in sign around the circuit so consecutive arcs join smoothly
/// (the reference implementation's `switch` flag).
fn vertex(n: usize, sign: f64) -> (Pt, Pt) {
    let p = POINTS[n - 1];
    ((p.0, p.1), (p.2 * sign, p.3 * sign))
}

/// Arc from p1 to p2 with tangents t1, t2 (the unique circle tangent to
/// both, sampled in ~5 degree increments like the reference package).
fn arc(p1: Pt, t1: Pt, p2: Pt, t2: Pt) -> Vec<Pt> {
    let dot = t1.0 * t2.0 + t1.1 * t2.1;
    // Parallel tangents: straight segment.
    if (dot - 1.0).abs() < 1e-9 {
        return vec![p1, p2];
    }
    // Antiparallel tangents: half-circle on the midpoint.
    let c = if (dot + 1.0).abs() < 1e-9 {
        ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0)
    } else {
        // Centre on the line through p1 perpendicular to t1, chosen so the
        // circle is also tangent to t2 at p2.
        let n1 = (-t1.1, t1.0);
        let s = ((p2.0 - p1.0) * t2.0 + (p2.1 - p1.1) * t2.1) / (n1.0 * t2.0 + n1.1 * t2.1);
        (p1.0 + n1.0 * s, p1.1 + n1.1 * s)
    };
    let r = (p1.0 - c.0).hypot(p1.1 - c.1);
    let a1 = (p1.1 - c.1).atan2(p1.0 - c.0);
    let mut a2 = (p2.1 - c.1).atan2(p2.0 - c.0);
    // Sweep direction: the one whose initial tangent matches t1. The
    // CCW-tangent of the circle at a1 is the unit vector u1 below.
    let u1 = (-(p1.1 - c.1) / r, (p1.0 - c.0) / r);
    if t1.0 * u1.0 + t1.1 * u1.1 > 0.0 {
        while a2 < a1 {
            a2 += 2.0 * std::f64::consts::PI;
        }
    } else {
        while a2 > a1 {
            a2 -= 2.0 * std::f64::consts::PI;
        }
    }
    let steps = (((a2 - a1).abs() / (5.0_f64.to_radians())).ceil() as usize).max(1);
    (0..=steps)
        .map(|i| {
            let a = a1 + (a2 - a1) * (i as f64 / steps as f64);
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// How often animation updates may refresh the warp. The warp touches the
/// whole canvas, so it is throttled rather than done per tick; this caps its
/// CPU use at roughly one warp every half second.
const WARP_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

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
struct WarpLut {
    step: usize,
    cols: usize,
    rows: usize,
    sx: Vec<f32>,
    sy: Vec<f32>,
    level: Vec<f32>,
}

impl WarpLut {
    /// Every `LUT_STEP` output pixels, store the source coordinate.
    const LUT_STEP: usize = 8;

    fn new(w: usize, h: usize, period: (usize, usize), cfg: Config) -> Self {
        let step = Self::LUT_STEP;
        let cols = w.div_ceil(step) + 1;
        let rows = h.div_ceil(step) + 1;
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        // Reach the screen corners so every pixel is inside the disk.
        let radius = (cx * cx + cy * cy).sqrt();
        // 1:1 with the output at the centre, where |dz/dw| = 2.
        let k = radius / 2.0;
        let gravity = GravityProfile::new(
            radius,
            cfg.gravity_radius,
            cfg.gravity_depth,
            cfg.gravity_swirl,
            w.min(h) as f64,
        );

        let mut sx = Vec::with_capacity(cols * rows);
        let mut sy = Vec::with_capacity(cols * rows);
        let mut level = Vec::with_capacity(cols * rows);
        for j in 0..rows {
            let y = (j * step).min(h - 1) as f64;
            for i in 0..cols {
                let x = (i * step).min(w - 1) as f64;
                let (u, v, l) = match cfg.mapping {
                    Mapping::Hyperbolic => hyperbolic_source(x, y, cx, cy, radius, k, period),
                    Mapping::Gravity => gravity_source(x, y, cx, cy, radius, period, &gravity),
                    // Linear never builds a LUT; keep it the identity.
                    Mapping::Linear => (x, y, 0.0),
                };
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
fn hyperbolic_source(x: f64, y: f64, cx: f64, cy: f64, radius: f64, k: f64, period: (usize, usize)) -> (f64, f64, f32) {
    let mut wx = (x - cx) / radius;
    let mut wy = (y - cy) / radius;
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

    // Coordinates stay *unwrapped* (continuous) here: the LUT is interpolated
    // between nodes, and wrapping now would jump from w-1 to 0 and tear the
    // image along that line. Sampling wraps at the very end instead.
    // The half-period phase shift moves the wrap line away from the centre.
    // `period` is the tile grid (the pattern's true period), not the screen
    // size: wrapping at the screen size would cut tiles mid-shape.
    (
        a * k + period.0 as f64 / 2.0,
        b * k + period.1 as f64 / 2.0,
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
struct GravityProfile {
    step: f64,
    rho: Vec<f64>,
    /// `C = depth * r_t^2`.
    c: f64,
    /// Throat radius `r_t` (output pixels).
    rt: f64,
    /// Swirl amplitude `Omega_0` (radians).
    swirl: f64,
}

impl GravityProfile {
    /// Table samples across `0..=radius`.
    const SAMPLES: usize = 4096;

    fn new(radius: f64, radius_frac: f64, depth: f64, swirl: f64, min_dim: f64) -> Self {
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
        Self { step, rho, c, rt, swirl }
    }

    /// `(rho, d rho / dr)` at radius `r`.
    fn radial(&self, r: f64) -> (f64, f64) {
        let x = (r / self.step).clamp(0.0, Self::SAMPLES as f64);
        let i = (x.floor() as usize).min(Self::SAMPLES - 1);
        let f = x - i as f64;
        let rho = self.rho[i] + (self.rho[i + 1] - self.rho[i]) * f;
        let d = r * r + self.rt * self.rt;
        (rho, (1.0 + (self.c / d) * (self.c / d)).sqrt())
    }

    /// `(Omega, d Omega / dr)` at radius `r`.
    fn angular(&self, r: f64) -> (f64, f64) {
        let rt2 = self.rt * self.rt;
        let d = r * r + rt2;
        (self.swirl * rt2 / d, -2.0 * self.swirl * rt2 * r / (d * d))
    }
}

/// Map an output pixel to source coordinates for the gravity well.
///
/// Returns `(source_x, source_y, mip_level)`: `rho(r)` is the arc length
/// along the funnel surface and `Omega(r)` winds the pattern around it (an
/// orbiting body's angular velocity grows toward the centre).
fn gravity_source(
    x: f64,
    y: f64,
    cx: f64,
    cy: f64,
    radius: f64,
    period: (usize, usize),
    profile: &GravityProfile,
) -> (f64, f64, f32) {
    let dx = x - cx;
    let dy = y - cy;
    let r = (dx * dx + dy * dy).sqrt().min(radius);
    let (rho, drho) = profile.radial(r);
    let (omega, domega) = profile.angular(r);
    let theta = dy.atan2(dx) + omega;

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
    let (sin, cos) = theta.sin_cos();
    (
        period.0 as f64 / 2.0 + rho * cos,
        period.1 as f64 / 2.0 + rho * sin,
        level,
    )
}

/// Box-filtered mip chain of the output-resolution pattern, used so that
/// strongly minified regions of the warp average instead of aliasing.
struct WarpMips {
    /// (width, height, pixels) per level; level 0 is output resolution.
    levels: Vec<(usize, usize, Vec<u32>)>,
}

impl WarpMips {
    fn from_ss(buf: &[u32], w: usize, h: usize) -> Self {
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
fn warp_image(mips: &WarpMips, lut: &WarpLut, out: &mut [u32], w: usize, h: usize) {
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

/// Convert an output-resolution `0xAARRGGBB` image to shm Argb8888 bytes.
fn shm_from_u32(buf: &[u32], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for (i, &c) in buf.iter().enumerate() {
        out[i * 4] = (c & 0xFF) as u8;
        out[i * 4 + 1] = ((c >> 8) & 0xFF) as u8;
        out[i * 4 + 2] = ((c >> 16) & 0xFF) as u8;
        out[i * 4 + 3] = 0xFF;
    }
    out
}

/// Copy an output-resolution region into the shm canvas.
fn copy_shm_region(buf: &[u32], w: usize, rect: Rect, out: &mut [u8]) {
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let c = buf[y * w + x];
            let o = (y * w + x) * 4;
            out[o] = (c & 0xFF) as u8;
            out[o + 1] = ((c >> 8) & 0xFF) as u8;
            out[o + 2] = ((c >> 16) & 0xFF) as u8;
            out[o + 3] = 0xFF;
        }
    }
}

/// Closed polygon (unit-square coordinates) for one circuit.
fn circuit_polygon(circuit: &[usize]) -> Vec<Pt> {
    let n = circuit.len();
    let mut pts = Vec::new();
    // Carlson's `ArcCircuitPolygon` toggles `switch` before selecting the
    // tangent: `If[switch = !switch, -1, 1]`. With switch starting True the
    // first assignment yields False, so the sequence is +, -, +, -, … .
    for i in 0..n {
        let (p1, t1) = vertex(circuit[i], if i % 2 == 0 { 1.0 } else { -1.0 });
        let j = (i + 1) % n;
        let (p2, t2) = vertex(circuit[j], if j % 2 == 0 { 1.0 } else { -1.0 });
        pts.extend(arc(p1, t1, p2, t2));
    }
    pts
}

/// Tile polygons: (ink?, polygon), background-coloured polygons first so
/// ink polygons paint over them (reference package draw order).
fn tile_polygons(motif: &[(usize, usize)]) -> Vec<(bool, Vec<Pt>)> {
    let mut polys: Vec<(bool, Vec<Pt>)> = circuits(motif)
        .into_iter()
        .map(|(ink, c)| (ink, circuit_polygon(&c)))
        .collect();
    polys.sort_by_key(|&(ink, _)| ink);
    polys
}

#[derive(Clone, Copy)]
struct Clip {
    x0: usize,
    y0: usize,
    x1: usize, // exclusive
    y1: usize, // exclusive
}

/// Nonzero-winding scanline fill of a polygon into the canvas, clipped to
/// `clip`. Carlson's `Polygon` uses Mathematica's default nonzero winding
/// rule; an even-odd rule "xors" self-overlapping circuit polygons and makes
/// otherwise correct tiles look mangled.
fn fill(buf: &mut [u32], w: usize, h: usize, poly: &[(f64, f64)], color: u32, clip: Clip) {
    if poly.len() < 3 {
        return;
    }
    let mut ymin = f64::MAX;
    let mut ymax = f64::MIN;
    for &(_, y) in poly {
        ymin = ymin.min(y);
        ymax = ymax.max(y);
    }
    let first = (ymin.floor() as i64).max(clip.y0 as i64).max(0) as i64;
    // Clamp before casting: a polygon entirely above the clip would otherwise
    // wrap to a huge usize and spin the row loop forever.
    let last = (ymax.ceil() as i64).min(clip.y1 as i64).min(h as i64).max(first);
    let (first, last) = (first as usize, last as usize);
    let n = poly.len();
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for py in first..last {
        let y = py as f64 + 0.5;
        crossings.clear();
        for i in 0..n {
            let (x1, y1) = poly[i];
            let (x2, y2) = poly[(i + 1) % n];
            // Half-open interval test to hit each vertex once. Record the
            // crossing direction so we can accumulate winding number.
            if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                let x = x1 + (y - y1) * (x2 - x1) / (y2 - y1);
                crossings.push((x, if y2 > y1 { 1 } else { -1 }));
            }
        }
        if crossings.len() < 2 {
            continue;
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0i32;
        let mut span_start: Option<f64> = None;
        for &(x, dir) in &crossings {
            let prev = winding;
            winding += dir;
            if prev == 0 && winding != 0 {
                span_start = Some(x);
            } else if prev != 0 && winding == 0 {
                if let Some(s) = span_start.take() {
                    let x0 = (s - 0.5).ceil().max(clip.x0 as f64).max(0.0) as usize;
                    let x1 = (x - 0.5).ceil().min(clip.x1 as f64).min(w as f64) as usize;
                    let row = py * w;
                    for px in x0..x1 {
                        buf[row + px] = color;
                    }
                }
            }
        }
    }
}

/// Draw one tile: its polygons scaled from unit-square coordinates into the
/// canvas, rotated by `rot` quarter-turns around the tile centre, optionally
/// reflected (`mirror`: [`MIRROR_X`]/[`MIRROR_Y`]) and coloured. `invert`
/// swaps ink and background (the paper's colour swap at each subdivision
/// step).
///
/// Quarter-turns keep the edge connection points (at 1/3 and 2/3 of each
/// edge, met perpendicularly) invariant as a set, so rotated tiles still
/// join seamlessly to their neighbours.
///
/// `mirror` reflects the tile inside its own cell *after* the rotation, so a
/// reflected tile is the exact pixel mirror of the unreflected one.
#[allow(clippy::too_many_arguments)]
fn draw_tile(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    size: usize,
    invert: bool,
    rot: usize,
    mirror: u8,
    fg: u32,
    bg: u32,
    polys: &[(bool, Vec<Pt>)],
    clip: Clip,
) {
    draw_tile_offset(buf, w, h, x0, y0, 0.0, 0.0, size, invert, rot, mirror, fg, bg, polys, clip);
}

/// Like [`draw_tile`], but shifted by `(ox, oy)` output pixels. Used to draw
/// wrapped copies of boundary tiles onto a torus (see `periodic_source`).
#[allow(clippy::too_many_arguments)]
fn draw_tile_offset(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    ox: f64,
    oy: f64,
    size: usize,
    invert: bool,
    rot: usize,
    mirror: u8,
    fg: u32,
    bg: u32,
    polys: &[(bool, Vec<Pt>)],
    clip: Clip,
) {
    let flip_x = mirror & MIRROR_X != 0;
    let flip_y = mirror & MIRROR_Y != 0;
    for &(ink, ref poly) in polys {
        // Ink stays ink unless the tile's colours are swapped.
        let color = if ink == invert { bg } else { fg };
        let scaled: Vec<Pt> = poly
            .iter()
            .map(|&(x, y)| {
                let (ux, uy) = match rot & 3 {
                    1 => (1.0 - y, x),
                    2 => (1.0 - x, 1.0 - y),
                    3 => (y, 1.0 - x),
                    _ => (x, y),
                };
                let ux = if flip_x { 1.0 - ux } else { ux };
                let uy = if flip_y { 1.0 - uy } else { uy };
                (
                    (x0 as f64 + ox + ux * size as f64) * SS as f64,
                    (y0 as f64 + oy + uy * size as f64) * SS as f64,
                )
            })
            .collect();
        fill(buf, w * SS, h * SS, &scaled, color, clip);
    }
}

fn draw_tile_border(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    size: usize,
    color: u32,
    clip: Clip,
) {
    let cw = w * SS;
    let ch = h * SS;
    let x_start = x0 * SS;
    let y_start = y0 * SS;
    let x_end = ((x0 + size) * SS).min(cw);
    let y_end = ((y0 + size) * SS).min(ch);
    if x_start >= x_end || y_start >= y_end {
        return;
    }
    let thickness = SS; // 1 output pixel
                        // top/bottom
    for t in 0..thickness {
        let yt = y_start + t;
        let yb = y_end - 1 - t;
        if yt < y_end && yt >= clip.y0 && yt < clip.y1 {
            let sx = x_start.max(clip.x0);
            let ex = x_end.min(clip.x1);
            for x in sx..ex {
                buf[yt * cw + x] = color;
            }
        }
        if yb < y_end && yb != yt && yb >= clip.y0 && yb < clip.y1 {
            let sx = x_start.max(clip.x0);
            let ex = x_end.min(clip.x1);
            for x in sx..ex {
                buf[yb * cw + x] = color;
            }
        }
    }
    // left/right
    for y in y_start.max(clip.y0)..y_end.min(clip.y1) {
        for t in 0..thickness {
            let xl = x_start + t;
            let xr = x_end - 1 - t;
            if xl < x_end && xl >= clip.x0 && xl < clip.x1 {
                buf[y * cw + xl] = color;
            }
            if xr < x_end && xr != xl && xr >= clip.x0 && xr < clip.x1 {
                buf[y * cw + xr] = color;
            }
        }
    }
}

fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

/// Max geometric overhang of a tile's arcs outside its cell is size/3.
/// Add 1px margin for raster/AA safety.
fn overflow_margin(size: usize) -> usize {
    size.div_ceil(3) + 1
}

fn expand_clamped(r: Rect, margin: usize, max_w: usize, max_h: usize) -> Rect {
    let x0 = r.x.saturating_sub(margin);
    let y0 = r.y.saturating_sub(margin);
    let x1 = (r.x + r.w + margin).min(max_w);
    let y1 = (r.y + r.h + margin).min(max_h);
    Rect {
        x: x0,
        y: y0,
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    }
}

fn downsample_rect(buf: &[u32], full_w: usize, rect: Rect, out: &mut [u8]) {
    downsample_rect_from(buf, full_w, (0, 0), full_w, rect, out);
}

/// Downsample a screen-space rect from a supersampled pattern buffer into the
/// shm canvas (`out_w` wide). `buf_w` is the pattern's width in output pixels
/// (it may be larger than the screen) and `origin` is where the screen's
/// top-left pixel sits inside the pattern.
fn downsample_rect_from(
    buf: &[u32],
    buf_w: usize,
    origin: (usize, usize),
    out_w: usize,
    rect: Rect,
    out: &mut [u8],
) {
    let buf_w_ss = buf_w * SS;
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let i = ((y + origin.1) * SS) * buf_w_ss + (x + origin.0) * SS;
            let mut acc = [0u32; 3];
            for p in [
                buf[i],
                buf[i + 1],
                buf[i + buf_w_ss],
                buf[i + buf_w_ss + 1],
            ] {
                acc[0] += p >> 16 & 0xFF;
                acc[1] += p >> 8 & 0xFF;
                acc[2] += p & 0xFF;
            }
            let o = (y * out_w + x) * 4;
            out[o] = (acc[2] / 4) as u8;
            out[o + 1] = (acc[1] / 4) as u8;
            out[o + 2] = (acc[0] / 4) as u8;
            out[o + 3] = 0xFF;
        }
    }
}

fn downsample_full_buf(buf: &[u32], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    downsample_rect(buf, w, Rect { x: 0, y: 0, w, h }, &mut out);
    out
}

fn subdivision_factor(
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

pub struct Pattern {
    w: usize,
    h: usize,
    cfg: Config,
    /// Complete tile list, including the three mirrored copies of the top-left
    /// quarter for symmetric subdivision strategies (`mirror != 0`).
    tiles: Vec<TileState>,
    /// Polygon sets for all fifteen allowed motifs, indexed by `TileState::motif`.
    polys: Vec<Vec<(bool, Vec<Pt>)>>,
    motif_picker: MotifPicker,
    /// Supersampled pattern over the whole torus grid (`grid` at `SS`).
    buf: Vec<u32>,
    rng: Rng,
    /// Warped mappings: output-resolution warped image of `buf`.
    warped: Option<Vec<u32>>,
    /// Sampling LUT for the warp (output pixel -> source SS pixel).
    warp: Option<WarpLut>,
    /// When the warp was last refreshed (animation updates are throttled).
    last_warp: Option<std::time::Instant>,
    /// The tile grid's extent (ncx*base, ncy*base): the pattern's true period
    /// for wrapping. The screen may be smaller (the grid is rounded up).
    grid: (usize, usize),
    /// Position of the screen's top-left corner inside the torus grid. Zero
    /// unless the pattern is mirrored, where the grid is centred on the screen
    /// so the mirror axes pass through the screen centre.
    view: (usize, usize),
}

impl Pattern {
    pub fn new(w: usize, h: usize, cfg: Config) -> Self {
        let base = cfg.base.max(1);
        let max_passes = (base as f64).log2().floor().max(0.0) as usize;
        let passes = cfg.passes.min(max_passes);
        let polys: Vec<_> = CARLSON_MOTIFS.iter().map(|m| tile_polygons(m)).collect();
        let symmetric = cfg.subdivision_strategy.is_symmetric();

        // Tile grid, rounded up to whole tiles. Mirrored patterns need an
        // even number of tiles in each direction so a tile boundary is the
        // mirror axis, and the grid is centred on the screen so those axes
        // pass through the screen centre.
        let mut ncx = w.div_ceil(base);
        let mut ncy = h.div_ceil(base);
        if symmetric {
            ncx += ncx % 2;
            ncy += ncy % 2;
        }
        let grid = (ncx * base, ncy * base);
        let view = if symmetric {
            ((grid.0 - w) / 2, (grid.1 - h) / 2)
        } else {
            (0, 0)
        };
        let cw = grid.0 * SS;
        let ch = grid.1 * SS;
        let mut buf = vec![cfg.bg; cw * ch];

        let mut rng = Rng::new(0x0A24_BEEF_CAFE_F00D ^ ((w as u64) << 32) ^ h as u64);
        let mut motif_picker = MotifPicker::new(cfg.excluded);

        // Mirrored patterns generate the top-left quarter only; the other
        // three quarters are mirror images of it.
        let (qncx, qncy) = if symmetric {
            (ncx / 2, ncy / 2)
        } else {
            (ncx, ncy)
        };
        let mut tiles: Vec<TileState> = Vec::with_capacity(qncx * qncy);
        for gy in 0..qncy {
            for gx in 0..qncx {
                tiles.push(TileState {
                    x: gx * base,
                    y: gy * base,
                    depth: 0,
                    motif: motif_picker.next(&mut rng),
                    rot: 0,
                    mirror: 0,
                    rotated: false,
                });
            }
        }

        let total_w = grid.0 as f64;
        for round in 0..passes {
            let mut next = Vec::with_capacity(tiles.len());
            for t in &tiles {
                if t.depth == round {
                    let size = base >> round;
                    let center_x = t.x as f64 + size as f64 / 2.0;
                    let center_y = t.y as f64 + size as f64 / 2.0;
                    let factor = subdivision_factor(
                        cfg.subdivision_strategy,
                        center_x - view.0 as f64,
                        center_y - view.1 as f64,
                        total_w,
                        w as f64,
                        h as f64,
                    );
                    let p = (cfg.probability * factor).clamp(0.0, 1.0);
                    if rng.next_f64() < p {
                        let s = base >> (round + 1);
                        if s > 0 {
                            for dy in [0, s] {
                                for dx in [0, s] {
                                    next.push(TileState {
                                        x: t.x + dx,
                                        y: t.y + dy,
                                        depth: round + 1,
                                        motif: motif_picker.next(&mut rng),
                                        rot: 0,
                                        mirror: 0,
                                        rotated: false,
                                    });
                                }
                            }
                            continue;
                        }
                    }
                }
                next.push(*t);
            }
            tiles = next;
        }

        // Assign random rotations and draw largest-first.
        tiles.sort_by_key(|t| t.depth);
        for t in &mut tiles {
            t.rot = (rng.next_u64() & 3) as u8;
        }
        if symmetric {
            tiles = mirror_quarter(&tiles, base, grid);
        }
        let full_clip = if symmetric {
            // Draw the top-left quarter only, then mirror it.
            Clip {
                x0: 0,
                y0: 0,
                x1: (grid.0 / 2) * SS,
                y1: (grid.1 / 2) * SS,
            }
        } else {
            Clip {
                x0: 0,
                y0: 0,
                x1: cw,
                y1: ch,
            }
        };
        for t in &tiles {
            if symmetric && t.mirror != 0 {
                continue;
            }
            draw_tile(
                &mut buf,
                grid.0,
                grid.1,
                t.x,
                t.y,
                t.size(base),
                t.depth & 1 == 1,
                t.rot as usize,
                t.mirror,
                cfg.fg,
                cfg.bg,
                &polys[t.motif as usize],
                full_clip,
            );
            if cfg.debug_tiles && t.rotated {
                draw_tile_border(
                    &mut buf,
                    grid.0,
                    grid.1,
                    t.x,
                    t.y,
                    t.size(base),
                    0xFFFF0000,
                    full_clip,
                );
            }
        }

        let mut app = Self {
            w,
            h,
            cfg: Config {
                base,
                passes,
                ..cfg
            },
            tiles,
            polys,
            motif_picker,
            buf,
            rng,
            warped: None,
            warp: None,
            last_warp: None,
            grid,
            view,
        };
        if symmetric {
            app.mirror_buffer_rect(Rect {
                x: 0,
                y: 0,
                w: grid.0 / 2,
                h: grid.1 / 2,
            });
        }
        if cfg.mapping.is_warped() {
            app.init_warp();
        }
        app
    }

    /// Whether the pattern is stored as a mirrored top-left quarter.
    fn symmetric(&self) -> bool {
        self.cfg.subdivision_strategy.is_symmetric()
    }

    /// Copy `r` (pattern coordinates, inside the top-left quarter) into its
    /// three mirror images in the pattern buffer.
    fn mirror_buffer_rect(&mut self, r: Rect) {
        let cw = self.grid.0 * SS;
        let ch = self.grid.1 * SS;
        let x0 = r.x * SS;
        let y0 = r.y * SS;
        let x1 = ((r.x + r.w) * SS).min(cw / 2);
        let y1 = ((r.y + r.h) * SS).min(ch / 2);
        for y in y0..y1 {
            let my = ch - 1 - y;
            for x in x0..x1 {
                let mx = cw - 1 - x;
                let c = self.buf[y * cw + x];
                self.buf[y * cw + mx] = c;
                self.buf[my * cw + x] = c;
                self.buf[my * cw + mx] = c;
            }
        }
    }

    /// Create the warp state and draw the first warped image.
    fn init_warp(&mut self) {
        self.warp = Some(WarpLut::new(self.w, self.h, self.grid, self.cfg));
        self.warped = Some(vec![self.cfg.bg; self.w * self.h]);
        self.last_warp = Some(std::time::Instant::now());
        let periodic = self.periodic_source();
        let mips = WarpMips::from_ss(&periodic, self.grid.0, self.grid.1);
        let lut = self.warp.as_ref().unwrap();
        let warped = self.warped.as_mut().unwrap();
        warp_image(&mips, lut, warped, self.w, self.h);
    }

    pub fn downsample_full(&self) -> Vec<u8> {
        match &self.warped {
            Some(warped) => shm_from_u32(warped, self.w, self.h),
            None => {
                let mut out = vec![0u8; self.w * self.h * 4];
                self.downsample_into(
                    &mut out,
                    Rect {
                        x: 0,
                        y: 0,
                        w: self.w,
                        h: self.h,
                    },
                );
                out
            }
        }
    }

    /// Convert a pattern-space rect to a screen-space dirty rect, clamped to
    /// the screen. None if it is entirely off-screen.
    fn pattern_to_screen(&self, r: Rect) -> Option<Rect> {
        let vx = self.view.0 as isize;
        let vy = self.view.1 as isize;
        let x0 = (r.x as isize - vx).max(0);
        let y0 = (r.y as isize - vy).max(0);
        let x1 = ((r.x + r.w) as isize - vx).min(self.w as isize);
        let y1 = ((r.y + r.h) as isize - vy).min(self.h as isize);
        if x0 >= x1 || y0 >= y1 {
            None
        } else {
            Some(Rect {
                x: x0 as usize,
                y: y0 as usize,
                w: (x1 - x0) as usize,
                h: (y1 - y0) as usize,
            })
        }
    }

    /// Screen-space dirty rects for a top-left tile's cell and its three
    /// mirror images, each expanded by `margin` and clamped to the screen.
    fn orbit_dirty(&self, cell: Rect, margin: usize) -> Vec<Rect> {
        let (gw, gh) = self.grid;
        let (x, y, s) = (cell.x, cell.y, cell.w);
        let mut out = Vec::with_capacity(4);
        for (tx, ty) in [
            (x, y),
            (x, gh - y - s),
            (gw - x - s, y),
            (gw - x - s, gh - y - s),
        ] {
            let tr = Rect {
                x: tx,
                y: ty,
                w: s,
                h: s,
            };
            let expanded = expand_clamped(tr, margin, gw, gh);
            if let Some(sr) = self.pattern_to_screen(expanded) {
                out.push(sr);
            }
        }
        out
    }

    /// Top-left-quarter rects whose mirror images cover `r` (pattern coords).
    fn quarter_rects(&self, r: Rect) -> Vec<Rect> {
        let (gw, gh) = self.grid;
        let (hw, hh) = (gw / 2, gh / 2);
        let x0 = r.x.min(gw);
        let y0 = r.y.min(gh);
        let x1 = (r.x + r.w).min(gw);
        let y1 = (r.y + r.h).min(gh);
        let mut out = Vec::with_capacity(4);
        if x0 >= x1 || y0 >= y1 {
            return out;
        }
        for (rx0, rx1, flip_x) in [(x0, x1.min(hw), false), (x0.max(hw), x1, true)] {
            if rx0 >= rx1 {
                continue;
            }
            for (ry0, ry1, flip_y) in [(y0, y1.min(hh), false), (y0.max(hh), y1, true)] {
                if ry0 >= ry1 {
                    continue;
                }
                let qx = if flip_x { gw - rx1 } else { rx0 };
                let qy = if flip_y { gh - ry1 } else { ry0 };
                out.push(Rect {
                    x: qx,
                    y: qy,
                    w: rx1 - rx0,
                    h: ry1 - ry0,
                });
            }
        }
        out
    }

    /// Rebuild the three mirrored copies of the top-left quarter from the
    /// top-left tiles.
    fn rebuild_mirrors(&mut self) {
        let base = self.cfg.base;
        let quarter: Vec<TileState> = self
            .tiles
            .iter()
            .copied()
            .filter(|t| t.mirror == 0)
            .collect();
        self.tiles = mirror_quarter(&quarter, base, self.grid);
        self.tiles.sort_by_key(|t| t.depth);
    }

    /// Pick a random tile index. For mirrored patterns only the top-left
    /// quarter is the source of truth, so pick among its tiles.
    fn pick_tile(&mut self) -> usize {
        if !self.symmetric() {
            return (self.rng.next_u64() as usize) % self.tiles.len();
        }
        let count = self.tiles.iter().filter(|t| t.mirror == 0).count();
        let mut k = (self.rng.next_u64() as usize) % count;
        for (i, t) in self.tiles.iter().enumerate() {
            if t.mirror == 0 {
                if k == 0 {
                    return i;
                }
                k -= 1;
            }
        }
        unreachable!("a mirrored pattern always has a top-left quarter")
    }

    /// Repaint the pattern for a changed tile `cell` (pattern coords),
    /// returning the screen-space dirty rects.
    fn repaint_cell(&mut self, cell: Rect) -> Vec<Rect> {
        let margin = overflow_margin(cell.w);
        let expanded = expand_clamped(cell, margin, self.grid.0, self.grid.1);
        if self.symmetric() {
            for r in self.quarter_rects(expanded) {
                self.repaint_quarter(r);
            }
            self.orbit_dirty(cell, margin)
        } else {
            match self.pattern_to_screen(expanded) {
                Some(sr) => {
                    self.repaint_pattern(sr);
                    vec![sr]
                }
                None => Vec::new(),
            }
        }
    }

    /// Redraw a pattern-space rect from all tiles (non-mirrored patterns).
    fn repaint_pattern(&mut self, rect: Rect) {
        let base = self.cfg.base;
        let gw = self.grid.0;
        let gh = self.grid.1;
        let cw = gw * SS;
        let ch = gh * SS;
        // Clear dirty rect to background in supersampled buffer.
        let x0 = (rect.x * SS).min(cw);
        let y0 = (rect.y * SS).min(ch);
        let x1 = ((rect.x + rect.w) * SS).min(cw);
        let y1 = ((rect.y + rect.h) * SS).min(ch);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy * cw;
            for xx in x0..x1 {
                self.buf[row + xx] = self.cfg.bg;
            }
        }
        let clip = Clip {
            x0,
            y0,
            x1,
            y1,
        };
        // Redraw intersecting tiles in depth order (largest first).
        // Tile arcs intentionally overhang the tile cell (up to size/3), so
        // include a tile when its overhang bounds intersect the dirty rect.
        // Clip drawing to the dirty rect so a redrawn neighbor doesn't overwrite
        // tiles outside this region (which would erase their on-top overhangs).
        for t in &self.tiles {
            let tr = expand_clamped(t.rect(base), overflow_margin(t.size(base)), gw, gh);
            if rects_intersect(tr, rect) {
                draw_tile(
                    &mut self.buf,
                    gw,
                    gh,
                    t.x,
                    t.y,
                    t.size(base),
                    t.depth & 1 == 1,
                    t.rot as usize,
                    t.mirror,
                    self.cfg.fg,
                    self.cfg.bg,
                    &self.polys[t.motif as usize],
                    clip,
                );
                if self.cfg.debug_tiles && t.rotated {
                    draw_tile_border(
                        &mut self.buf,
                        gw,
                        gh,
                        t.x,
                        t.y,
                        t.size(base),
                        0xFFFF0000,
                        clip,
                    );
                }
            }
        }
    }

    /// Redraw a top-left-quarter rect from the top-left tiles, then mirror it
    /// into the other three quadrants.
    fn repaint_quarter(&mut self, r: Rect) {
        let base = self.cfg.base;
        let gw = self.grid.0;
        let gh = self.grid.1;
        let cw = gw * SS;
        let ch = gh * SS;
        let x0 = (r.x * SS).min(cw / 2);
        let y0 = (r.y * SS).min(ch / 2);
        let x1 = ((r.x + r.w) * SS).min(cw / 2);
        let y1 = ((r.y + r.h) * SS).min(ch / 2);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy * cw;
            for xx in x0..x1 {
                self.buf[row + xx] = self.cfg.bg;
            }
        }
        let clip = Clip {
            x0,
            y0,
            x1,
            y1,
        };
        let region = Rect {
            x: x0 / SS,
            y: y0 / SS,
            w: (x1 - x0) / SS,
            h: (y1 - y0) / SS,
        };
        for t in &self.tiles {
            if t.mirror != 0 {
                continue;
            }
            let tr = expand_clamped(t.rect(base), overflow_margin(t.size(base)), gw, gh);
            if rects_intersect(tr, region) {
                draw_tile(
                    &mut self.buf,
                    gw,
                    gh,
                    t.x,
                    t.y,
                    t.size(base),
                    t.depth & 1 == 1,
                    t.rot as usize,
                    0,
                    self.cfg.fg,
                    self.cfg.bg,
                    &self.polys[t.motif as usize],
                    clip,
                );
                if self.cfg.debug_tiles && t.rotated {
                    draw_tile_border(
                        &mut self.buf,
                        gw,
                        gh,
                        t.x,
                        t.y,
                        t.size(base),
                        0xFFFF0000,
                        clip,
                    );
                }
            }
        }
        self.mirror_buffer_rect(region);
    }

    /// Rotate `n` random tiles by 90 degrees and return the dirty rects (canvas coords).
    pub fn rotate(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<Rect> = Vec::with_capacity(n);
        let base = self.cfg.base;
        for _ in 0..n {
            let idx = self.pick_tile();
            self.tiles[idx].rot = (self.tiles[idx].rot + 1) & 3;
            self.tiles[idx].rotated = true;
            let cell = self.tiles[idx].rect(base);
            if self.symmetric() {
                // The mirrored tiles share the top-left tile's rotation.
                self.rebuild_mirrors();
            }
            rects.extend(self.repaint_cell(cell));
        }
        self.warped_dirty(rects)
    }

    /// Replace `count` random tiles with a random *different* motif from the
    /// allowed set. Unlike resorption, tiles keep their position and size;
    /// only the tile shape changes.
    pub fn mutate(&mut self, count: usize) -> Vec<Rect> {
        if count == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let base = self.cfg.base;
        let mut rects: Vec<Rect> = Vec::with_capacity(count);
        for _ in 0..count {
            let idx = self.pick_tile();
            let current = self.tiles[idx].motif;
            let next = self.motif_picker.random_other(&mut self.rng, current);
            if next == current {
                continue;
            }
            self.tiles[idx].motif = next;
            let cell = self.tiles[idx].rect(base);
            if self.symmetric() {
                // The mirrored tiles share the top-left tile's motif.
                self.rebuild_mirrors();
            }
            rects.extend(self.repaint_cell(cell));
        }
        self.warped_dirty(rects)
    }

    /// Resorb `n` random tiles: subdivide or join based on the same
    /// subdivision-strategy/probability rule as initial generation.
    pub fn resorb(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<Rect> = Vec::new();
        let base = self.cfg.base;
        let max_depth = self.cfg.passes;
        let total_w = self.grid.0 as f64;
        let symmetric = self.symmetric();

        for _ in 0..n {
            if symmetric {
                // Work on the top-left quarter only: the rest is rebuilt from it.
                self.tiles.retain(|t| t.mirror == 0);
            }
            if self.tiles.is_empty() {
                break;
            }
            let idx = (self.rng.next_u64() as usize) % self.tiles.len();
            let t = self.tiles[idx];
            let size = t.size(base);
            let center_x = t.x as f64 + size as f64 / 2.0 - self.view.0 as f64;
            let center_y = t.y as f64 + size as f64 / 2.0 - self.view.1 as f64;
            let factor = subdivision_factor(
                self.cfg.subdivision_strategy,
                center_x,
                center_y,
                total_w,
                self.w as f64,
                self.h as f64,
            );
            let p = (self.cfg.probability * factor).clamp(0.0, 1.0);
            let roll = self.rng.next_f64();

            let changed: Option<Rect> = if roll < p {
                // Subdivide (only if not smaller than min size / beyond max depth).
                if t.depth >= max_depth {
                    None
                } else {
                    let child_depth = t.depth + 1;
                    let s = base >> child_depth;
                    if s == 0 {
                        None
                    } else {
                        let old = self.tiles.swap_remove(idx);
                        for dy in [0, s] {
                            for dx in [0, s] {
                                self.tiles.push(TileState {
                                    x: old.x + dx,
                                    y: old.y + dy,
                                    depth: child_depth,
                                    motif: self.motif_picker.next(&mut self.rng),
                                    rot: (self.rng.next_u64() & 3) as u8,
                                    mirror: 0,
                                    rotated: false,
                                });
                            }
                        }
                        self.tiles.sort_by_key(|tt| tt.depth);
                        Some(old.rect(base))
                    }
                }
            } else {
                // Join with the 3 siblings it was previously subdivided from.
                if t.depth == 0 {
                    None
                } else {
                    let parent_depth = t.depth - 1;
                    let parent_size = base >> parent_depth;
                    let px = (t.x / parent_size) * parent_size;
                    let py = (t.y / parent_size) * parent_size;
                    let s = base >> t.depth; // child size

                    // Find the exact 4 sibling quadrants.
                    let mut siblings: Vec<usize> = Vec::with_capacity(4);
                    for (i, tt) in self.tiles.iter().enumerate() {
                        if tt.depth == t.depth
                            && (tt.x == px || tt.x == px + s)
                            && (tt.y == py || tt.y == py + s)
                        {
                            siblings.push(i);
                        }
                    }
                    if siblings.len() != 4 {
                        None
                    } else {
                        let mut found = [false; 4];
                        for &si in &siblings {
                            let tt = self.tiles[si];
                            let qx = if tt.x == px { 0usize } else { 1usize };
                            let qy = if tt.y == py { 0usize } else { 1usize };
                            found[qy * 2 + qx] = true;
                        }
                        if !found.iter().all(|&v| v) {
                            None
                        } else {
                            // Remove siblings (descending) so indices remain valid.
                            siblings.sort_unstable();
                            siblings.dedup();
                            for &si in siblings.iter().rev() {
                                self.tiles.remove(si);
                            }
                            let new_tile = TileState {
                                x: px,
                                y: py,
                                depth: parent_depth,
                                motif: self.motif_picker.next(&mut self.rng),
                                rot: (self.rng.next_u64() & 3) as u8,
                                mirror: 0,
                                rotated: false,
                            };
                            let cell = new_tile.rect(base);
                            self.tiles.push(new_tile);
                            self.tiles.sort_by_key(|tt| tt.depth);
                            Some(cell)
                        }
                    }
                }
            };
            if let Some(cell) = changed {
                if symmetric {
                    self.rebuild_mirrors();
                }
                rects.extend(self.repaint_cell(cell));
            }
        }
        if symmetric && self.tiles.iter().all(|t| t.mirror == 0) {
            self.rebuild_mirrors();
        }
        self.warped_dirty(rects)
    }

    pub fn downsample_into(&self, canvas: &mut [u8], rect: Rect) {
        let rect = Rect {
            x: rect.x.min(self.w),
            y: rect.y.min(self.h),
            w: rect.w.min(self.w.saturating_sub(rect.x.min(self.w))),
            h: rect.h.min(self.h.saturating_sub(rect.y.min(self.h))),
        };
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        match &self.warped {
            // The warped image is already at output resolution.
            Some(warped) => copy_shm_region(warped, self.w, rect, canvas),
            None => downsample_rect_from(&self.buf, self.grid.0, self.view, self.w, rect, canvas),
        }
    }

    /// Dirty rects to report after an animation tick. Linear mapping: the
    /// source rects themselves. Under the warp, source rects are meaningless,
    /// so report the throttled full-warp rect instead.
    fn warped_dirty(&mut self, rects: Vec<Rect>) -> Vec<Rect> {
        if self.warped.is_none() {
            return rects;
        }
        self.refresh_warp_if_due().into_iter().collect()
    }

    /// Render the tiles onto a torus: boundary tiles are also drawn at their
    /// wrapped positions so their wings complete across the pattern edges.
    /// This is the warp source; sampling it with wrapping is then continuous.
    fn periodic_source(&self) -> Vec<u32> {
        let (gw, gh) = self.grid;
        let (cw, ch) = (gw * SS, gh * SS);
        let mut buf = vec![self.cfg.bg; cw * ch];
        // Split the canvas into disjoint row bands and draw every tile that
        // reaches a band, clipped to it. The bands partition the canvas, so the
        // result is exactly a full torus render (same tiles, same depth order),
        // just parallelised.
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(8);
        // Bands are whole output rows (draw_tile works in output units).
        let band_rows = gh.div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for (i, chunk) in buf.chunks_mut(band_rows * SS * cw).enumerate() {
                let y0 = i * band_rows;
                let rows = chunk.len() / (cw * SS);
                scope.spawn(move || self.draw_torus_band(y0, rows, chunk));
            }
        });
        buf
    }

    /// Draw all tiles (with wrapped copies) that reach rows `y0..y0+rows` into
    /// `out` (a band of the torus canvas, `gw` wide).
    fn draw_torus_band(&self, y0: usize, rows: usize, out: &mut [u32]) {
        let (gw, gh) = self.grid;
        let base = self.cfg.base;
        let (wi, hi) = (gw as isize, gh as isize);
        let clip = Clip { x0: 0, y0: 0, x1: gw * SS, y1: rows * SS };
        // Absolute band extent, in output pixels.
        let band = Rect { x: 0, y: y0, w: gw, h: rows };

        // Does the tile, drawn at `(ox, oy)`, reach the band? Use the
        // *unclamped* extent: a wrapped copy straddles the canvas edge, and
        // clamping would hide the part that lands on the other side.
        let reaches = |r: Rect, m: usize, ox: isize, oy: isize| {
            let x0 = r.x as isize - m as isize + ox;
            let y0 = r.y as isize - m as isize + oy;
            let x1 = r.x as isize + r.w as isize + m as isize + ox;
            let y1 = r.y as isize + r.h as isize + m as isize + oy;
            x0 < (band.x + band.w) as isize
                && x1 > band.x as isize
                && y0 < (band.y + band.h) as isize
                && y1 > band.y as isize
        };

        for t in &self.tiles {
            let r = t.rect(base);
            let m = overflow_margin(r.w);
            let mut xs: Vec<isize> = vec![0];
            if r.x < m {
                xs.push(wi);
            }
            if r.x + r.w + m > gw {
                xs.push(-wi);
            }
            let mut ys: Vec<isize> = vec![0];
            if r.y < m {
                ys.push(hi);
            }
            if r.y + r.h + m > gh {
                ys.push(-hi);
            }
            for &ox in &xs {
                for &oy in &ys {
                    if !reaches(r, m, ox, oy) {
                        continue;
                    }
                    draw_tile_offset(
                        out, gw, rows, t.x, t.y,
                        ox as f64, oy as f64 - y0 as f64,
                        t.size(base), t.depth & 1 == 1, t.rot as usize, t.mirror,
                        self.cfg.fg, self.cfg.bg, &self.polys[t.motif as usize], clip,
                    );
                }
            }
        }
    }

    /// Refresh the warp if the throttle interval elapsed. Returns the
    /// full-canvas dirty rect when it did.
    fn refresh_warp_if_due(&mut self) -> Option<Rect> {
        let now = std::time::Instant::now();
        if let Some(last) = self.last_warp {
            if now.duration_since(last) < WARP_MIN_INTERVAL {
                return None;
            }
        }
        self.warp.as_ref()?;
        self.warped.as_ref()?;
        self.last_warp = Some(now);
        // Build the source outside the borrow of `warped`.
        let periodic = self.periodic_source();
        let mips = WarpMips::from_ss(&periodic, self.grid.0, self.grid.1);
        let lut = self.warp.as_ref().unwrap();
        let warped = self.warped.as_mut().unwrap();
        warp_image(&mips, lut, warped, self.w, self.h);
        Some(Rect { x: 0, y: 0, w: self.w, h: self.h })
    }
}

/// Render with explicit config.
pub fn render_with(w: usize, h: usize, cfg: Config) -> Vec<u8> {
    Pattern::new(w, h, cfg).downsample_full()
}

/// Render one motif tile (including its wing overhang) at `size` px in the
/// given colors: returns (width, height, shm Argb8888 bytes). Used by the
/// Settings GUI for its exclusion thumbnails.
pub fn tile_shm(
    motif: usize,
    size: usize,
    fg: u32,
    bg: u32,
    invert: bool,
) -> (usize, usize, Vec<u8>) {
    let size = size.max(8);
    let margin = overflow_margin(size);
    let w = size + 2 * margin;
    let h = w;
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![bg; cw * ch];
    let polys = tile_polygons(CARLSON_MOTIFS[motif]);
    let clip = Clip {
        x0: 0,
        y0: 0,
        x1: cw,
        y1: ch,
    };
    draw_tile(
        &mut buf, w, h, margin, margin, size, invert, 0, 0, fg, bg, &polys, clip,
    );
    (w, h, downsample_full_buf(&buf, w, h))
}

/// One tile placed on a shared mosaic canvas (see [`render_mosaic`]).
#[derive(Clone, Copy, Debug)]
pub struct MosaicTile {
    pub x: usize,
    pub y: usize,
    pub size: usize,
    /// Index into `CARLSON_MOTIFS`.
    pub motif: usize,
    /// Swap ink and background (subdivision parity).
    pub invert: bool,
    /// Quarter-turn rotation, 0..=3.
    pub rot: u8,
}

/// Render several tiles into one `w`×`h` canvas (for icons and other media):
/// returns shm Argb8888 bytes. Tiles are drawn in the given order, so list
/// larger tiles first and subdivided children after (as the wallpaper does);
/// winged overhangs blend across neighbours and are clipped to the canvas.
pub fn render_mosaic(w: usize, h: usize, tiles: &[MosaicTile], fg: u32, bg: u32) -> Vec<u8> {
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![bg; cw * ch];
    let clip = Clip { x0: 0, y0: 0, x1: cw, y1: ch };
    let polys: Vec<_> = CARLSON_MOTIFS.iter().map(|m| tile_polygons(m)).collect();
    for t in tiles {
        draw_tile(
            &mut buf, w, h, t.x, t.y, t.size, t.invert, (t.rot & 3) as usize, 0,
            fg, bg, &polys[t.motif], clip,
        );
    }
    downsample_full_buf(&buf, w, h)
}

/// Debug contact sheet of Carlson's fifteen tile motifs: returns
/// (width, height, shm Argb8888 bytes).
///
/// Each motif is drawn into its own square cell, separated by a gap as wide
/// as a tile so an arc's overhang (up to `tile/3`) can never overlap the next
/// tile. A margin around the whole sheet keeps the outermost overhangs from
/// being clipped, and each tile is clipped to its own padded cell so a motif
/// can never repaint a neighbour.
pub fn sheet() -> (usize, usize, Vec<u8>) {
    use crate::settings::CARLSON_MOTIF_GROUPS;
    let groups = &CARLSON_MOTIF_GROUPS;
    // One row per tile family, so related tiles share a horizontal line.
    let cols = groups.iter().map(|g| g.len()).max().unwrap_or(1);
    let rows = groups.len();
    let tile = 80usize;
    let gap = tile; // gap equal to the tile size
    let cell = tile + gap;
    let margin = overflow_margin(tile);
    let w = cols * cell + 2 * margin;
    let h = rows * cell + 2 * margin;
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![SHEET_CANVAS_BG; cw * ch];
    for (row, group) in groups.iter().enumerate() {
        for (col, &i) in group.iter().enumerate() {
            let m = CARLSON_MOTIFS[i];
            let polys = tile_polygons(m);
            let x0 = margin + col * cell;
            let y0 = margin + row * cell;
            // Include the full arc overhang, but never spill into another tile.
            let clip = Clip {
                x0: x0.saturating_sub(margin) * SS,
                y0: y0.saturating_sub(margin) * SS,
                x1: ((x0 + tile + margin) * SS).min(cw),
                y1: ((y0 + tile + margin) * SS).min(ch),
            };
            draw_tile(
                &mut buf,
                w,
                h,
                x0,
                y0,
                tile,
                false,
                0,
                0,
                SHEET_FG,
                SHEET_TILE_BG,
                &polys,
                clip,
            );
        }
    }
    (w, h, downsample_full_buf(&buf, w, h))
}

#[cfg(test)]
mod tests {
    use super::{MotifPicker, Pattern, Rng, CARLSON_MOTIFS};
    use crate::settings::{Config, CARLSON_MOTIF_NAMES};

    fn canonical(m: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let mut v: Vec<_> = m.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
        v.sort_unstable();
        v
    }

    fn rotate(m: &[(usize, usize)], turns: usize) -> Vec<(usize, usize)> {
        canonical(
            &m.iter()
                .map(|&(a, b)| ((a - 1 + 2 * turns) % 8 + 1, (b - 1 + 2 * turns) % 8 + 1))
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn names_match_motifs() {
        assert_eq!(CARLSON_MOTIF_NAMES.len(), CARLSON_MOTIFS.len());
    }

    #[test]
    fn motif_picker_omits_excluded_tiles() {
        let excluded = (1u16 << 4) | (1u16 << 9); // "-" and "+"
        let mut rng = Rng::new(123);
        let mut picker = MotifPicker::new(excluded);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..100 {
            seen.insert(picker.next(&mut rng));
        }
        assert!(!seen.contains(&4));
        assert!(!seen.contains(&9));
        assert_eq!(seen.len(), CARLSON_MOTIFS.len() - 2);
    }

    /// Shape mutation: tiles keep position/size but picked ones get a random
    /// *different* allowed motif; excluded motifs never appear.
    #[test]
    fn shape_mutations_replace_motifs_within_allowed_set() {
        let excluded = 1u16 << 9; // "+"
        let mut pattern = Pattern::new(
            1920,
            1080,
            Config {
                excluded,
                ..Config::default()
            },
        );
        let before: Vec<(usize, usize, usize, u8, u8)> = pattern
            .tiles
            .iter()
            .map(|t| (t.x, t.y, t.depth, t.motif, t.rot))
            .collect();
        let dirty = pattern.mutate(300);
        assert!(!dirty.is_empty(), "mutations should produce dirty rects");
        let mut changed = 0;
        for (t, b) in pattern.tiles.iter().zip(&before) {
            // Position, size and rotation are untouched; only the motif moves.
            assert_eq!((t.x, t.y, t.depth, t.rot), (b.0, b.1, b.2, b.4));
            assert!(t.motif < CARLSON_MOTIFS.len() as u8);
            assert_ne!(t.motif, 9, "excluded motif must never appear");
            if t.motif != b.3 {
                changed += 1;
            } else {
                // Unpicked tiles keep their motif entirely.
                assert_eq!(t.motif, b.3);
            }
        }
        assert!(changed > 0, "at least one tile should be mutated");
    }

    /// Many mutations never introduce an excluded motif.
    #[test]
    fn shape_mutations_respect_exclusions_over_time() {
        let excluded = (1u16 << 9) | (1u16 << 4); // "+" and "-"
        let mut pattern = Pattern::new(
            1920,
            1080,
            Config {
                excluded,
                ..Config::default()
            },
        );
        for _ in 0..20 {
            pattern.mutate(200);
            for t in &pattern.tiles {
                assert!(t.motif < CARLSON_MOTIFS.len() as u8);
                assert_ne!(t.motif, 9);
                assert_ne!(t.motif, 4);
            }
        }
    }

    #[test]
    fn live_pattern_honors_exclusions() {
        let excluded = (1u16 << 4) | (1u16 << 9); // "-" and "+"
        let mut pattern = Pattern::new(
            1920,
            1080,
            Config {
                excluded,
                ..Config::default()
            },
        );
        for _ in 0..3 {
            assert!(pattern.tiles.iter().all(|t| t.motif != 4 && t.motif != 9));
            pattern.resorb(200);
        }
    }

    #[test]
    fn live_pattern_uses_all_carlson_motifs() {
        let mut pattern = Pattern::new(1920, 1080, Config::default());
        let used: std::collections::HashSet<u8> = pattern.tiles.iter().map(|t| t.motif).collect();
        assert_eq!(used.len(), CARLSON_MOTIFS.len());
        assert!(used.iter().all(|&m| (m as usize) < CARLSON_MOTIFS.len()));

        // Animation keeps dealing from the same shuffled deck.
        pattern.resorb(200);
        let used: std::collections::HashSet<u8> = pattern.tiles.iter().map(|t| t.motif).collect();
        assert_eq!(used.len(), CARLSON_MOTIFS.len());
    }

    #[test]
    fn tile_shm_renders_each_motif() {
        for motif in 0..CARLSON_MOTIFS.len() {
            let (w, h, shm) = super::tile_shm(motif, 48, 0xFF00_0000, 0xFFFF_FFFF, false);
            assert_eq!(shm.len(), w * h * 4);
            let ink = shm.chunks_exact(4).filter(|p| p[0] < 128).count();
            assert!(ink > 0, "motif {motif} rendered nothing");
        }
    }

    #[test]
    fn render_mosaic_draws_into_one_canvas() {
        use super::{render_mosaic, MosaicTile};
        let tiles = [
            MosaicTile { x: 0, y: 0, size: 128, motif: 0, invert: false, rot: 0 },
            MosaicTile { x: 128, y: 0, size: 128, motif: 3, invert: false, rot: 1 },
            MosaicTile { x: 0, y: 128, size: 128, motif: 6, invert: false, rot: 2 },
            // Bottom-right decomposed one level (inverted by parity).
            MosaicTile { x: 128, y: 128, size: 64, motif: 9, invert: true, rot: 0 },
            MosaicTile { x: 192, y: 128, size: 64, motif: 1, invert: true, rot: 0 },
            MosaicTile { x: 128, y: 192, size: 64, motif: 11, invert: true, rot: 0 },
            MosaicTile { x: 192, y: 192, size: 64, motif: 14, invert: true, rot: 0 },
        ];
        let shm = render_mosaic(256, 256, &tiles, 0xFF00_0000, 0xFF_22_30_4F);
        assert_eq!(shm.len(), 256 * 256 * 4);
        let ink = shm.chunks_exact(4).filter(|p| p[0] < 64).count();
        assert!(ink > 0, "mosaic rendered no ink");
    }

    /// Incremental dirty-rect repaints must reproduce a full redraw exactly;
    /// otherwise stale/missing regions show up as artifacts over time. Checked
    /// for the plain, radial and mirrored (symmetric) subdivision strategies.
    #[test]
    fn incremental_repaints_match_a_full_redraw() {
        use crate::settings::{Mapping, SubdivisionStrategy};
        for strategy in [
            SubdivisionStrategy::RadiusInv,
            SubdivisionStrategy::SymmetricIn,
            SubdivisionStrategy::SymmetricOut,
        ] {
            // The live daemon's settings: dense subdivision, radial strategy,
            // one motif excluded, with all three animations running.
            let cfg = Config {
                base: 128,
                passes: 2,
                probability: 0.96,
                subdivision_strategy: strategy,
                fg: 0xFF2E3440,
                bg: 0xFF3B4252,
                debug_tiles: false,
                excluded: 1 << 9,
                mapping: Mapping::Linear,
                ..Config::default()
            };
            let (w, h) = (1024, 768);
            let mut p = Pattern::new(w, h, cfg);
            let mut canvas = p.downsample_full();

            // Compare the shadow canvas with a full render after one op's rects
            // have been applied to it.
            let check = |p: &Pattern, canvas: &[u8], label: &str| {
                let full = p.downsample_full();
                let diff = canvas.iter().zip(&full).filter(|(a, b)| a != b).count();
                assert_eq!(diff, 0, "{label}: {diff} canvas bytes differ from a full render");
            };

            for round in 0..3 {
                let rects = p.rotate(10);
                for r in rects { p.downsample_into(&mut canvas, r); }
                check(&p, &canvas, &format!("{strategy:?} round {round} rotate"));

                let rects = p.resorb(5);
                for r in rects { p.downsample_into(&mut canvas, r); }
                check(&p, &canvas, &format!("{strategy:?} round {round} resorb"));

                let rects = p.mutate(6);
                for r in rects { p.downsample_into(&mut canvas, r); }
                check(&p, &canvas, &format!("{strategy:?} round {round} mutate"));
            }
        }
    }

    /// The dirty-rect expansion must cover the real overhang of every motif,
    /// or clipped arc polygons leave hard-edged artifacts at the rect border.
    #[test]
    fn overflow_margin_covers_every_motif() {
        let size = 96usize;
        let margin = super::overflow_margin(size) as f64;
        for (i, m) in CARLSON_MOTIFS.iter().enumerate() {
            let polys = super::tile_polygons(m);
            let mut lo = f64::MAX;
            let mut hi = f64::MIN;
            for (_, poly) in &polys {
                for &(x, y) in poly {
                    lo = lo.min(x).min(y);
                    hi = hi.max(x).max(y);
                }
            }
            let over = (-lo).max(hi - 1.0).max(0.0) * size as f64;
            println!("{} {m:?}: extent {lo:.3}..{hi:.3} -> overhang {over:.1}px (margin {margin})",
                     crate::settings::CARLSON_MOTIF_NAMES[i]);
            assert!(over <= margin, "motif {} overhangs {over:.1}px > margin {margin}", i);
        }
    }

    /// Fully off-canvas polygons must terminate (a negative row bound used to
    /// wrap to usize and spin forever).
    #[test]
    fn off_canvas_tiles_draw_nothing_and_terminate() {
        let (w, h) = (32, 32);
        let mut buf = vec![0u32; w * super::SS * h * super::SS];
        let polys = super::tile_polygons(CARLSON_MOTIFS[0]);
        let clip = super::Clip { x0: 0, y0: 0, x1: w * super::SS, y1: h * super::SS };
        for (ox, oy) in [(0.0, -100.0), (-100.0, 0.0), (100.0, 100.0)] {
            super::draw_tile_offset(
                &mut buf, w, h, 0, 0, ox, oy, 16, false, 0, 0,
                0xFF00_0000, 0xFFFF_FFFF, &polys, clip,
            );
        }
        assert!(buf.iter().all(|&c| c == 0), "off-canvas tile painted something");
    }

    /// Timing probe for the hyperbolic pipeline (run manually with
    /// --ignored --nocapture to profile).
    #[test]
    #[ignore]
    fn profile_hyperbolic_pipeline() {
        profile_warp(crate::settings::Mapping::Hyperbolic);
    }

    /// Timing probe for the gravity pipeline (run manually with --ignored
    /// --nocapture to profile).
    #[test]
    #[ignore]
    fn profile_gravity_pipeline() {
        profile_warp(crate::settings::Mapping::Gravity);
    }

    fn profile_warp(mapping: crate::settings::Mapping) {
        use std::time::Instant;
        let (w, h) = (5120, 1440);
        let cfg = Config {
            base: 128, passes: 2, probability: 0.96,
            subdivision_strategy: crate::settings::SubdivisionStrategy::RadiusInv,
            fg: 0xFF2E3440, bg: 0xFF3B4252, debug_tiles: false,
            excluded: 1 << 9, mapping,
            ..Config::default()
        };
        eprintln!("[prof] mapping: {mapping:?}");
        // Construction = one full warp (LUT + periodic source + mips + warp).
        let t = Instant::now();
        let mut p = Pattern::new(w, h, cfg);
        eprintln!("[prof] Pattern::new (incl. first warp): {:?}", t.elapsed());

        let lut = p.warp.take().unwrap();
        let t = Instant::now();
        let periodic = p.periodic_source();
        eprintln!("[prof] periodic_source: {:?}", t.elapsed());
        let t = Instant::now();
        let mips = super::WarpMips::from_ss(&periodic, p.grid.0, p.grid.1);
        eprintln!("[prof] WarpMips::from_ss: {:?}", t.elapsed());
        let t = Instant::now();
        let mut warped = vec![0u32; w * h];
        super::warp_image(&mips, &lut, &mut warped, w, h);
        eprintln!("[prof] warp_image: {:?}", t.elapsed());
        let t = Instant::now();
        let _ = p.downsample_full();
        eprintln!("[prof] downsample_full: {:?}", t.elapsed());
        p.warp = Some(lut);
    }

    /// The incremental torus source must equal a naive render of every tile
    /// (with wrapped copies) over the whole grid. Mixing coordinate spaces
    /// once left holes along the edge band.
    #[test]
    fn periodic_source_matches_a_naive_torus_render() {
        use crate::settings::SubdivisionStrategy;
        for strategy in [SubdivisionStrategy::None, SubdivisionStrategy::SymmetricIn] {
            let cfg = Config {
                base: 64,
                passes: 2,
                probability: 0.8,
                subdivision_strategy: strategy,
                ..Config::default()
            };
            let (w, h) = (200, 130); // deliberately not a whole number of tiles
            let p = Pattern::new(w, h, cfg);
            let incremental = p.periodic_source();

            let (gw, gh) = p.grid;
            let (cw, ch) = (gw * super::SS, gh * super::SS);
            let mut naive = vec![cfg.bg; cw * ch];
            let clip = super::Clip { x0: 0, y0: 0, x1: cw, y1: ch };
            let (wi, hi) = (gw as isize, gh as isize);
            for t in &p.tiles {
                let r = t.rect(cfg.base);
                let m = super::overflow_margin(r.w);
                let mut xs = vec![0isize];
                if r.x < m {
                    xs.push(wi);
                }
                if r.x + r.w + m > gw {
                    xs.push(-wi);
                }
                let mut ys = vec![0isize];
                if r.y < m {
                    ys.push(hi);
                }
                if r.y + r.h + m > gh {
                    ys.push(-hi);
                }
                for &ox in &xs {
                    for &oy in &ys {
                        super::draw_tile_offset(
                            &mut naive, gw, gh, t.x, t.y, ox as f64, oy as f64,
                            t.size(cfg.base), t.depth & 1 == 1, t.rot as usize, t.mirror,
                            cfg.fg, cfg.bg, &p.polys[t.motif as usize], clip,
                        );
                    }
                }
            }
            let diff = incremental.iter().zip(&naive).filter(|(a, b)| a != b).count();
            assert_eq!(diff, 0, "{strategy:?}: {diff} px differ from a naive torus render");
        }
    }

    #[test]
    fn hyperbolic_warp_fills_the_screen() {
        use crate::settings::Mapping;
        let cfg = Config { mapping: Mapping::Hyperbolic, ..Config::default() };
        let pattern = Pattern::new(320, 240, cfg);
        let out = pattern.downsample_full();
        assert_eq!(out.len(), 320 * 240 * 4);
        // Every pixel is opaque: the disk covers the whole background.
        assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
        // Not a flat color (the pattern is actually visible).
        let colors: std::collections::HashSet<[u8; 3]> =
            out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        assert!(colors.len() > 2);
    }

    #[test]
    fn gravity_profile_is_monotone_and_matches_the_surface_slope() {
        // Radius 500, throat 0.2*300 = 60, depth 3, swirl 1.2.
        let p = super::GravityProfile::new(500.0, 0.2, 3.0, 1.2, 300.0);
        assert_eq!(p.radial(0.0).0, 0.0);
        let mut prev = 0.0;
        for i in 1..=100 {
            let r = i as f64 * 5.0;
            let (rho, drho) = p.radial(r);
            assert!(rho > prev, "rho must increase at r={r}");
            prev = rho;
            // The analytic slope of the well surface at this radius.
            let d = r * r + p.rt * p.rt;
            let expect = (1.0 + (p.c / d) * (p.c / d)).sqrt();
            assert!((drho - expect).abs() < 1e-9, "r={r}: slope {drho} vs {expect}");
            if r >= 5.0 {
                let (before, _) = p.radial(r - 5.0);
                let numeric = (rho - before) / 5.0;
                // A chord slope equals the point slope at some midpoint; the
                // surface slope is monotone, so compare at r - 2.5.
                let mid = r - 2.5;
                let d = mid * mid + p.rt * p.rt;
                let expect_mid = (1.0 + (p.c / d) * (p.c / d)).sqrt();
                assert!(
                    (numeric - expect_mid).abs() < 0.01,
                    "r={r}: numeric slope {numeric} vs {expect_mid}"
                );
            }
        }
        // Far from the well the surface is flat: the slope returns to 1.
        assert!((p.radial(500.0).1 - 1.0).abs() < 0.01);
    }

    #[test]
    fn gravity_swirl_decays_from_the_centre() {
        let p = super::GravityProfile::new(500.0, 0.2, 3.0, 1.2, 300.0);
        assert!((p.angular(0.0).0 - 1.2).abs() < 1e-12);
        let mut prev = p.angular(0.0).0;
        for i in 1..=50 {
            let omega = p.angular(i as f64 * 10.0).0;
            assert!(omega < prev && omega > 0.0, "swirl must decay monotonically");
            prev = omega;
        }
        // The analytic derivative matches a central difference.
        let (_, domega) = p.angular(60.0);
        let h = 1e-6;
        let numeric = (p.angular(60.0 + h).0 - p.angular(60.0 - h).0) / (2.0 * h);
        assert!((domega - numeric).abs() < 1e-6);
    }

    #[test]
    fn gravity_lut_is_continuous_and_minifies_at_the_well() {
        use crate::settings::Mapping;
        let cfg = Config { mapping: Mapping::Gravity, ..Config::default() };
        let lut = super::WarpLut::new(800, 600, (800, 600), cfg);
        // The map is smooth and unwrapped, so neighbouring LUT nodes differ by
        // at most a few source pixels per 8px step (a tear or fold would jump).
        for j in 0..lut.rows {
            for i in 0..lut.cols {
                let at = j * lut.cols + i;
                assert!(lut.sx[at].is_finite() && lut.sy[at].is_finite());
                assert!(lut.level[at] >= 0.0 && lut.level[at].is_finite());
                if i + 1 < lut.cols {
                    let dx = (lut.sx[at + 1] - lut.sx[at]).abs();
                    let dy = (lut.sy[at + 1] - lut.sy[at]).abs();
                    assert!(dx < 8.0 * 32.0 && dy < 8.0 * 32.0, "jump at {i},{j}: {dx},{dy}");
                }
            }
        }
        // The well centre is strongly minified (the funnel packs pattern in);
        // the far corner is far less so (the arc-length map gently shrinks the
        // whole plane outward of the throat).
        let center = (lut.rows / 2) * lut.cols + lut.cols / 2;
        assert!(lut.level[center] > 1.0, "centre should be minified, got {}", lut.level[center]);
        assert!(lut.level[0] < 1.0, "corner should be nearly 1:1, got {}", lut.level[0]);
    }

    #[test]
    fn gravity_parameters_change_the_warp() {
        use crate::settings::{Config, Mapping};
        let base = Config { mapping: Mapping::Gravity, ..Config::default() };
        let a = super::WarpLut::new(320, 240, (320, 240), base);
        let deeper = super::WarpLut::new(
            320,
            240,
            (320, 240),
            Config { gravity_depth: base.gravity_depth + 4.0, ..base },
        );
        let swirled = super::WarpLut::new(
            320,
            240,
            (320, 240),
            Config { gravity_swirl: base.gravity_swirl - 1.0, ..base },
        );
        // A node a few LUT steps out from the centre, where the well bites.
        let at = (a.rows / 2 + 2) * a.cols + a.cols / 2 + 3;
        assert!(
            (deeper.sx[at] - a.sx[at]).abs() > 0.5 || (deeper.sy[at] - a.sy[at]).abs() > 0.5,
            "depth did not change the warp"
        );
        assert!(
            (swirled.sx[at] - a.sx[at]).abs() > 0.5 || (swirled.sy[at] - a.sy[at]).abs() > 0.5,
            "swirl did not change the warp"
        );
    }

    #[test]
    fn gravity_warp_fills_the_screen() {
        use crate::settings::Mapping;
        let cfg = Config { mapping: Mapping::Gravity, ..Config::default() };
        let pattern = Pattern::new(320, 240, cfg);
        let out = pattern.downsample_full();
        assert_eq!(out.len(), 320 * 240 * 4);
        // Every pixel is opaque: the well covers the whole background.
        assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
        // Not a flat color (the pattern is actually visible).
        let colors: std::collections::HashSet<[u8; 3]> =
            out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        assert!(colors.len() > 2);
    }

    fn assert_mirrored(out: &[u8], w: usize, h: usize, label: &str) {
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let lr = (y * w + (w - 1 - x)) * 4;
                assert_eq!(
                    out[i..i + 4],
                    out[lr..lr + 4],
                    "{label}: not left-right mirrored at ({x},{y})"
                );
                let ud = ((h - 1 - y) * w + x) * 4;
                assert_eq!(
                    out[i..i + 4],
                    out[ud..ud + 4],
                    "{label}: not top-bottom mirrored at ({x},{y})"
                );
            }
        }
    }

    #[test]
    fn subdivision_factor_endpoints() {
        use crate::settings::SubdivisionStrategy;
        let (w, h) = (800.0, 600.0);
        let at = |s, x: f64, y: f64| super::subdivision_factor(s, x, y, w, w, h);
        // Top-left corner and screen centre.
        assert!(at(SubdivisionStrategy::SymmetricIn, 0.0, 0.0) < 1e-9);
        assert!((at(SubdivisionStrategy::SymmetricIn, w / 2.0, h / 2.0) - 1.0).abs() < 1e-9);
        assert!((at(SubdivisionStrategy::SymmetricOut, 0.0, 0.0) - 1.0).abs() < 1e-9);
        assert!(at(SubdivisionStrategy::SymmetricOut, w / 2.0, h / 2.0) < 1e-9);
        // Same radial ramp as radius/radius-inv.
        for (x, y) in [(0.0, 0.0), (100.0, 50.0), (400.0, 300.0), (800.0, 600.0)] {
            assert!(
                (at(SubdivisionStrategy::SymmetricIn, x, y)
                    - at(SubdivisionStrategy::RadiusInv, x, y))
                .abs()
                    < 1e-12
            );
            assert!(
                (at(SubdivisionStrategy::SymmetricOut, x, y)
                    - at(SubdivisionStrategy::Radius, x, y))
                .abs()
                    < 1e-12
            );
        }
    }

    fn assert_tiles_mirrored(p: &Pattern) {
        let (gw, gh) = p.grid;
        let quarter: Vec<_> = p.tiles.iter().filter(|t| t.mirror == 0).collect();
        assert!(quarter.iter().all(|t| t.x < gw / 2 && t.y < gh / 2));
        for t in &quarter {
            let s = t.size(p.cfg.base);
            for (x, y, mirror) in [
                (t.x, t.y, 0),
                (t.x, gh - t.y - s, super::MIRROR_Y),
                (gw - t.x - s, t.y, super::MIRROR_X),
                (gw - t.x - s, gh - t.y - s, super::MIRROR_X | super::MIRROR_Y),
            ] {
                let found = p
                    .tiles
                    .iter()
                    .find(|tt| tt.x == x && tt.y == y)
                    .expect("missing mirror tile");
                assert_eq!(found.mirror, mirror);
                assert_eq!(
                    (found.depth, found.motif, found.rot),
                    (t.depth, t.motif, t.rot)
                );
            }
        }
        assert_eq!(p.tiles.len(), quarter.len() * 4);
    }

    #[test]
    fn symmetric_pattern_mirrors_the_top_left_quarter() {
        use crate::settings::SubdivisionStrategy;
        let cfg = Config {
            base: 64,
            passes: 3,
            probability: 0.9,
            subdivision_strategy: SubdivisionStrategy::SymmetricIn,
            ..Config::default()
        };
        let (w, h) = (600, 350);
        let p = Pattern::new(w, h, cfg);
        // Even tile counts, grid centred on the screen.
        assert_eq!(p.grid, (640, 384));
        assert_eq!(p.view, (20, 17));
        assert_tiles_mirrored(&p);
    }

    /// Animations act on the top-left quarter and rebuild the mirror images,
    /// so the pattern stays exactly symmetric when rotating, mutating and
    /// resorbing.
    #[test]
    fn symmetric_animation_keeps_the_mirror() {
        use crate::settings::SubdivisionStrategy;
        for strategy in [
            SubdivisionStrategy::SymmetricIn,
            SubdivisionStrategy::SymmetricOut,
        ] {
            let cfg = Config {
                base: 64,
                passes: 3,
                probability: 0.9,
                subdivision_strategy: strategy,
                ..Config::default()
            };
            let (w, h) = (512, 256);
            let mut p = Pattern::new(w, h, cfg);
            let before = p.downsample_full();
            for round in 0..5 {
                p.rotate(20);
                assert_tiles_mirrored(&p);
                p.mutate(20);
                assert_tiles_mirrored(&p);
                p.resorb(20);
                assert_tiles_mirrored(&p);
                let out = p.downsample_full();
                assert_mirrored(&out, w, h, &format!("{strategy:?} round {round}"));
            }
            assert_ne!(p.downsample_full(), before, "the animation changed nothing");
        }
    }

    #[test]
    fn symmetric_render_is_mirrored() {
        use crate::settings::SubdivisionStrategy;
        for strategy in [
            SubdivisionStrategy::SymmetricIn,
            SubdivisionStrategy::SymmetricOut,
        ] {
            // Whole tiles and deliberately non-tile-aligned screens.
            for (w, h) in [(512, 256), (600, 350)] {
                let cfg = Config {
                    base: 64,
                    passes: 3,
                    probability: 0.9,
                    subdivision_strategy: strategy,
                    ..Config::default()
                };
                let pattern = Pattern::new(w, h, cfg);
                let out = pattern.downsample_full();
                assert_mirrored(&out, w, h, &format!("{strategy:?} {w}x{h}"));
                let colors: std::collections::HashSet<[u8; 3]> =
                    out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
                assert!(colors.len() > 2);
            }
        }
    }

    #[test]
    fn symmetric_strategies_favour_centre_or_corner() {
        use crate::settings::SubdivisionStrategy;
        let base = 128;
        let (w, h) = (1024, 768);
        let count = |strategy| {
            let cfg = Config {
                base,
                passes: 3,
                probability: 1.0,
                subdivision_strategy: strategy,
                ..Config::default()
            };
            let p = Pattern::new(w, h, cfg);
            let corner = p
                .tiles
                .iter()
                .filter(|t| t.x < base && t.y < base)
                .count();
            let centre = p
                .tiles
                .iter()
                .filter(|t| {
                    t.x >= w / 2 - base
                        && t.x < w / 2 + base
                        && t.y >= h / 2 - base
                        && t.y < h / 2 + base
                })
                .count();
            (corner, centre)
        };
        let (corner_in, centre_in) = count(SubdivisionStrategy::SymmetricIn);
        assert!(
            centre_in > 4 * corner_in,
            "symmetric-in: corner {corner_in}, centre {centre_in}"
        );
        let (corner_out, centre_out) = count(SubdivisionStrategy::SymmetricOut);
        assert!(
            corner_out > centre_out,
            "symmetric-out: corner {corner_out}, centre {centre_out}"
        );
    }

    #[test]
    fn symmetric_warps_fill_the_screen() {
        use crate::settings::{Mapping, SubdivisionStrategy};
        for mapping in [Mapping::Hyperbolic, Mapping::Gravity] {
            for strategy in [
                SubdivisionStrategy::SymmetricIn,
                SubdivisionStrategy::SymmetricOut,
            ] {
                let cfg = Config {
                    mapping,
                    subdivision_strategy: strategy,
                    ..Config::default()
                };
                let pattern = Pattern::new(320, 240, cfg);
                let out = pattern.downsample_full();
                assert_eq!(out.len(), 320 * 240 * 4);
                assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
            }
        }
    }

    #[test]
    fn warp_preserves_colors() {
        // A uniform, asymmetric color must come out unchanged: any channel
        // swap (R<->B) would turn 0x804020 into 0x204080.
        let (w, h) = (64, 64);
        let color = 0xFF80_4020u32;
        let src = vec![color; w * h * 4]; // supersampled source
        let cfg = crate::settings::Config {
            mapping: crate::settings::Mapping::Hyperbolic,
            ..crate::settings::Config::default()
        };
        let lut = super::WarpLut::new(w, h, (w, h), cfg);
        let mut out = vec![0u32; w * h];
        super::warp_image(&super::WarpMips::from_ss(&src, w, h), &lut, &mut out, w, h);
        assert!(out.iter().all(|&c| c == color), "color changed under the warp");
    }

    #[test]
    fn warp_is_sharp_at_the_centre_and_minified_at_the_edges() {
        // Wide canvas: the disk circumscribes the screen, so the left/right
        // edge midpoints approach the ideal points and compress strongly.
        let cfg = crate::settings::Config {
            mapping: crate::settings::Mapping::Hyperbolic,
            ..crate::settings::Config::default()
        };
        let lut = super::WarpLut::new(1000, 300, (1000, 300), cfg);
        let center = (lut.rows / 2) * lut.cols + lut.cols / 2;
        assert!(lut.level[center] < 0.2, "centre should be ~1:1, got {}", lut.level[center]);
        let left_mid = (lut.rows / 2) * lut.cols;
        assert!(
            lut.level[left_mid] > 2.0,
            "edge should be minified, got {}",
            lut.level[left_mid]
        );
    }

    #[test]
    fn carlson_motifs_are_exactly_fifteen_and_closed_under_rotation() {
        assert_eq!(CARLSON_MOTIFS.len(), 15);
        let set: Vec<_> = CARLSON_MOTIFS.iter().map(|m| canonical(m)).collect();
        let mut seen = std::collections::HashSet::new();
        for m in CARLSON_MOTIFS {
            for turns in 0..4 {
                assert!(
                    set.contains(&rotate(m, turns)),
                    "rotation of a Carlson motif left the 15-tile set"
                );
            }
            assert!(seen.insert(canonical(m)), "duplicate Carlson motif");
        }
    }
}
