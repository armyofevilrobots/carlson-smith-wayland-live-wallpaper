#!/usr/bin/env python3
"""Generate the application icon set in media/icons/.

The 256x256 base icon (a 2x2 Carlson tile mosaic with the bottom-right tile
decomposed one level) is rendered by the Rust example, which reuses the real
pattern engine: `examples/motif_icon.rs`.

From that base we produce, for both applications:
  csw-live-wallpaper.png          (256, used by Icon= in the .desktop file)
  csw-live-wallpaper-{128,64,32}.png
  csw-wallpaper-settings.png     (same mosaic + a gear over the top-right corner)
  csw-wallpaper-settings-{128,64,32}.png

Usage: python3 tools/gen_icons.py
"""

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

GEAR_FILL = (215, 166, 87, 255)     # warm amber
GEAR_OUTLINE = (20, 22, 25, 255)    # near-black
GEAR_HOLE = (29, 32, 33, 255)       # dark hub


def draw_gear(icon: Image.Image) -> Image.Image:
    """Overlay a gear on the top-right corner with 4x supersampling."""
    ss = 4
    size = icon.width
    layer = Image.new("RGBA", (size * ss, size * ss), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)

    cx, cy = (size - 58) * ss, 58 * ss
    teeth = 8
    body, tooth, hole = 34 * ss, 50 * ss, 13 * ss
    half_w = 9 * ss

    def gear(r_in: int, r_out: int, half: int, fill) -> None:
        import math
        draw.ellipse(
            (cx - r_in, cy - r_in, cx + r_in, cy + r_in), fill=fill
        )
        for k in range(teeth):
            a = k * math.tau / teeth
            ca, sa = math.cos(a), math.sin(a)
            # tooth quad: inner edge along the radial direction, rounded tip.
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


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)

    base = OUT / "csw-live-wallpaper.png"
    subprocess.run(
        [str(EXAMPLE), str(base), FG, BG], check=True, cwd=REPO
    )

    plain = Image.open(base).convert("RGB")
    # The Rust PNG writer uses stored deflate; re-encode to shrink the file.
    plain.save(base, optimize=True)
    gear = draw_gear(plain)
    gear.save(OUT / "csw-wallpaper-settings.png", optimize=True)

    for size in SIZES:
        plain.resize((size, size), Image.LANCZOS).save(
            OUT / f"csw-live-wallpaper-{size}.png", optimize=True
        )
        gear.resize((size, size), Image.LANCZOS).save(
            OUT / f"csw-wallpaper-settings-{size}.png", optimize=True
        )

    print(f"wrote icons to {OUT}")


if __name__ == "__main__":
    main()
