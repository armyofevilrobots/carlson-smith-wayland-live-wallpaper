//! Render animation frames of the truchet pattern for `media/animated.gif`.
//!
//! Usage: animate <out_dir> <width> <height> <frames> <fg-hex> <bg-hex>
//!
//! Each frame advances the pattern like the live daemon's animation does
//! (4 quarter-turns + 2 resorptions), then writes `frameNNN.png`.

use carlson_wallpaper::settings::Config;
use carlson_wallpaper::truchet::rng::stable_seed;
use carlson_wallpaper::{png, truchet::Pattern};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 7 {
        eprintln!("usage: animate <out_dir> <w> <h> <frames> <fg> <bg>");
        std::process::exit(2);
    }
    let out_dir = &args[1];
    let w: usize = args[2].parse().unwrap();
    let h: usize = args[3].parse().unwrap();
    let frames: usize = args[4].parse().unwrap();
    let fg = carlson_wallpaper::settings::parse_color(&args[5]).unwrap();
    let bg = carlson_wallpaper::settings::parse_color(&args[6]).unwrap();

    let cfg = Config {
        base: 128,
        passes: 3,
        probability: 0.5,
        subdivision_strategy: carlson_wallpaper::settings::SubdivisionStrategy::None,
        fg,
        bg,
        debug_tiles: false,
        mapping: carlson_wallpaper::settings::Mapping::Linear,
        ..Config::default()
    };
    let mut pattern = Pattern::with_seed(w, h, cfg, stable_seed(w, h));
    for i in 0..frames {
        let rgba = png::from_shm(&pattern.downsample_full());
        let path = format!("{out_dir}/frame{i:03}.png");
        png::write(&path, w, h, &rgba).unwrap();
        // Advance one animation tick between captured frames.
        pattern.rotate(4);
        pattern.resorb(2);
    }
    eprintln!("wrote {frames} frames to {out_dir}");
}
