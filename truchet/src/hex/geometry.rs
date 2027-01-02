//! Hexagonal Carlson-Smith geometry: normalized shapes, cell state and the
//! equal-area decomposition rules.
//!
//! Coordinates are normalized in the shape's own frame: a hexagon or triangle
//! has circumradius 1, a diamond has side length 1 and vertices at
//! `(±0.5, 0)` and `(0, ±√3/2)`. A [`HexCell`] maps that frame to pattern
//! pixels with per-axis radii `(rx, ry)` and a rotation in 30° steps.

use std::f64::consts::PI;

use crate::Pt;

/// Maximum overhang of a motif outline outside its nominal shape, as a
/// fraction of the cell's radius. The reference inverted bases reach 1.6
/// (triangles) or 1.333 (hexagons).
pub const OVERFLOW_SCALE: f64 = 0.6;

/// Minimum child radius in output pixels before a cell may decompose.
pub const MIN_CHILD_PX: f64 = 2.0;

pub const SQRT3_2: f64 = 0.8660254037844386;
pub const INV_SQRT3: f64 = 0.5773502691896258;
pub const INV_2SQRT3: f64 = 0.2886751345948129;

/// The three shapes of the hexagonal tiling. Discriminants are part of the
/// GPU tile protocol (`0 = hex`, `1 = diamond`, `2 = triangle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HexShape {
    Hex = 0,
    Diamond = 1,
    Triangle = 2,
}

impl HexShape {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Hex),
            1 => Some(Self::Diamond),
            2 => Some(Self::Triangle),
            _ => None,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Unit vertices of each shape in its canonical frame.
pub fn shape_vertices(shape: HexShape) -> &'static [Pt] {
    match shape {
        // Vertices at 0°, 60°, … (flat top and bottom).
        HexShape::Hex => &[
            (1.0, 0.0),
            (0.5, SQRT3_2),
            (-0.5, SQRT3_2),
            (-1.0, 0.0),
            (-0.5, -SQRT3_2),
            (0.5, -SQRT3_2),
        ],
        // Rhombus: short diagonal 1, long diagonal √3.
        HexShape::Diamond => &[
            (0.5, 0.0),
            (0.0, SQRT3_2),
            (-0.5, 0.0),
            (0.0, -SQRT3_2),
        ],
        // Equilateral triangle with vertices at 0°, 120°, 240°.
        HexShape::Triangle => &[
            (1.0, 0.0),
            (-0.5, SQRT3_2),
            (-0.5, -SQRT3_2),
        ],
    }
}

/// Cosine/sine of `k * 30°`.
const ROT30: [(f64, f64); 12] = [
    (1.0, 0.0),
    (0.8660254037844386, 0.5),
    (0.5, 0.8660254037844386),
    (0.0, 1.0),
    (-0.5, 0.8660254037844386),
    (-0.8660254037844386, 0.5),
    (-1.0, 0.0),
    (-0.8660254037844386, -0.5),
    (-0.5, -0.8660254037844386),
    (0.0, -1.0),
    (0.5, -0.8660254037844386),
    (0.8660254037844386, -0.5),
];

/// Rotate `p` counter-clockwise by `step * 30°`.
pub fn rotate30(p: Pt, step: u8) -> Pt {
    let (c, s) = ROT30[(step % 12) as usize];
    (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
}

/// The parent snapshot stored on every child of a decomposition, so that a
/// resorption can join the children back into their parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HexParent {
    pub cx: f64,
    pub cy: f64,
    pub rx: f64,
    pub ry: f64,
    pub shape: HexShape,
    pub shape_rotation: u8,
    pub depth: usize,
    pub invert: bool,
    pub mirror: u8,
}

