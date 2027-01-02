//! Offline outputs: a single frame, a motif thumbnail, a tile mosaic and the
//! debug contact sheet.

use crate::config::Config;
use crate::hex::draw::draw_design;
use crate::hex::geometry::{HexCell, HexShape, OVERFLOW_SCALE};
use crate::hex::motifs::{self as hex_motifs};
use crate::motifs::{tile_polygons, CARLSON_MOTIFS};
use crate::pattern::Pattern;
use crate::raster::{bgra_from_u32, downsample_full_buf, overflow_margin, Clip};
use crate::tiles::draw_tile;
use crate::SS;

// The reference figure uses black ink on white tiles, surrounded by gray.
const SHEET_FG: u32 = 0xFF_00_00_00;
const SHEET_TILE_BG: u32 = 0xFF_FF_FF_FF;
const SHEET_CANVAS_BG: u32 = 0xFF_80_80_80;
/// Red notional-boundary outline for contact sheets.
const SHEET_OUTLINE: u32 = 0xFF_FF_00_00;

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

/// Number of motif columns in the GPU mask atlas.
pub const MOTIF_ATLAS_COLS: usize = 4;
/// Number of motif rows in the GPU mask atlas.
pub const MOTIF_ATLAS_ROWS: usize = 4;

/// GPU tile-rendering mask atlas for the 16 motifs.
///
/// Each cell contains one motif rendered at `SS` times `base` resolution with
/// its full overhang margin: white pixels are ink, black pixels are the tile
/// background, and transparent pixels are outside the painted polygons.
/// `bgra` is in shm/BGRA byte order (alpha preserved), ready for a
/// `Bgra8Unorm` texture.
#[derive(Clone, Debug)]
pub struct MotifAtlas {
    pub width: usize,
    pub height: usize,
    /// Tile body size in atlas texels (`base * SS`).
    pub body: usize,
    /// Margin around each tile body in atlas texels.
    pub margin: usize,
    pub bgra: Vec<u8>,
}

/// Render the 16-motif mask atlas used by the GPU tile renderer.
///
/// Cells are `body + 2 * margin` texels square, laid out in
/// [`MOTIF_ATLAS_COLS`] × [`MOTIF_ATLAS_ROWS`] cells in `CARLSON_MOTIFS`
/// order. The margin uses the largest possible overhang for `base`, so the
/// same atlas can be sampled for every subdivision depth.
pub fn motif_atlas(base: usize) -> MotifAtlas {
    let base = base.max(1);
    let margin = overflow_margin(base);
    let cell = base + 2 * margin;
    let cols = MOTIF_ATLAS_COLS;
    let rows = MOTIF_ATLAS_ROWS;
    let w = cols * cell;
    let h = rows * cell;
    let cw = w * SS;
    let ch = h * SS;
    // Transparent canvas: polygons paint opaque white (ink) or black (bg).
    let mut buf = vec![0u32; cw * ch];
    let polys: Vec<_> = CARLSON_MOTIFS.iter().map(|m| tile_polygons(m)).collect();
    for (i, _) in CARLSON_MOTIFS.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let x0 = col * cell + margin;
        let y0 = row * cell + margin;
        let clip = Clip {
            x0: col * cell * SS,
            y0: row * cell * SS,
            x1: (col + 1) * cell * SS,
            y1: (row + 1) * cell * SS,
        };
        draw_tile(
            &mut buf,
            w,
            h,
            x0,
            y0,
            base,
            false,
            0,
            0,
            0xFFFF_FFFF,
            0xFF00_0000,
            &polys[i],
            clip,
        );
    }
    MotifAtlas {
        width: cw,
        height: ch,
        body: base * SS,
        margin: margin * SS,
        bgra: bgra_from_u32(&buf),
    }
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
    use crate::motifs::CARLSON_MOTIF_GROUPS;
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
            // Red outline on the notional square tile boundary.
            crate::tiles::draw_tile_border(
                &mut buf,
                w,
                h,
                x0,
                y0,
                tile,
                SHEET_OUTLINE,
                clip,
            );
        }
    }
    (w, h, downsample_full_buf(&buf, w, h))
}

