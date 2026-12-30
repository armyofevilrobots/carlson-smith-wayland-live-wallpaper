//! Render the 256×256 application icon: a 2×2 mosaic of randomly selected
//! Carlson tiles whose bottom-right tile is decomposed one subdivision level
//! (its four children are drawn inverted, per the paper's parity rule).
//!
//! Usage: motif_icon <out.png> [fg] [bg] [turn] [seed]
//!
//! `turn` rotates every tile by that many quarter-turns (for the animated icon).
//!
//! Selection is seeded, so the same icon is reproduced every run.

use carlson_wallpaper::settings::{parse_color, BLANK_MOTIF_INDEX, CARLSON_MOTIFS};
use carlson_wallpaper::truchet::{render_mosaic, MosaicTile};
use carlson_wallpaper::png;

/// Fixed seed so the icon set is reproducible.
const SEED: u64 = 0x5750_1C0F;

/// splitmix64 (same algorithm as the pattern engine, kept local to this tool).
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).map(String::as_str).unwrap_or("media/icons/csw-live-wallpaper.png");
    let fg = parse_color(args.get(2).map(String::as_str).unwrap_or("#000000")).expect("fg color");
    let bg = parse_color(args.get(3).map(String::as_str).unwrap_or("#22304f")).expect("bg color");

    // Quarter-turn applied to every tile, used to animate the icon.
    let turn: u8 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(0);

    // Shuffled deck: the three outer tiles and four sub-tiles are all distinct.
    let seed = args.get(5).and_then(|v| v.parse().ok()).unwrap_or(SEED);
    let mut rng = Rng(seed);
    // The blank `0` motif is opt-in and not part of the app icon.
    let mut deck: Vec<usize> = (0..BLANK_MOTIF_INDEX.min(CARLSON_MOTIFS.len())).collect();
    for i in (1..deck.len()).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        deck.swap(i, j);
    }

    let half = 128;
    let quarter = half / 2;
    let mut tiles = vec![
        MosaicTile { x: 0, y: 0, size: half, motif: deck[0], invert: false, rot: turn },
        MosaicTile { x: half, y: 0, size: half, motif: deck[1], invert: false, rot: turn },
        MosaicTile { x: 0, y: half, size: half, motif: deck[2], invert: false, rot: turn },
    ];
    // Bottom-right tile decomposed one level: four children, inverted by parity.
    let mut sub = 3;
    for (dx, dy) in [(0, 0), (quarter, 0), (0, quarter), (quarter, quarter)] {
        tiles.push(MosaicTile {
            x: half + dx,
            y: half + dy,
            size: quarter,
            motif: deck[sub],
            invert: true,
            rot: turn,
        });
        sub += 1;
    }

    let shm = render_mosaic(256, 256, &tiles, fg, bg);
    png::write(out, 256, 256, &png::from_shm(&shm)).expect("write icon");
    eprintln!(
        "wrote {out} (256x256, turn {turn}; motifs {:?})",
        &deck[..7]
    );
}