/// One tile of the hexagonal pattern.
#[derive(Clone, Copy, Debug)]
pub struct HexCell {
    pub cx: f64,
    pub cy: f64,
    /// Pixels per normalized unit along the cell's local x/y axes. These
    /// already include the lattice scale, so `rx = sy` up to the subpixel
    /// period rounding.
    pub rx: f64,
    pub ry: f64,
    pub shape: HexShape,
    /// Index of the design family within this shape's catalog.
    pub design: u8,
    /// Orientation of the cell shape in 30° steps.
    pub shape_rotation: u8,
    /// Extra rotation of the design ink relative to the shape, in 30° steps.
    pub design_rotation: u8,
    pub invert: bool,
    /// Reflection of the design in its local frame (`1` = mirror across the
    /// design-local x axis), used by symmetric strategies.
    pub mirror: u8,
    pub depth: usize,
    pub changed: bool,
    /// Non-zero for cells created by a decomposition; all children of one
    /// event share the same group id.
    pub group: u64,
    pub parent: Option<HexParent>,
    /// How many children the parent decomposition produced (for joining).
    pub group_size: u8,
}

impl HexCell {
    /// Effective ink rotation in 30° steps.
    pub fn ink_rotation(&self) -> u8 {
        (self.shape_rotation + self.design_rotation) % 12
    }

    pub fn parent_snapshot(&self) -> HexParent {
        HexParent {
            cx: self.cx,
            cy: self.cy,
            rx: self.rx,
            ry: self.ry,
            shape: self.shape,
            shape_rotation: self.shape_rotation,
            depth: self.depth,
            invert: self.invert,
            mirror: self.mirror,
        }
    }

    /// Pixel bounding box `(x0, y0, x1, y1)` including the motif overhang.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let ex = self.rx * (1.0 + OVERFLOW_SCALE);
        let ey = self.ry * (1.0 + OVERFLOW_SCALE);
        (self.cx - ex, self.cy - ey, self.cx + ex, self.cy + ey)
    }

    /// Integer pattern-space bounding box, clamped to the torus.
    pub fn pixel_rect(&self, grid: (usize, usize)) -> crate::Rect {
        let (x0, y0, x1, y1) = self.bounds();
        let x = (x0.floor().max(0.0) as usize).min(grid.0);
        let y = (y0.floor().max(0.0) as usize).min(grid.1);
        let xe = (x1.ceil().max(0.0) as usize).min(grid.0);
        let ye = (y1.ceil().max(0.0) as usize).min(grid.1);
        crate::Rect {
            x,
            y,
            w: xe.saturating_sub(x),
            h: ye.saturating_sub(y),
        }
    }
}

/// A child shape placed relative to its parent in the parent's normalized
/// frame (parent size = 1, rotation = 0).
#[derive(Clone, Copy, Debug)]
pub struct HexChild {
    pub shape: HexShape,
    pub offset: Pt,
    pub scale: f64,
    /// Added rotation in 30° steps.
    pub rotation: u8,
}

/// One legal way to partition a parent cell.
#[derive(Clone, Copy, Debug)]
pub struct HexDecomposition {
    pub name: &'static str,
    /// Whether the decomposition cuts parent edges at their midpoints (so the
    /// parent's edge-midpoint ink must be supplied by child vertex ink). Such
    /// decompositions flip child polarity relative to the parent.
    pub invert_children: bool,
    pub children: &'static [HexChild],
}

const HEX_TO_DIAMONDS: &[HexChild] = &[
    HexChild {
        shape: HexShape::Diamond,
        offset: (0.5, 0.0),
        scale: 1.0,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Diamond,
        offset: (-0.25, 0.4330127018922193),
        scale: 1.0,
        rotation: 4,
    },
    HexChild {
        shape: HexShape::Diamond,
        offset: (-0.25, -0.4330127018922193),
        scale: 1.0,
        rotation: 8,
    },
];

const HEX_TO_TRIANGLES: &[HexChild] = &[
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.5, 0.2886751345948129),
        scale: INV_SQRT3,
        rotation: 7,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, INV_SQRT3),
        scale: INV_SQRT3,
        rotation: 9,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (-0.5, 0.2886751345948129),
        scale: INV_SQRT3,
        rotation: 11,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (-0.5, -0.2886751345948129),
        scale: INV_SQRT3,
        rotation: 1,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, -INV_SQRT3),
        scale: INV_SQRT3,
        rotation: 3,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.5, -0.2886751345948129),
        scale: INV_SQRT3,
        rotation: 5,
    },
];

