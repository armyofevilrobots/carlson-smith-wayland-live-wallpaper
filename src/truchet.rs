//! Multi-scale Truchet pattern generator, after Christopher Carlson's
//! "Multi-Scale Truchet Patterns" (bridges 2018) and his reference package
//! `MultiScaleTruchetPatterns.wl`.
//!
//! The screen is divided into 128x128 super-cells. Each super-cell is
//! randomly either a single large tile or split into four 64x64 small
//! tiles — the paper's two scale levels. Following the paper's recipe:
//!
//! * larger tiles are drawn first, smaller tiles on top of them;
//! * tiles one subdivision deeper ("half-scale") have their colours
//!   swapped (black curves <-> navy background);
//! * every tile is randomly rotated by 0, 90, 180 or 270 degrees around
//!   its centre (the edge connection geometry is invariant under these,
//!   so curves still join across tile boundaries).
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

/// Small-tile edge length in pixels.
pub const SMALL: usize = 64;
/// Large-tile edge length in pixels (two scale levels: 64 and 128).
pub const LARGE: usize = 2 * SMALL;

/// Supersampling factor for antialiasing.
const SS: usize = 2;
/// Medium-dark navy background.
const NAVY: u32 = 0xFF_22_30_4F;
/// Black curve ink.
const INK: u32 = 0xFF_00_00_00;

/// The tile motif: internal connections between the 8 edge connection
/// points (see module docs for the numbering).
const MOTIF: &[(usize, usize)] = &[(1, 4), (2, 3), (5, 8), (6, 7)];

type Pt = (f64, f64);

/// The 8 edge connection points: (x, y, inward tangent x, inward tangent y)
/// in unit-square coordinates, for points 1..8.
const POINTS: [(f64, f64, f64, f64); 8] = [
    (1.0 / 3.0, 0.0, 0.0, 1.0),        // 1 top
    (2.0 / 3.0, 0.0, 0.0, 1.0),        // 2 top
    (1.0, 1.0 / 3.0, -1.0, 0.0),       // 3 right
    (1.0, 2.0 / 3.0, -1.0, 0.0),       // 4 right
    (2.0 / 3.0, 1.0, 0.0, -1.0),       // 5 bottom
    (1.0 / 3.0, 1.0, 0.0, -1.0),       // 6 bottom
    (0.0, 2.0 / 3.0, 1.0, 0.0),        // 7 left
    (0.0, 1.0 / 3.0, 1.0, 0.0),        // 8 left
];

/// Deterministic PRNG (splitmix64) so the pattern is stable per resolution.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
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
        let s = ((p2.0 - p1.0) * t2.0 + (p2.1 - p1.1) * t2.1)
            / (n1.0 * t2.0 + n1.1 * t2.1);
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

/// Even-odd scanline fill of a polygon into the canvas.
fn fill(buf: &mut [u32], w: usize, h: usize, poly: &[(f64, f64)], color: u32) {
    if poly.len() < 3 {
        return;
    }
    let mut ymin = f64::MAX;
    let mut ymax = f64::MIN;
    for &(_, y) in poly {
        ymin = ymin.min(y);
        ymax = ymax.max(y);
    }
    let first = (ymin.floor() as i64).max(0) as usize;
    let last = (ymax.ceil() as i64).min(h as i64) as usize;
    let n = poly.len();
    let mut xs: Vec<f64> = Vec::new();
    for py in first..last {
        let y = py as f64 + 0.5;
        xs.clear();
        for i in 0..n {
            let (x1, y1) = poly[i];
            let (x2, y2) = poly[(i + 1) % n];
            // Half-open interval test to hit each vertex once.
            if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                xs.push(x1 + (y - y1) * (x2 - x1) / (y2 - y1));
            }
        }
        if xs.len() < 2 {
            continue;
        }
        xs.sort_by(f64::total_cmp);
        for span in xs.chunks(2) {
            let x0 = (span[0] - 0.5).ceil().max(0.0) as usize;
            let x1 = (span[1] - 0.5).ceil().min(w as f64) as usize;
            for px in x0..x1.min(w) {
                buf[py * w + px] = color;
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
    polys: &[(bool, Vec<Pt>)],
) {
    for &(ink, ref poly) in polys {
        // Ink stays ink unless the tile's colours are swapped.
        let color = if ink == invert { NAVY } else { INK };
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
        fill(buf, w * SS, h * SS, &scaled, color);
    }
}

/// 2x2 box downsample of the supersampled canvas to shm Argb8888 bytes.
/// On little-endian, `Argb8888` pixels sit in memory as B, G, R, A.
fn downsample(buf: &[u32], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let i = (y * 2) * (w * 2) + x * 2;
            let mut acc = [0u32; 3];
            for p in [buf[i], buf[i + 1], buf[i + w * 2], buf[i + w * 2 + 1]] {
                acc[0] += p >> 16 & 0xFF;
                acc[1] += p >> 8 & 0xFF;
                acc[2] += p & 0xFF;
            }
            out.extend_from_slice(&[
                (acc[2] / 4) as u8,
                (acc[1] / 4) as u8,
                (acc[0] / 4) as u8,
                0xFF,
            ]);
        }
    }
    out
}

