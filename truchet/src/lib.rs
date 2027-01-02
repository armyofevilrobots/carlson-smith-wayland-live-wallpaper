//! Multi-scale Truchet pattern generator, after Christopher Carlson's
//! "Multi-Scale Truchet Patterns" (Bridges 2018) and his reference package
//! `MultiScaleTruchetPatterns.wl`.
//!
//! This library is the pattern engine shared by the wallpaper daemon and its
//! Settings GUI. It is organised by functionality:
//!
//! * [`motifs`]: Carlson's fifteen Figure 7 motifs, their names/groups and
//!   the arc geometry of a tile;
//! * [`config`]: the rendering configuration ([`Config`], [`Mapping`],
//!   [`SubdivisionStrategy`], [`DEFAULT_FG`], [`DEFAULT_BG`]) and the
//!   subdivision-probability factor;
//! * [`rng`]: the deterministic PRNG and the shuffled motif deck;
//! * [`raster`]: rectangles, clipping, scanline polygon fill, supersampled
//!   downsampling and shm conversion;
//! * [`tiles`]: tile state, mirroring and tile drawing;
//! * [`warp`]: the hyperbolic and gravity-well screen mappings (LUT, mip
//!   chain and sampling);
//! * [`pattern`]: the [`Pattern`] engine (generation, animation, dirty-rect
//!   repainting, periodic torus source);
//! * [`media`]: offline outputs (single frames, contact sheet, icons).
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

pub mod config;
pub mod hex;
pub mod media;
pub mod motifs;
pub mod pattern;
pub mod raster;
pub mod rng;
pub mod square;
pub mod tiles;
pub mod warp;

pub use config::{
    Config, Mapping, MappingChain, MappingSpec, SubdivisionStrategy, Tiling, DEFAULT_BG,
    DEFAULT_FG, MAX_MAPPINGS,
};
pub use hex::{cell_decorations, CircleDecoration, HexCell, HexPattern, HexShape};
pub use hex::motifs::{
    hex_motif_display_order, hex_motif_index, hex_variant_name, parse_hex_motif_variant,
    ALL_HEX_MOTIFS_MASK, HEX_MOTIF_GROUPS, HEX_MOTIF_NAMES,
};
pub use tiles::HexTileInstance;
pub use media::{
    hex_sheet, motif_atlas, render_mosaic, render_with, sheet, tile_shm, MosaicTile, MotifAtlas,
    MOTIF_ATLAS_COLS, MOTIF_ATLAS_ROWS,
};
pub use motifs::{
    motif_display_order, motif_index, ALL_MOTIFS_MASK, BLANK_MOTIF_BIT, BLANK_MOTIF_INDEX,
    BLANK_MOTIF_NAME, CARLSON_MOTIF_GROUPS, CARLSON_MOTIF_NAMES, CARLSON_MOTIFS,
};
pub use pattern::Pattern;
pub use raster::Rect;
pub use tiles::TileInstance;

/// Supersampling factor for antialiasing.
pub(crate) const SS: usize = 2;

/// Supersampling factor used for tile rendering and torus source images
/// (public mirror of `SS`, for GPU texture uploads).
pub const SUPERSAMPLE: usize = SS;

/// A point in tile or canvas coordinates.
pub(crate) type Pt = (f64, f64);

#[cfg(test)]
mod tests;
