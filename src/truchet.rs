//! Multi-scale Truchet pattern generator, after Christopher Carlson's
//! "Multi-Scale Truchet Patterns" (bridges 2018) and his reference package
//! `MultiScaleTruchetPatterns.wl`.
//!
//! The screen is covered with a grid of tiles. Then, for a number of passes,
//! candidate tiles are subdivided (each into four) with a probability that is
//! the product of a gradient factor and `--probability`. The gradient may be
//! horizontal (`left`/`right`) or radial (`radius`: 0 at the screen centre,
//! 100% at the corners). Following the paper's recipe:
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

use crate::settings::{Config, Gradient, CARLSON_MOTIFS};

type Pt = (f64, f64);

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
    let first = (ymin.floor() as i64).max(clip.y0 as i64).max(0) as usize;
    let last = (ymax.ceil() as i64).min(clip.y1 as i64).min(h as i64) as usize;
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
/// canvas, rotated by `rot` quarter-turns around the tile centre and
/// coloured. `invert` swaps ink and background (the paper's colour swap at
/// each subdivision step).
///
/// Quarter-turns keep the edge connection points (at 1/3 and 2/3 of each
/// edge, met perpendicularly) invariant as a set, so rotated tiles still
/// join seamlessly to their neighbours.
fn draw_tile(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    size: usize,
    invert: bool,
    rot: usize,
    fg: u32,
    bg: u32,
    polys: &[(bool, Vec<Pt>)],
    clip: Clip,
) {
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
                (
                    (x0 as f64 + ux * size as f64) * SS as f64,
                    (y0 as f64 + uy * size as f64) * SS as f64,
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
    // out is the full canvas (full_w * full_h * 4), write only rect region.
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let i = (y * 2) * (full_w * 2) + x * 2;
            let mut acc = [0u32; 3];
            for p in [
                buf[i],
                buf[i + 1],
                buf[i + full_w * 2],
                buf[i + full_w * 2 + 1],
            ] {
                acc[0] += p >> 16 & 0xFF;
                acc[1] += p >> 8 & 0xFF;
                acc[2] += p & 0xFF;
            }
            let o = (y * full_w + x) * 4;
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

fn gradient_factor(
    gradient: Gradient,
    tile_center_x: f64,
    tile_center_y: f64,
    total_w: f64,
    screen_w: f64,
    screen_h: f64,
) -> f64 {
    match gradient {
        Gradient::None => 1.0,
        Gradient::Left | Gradient::Right => {
            let t = if total_w <= 0.0 {
                0.5
            } else {
                (tile_center_x / total_w).clamp(0.0, 1.0)
            };
            if gradient == Gradient::Left {
                1.0 - t
            } else {
                t
            }
        }
        Gradient::Radius | Gradient::RadiusInv => {
            // Ramp linearly with distance from screen centre, normalised so the
            // four corners reach 1.0 (and the centre is 0.0). `RadiusInv`
            // inverts this: 1.0 at the centre, 0.0 at the corners.
            let cx = screen_w / 2.0;
            let cy = screen_h / 2.0;
            let dx = tile_center_x - cx;
            let dy = tile_center_y - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let corner = (cx * cx + cy * cy).sqrt();
            if corner <= 0.0 {
                0.0
            } else {
                let t = (dist / corner).clamp(0.0, 1.0);
                if gradient == Gradient::Radius {
                    t
                } else {
                    1.0 - t
                }
            }
        }
    }
}

pub struct Pattern {
    w: usize,
    h: usize,
    cfg: Config,
    tiles: Vec<TileState>,
    /// Polygon sets for all fifteen allowed motifs, indexed by `TileState::motif`.
    polys: Vec<Vec<(bool, Vec<Pt>)>>,
    motif_picker: MotifPicker,
    buf: Vec<u32>, // supersampled
    rng: Rng,
}

impl Pattern {
    pub fn new(w: usize, h: usize, cfg: Config) -> Self {
        let base = cfg.base.max(1);
        let max_passes = (base as f64).log2().floor().max(0.0) as usize;
        let passes = cfg.passes.min(max_passes);
        let polys: Vec<_> = CARLSON_MOTIFS.iter().map(|m| tile_polygons(m)).collect();
        let cw = w * SS;
        let ch = h * SS;
        let mut buf = vec![cfg.bg; cw * ch];

        let ncx = w.div_ceil(base);
        let ncy = h.div_ceil(base);
        let mut rng = Rng::new(0x0A24_BEEF_CAFE_F00D ^ ((w as u64) << 32) ^ h as u64);
        let mut motif_picker = MotifPicker::new(cfg.excluded);

        let mut tiles: Vec<TileState> = Vec::with_capacity(ncx * ncy);
        for gy in 0..ncy {
            for gx in 0..ncx {
                tiles.push(TileState {
                    x: gx * base,
                    y: gy * base,
                    depth: 0,
                    motif: motif_picker.next(&mut rng),
                    rot: 0,
                    rotated: false,
                });
            }
        }

        let total_w = (ncx * base) as f64;
        for round in 0..passes {
            let mut next = Vec::with_capacity(tiles.len());
            for t in &tiles {
                if t.depth == round {
                    let size = base >> round;
                    let center_x = t.x as f64 + size as f64 / 2.0;
                    let center_y = t.y as f64 + size as f64 / 2.0;
                    let factor = gradient_factor(
                        cfg.gradient,
                        center_x,
                        center_y,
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
        let full_clip = Clip {
            x0: 0,
            y0: 0,
            x1: cw,
            y1: ch,
        };
        for t in &tiles {
            draw_tile(
                &mut buf,
                w,
                h,
                t.x,
                t.y,
                t.size(base),
                t.depth & 1 == 1,
                t.rot as usize,
                cfg.fg,
                cfg.bg,
                &polys[t.motif as usize],
                full_clip,
            );
            if cfg.debug_tiles && t.rotated {
                draw_tile_border(
                    &mut buf,
                    w,
                    h,
                    t.x,
                    t.y,
                    t.size(base),
                    0xFFFF0000,
                    full_clip,
                );
            }
        }

        Self {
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
        }
    }

    pub fn downsample_full(&self) -> Vec<u8> {
        downsample_full_buf(&self.buf, self.w, self.h)
    }

    fn repaint_rect(&mut self, rect: Rect) {
        let base = self.cfg.base;
        let cw = self.w * SS;
        let ch = self.h * SS;
        // Clear dirty rect to background in supersampled buffer.
        let x0 = rect.x * SS;
        let y0 = rect.y * SS;
        let x1 = ((rect.x + rect.w) * SS).min(cw);
        let y1 = ((rect.y + rect.h) * SS).min(ch);
        for yy in y0..y1 {
            let row = yy * cw;
            for xx in x0..x1 {
                self.buf[row + xx] = self.cfg.bg;
            }
        }
        let clip = Clip { x0, y0, x1, y1 };
        // Redraw intersecting tiles in depth order (largest first).
        // Tile arcs intentionally overhang the tile cell (up to size/3), so
        // include a tile when its overhang bounds intersect the dirty rect.
        // Clip drawing to the dirty rect so a redrawn neighbor doesn't overwrite
        // tiles outside this region (which would erase their on-top overhangs).
        for t in &self.tiles {
            let tr = expand_clamped(t.rect(base), overflow_margin(t.size(base)), self.w, self.h);
            if rects_intersect(tr, rect) {
                draw_tile(
                    &mut self.buf,
                    self.w,
                    self.h,
                    t.x,
                    t.y,
                    t.size(base),
                    t.depth & 1 == 1,
                    t.rot as usize,
                    self.cfg.fg,
                    self.cfg.bg,
                    &self.polys[t.motif as usize],
                    clip,
                );
                if self.cfg.debug_tiles && t.rotated {
                    draw_tile_border(
                        &mut self.buf,
                        self.w,
                        self.h,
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

    /// Rotate `n` random tiles by 90 degrees and return the dirty rects (canvas coords).
    pub fn rotate(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<Rect> = Vec::with_capacity(n);
        let base = self.cfg.base;
        for _ in 0..n {
            let idx = (self.rng.next_u64() as usize) % self.tiles.len();
            self.tiles[idx].rot = (self.tiles[idx].rot + 1) & 3;
            self.tiles[idx].rotated = true;
            let r = self.tiles[idx].rect(base);
            // Arcs overhang the tile by up to size/3; dirty the expanded area so
            // overhang pixels and overlapping neighbors are cleared/redrawn.
            rects.push(expand_clamped(r, overflow_margin(r.w), self.w, self.h));
        }
        // Repaint each rect. (N is small; duplicates are harmless.)
        for &r in &rects {
            if r.w == 0 || r.h == 0 {
                continue;
            }
            self.repaint_rect(r);
        }
        rects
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
            let idx = (self.rng.next_u64() as usize) % self.tiles.len();
            let current = self.tiles[idx].motif;
            let next = self.motif_picker.random_other(&mut self.rng, current);
            if next == current {
                continue;
            }
            self.tiles[idx].motif = next;
            let r = self.tiles[idx].rect(base);
            // Different motifs overhang differently; dirty the expanded area so
            // overhang pixels and overlapping neighbors are cleared/redrawn.
            rects.push(expand_clamped(r, overflow_margin(r.w), self.w, self.h));
        }
        // Repaint each rect. (N is small; duplicates are harmless.)
        for &r in &rects {
            if r.w == 0 || r.h == 0 {
                continue;
            }
            self.repaint_rect(r);
        }
        rects
    }

    /// Resorb `n` random tiles: subdivide or join based on the same
    /// gradient/probability rule as initial generation.
    pub fn resorb(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<Rect> = Vec::new();
        let base = self.cfg.base;
        let max_depth = self.cfg.passes;
        let total_w = (self.w.div_ceil(base) * base) as f64;

        for _ in 0..n {
            if self.tiles.is_empty() {
                break;
            }
            let idx = (self.rng.next_u64() as usize) % self.tiles.len();
            let t = self.tiles[idx];
            let size = t.size(base);
            let center_x = t.x as f64 + size as f64 / 2.0;
            let center_y = t.y as f64 + size as f64 / 2.0;
            let factor = gradient_factor(
                self.cfg.gradient,
                center_x,
                center_y,
                total_w,
                self.w as f64,
                self.h as f64,
            );
            let p = (self.cfg.probability * factor).clamp(0.0, 1.0);
            let roll = self.rng.next_f64();

            if roll < p {
                // Subdivide (only if not smaller than min size / beyond max depth).
                if t.depth >= max_depth {
                    continue;
                }
                let child_depth = t.depth + 1;
                let s = base >> child_depth;
                if s == 0 {
                    continue;
                }
                let old = self.tiles.swap_remove(idx);
                let dirty = expand_clamped(
                    old.rect(base),
                    overflow_margin(old.size(base)),
                    self.w,
                    self.h,
                );
                for dy in [0, s] {
                    for dx in [0, s] {
                        self.tiles.push(TileState {
                            x: old.x + dx,
                            y: old.y + dy,
                            depth: child_depth,
                            motif: self.motif_picker.next(&mut self.rng),
                            rot: (self.rng.next_u64() & 3) as u8,
                            rotated: false,
                        });
                    }
                }
                self.tiles.sort_by_key(|tt| tt.depth);
                rects.push(dirty);
                self.repaint_rect(dirty);
            } else {
                // Join with the 3 siblings it was previously subdivided from.
                if t.depth == 0 {
                    continue;
                }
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
                    continue;
                }
                let mut found = [false; 4];
                for &si in &siblings {
                    let tt = self.tiles[si];
                    let qx = if tt.x == px { 0usize } else { 1usize };
                    let qy = if tt.y == py { 0usize } else { 1usize };
                    found[qy * 2 + qx] = true;
                }
                if !found.iter().all(|&v| v) {
                    continue;
                }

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
                    rotated: false,
                };
                let dirty = expand_clamped(
                    new_tile.rect(base),
                    overflow_margin(new_tile.size(base)),
                    self.w,
                    self.h,
                );
                self.tiles.push(new_tile);
                self.tiles.sort_by_key(|tt| tt.depth);
                rects.push(dirty);
                self.repaint_rect(dirty);
            }
        }
        rects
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
        downsample_rect(&self.buf, self.w, rect, canvas);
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
        &mut buf, w, h, margin, margin, size, invert, 0, fg, bg, &polys, clip,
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
            &mut buf, w, h, t.x, t.y, t.size, t.invert, (t.rot & 3) as usize,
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
