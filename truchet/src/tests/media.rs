use crate::media::tile_shm;
use crate::motifs::CARLSON_MOTIFS;

#[test]
fn tile_shm_renders_each_motif() {
    for motif in 0..CARLSON_MOTIFS.len() {
        let (w, h, shm) = tile_shm(motif, 48, 0xFF00_0000, 0xFFFF_FFFF, false);
        assert_eq!(shm.len(), w * h * 4);
        let ink = shm.chunks_exact(4).filter(|p| p[0] < 128).count();
        assert!(ink > 0, "motif {motif} rendered nothing");
    }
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
