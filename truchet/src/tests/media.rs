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

#[test]
fn motif_atlas_has_transparent_outside_and_painted_cells() {
    use crate::media::{motif_atlas, MOTIF_ATLAS_COLS, MOTIF_ATLAS_ROWS};
    let atlas = motif_atlas(32);
    let cell = atlas.body + 2 * atlas.margin;
    assert_eq!(atlas.body, 64);
    assert!(atlas.margin >= 10);
    assert_eq!(atlas.width, MOTIF_ATLAS_COLS * cell);
    assert_eq!(atlas.height, MOTIF_ATLAS_ROWS * cell);
    assert_eq!(atlas.bgra.len(), atlas.width * atlas.height * 4);

    let px = |x: usize, y: usize| {
        let o = (y * atlas.width + x) * 4;
        [atlas.bgra[o], atlas.bgra[o + 1], atlas.bgra[o + 2], atlas.bgra[o + 3]]
    };
    // The outer corner of a cell is outside the padded tile body and stays
    // transparent (the tile background only paints the body + any overhang).
    assert_eq!(px(0, 0)[3], 0, "atlas corner must be transparent");
    // Interior of the first cell contains both tile background (opaque
    // black) and ink (opaque white).
    let body_x = atlas.margin + atlas.body / 2;
    let body_y = atlas.margin + atlas.body / 2;
    let mut opaque_black = 0usize;
    let mut opaque_white = 0usize;
    for y in atlas.margin..atlas.margin + atlas.body {
        for x in atlas.margin..atlas.margin + atlas.body {
            let p = px(x, y);
            assert_eq!(p[3], 0xFF, "tile body must be opaque at ({x},{y})");
            if p[0] == 0 && p[1] == 0 && p[2] == 0 {
                opaque_black += 1;
            } else if p[0] == 255 && p[1] == 255 && p[2] == 255 {
                opaque_white += 1;
            } else {
                panic!("unexpected atlas color at ({x},{y}): {p:?}");
            }
        }
    }
    assert!(opaque_black > 0 && opaque_white > 0, "first cell must have ink and background");
    // The centre of the body is inside the first cell.
    let _ = (body_x, body_y);

    // Every cell differs (16 distinct motifs).
    let mut cells: Vec<Vec<u8>> = Vec::new();
    for i in 0..16 {
        let col = i % MOTIF_ATLAS_COLS;
        let row = i / MOTIF_ATLAS_COLS;
        let x0 = col * cell;
        let y0 = row * cell;
        let mut bytes = Vec::new();
        for y in y0..y0 + cell {
            for x in x0..x0 + cell {
                let o = (y * atlas.width + x) * 4;
                bytes.extend_from_slice(&atlas.bgra[o..o + 4]);
            }
        }
        assert!(!cells.contains(&bytes), "duplicate atlas cell {i}");
        cells.push(bytes);
    }
}

#[test]
fn contact_sheets_draw_red_notional_boundaries() {
    let (w, h, shm) = crate::media::sheet();
    assert!(w > 0 && h > 0);
    assert_eq!(shm.len(), w * h * 4);
    let red = shm
        .chunks_exact(4)
        .filter(|p| *p == [0, 0, 255, 255])
        .count();
    let white = shm
        .chunks_exact(4)
        .filter(|p| *p == [255, 255, 255, 255])
        .count();
    let black = shm
        .chunks_exact(4)
        .filter(|p| *p == [0, 0, 0, 255])
        .count();
    assert!(red > 100, "square sheet has too few red outline pixels: {red}");
    assert!(white > 0 && black > 0, "square sheet is missing motif colors");

    let (w, h, shm) = crate::media::hex_sheet();
    assert_eq!((w, h), (696, 536));
    assert_eq!(shm.len(), w * h * 4);
    let red = shm
        .chunks_exact(4)
        .filter(|p| *p == [0, 0, 255, 255])
        .count();
    let white = shm
        .chunks_exact(4)
        .filter(|p| *p == [255, 255, 255, 255])
        .count();
    let black = shm
        .chunks_exact(4)
        .filter(|p| *p == [0, 0, 0, 255])
        .count();
    assert!(red > 100, "hex sheet has too few red outline pixels: {red}");
    assert!(white > 0 && black > 0, "hex sheet is missing motif colors");

    // The first hexagon is centred at (28 + 40, 28 + 40) = (68, 68) with
    // circumradius 40. Its vertices are at (108, 68) right, (28, 68) left,
    // and (48, 33.36) / (88, 33.36) on the top. The white circles have radius
    // side/3 = 40/3 and must be complete on all sides (including the top and
    // left vertices, which are outside the notional hex boundary but inside
    // the padded clip).
    let pixel = |x: usize, y: usize| {
        let o = (y * w + x) * 4;
        [shm[o], shm[o + 1], shm[o + 2], shm[o + 3]]
    };
    assert_eq!(
        pixel(118, 68),
        [255, 255, 255, 255],
        "hex right vertex white circle is missing"
    );
    assert_eq!(
        pixel(18, 68),
        [255, 255, 255, 255],
        "hex left vertex white circle is clipped"
    );
    assert_eq!(
        pixel(48, 23),
        [255, 255, 255, 255],
        "hex top-left vertex white circle is clipped"
    );
    assert_eq!(
        pixel(1, 68),
        [128, 128, 128, 255],
        "unexpected ink outside the padded cell"
    );
}