const DIAMOND_TO_TRIANGLES: &[HexChild] = &[
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, INV_2SQRT3),
        scale: INV_SQRT3,
        rotation: 3,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, -INV_2SQRT3),
        scale: INV_SQRT3,
        rotation: 9,
    },
];

const DIAMOND_TO_HEX_AND_TRIANGLES: &[HexChild] = &[
    HexChild {
        shape: HexShape::Hex,
        offset: (0.0, 0.0),
        scale: 0.5,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, INV_SQRT3),
        scale: INV_2SQRT3,
        rotation: 3,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, -INV_SQRT3),
        scale: INV_2SQRT3,
        rotation: 9,
    },
];

const TRIANGLE_TO_FOUR_TRIANGLES: &[HexChild] = &[
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.5, 0.0),
        scale: 0.5,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (-0.25, 0.4330127018922193),
        scale: 0.5,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (-0.25, -0.4330127018922193),
        scale: 0.5,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.0, 0.0),
        scale: 0.5,
        rotation: 6,
    },
];

const TRIANGLE_TO_HEX_AND_TRIANGLES: &[HexChild] = &[
    HexChild {
        shape: HexShape::Hex,
        offset: (0.0, 0.0),
        scale: INV_SQRT3,
        rotation: 1,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (0.6666666666666666, 0.0),
        scale: 0.3333333333333333,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (-0.3333333333333333, INV_SQRT3),
        scale: 0.3333333333333333,
        rotation: 0,
    },
    HexChild {
        shape: HexShape::Triangle,
        offset: (-0.3333333333333333, -INV_SQRT3),
        scale: 0.3333333333333333,
        rotation: 0,
    },
];

pub const HEX_DECOMPOSITIONS: &[HexDecomposition] = &[
    HexDecomposition {
        name: "hex-to-diamonds",
        invert_children: false,
        children: HEX_TO_DIAMONDS,
    },
    HexDecomposition {
        name: "hex-to-triangles",
        invert_children: false,
        children: HEX_TO_TRIANGLES,
    },
];

pub const DIAMOND_DECOMPOSITIONS: &[HexDecomposition] = &[
    HexDecomposition {
        name: "diamond-to-triangles",
        invert_children: false,
        children: DIAMOND_TO_TRIANGLES,
    },
    HexDecomposition {
        name: "diamond-to-hex-and-triangles",
        invert_children: true,
        children: DIAMOND_TO_HEX_AND_TRIANGLES,
    },
];

pub const TRIANGLE_DECOMPOSITIONS: &[HexDecomposition] = &[
    HexDecomposition {
        name: "triangle-to-four-triangles",
        invert_children: true,
        children: TRIANGLE_TO_FOUR_TRIANGLES,
    },
    HexDecomposition {
        name: "triangle-to-hex-and-triangles",
        invert_children: false,
        children: TRIANGLE_TO_HEX_AND_TRIANGLES,
    },
];

/// All legal decompositions of a shape.
pub fn decompositions(shape: HexShape) -> &'static [HexDecomposition] {
    match shape {
        HexShape::Hex => HEX_DECOMPOSITIONS,
        HexShape::Diamond => DIAMOND_DECOMPOSITIONS,
        HexShape::Triangle => TRIANGLE_DECOMPOSITIONS,
    }
}

/// Whether a decomposition would make every child at least [`MIN_CHILD_PX`]
/// pixels across.
pub fn decomposition_fits(cell: &HexCell, decomp: &HexDecomposition) -> bool {
    let min_r = cell.rx.min(cell.ry);
    decomp
        .children
        .iter()
        .all(|c| min_r * c.scale >= MIN_CHILD_PX)
}