/// Debug contact sheet of the ten hexagonal motif families: returns
/// (width, height, shm Argb8888 bytes).
///
/// Families are laid out at most four per row ([4 hexagons, 2 hexagons +
/// 2 diamonds, 2 triangles]) with the same 80px body, 80px gap and 28px
/// margin as the square sheet, and each family's notional shape boundary is
/// outlined in red. Like the square sheet, each vertex also gets a white
/// circle of radius one third of the shape's side length. Per-cell clipping
/// is padded by the maximum outline+inverse extent so nothing is cropped.
pub fn hex_sheet() -> (usize, usize, Vec<u8>) {
    use crate::hex::draw::{draw_design, draw_polygon_border};
    use crate::hex::geometry::{shape_polygon, HexCell};
    use crate::hex::motifs::{families, shape_base};
    use crate::raster::fill;
    // At most four tiles across; the two remaining hexagons join the diamond
    // row so the sheet has an aspect ratio closer to the square sheet.
    const SHEET_GROUPS: [&[usize]; 3] = [&[0, 1, 2, 3], &[4, 5, 6, 7], &[8, 9]];
    let groups = &SHEET_GROUPS;
    let cols = groups.iter().map(|g| g.len()).max().unwrap_or(1);
    let rows = groups.len();
    let radius = 40.0_f64;
    let tile = (2.0 * radius) as usize;
    let gap = tile;
    let cell = tile + gap;
    let margin = overflow_margin(tile);
    let pad = ((crate::hex::geometry::OVERFLOW_SCALE * radius).ceil() as usize) + 2;
    let w = cols * cell + 2 * margin;
    let h = rows * cell + 2 * margin;
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![SHEET_CANVAS_BG; cw * ch];
    let fams = families();
    for (row, group) in groups.iter().enumerate() {
        for (col, &i) in group.iter().enumerate() {
            let fam = &fams[i];
            let design = i - shape_base(fam.shape);
            let cell_x = margin + col * cell;
            let cell_y = margin + row * cell;
            let cell_data = HexCell {
                cx: cell_x as f64 + radius,
                cy: cell_y as f64 + radius,
                rx: radius,
                ry: radius,
                shape: fam.shape,
                design: design as u8,
                shape_rotation: 0,
                design_rotation: 0,
                mirror: 0,
                invert: false,
                depth: 0,
                changed: false,
                group: 0,
                parent: None,
                group_size: 0,
            };
            let shape_poly = shape_polygon(&cell_data);
            let scaled: Vec<crate::Pt> = shape_poly
                .iter()
                .map(|&(x, y)| (x * SS as f64, y * SS as f64))
                .collect();
            // Clip to the cell plus enough padding for motif overhang, inverse
            // geometry and the white vertex circles (they extend past the
            // notional boundary). The 80px gap keeps neighbouring cells apart.
            let clip = Clip {
                x0: cell_x.saturating_sub(pad) * SS,
                y0: cell_y.saturating_sub(pad) * SS,
                x1: ((cell_x + cell + pad).min(w)) * SS,
                y1: ((cell_y + cell + pad).min(h)) * SS,
            };
            // White notional tile plus the white vertex circles, then black
            // motif ink, then the red notional boundary.
            fill(&mut buf, cw, ch, &scaled, SHEET_TILE_BG, clip);
            let dx = shape_poly[1].0 - shape_poly[0].0;
            let dy = shape_poly[1].1 - shape_poly[0].1;
            let circle_radius = dx.hypot(dy) / 3.0;
            const CIRCLE_STEPS: usize = 32;
            for &vertex in &shape_poly {
                let circle: Vec<crate::Pt> = (0..CIRCLE_STEPS)
                    .map(|k| {
                        let a = k as f64 * std::f64::consts::TAU / CIRCLE_STEPS as f64;
                        (
                            (vertex.0 + circle_radius * a.cos()) * SS as f64,
                            (vertex.1 + circle_radius * a.sin()) * SS as f64,
                        )
                    })
                    .collect();
                fill(&mut buf, cw, ch, &circle, SHEET_TILE_BG, clip);
            }
            draw_design(
                &mut buf,
                w,
                h,
                &cell_data,
                0.0,
                0.0,
                SHEET_FG,
                clip,
            );
            draw_polygon_border(
                &mut buf,
                w,
                h,
                &shape_poly,
                0.0,
                0.0,
                SHEET_OUTLINE,
                clip,
            );
        }
    }
    (w, h, downsample_full_buf(&buf, w, h))
}

/// Number of motif columns in the hexagonal GPU ink atlas (10 families × 2).
pub const HEX_MOTIF_ATLAS_COLS: usize = 5;
/// Number of motif rows in the hexagonal GPU ink atlas.
pub const HEX_MOTIF_ATLAS_ROWS: usize = 4;

