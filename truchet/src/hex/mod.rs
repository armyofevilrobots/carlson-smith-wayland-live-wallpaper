//! Hexagonal Carlson-Smith tiling.
//!
//! The hexagonal tiling arranges flat-top hexagons on a rectangular torus of
//! period `3R × √3R` (two hexagons per period), then recursively decomposes
//! hexagons, diamonds and triangles into equal-area sets of smaller shapes.
//! Each shape carries a reference motif family from `motifs`.
//!
//! Submodules:
//! * [`geometry`]: normalized shapes, cell state and the six decomposition
//!   rules;
//! * [`motifs`]: the ten reference design families and their canonical
//!   outlines;
//! * [`motif_data`]: generated canonical polygon data;
//! * [`layout`]: lattice period and top-level cell enumeration;
//! * [`draw`]: CPU raster drawing of hex cells;
//! * [`pattern`]: the [`pattern::HexPattern`] engine.

pub mod decorations;
pub mod draw;
pub mod geometry;
pub mod layout;
pub mod motif_data;
pub mod motifs;
pub mod pattern;
pub mod symmetry;

pub use decorations::{cell_decorations, CircleDecoration};
pub use symmetry::{TriMirrorSymmetry, SymElement};
pub use geometry::{HexCell, HexShape};
pub use pattern::HexPattern;
