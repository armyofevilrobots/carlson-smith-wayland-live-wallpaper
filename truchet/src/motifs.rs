//! Carlson's fifteen Figure 7 motifs plus the blank motif: the matching table,
//! their names and display groups, and the arc geometry of one tile.

use crate::Pt;

/// Carlson's fifteen winged tile motifs (Figure 7 of the Bridges 2018 paper),
/// in the package's `SquareTileNameMapping` order, followed by the blank motif
/// (`0`, an empty matching that draws no ink). Every other perfect matching is
/// deliberately excluded; colour inverses are produced at render time by
/// parity, not by extra motifs.
pub const CARLSON_MOTIFS: &[&[(usize, usize)]] = &[
    &[(1, 2), (3, 4), (5, 6), (7, 8)], // +.
    &[(1, 2), (3, 4), (5, 8), (6, 7)], // fnw
    &[(1, 2), (3, 6), (4, 5), (7, 8)], // fne
    &[(1, 2), (3, 8), (4, 5), (6, 7)], // tn
    &[(1, 2), (3, 8), (4, 7), (5, 6)], // -
    &[(1, 4), (2, 3), (5, 6), (7, 8)], // fse
    &[(1, 4), (2, 3), (5, 8), (6, 7)], // /
    &[(1, 6), (2, 3), (4, 5), (7, 8)], // te
    &[(1, 6), (2, 5), (3, 4), (7, 8)], // |
    &[(1, 6), (2, 5), (3, 8), (4, 7)], // +
    &[(1, 8), (2, 3), (4, 5), (6, 7)], // x.
    &[(1, 8), (2, 3), (4, 7), (5, 6)], // ts
    &[(1, 8), (2, 5), (3, 4), (6, 7)], // tw
    &[(1, 8), (2, 7), (3, 4), (5, 6)], // fsw
    &[(1, 8), (2, 7), (3, 6), (4, 5)], // \
    &[],                                // 0 (blank: no ink)
];

/// Name of the blank motif (no ink), disabled by default.
pub const BLANK_MOTIF_NAME: &str = "0";
/// Index of the blank motif in [`CARLSON_MOTIFS`].
pub const BLANK_MOTIF_INDEX: usize = 15;
/// Bitmask bit for the blank motif (for `Config::excluded` / `--exclude 0`).
pub const BLANK_MOTIF_BIT: u16 = 1u16 << BLANK_MOTIF_INDEX;
/// Bitmask with every motif bit set.
pub const ALL_MOTIFS_MASK: u16 = ((1u32 << CARLSON_MOTIF_NAMES.len()) - 1) as u16;

/// The contact-sheet names, in the same order as `CARLSON_MOTIFS`.
pub const CARLSON_MOTIF_NAMES: [&str; 16] = [
    "+.", "fnw", "fne", "tn", "-", "fse", "/", "te", "|", "+", "x.", "ts", "tw", "fsw", "\\", "0",
];

/// Index of a motif by its contact-sheet name.
pub fn motif_index(name: &str) -> Option<usize> {
    CARLSON_MOTIF_NAMES.iter().position(|&n| n == name)
}

/// Canonical exclude-list name for a square motif variant. Inverse variants
/// end with `!` (for example `+!` or `0!`).
pub fn square_variant_name(index: usize, invert: bool) -> String {
    let name = CARLSON_MOTIF_NAMES[index];
    if invert {
        format!("{name}!")
    } else {
        name.to_string()
    }
}

/// Parse a square motif exclude-list name. Canonical inverse names end with
/// `!`; a leading `!` is also accepted as an alias.
pub fn parse_square_motif_variant(name: &str) -> Option<(usize, bool)> {
    let name = name.trim();
    let (base, invert) = if let Some(b) = name.strip_suffix('!') {
        (b, true)
    } else if let Some(b) = name.strip_prefix('!') {
        (b, true)
    } else {
        (name, false)
    };
    motif_index(base).map(|i| (i, invert))
}

/// Motif indices grouped by tile family for display, one group per row:
/// the four `fn*` frowns, the four `t*` T-junctions, `/` and `\`, `-` and `|`,
/// the remaining `+.`, `+` and `x.`, then the blank `0`. Covers every motif
/// exactly once.
pub const CARLSON_MOTIF_GROUPS: [&[usize]; 6] = [
    &[1, 2, 5, 13],  // fnw, fne, fse, fsw
    &[3, 7, 11, 12], // tn, te, ts, tw
    &[6, 14],        // /, \
    &[4, 8],         // -, |
    &[0, 9, 10],     // +., +, x.
    &[15],           // 0 (blank)
];

/// Motif indices in display order (groups flattened).
pub fn motif_display_order() -> Vec<usize> {
    CARLSON_MOTIF_GROUPS
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect()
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
///
/// The blank motif (`0`, an empty matching) is completely transparent: it has
/// no polygons at all, so nothing is drawn for it and whatever is underneath
/// (the background, or a parent tile at a shallower subdivision depth) shows
/// through.
pub(crate) fn tile_polygons(motif: &[(usize, usize)]) -> Vec<(bool, Vec<Pt>)> {
    if motif.is_empty() {
        return Vec::new();
    }
    let mut polys: Vec<(bool, Vec<Pt>)> = circuits(motif)
        .into_iter()
        .map(|(ink, c)| (ink, circuit_polygon(&c)))
        .collect();
    polys.sort_by_key(|&(ink, _)| ink);
    polys
}