/// GPU ink-coverage atlas for the hexagonal tiling.
///
/// Cells are laid out in [`HEX_MOTIF_ATLAS_COLS`] × [`HEX_MOTIF_ATLAS_ROWS`]
/// order, cell = `global_family * 2 + invert`. Each cell contains the
/// canonical `r-0` design ink (white) on a black background; the cell body
/// spans the nominal shape radius ±1 and the margin covers the reference
/// overhang. `r8` holds one coverage byte per texel (255 = ink).
#[derive(Clone, Debug)]
pub struct HexMotifAtlas {
    pub width: usize,
    pub height: usize,
    /// Shape body radius in texels (`base * SS / 2`).
    pub radius: usize,
    /// Margin around the body in texels.
    pub margin: usize,
    pub cols: usize,
    pub rows: usize,
    pub r8: Vec<u8>,
}

/// Build the 20-cell hexagonal ink atlas for a given `base` (hex width in
/// output pixels, so hex circumradius = `base / 2`).
pub fn hex_motif_atlas(base: usize) -> HexMotifAtlas {
    let base = base.max(2);
    let radius_out = base as f64 / 2.0;
    let margin_out = ((OVERFLOW_SCALE * radius_out).ceil() as usize).max(1);
    let cell_out = base + 2 * margin_out;
    let cols = HEX_MOTIF_ATLAS_COLS;
    let rows = HEX_MOTIF_ATLAS_ROWS;
    let w_out = cols * cell_out;
    let h_out = rows * cell_out;
    let cw = w_out * SS;
    let ch = h_out * SS;
    let mut buf = vec![0u32; cw * ch];
    let families = hex_motifs::families();
    for (gi, fam) in families.iter().enumerate() {
        for inv in [false, true] {
            let cell_idx = gi * 2 + usize::from(inv);
            let col = cell_idx % cols;
            let row = cell_idx / cols;
            let cx = (col * cell_out) as f64 + cell_out as f64 / 2.0;
            let cy = (row * cell_out) as f64 + cell_out as f64 / 2.0;
            let cell = HexCell {
                cx,
                cy,
                rx: radius_out,
                ry: radius_out,
                shape: fam.shape,
                design: 0,
                shape_rotation: 0,
                design_rotation: 0,
                mirror: 0,
                invert: inv,
                depth: usize::from(inv),
                changed: false,
                group: 0,
                parent: None,
                group_size: 0,
            };
            // Use the family index within its shape catalog.
            let shape_base = hex_motifs::shape_base(fam.shape);
            let local_design = (gi - shape_base) as u8;
            let cell = HexCell {
                design: local_design,
                ..cell
            };
            let clip = Clip {
                x0: col * cell_out * SS,
                y0: row * cell_out * SS,
                x1: (col + 1) * cell_out * SS,
                y1: (row + 1) * cell_out * SS,
            };
            draw_design(
                &mut buf,
                w_out,
                h_out,
                &cell,
                0.0,
                0.0,
                0xFFFF_FFFF,
                clip,
            );
        }
    }
    let r8 = buf
        .iter()
        .map(|&c| if (c & 0x00FF_FFFF) != 0 { 255 } else { 0 })
        .collect();
    HexMotifAtlas {
        width: cw,
        height: ch,
        radius: (radius_out * SS as f64).round() as usize,
        margin: margin_out * SS,
        cols,
        rows,
        r8,
    }
}

/// Render one hexagonal motif cell (shape + ink) into a small shm thumbnail.
#[allow(clippy::too_many_arguments)]
pub fn hex_tile_shm(
    shape: HexShape,
    design: usize,
    radius: usize,
    fg: u32,
    bg: u32,
    invert: bool,
    shape_rotation: u8,
    design_rotation: u8,
) -> (usize, usize, Vec<u8>) {
    let radius = radius.max(4);
    let margin = ((OVERFLOW_SCALE * radius as f64).ceil() as usize).max(1) + 1;
    let w = 2 * radius + 2 * margin;
    let h = w;
    let cell = HexCell {
        cx: w as f64 / 2.0,
        cy: h as f64 / 2.0,
        rx: radius as f64,
        ry: radius as f64,
        shape,
        design: design as u8,
        shape_rotation,
        design_rotation,
        mirror: 0,
        invert,
        depth: usize::from(invert),
        changed: false,
        group: 0,
        parent: None,
        group_size: 0,
    };
    let cw = w * SS;
    let ch = h * SS;
    let mut buf = vec![bg; cw * ch];
    let clip = Clip {
        x0: 0,
        y0: 0,
        x1: cw,
        y1: ch,
    };
    crate::hex::draw::draw_cell(&mut buf, w, h, &cell, 0.0, 0.0, fg, clip);
    (w, h, downsample_full_buf(&buf, w, h))
}