/// Build the child cells of `parent` for `decomp`. The caller fills in
/// designs, rotations and inversion; the returned cells carry their depth,
/// group id, parent snapshot and shape rotations.
pub fn child_cells(
    parent: &HexCell,
    decomp: &HexDecomposition,
    group: u64,
) -> Vec<HexCell> {
    let count = decomp.children.len();
    decomp
        .children
        .iter()
        .map(|child| {
            let local = rotate30(child.offset, parent.shape_rotation);
            HexCell {
                cx: parent.cx + local.0 * parent.rx,
                cy: parent.cy + local.1 * parent.ry,
                rx: parent.rx * child.scale,
                ry: parent.ry * child.scale,
                shape: child.shape,
                design: 0,
                shape_rotation: (parent.shape_rotation + child.rotation) % 12,
                design_rotation: 0,
                mirror: 0,
                invert: if decomp.invert_children {
                    !parent.invert
                } else {
                    parent.invert
                },
                depth: parent.depth + 1,
                changed: true,
                group,
                parent: Some(parent.parent_snapshot()),
                group_size: count as u8,
            }
        })
        .collect()
}

/// The canonical shape polygon transformed into pattern pixel coordinates.
pub fn shape_polygon(cell: &HexCell) -> Vec<Pt> {
    shape_points_inset(
        cell.shape,
        cell.shape_rotation,
        cell.cx,
        cell.cy,
        cell.rx,
        cell.ry,
        0.0,
    )
}

/// Apothem (centre-to-edge distance) of a unit shape.
pub fn shape_apothem(shape: HexShape) -> f64 {
    match shape {
        HexShape::Hex => SQRT3_2,
        HexShape::Diamond => SQRT3_2 / 2.0,
        HexShape::Triangle => 0.5,
    }
}

/// Transform a shape's vertices into pattern pixels, optionally inset from
/// every edge by `inset_px` output pixels. Because the three shapes are all
/// tangential (every edge at the same distance from the centre), a uniform
/// scale about the centre moves every edge inward by the requested amount.
#[allow(clippy::too_many_arguments)]
pub fn shape_points_inset(
    shape: HexShape,
    shape_rotation: u8,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    inset_px: f64,
) -> Vec<Pt> {
    let radius_px = (rx + ry) / 2.0;
    let scale = if inset_px > 0.0 && radius_px > 0.0 {
        (1.0 - inset_px / (shape_apothem(shape) * radius_px)).max(0.05)
    } else {
        1.0
    };
    shape_vertices(shape)
        .iter()
        .map(|&p| {
            let q = rotate30((p.0 * scale, p.1 * scale), shape_rotation);
            (cx + q.0 * rx, cy + q.1 * ry)
        })
        .collect()
}

/// Transform a normalized design point into pattern pixel coordinates.
pub fn design_point(cell: &HexCell, p: Pt) -> Pt {
    let p = if cell.mirror & 1 != 0 {
        (p.0, -p.1)
    } else {
        p
    };
    let q = rotate30(p, cell.ink_rotation());
    (cell.cx + q.0 * cell.rx, cell.cy + q.1 * cell.ry)
}

/// Check whether a normalized point is inside the cell's shape (unrotated
/// coordinates in the cell's shape frame).
pub fn inside_shape(shape: HexShape, p: Pt) -> bool {
    match shape {
        HexShape::Hex => {
            p.1.abs() <= SQRT3_2 + 1e-12 && p.0.abs() + p.1.abs() / 3.0_f64.sqrt() <= 1.0 + 1e-12
        }
        HexShape::Diamond => p.0.abs() / 0.5 + p.1.abs() / SQRT3_2 <= 1.0 + 1e-12,
        HexShape::Triangle => {
            p.0 >= -0.5 - 1e-12 && p.0 + 3.0_f64.sqrt() * p.1.abs() <= 1.0 + 1e-12
        }
    }
}

/// Normalized angle (in degrees, 0..360) for a 30° step count.
pub fn step_degrees(step: u8) -> f64 {
    (step % 12) as f64 * 30.0
}

/// Radians for a 30° step count.
pub fn step_radians(step: u8) -> f64 {
    (step % 12) as f64 * PI / 6.0
}
