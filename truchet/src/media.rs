//! Offline outputs: a single frame, a motif thumbnail, a tile mosaic and the
//! debug contact sheet.

use crate::config::Config;
use crate::motifs::{tile_polygons, CARLSON_MOTIFS};
use crate::pattern::Pattern;
use crate::raster::{downsample_full_buf, overflow_margin, Clip};
use crate::tiles::draw_tile;
use crate::SS;

// The reference figure uses black ink on white tiles, surrounded by gray.
const SHEET_FG: u32 = 0xFF_00_00_00;
const SHEET_TILE_BG: u32 = 0xFF_FF_FF_FF;
const SHEET_CANVAS_BG: u32 = 0xFF_80_80_80;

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
        }
    }
    (w, h, downsample_full_buf(&buf, w, h))
}
