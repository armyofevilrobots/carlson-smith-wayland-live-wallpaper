use crate::media::tile_shm;
use crate::motifs::{BLANK_MOTIF_INDEX, BLANK_MOTIF_NAME, CARLSON_MOTIF_NAMES, CARLSON_MOTIFS};

#[test]
fn tile_shm_renders_each_motif() {
    for motif in 0..CARLSON_MOTIFS.len() {
        let (w, h, shm) = tile_shm(motif, 48, 0xFF00_0000, 0xFFFF_FFFF, false);
        assert_eq!(shm.len(), w * h * 4);
        let ink = shm.chunks_exact(4).filter(|p| p[0] < 128).count();
        if CARLSON_MOTIF_NAMES[motif] == BLANK_MOTIF_NAME {
            assert_eq!(motif, BLANK_MOTIF_INDEX);
            assert_eq!(ink, 0, "the blank motif must draw no ink");
        } else {
            assert!(ink > 0, "motif {motif} rendered nothing");
        }
    }
}

#[test]
fn blank_motif_draws_nothing() {
    use crate::media::tile_shm;
    let size = 64usize;
    let margin = crate::raster::overflow_margin(size);
    let w = size + 2 * margin;
    // The blank motif has no polygons: the tile is completely transparent.
    assert!(crate::motifs::tile_polygons(&[]).is_empty());
    // tile_shm's canvas starts as bg; drawing nothing leaves it all bg, for
    // both normal and inverted (odd-depth) tiles.
    for invert in [false, true] {
        let (_, _, shm) = tile_shm(BLANK_MOTIF_INDEX, size, 0xFF00_0000, 0xFFFF_FFFF, invert);
        assert_eq!(shm.len(), w * w * 4);
        assert!(
            shm.chunks_exact(4).all(|p| p == [0xFF, 0xFF, 0xFF, 0xFF]),
            "blank tile must draw nothing (invert={invert})"
        );
    }
    // Drawing the blank motif over existing pixels leaves them untouched.
    let mut buf = vec![0xFF11_2233u32; w * crate::SS * w * crate::SS];
    let before = buf.clone();
    let polys = crate::motifs::tile_polygons(&[]);
    let clip = crate::raster::Clip { x0: 0, y0: 0, x1: w * crate::SS, y1: w * crate::SS };
    crate::tiles::draw_tile(
        &mut buf, w, w, margin, margin, size, false, 0, 0,
        0xFF00_0000, 0xFFFF_FFFF, &polys, clip,
    );
    assert_eq!(buf, before, "blank tile must not change any pixel");
}

#[test]
fn render_mosaic_draws_into_one_canvas() {
    use crate::media::{render_mosaic, MosaicTile};
    let tiles = [
        MosaicTile { x: 0, y: 0, size: 128, motif: 0, invert: false, rot: 0 },
        MosaicTile { x: 128, y: 0, size: 128, motif: 3, invert: false, rot: 1 },
        MosaicTile { x: 0, y: 128, size: 128, motif: 6, invert: false, rot: 2 },
        // Bottom-right decomposed one level (inverted by parity).
        MosaicTile { x: 128, y: 128, size: 64, motif: 9, invert: true, rot: 0 },
        MosaicTile { x: 192, y: 128, size: 64, motif: 1, invert: true, rot: 0 },
        MosaicTile { x: 128, y: 192, size: 64, motif: 11, invert: true, rot: 0 },
        MosaicTile { x: 192, y: 192, size: 64, motif: 14, invert: true, rot: 0 },
    ];
    let shm = render_mosaic(256, 256, &tiles, 0xFF00_0000, 0xFF_22_30_4F);
    assert_eq!(shm.len(), 256 * 256 * 4);
    let ink = shm.chunks_exact(4).filter(|p| p[0] < 64).count();
    assert!(ink > 0, "mosaic rendered no ink");
}
