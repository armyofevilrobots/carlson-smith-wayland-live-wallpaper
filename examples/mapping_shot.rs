//! Render animation frames of the pattern under one screen mapping, for the
//! README's mapping preview GIFs (`media/mapping-<name>.gif`).
//!
//! Usage: mapping_shot <out_dir> <mapping> <width> <height> <frames> [theme]
//!
//! Every mapping uses the same pattern configuration so the previews can be
//! compared directly: 128px tiles, 3 passes, probability 0.8, mirrored
//! (`symmetric-in`) subdivision, `+` excluded, `gruvbox-dark` by default. The
//! `sinusoidal-angle` preview uses 45 degrees.
//!
//! Each captured frame is followed by `rotate(4)` + `mutate(2)`, matching the
//! theme screenshots; `tools/gen_media.py` turns the frames into a seamless
//! ping-pong GIF.

use carlson_wallpaper::settings::theme::ThemeArg;
use carlson_wallpaper::settings::{
    motif_index, parse_color, Config, Mapping, SubdivisionStrategy, BLANK_MOTIF_BIT,
};
use carlson_wallpaper::truchet::rng::stable_seed;
use carlson_wallpaper::{png, truchet::Pattern};
use clap::ValueEnum;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 7 {
        eprintln!("usage: mapping_shot <out_dir> <mapping> <width> <height> <frames> [theme]");
        std::process::exit(2);
    }
    let out_dir = &args[1];
    let Some(mapping) = <Mapping as ValueEnum>::from_str(&args[2], true).ok() else {
        eprintln!("unknown mapping '{}'", args[2]);
        std::process::exit(2);
    };
    let w: usize = args[3].parse()?;
    let h: usize = args[4].parse()?;
    let frames: usize = args[5].parse()?;
    let theme_name = args.get(6).map(String::as_str).unwrap_or("gruvbox-dark");
    let Some(theme) = <ThemeArg as ValueEnum>::from_str(theme_name, true).ok() else {
        eprintln!("unknown theme '{theme_name}'");
        std::process::exit(2);
    };
    let (fg_s, bg_s) = theme.colors();
    let fg = parse_color(fg_s)?;
    let bg = parse_color(bg_s)?;

    let cfg = Config {
        base: 128,
        passes: 3,
        probability: 0.8,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        fg,
        bg,
        debug_tiles: false,
        excluded: BLANK_MOTIF_BIT | (1u16 << motif_index("+").unwrap()),
        mappings: carlson_wallpaper::settings::MappingChain::single(
            carlson_wallpaper::settings::MappingSpec {
                mapping,
                spin_rate: if mapping == Mapping::Spin { 0.25 } else { 0.0 },
                zoom_amplitude: 1.5,
                zoom_rate: if mapping == Mapping::Zoom { 0.5 } else { 0.0 },
                sinusoidal_amplitude: 0.25,
                sinusoidal_scale: 1.0,
                sinusoidal_angle: if mapping == Mapping::SinusoidalAngle {
                    45.0
                } else {
                    0.0
                },
                sinusoidal_cycle: if matches!(
                    mapping,
                    Mapping::Sinusoidal | Mapping::SinusoidalAngle
                ) {
                    0.5
                } else {
                    0.0
                },
                perlin_rate: if mapping == Mapping::PerlinDisplacement {
                    0.5
                } else {
                    0.0
                },
                ..carlson_wallpaper::settings::MappingSpec::default()
            },
        ),
        ..Config::default()
    };
    std::fs::create_dir_all(out_dir)?;
    let mut pattern = Pattern::with_seed(w, h, cfg, stable_seed(w, h));
    for i in 0..frames {
        // Animate the mapping itself (spin, waves, crawling Perlin) in step
        // with the tile animation (0.1 s per captured frame).
        pattern.set_animation_time(i as f64 * 0.1);
        // The live animation throttles warp refreshes; offline frames must be
        // current, so force one before capturing.
        pattern.refresh_warp_now();
        let rgba = png::from_shm(&pattern.downsample_full());
        let path = format!("{out_dir}/frame{i:03}.png");
        png::write(&path, w, h, &rgba)?;
        // Advance the animation like the live daemon does.
        pattern.rotate(4);
        pattern.mutate(2);
    }
    eprintln!("wrote {frames} frames to {out_dir} ({w}x{h}, {mapping:?})");
    Ok(())
}
