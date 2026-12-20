#!/usr/bin/env python3
"""Generate the application icon set in media/icons/.

The 256x256 base icon (a 2x2 Carlson tile mosaic with the bottom-right tile
decomposed one level) is rendered by the Rust example, which reuses the real
pattern engine: `examples/motif_icon.rs`.

Static icons, for both applications:
  csw-live-wallpaper.png          (256, used by Icon= in the .desktop file)
  csw-live-wallpaper-{128,64,32}.png
  csw-wallpaper-settings.png     (same mosaic + a gear over the top-right corner)
  csw-wallpaper-settings-{128,64,32}.png

Animated icons (256, seamless ping-pong loops like media/animated.gif):
  csw-live-wallpaper.gif          (tiles rotate 0->90->180->270->180->90->0)
  csw-wallpaper-settings.gif     (same, gear rocking in step)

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

GEAR_FILL = (215, 166, 87, 255)     # warm amber
GEAR_OUTLINE = (20, 22, 25, 255)    # near-black
GEAR_HOLE = (29, 32, 33, 255)       # dark hub


def draw_gear(icon: Image.Image, angle_deg: float = 0.0) -> Image.Image:
    """Overlay a gear on the top-right corner with 4x supersampling."""
    ss = 4
    size = icon.width
    layer = Image.new("RGBA", (size * ss, size * ss), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)

    cx, cy = (size - 58) * ss, 58 * ss
    teeth = 8
    body, tooth, hole = 34 * ss, 50 * ss, 13 * ss
    half_w = 9 * ss
    offset = math.radians(angle_deg)

    def gear(r_in: int, r_out: int, half: int, fill) -> None:
        draw.ellipse((cx - r_in, cy - r_in, cx + r_in, cy + r_in), fill=fill)
        for k in range(teeth):
            a = offset + k * math.tau / teeth
            ca, sa = math.cos(a), math.sin(a)
            # Tooth quad: inner edge along the radial direction, rounded tip.
            pts = [
                (cx + ca * r_in - sa * half, cy + sa * r_in + ca * half),
                (cx + ca * r_out - sa * half, cy + sa * r_out + ca * half),
                (cx + ca * r_out + sa * half, cy + sa * r_out - ca * half),
                (cx + ca * r_in + sa * half, cy + sa * r_in - ca * half),
            ]
            draw.polygon(pts, fill=fill)
            draw.ellipse(
                (cx + ca * r_out - half, cy + sa * r_out - half,
                 cx + ca * r_out + half, cy + sa * r_out + half),
                fill=fill,
            )

    # Outline, then fill, then the hub hole.
    gear(body + 3 * ss, tooth + 3 * ss, half_w + 2 * ss, GEAR_OUTLINE)
    gear(body, tooth, half_w, GEAR_FILL)
    draw.ellipse((cx - hole, cy - hole, cx + hole, cy + hole), fill=GEAR_HOLE)

    layer = layer.resize((size, size), Image.LANCZOS)
    out = icon.convert("RGBA").copy()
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
