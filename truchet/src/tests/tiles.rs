use crate::motifs::{tile_polygons, CARLSON_MOTIFS};
use crate::raster::{overflow_margin, Clip};
use crate::tiles::draw_tile_offset;
use crate::SS;

/// The dirty-rect expansion must cover the real overhang of every motif,
/// or clipped arc polygons leave hard-edged artifacts at the rect border.
#[test]
fn overflow_margin_covers_every_motif() {
    let size = 96usize;
    let margin = overflow_margin(size) as f64;
    for (i, m) in CARLSON_MOTIFS.iter().enumerate() {
        let polys = tile_polygons(m);
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for (_, poly) in &polys {
            for &(x, y) in poly {
                lo = lo.min(x).min(y);
                hi = hi.max(x).max(y);
            }
        }
        let over = (-lo).max(hi - 1.0).max(0.0) * size as f64;
        println!("{} {m:?}: extent {lo:.3}..{hi:.3} -> overhang {over:.1}px (margin {margin})",
                 crate::CARLSON_MOTIF_NAMES[i]);
        assert!(over <= margin, "motif {} overhangs {over:.1}px > margin {margin}", i);
    }
}

/// Fully off-canvas polygons must terminate (a negative row bound used to
/// wrap to usize and spin forever).
#[test]
fn off_canvas_tiles_draw_nothing_and_terminate() {
    let (w, h) = (32, 32);
    let mut buf = vec![0u32; w * SS * h * SS];
    let polys = tile_polygons(CARLSON_MOTIFS[0]);
    let clip = Clip { x0: 0, y0: 0, x1: w * SS, y1: h * SS };
    for (ox, oy) in [(0.0, -100.0), (-100.0, 0.0), (100.0, 100.0)] {
        draw_tile_offset(
            &mut buf, w, h, 0, 0, ox, oy, 16, false, 0, 0,
            0xFF00_0000, 0xFFFF_FFFF, &polys, clip,
        );
    }
    assert!(buf.iter().all(|&c| c == 0), "off-canvas tile painted something");
}
