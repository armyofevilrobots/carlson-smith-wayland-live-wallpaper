//! The hexagonal motif catalog: the ten reference design families and their
//! canonical ink/inverse outlines.

use crate::Pt;

use super::geometry::HexShape;
use super::motif_data::HEX_MOTIF_FAMILIES;

/// One closed outline of a hexagonal motif in normalized shape coordinates.
/// Interior rings are holes in the outline.
#[derive(Clone, Copy, Debug)]
pub struct HexPolygon {
    pub exterior: &'static [Pt],
    pub holes: &'static [&'static [Pt]],
}

/// One design family (one name, one shape) with its ink and inverse outlines
/// and the design rotations the reference provides, in 30° steps.
#[derive(Clone, Copy, Debug)]
pub struct HexMotifFamily {
    pub name: &'static str,
    pub shape: HexShape,
    pub ink: &'static [HexPolygon],
    pub inverse: &'static [HexPolygon],
    pub design_rotations: &'static [u8],
}

/// All ten families in stable atlas order: 6 hex, 2 diamond, 2 triangle.
pub fn families() -> &'static [HexMotifFamily] {
    HEX_MOTIF_FAMILIES
}

/// Names of all ten hexagonal motif families in catalog order.
pub const HEX_MOTIF_NAMES: [&str; 10] = [
    "hex-longdiv",
    "hex-shortdiv",
    "hex-sixdotsdonut",
    "hex-foureyes",
    "hex-sextopus",
    "hex-sextopusback",
    "diamond-shortarcs",
    "diamond-joinall",
    "tri-joinall",
    "tri-threedots",
];

/// Display groups for the Settings GUI's Exclude motifs grid, one row per
/// shape: hexagons, diamonds, then triangles.
pub const HEX_MOTIF_GROUPS: [&[usize]; 3] = [&[0, 1, 2, 3, 4, 5], &[6, 7], &[8, 9]];

/// Bitmask with every hex motif bit set.
pub const ALL_HEX_MOTIFS_MASK: u16 = (1u16 << 10) - 1;

/// Index of a hex motif family by its name.
pub fn hex_motif_index(name: &str) -> Option<usize> {
    HEX_MOTIF_NAMES.iter().position(|&n| n == name)
}

/// Canonical exclude-list name for a hex motif variant. Inverse variants end
/// with `!` (for example `hex-sixdotsdonut!`).
pub fn hex_variant_name(index: usize, invert: bool) -> String {
    let name = HEX_MOTIF_NAMES[index];
    if invert {
        format!("{name}!")
    } else {
        name.to_string()
    }
}

/// Parse a hex motif exclude-list name. Canonical inverse names end with `!`;
/// a leading `!` is also accepted as an alias.
pub fn parse_hex_motif_variant(name: &str) -> Option<(usize, bool)> {
    let name = name.trim();
    let (base, invert) = if let Some(b) = name.strip_suffix('!') {
        (b, true)
    } else if let Some(b) = name.strip_prefix('!') {
        (b, true)
    } else {
        (name, false)
    };
    hex_motif_index(base).map(|i| (i, invert))
}

/// Motif indices in display order (groups flattened).
pub fn hex_motif_display_order() -> Vec<usize> {
    HEX_MOTIF_GROUPS
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect()
}

/// Index of the first family of a shape in the global catalog.
pub fn shape_base(shape: HexShape) -> usize {
    match shape {
        HexShape::Hex => 0,
        HexShape::Diamond => 6,
        HexShape::Triangle => 8,
    }
}

/// Number of design families for a shape.
pub fn family_count(shape: HexShape) -> usize {
    match shape {
        HexShape::Hex => 6,
        HexShape::Diamond => 2,
        HexShape::Triangle => 2,
    }
}

/// Global catalog index of a (shape, design) pair.
pub fn global_family(shape: HexShape, design: u8) -> usize {
    shape_base(shape) + design as usize
}

/// Look up a family by shape and local design index.
pub fn family(shape: HexShape, design: u8) -> &'static HexMotifFamily {
    let idx = global_family(shape, design) % HEX_MOTIF_FAMILIES.len();
    &HEX_MOTIF_FAMILIES[idx]
}

/// Canonical outlines for a shape/design and an inverted flag.
pub fn polygons(shape: HexShape, design: u8, invert: bool) -> &'static [HexPolygon] {
    let f = family(shape, design);
    if invert {
        f.inverse
    } else {
        f.ink
    }
}

/// Atlas cell index for a shape/design/invert combination.
pub fn atlas_cell(shape: HexShape, design: u8, invert: bool) -> usize {
    global_family(shape, design) * 2 + usize::from(invert)
}

/// All design family names in catalog order.
pub fn names() -> Vec<&'static str> {
    HEX_MOTIF_FAMILIES.iter().map(|f| f.name).collect()
}

/// Allowed design rotations (30° steps) for a shape/design.
pub fn design_rotations(shape: HexShape, design: u8) -> &'static [u8] {
    family(shape, design).design_rotations
}

/// Total number of canonical atlas cells (10 families × ink/inverse).
pub fn atlas_cell_count() -> usize {
    HEX_MOTIF_FAMILIES.len() * 2
}
