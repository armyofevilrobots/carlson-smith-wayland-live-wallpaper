//! Round "eye" decorations at hex cell edge midpoints (ink motifs) or
//! corners (inverse motifs), and the collision check used to reject
//! decompositions that would place circles of different diameters at the same
//! point.

use std::collections::HashMap;

use super::geometry::{rotate30, shape_vertices, HexCell, HexShape};
use crate::Pt;

/// A round decoration drawn at one of a cell's edge midpoints or corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircleDecoration {
    /// Centre in pattern pixel coordinates.
    pub x: f64,
    pub y: f64,
    /// Circle radius in output pixels.
    pub radius: f64,
}

impl CircleDecoration {
    pub fn diameter(&self) -> f64 {
        self.radius * 2.0
    }
}

/// Position tolerance (output pixels) when deciding whether two decorations
/// occupy the same place.
pub const POSITION_TOLERANCE: f64 = 0.05;
/// Radius tolerance (output pixels) when deciding whether two decorations have
/// different diameters.
pub const RADIUS_TOLERANCE: f64 = 1e-3;

/// Normalized radius of the round decoration of a shape/polarity in the
/// shape's own coordinate system (hex/diamond size = side/radius 1, triangle
/// circumradius 1).
///
/// Non-inverse motifs have round shapes at every edge midpoint; inverse motifs
/// have round shapes at every corner. In both cases the inverse circle radius
/// is exactly double the non-inverse one.
pub fn decoration_radius_normalized(shape: HexShape, invert: bool) -> f64 {
    if invert {
        match shape {
            HexShape::Hex | HexShape::Diamond => 1.0 / 3.0,
            HexShape::Triangle => 1.0 / 3.0_f64.sqrt(),
        }
    } else {
        match shape {
            HexShape::Hex | HexShape::Diamond => 1.0 / 6.0,
            HexShape::Triangle => 3.0_f64.sqrt() / 6.0,
        }
    }
}

/// Decorations of one cell: edge midpoints for ink cells, vertices for
/// inverse cells, with the circle radius scaled to the cell's pixel size.
pub fn cell_decorations(cell: &HexCell) -> Vec<CircleDecoration> {
    let verts = shape_vertices(cell.shape);
    let mut points: Vec<Pt> = Vec::with_capacity(verts.len());
    if cell.invert {
        points.extend_from_slice(verts);
    } else {
        for i in 0..verts.len() {
            let a = verts[i];
            let b = verts[(i + 1) % verts.len()];
            points.push(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        }
    }
    let radius = decoration_radius_normalized(cell.shape, cell.invert)
        * (cell.rx + cell.ry)
        * 0.5;
    points
        .into_iter()
        .map(|p| {
            let q = rotate30(p, cell.shape_rotation);
            CircleDecoration {
                x: cell.cx + q.0 * cell.rx,
                y: cell.cy + q.1 * cell.ry,
                radius,
            }
        })
        .collect()
}

/// A toroidal multiset of decorations, used to test candidate decompositions
/// against the circles already present in the pattern.
pub(crate) struct DecorationSet {
    period: (f64, f64),
    bins: HashMap<(i64, i64), Vec<CircleDecoration>>,
}

impl DecorationSet {
    pub fn new(grid: (usize, usize)) -> Self {
        Self {
            period: (grid.0.max(1) as f64, grid.1.max(1) as f64),
            bins: HashMap::new(),
        }
    }

    fn snap(&self, mut x: f64, mut y: f64) -> (f64, f64) {
        x = x.rem_euclid(self.period.0);
        y = y.rem_euclid(self.period.1);
        if x < POSITION_TOLERANCE || self.period.0 - x < POSITION_TOLERANCE {
            x = 0.0;
        }
        if y < POSITION_TOLERANCE || self.period.1 - y < POSITION_TOLERANCE {
            y = 0.0;
        }
        (x, y)
    }

    fn key(&self, x: f64, y: f64) -> (i64, i64) {
        (
            (x / POSITION_TOLERANCE).round() as i64,
            (y / POSITION_TOLERANCE).round() as i64,
        )
    }

    fn same_place(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        Self::same_place_in(self.period, a, b)
    }

    fn same_place_in(period: (f64, f64), a: (f64, f64), b: (f64, f64)) -> bool {
        let mut dx = (a.0 - b.0).rem_euclid(period.0);
        if period.0 - dx < dx {
            dx = period.0 - dx;
        }
        let mut dy = (a.1 - b.1).rem_euclid(period.1);
        if period.1 - dy < dy {
            dy = period.1 - dy;
        }
        dx <= POSITION_TOLERANCE && dy <= POSITION_TOLERANCE
    }

    fn radius_differs(a: f64, b: f64) -> bool {
        (a - b).abs() > RADIUS_TOLERANCE
    }

    fn has_conflict(&self, d: &CircleDecoration, extra: &[CircleDecoration]) -> bool {
        let pos = self.snap(d.x, d.y);
        let (kx, ky) = self.key(pos.0, pos.1);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(entries) = self.bins.get(&(kx + dx, ky + dy)) {
                    for e in entries {
                        if self.same_place(pos, (e.x, e.y)) && Self::radius_differs(d.radius, e.radius) {
                            return true;
                        }
                    }
                }
            }
        }
        for e in extra {
            if self.same_place(pos, (e.x, e.y)) && Self::radius_differs(d.radius, e.radius) {
                return true;
            }
        }
        false
    }

    pub fn add_decoration(&mut self, d: CircleDecoration) {
        let (x, y) = self.snap(d.x, d.y);
        let key = self.key(x, y);
        self.bins.entry(key).or_default().push(CircleDecoration {
            x,
            y,
            radius: d.radius,
        });
    }

    pub fn remove_decoration(&mut self, d: CircleDecoration) {
        let (x, y) = self.snap(d.x, d.y);
        let key = self.key(x, y);
        let mut now_empty = false;
        let period = self.period;
        if let Some(entries) = self.bins.get_mut(&key) {
            if let Some(pos) = entries.iter().position(|e| {
                Self::same_place_in(period, (x, y), (e.x, e.y))
                    && !Self::radius_differs(e.radius, d.radius)
            }) {
                entries.remove(pos);
            }
            now_empty = entries.is_empty();
        }
        if now_empty {
            self.bins.remove(&key);
        }
    }

    pub fn add_cell(&mut self, cell: &HexCell) {
        for d in cell_decorations(cell) {
            self.add_decoration(d);
        }
    }

    pub fn remove_cell(&mut self, cell: &HexCell) {
        for d in cell_decorations(cell) {
            self.remove_decoration(d);
        }
    }

    /// Whether adding the decorations of `cells` would put circles of two
    /// different diameters at the same place, either against the existing set
    /// or among the new cells themselves.
    pub fn conflicts_with_cells(&self, cells: &[HexCell]) -> bool {
        let mut extra: Vec<CircleDecoration> = Vec::new();
        for cell in cells {
            for d in cell_decorations(cell) {
                if self.has_conflict(&d, &extra) {
                    return true;
                }
                extra.push(d);
            }
        }
        false
    }

    /// Whether adding one cell's decorations conflicts with the existing set.
    pub fn conflicts_with_cell(&self, cell: &HexCell) -> bool {
        self.conflicts_with_cells(std::slice::from_ref(cell))
    }

    #[cfg(test)]
    pub fn has_conflict_for_test(&self, d: CircleDecoration) -> bool {
        self.has_conflict(&d, &[])
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.bins.values().map(|v| v.len()).sum()
    }
}