/// Render the full-screen pattern: `w` x `h` RGBA8 bytes.
///
/// The pattern grid is sized up to whole super-cells (`ceil`), so it is
/// always at least as large as the display; the excess is trimmed by the
/// canvas bounds when the image is rasterised.
pub fn render(w: usize, h: usize) -> Vec<u8> {
    let polys = tile_polygons(MOTIF);
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![NAVY; cw * ch];

    let ncx = w.div_ceil(LARGE);
    let ncy = h.div_ceil(LARGE);
    let mut rng = Rng(0x0A24_BEEF_CAFE_F00D);
    let mut split = vec![false; ncx * ncy];
    for s in split.iter_mut() {
        *s = rng.next_u64() & 1 == 0;
    }

    // Two passes: large tiles first, small tiles on top (paper: "place
    // smaller tiles on top of larger tiles"). Every tile gets a random
    // quarter-turn.
    for pass in 0..2 {
        let small = pass == 1;
        for gy in 0..ncy {
            for gx in 0..ncx {
                if split[gy * ncx + gx] != small {
                    continue;
                }
                let x0 = gx * LARGE;
                let y0 = gy * LARGE;
                if small {
                    for dy in [0, SMALL] {
                        for dx in [0, SMALL] {
                            draw_tile(
                                &mut buf,
                                w,
                                h,
                                x0 + dx,
                                y0 + dy,
                                SMALL,
                                true,
                                (rng.next_u64() & 3) as usize,
                                &polys,
                            );
                        }
                    }
                } else {
                    draw_tile(
                        &mut buf,
                        w,
                        h,
                        x0,
                        y0,
                        LARGE,
                        false,
                        (rng.next_u64() & 3) as usize,
                        &polys,
                    );
                }
            }
        }
    }

    downsample(&buf, w, h)
}

/// All perfect matchings of the 8 connection points (the reference
/// package's tile set), for the debug contact sheet.
fn all_matchings() -> Vec<Vec<(usize, usize)>> {
    fn rec(
        mut used: u8,
        acc: &mut Vec<(usize, usize)>,
        out: &mut Vec<Vec<(usize, usize)>>,
    ) {
        if used == 0xFF {
            out.push(acc.clone());
            return;
        }
        let p = (0..8).find(|&i| used & (1 << i) == 0).unwrap();
        // The reference pairs the lowest free point with the points at
        // offsets {1, 3, 5, 7} around the ring.
        for off in [1usize, 3, 5, 7] {
            let q = (p + off) % 8;
            if used & (1 << q) == 0 {
                used |= 1 << p | 1 << q;
                acc.push((p + 1, q + 1));
                rec(used, acc, out);
                acc.pop();
                used &= !(1 << p | 1 << q);
            }
        }
    }
    let mut out = Vec::new();
    rec(0, &mut Vec::new(), &mut out);
    out
}

/// Debug contact sheet of every tile in the motif set: returns
/// (width, height, shm Argb8888 bytes).
pub fn sheet() -> (usize, usize, Vec<u8>) {
    let tiles = all_matchings();
    let cols = 10usize;
    let rows = tiles.len().div_ceil(cols);
    let cell = 80usize;
    let w = cols * cell;
    let h = rows * cell;
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![NAVY; cw * ch];
    for (i, m) in tiles.iter().enumerate() {
        let polys = tile_polygons(m);
        draw_tile(
            &mut buf,
            w,
            h,
            (i % cols) * cell,
            (i / cols) * cell,
            cell,
            false,
            0,
            &polys,
        );
    }
    (w, h, downsample(&buf, w, h))
}