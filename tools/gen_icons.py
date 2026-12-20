#!/usr/bin/env python3
"""Generate the application icon set in media/icons/.

The 256x256 base icon (a 2x2 Carlson tile mosaic with the bottom-right tile
decomposed one level) is rendered by the Rust example, which reuses the real
pattern engine: `examples/motif_icon.rs`.

Static icons, for both applications:
  csw-live-wallpaper.png          (256, used by Icon= in the .desktop file)
  csw-live-wallpaper-{128,64,32}.png
  csw-wallpaper-settings.png     (same mosaic + the settings glyph top-right)
  csw-wallpaper-settings-{128,64,32}.png

Animated icons (256, seamless ping-pong loops like media/animated.gif):
  csw-live-wallpaper.gif          (tiles rotate 0->90->180->270->180->90->0)
  csw-wallpaper-settings.gif     (same, settings glyph rocking in step)

Usage: python3 tools/gen_icons.py
"""

import math
import subprocess
from pathlib import Path

from PIL import Image, ImageDraw

REPO = Path(__file__).resolve().parent.parent
OUT = REPO / "media" / "icons"
EXAMPLE = REPO / "target" / "release" / "examples" / "motif_icon"

# White ink on navy reads far better at 32px than the app's default black ink.
FG = "#eceff4"
BG = "#22304f"

SIZES = (128, 64, 32)

# Quarter-turns for the ping-pong loop; the last frame is adjacent to the first,
# so playback is seamless.
TURNS = (0, 1, 2, 3, 2, 1)
FRAME_MS = 120

# Settings glyph drawn over the top-right corner. Source: the "settings"
# icon from iconsdb.com (gray), vendored as an asset so builds need no network.
SETTINGS_SRC = REPO / "tools" / "assets" / "settings-25-xxl.png"
SETTINGS_SIZE = 112
SETTINGS_CENTER = (256 - 58, 58)


def draw_gear(icon: Image.Image, angle_deg: float = 0.0) -> Image.Image:
    """Overlay the settings glyph on the top-right corner."""
    src = Image.open(SETTINGS_SRC).convert("RGBA")
    if angle_deg:
        # Rotate at full resolution, then downscale for a smooth edge.
        src = src.rotate(angle_deg, resample=Image.BICUBIC)
    src = src.resize((SETTINGS_SIZE, SETTINGS_SIZE), Image.LANCZOS)

    out = icon.convert("RGBA").copy()
    layer = Image.new("RGBA", out.size, (0, 0, 0, 0))
    cx, cy = SETTINGS_CENTER
    layer.paste(src, (cx - SETTINGS_SIZE // 2, cy - SETTINGS_SIZE // 2), src)
    out.alpha_composite(layer)
    return out.convert("RGB")


def render_base(turn: int, out: Path) -> Image.Image:
    """Render the 256px mosaic at a given quarter-turn rotation."""
    subprocess.run(
        [str(EXAMPLE), str(out), FG, BG, str(turn)], check=True, cwd=REPO
    )
    return Image.open(out).convert("RGB")


def save_loop(frames: list[Image.Image], path: Path) -> None:
    """Save a ping-pong-friendly loop as an optimized GIF."""
    frames[0].save(
        path,
        save_all=True,
        append_images=frames[1:],
        duration=FRAME_MS,
        loop=0,
        optimize=True,
    )


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    tmp = Path("/tmp/opencode/icon-frames")
    tmp.mkdir(parents=True, exist_ok=True)

    # Static 256 icons (first frame of the loop).
    plain = render_base(0, tmp / "base.png")
    plain.save(OUT / "csw-live-wallpaper.png", optimize=True)
    gear = draw_gear(plain)
    gear.save(OUT / "csw-wallpaper-settings.png", optimize=True)

    # Static downscales.
    for size in SIZES:
        plain.resize((size, size), Image.LANCZOS).save(
            OUT / f"csw-live-wallpaper-{size}.png", optimize=True
        )
        gear.resize((size, size), Image.LANCZOS).save(
            OUT / f"csw-wallpaper-settings-{size}.png", optimize=True
        )

    # Animated 256 icons: tiles rotate quarter-turns, gear rocks with them.
    plain_frames = []
    gear_frames = []
    for turn in TURNS:
        frame = render_base(turn, tmp / f"turn{turn}.png")
        plain_frames.append(frame)
        gear_frames.append(draw_gear(frame, angle_deg=turn * 15))
    save_loop(plain_frames, OUT / "csw-live-wallpaper.gif")
    save_loop(gear_frames, OUT / "csw-wallpaper-settings.gif")

    print(f"wrote icons to {OUT}")


if __name__ == "__main__":
    main()
