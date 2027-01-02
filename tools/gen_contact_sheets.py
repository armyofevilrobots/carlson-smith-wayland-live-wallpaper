#!/usr/bin/env python3
"""Generate the labelled README contact sheets.

Calls the release binary's `--sheet` output for both tilings (which draws the
notional tile boundaries in red) and adds motif-name labels:

  media/contact-sheet.png      (square Carlson-Smith, 16 motifs)
  media/hex-contact-sheet.png  (hexagonal families, 10 motifs)

Usage: python3 tools/gen_contact_sheets.py
"""

import os
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

REPO = Path(__file__).resolve().parent.parent
BIN = REPO / "target" / "release" / "carlson-smith-wayland-live-wallpaper"
MEDIA = REPO / "media"
FONT_PATH = "/usr/share/fonts/adobe-source-code-pro/SourceCodePro-Medium.otf"
FONT_SIZE = 22

# Match truchet::media::sheet() / hex_sheet() layout.
TILE = 80
SQUARE_GAP = 80
HEX_GAP = 80
MARGIN = 28

SQUARE_GROUPS = [4, 4, 2, 2, 3, 1]
SQUARE_NAMES = [
    "+.", "fnw", "fne", "tn", "-", "fse", "/", "te",
    "|", "+", "x.", "ts", "tw", "fsw", "\\", "0",
]

HEX_GROUPS = [4, 4, 2]
HEX_NAMES = [
    "hex-longdiv", "hex-shortdiv", "hex-sixdotsdonut", "hex-foureyes",
    "hex-sextopus", "hex-sextopusback", "diamond-shortarcs", "diamond-joinall",
    "tri-joinall", "tri-threedots",
]


def render_sheet(tiling: str, out_png: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="csw-sheet-") as tmp:
        raw = Path(tmp) / "sheet.png"
        env = dict(os.environ)
        env["XDG_CONFIG_HOME"] = str(Path(tmp) / "config")
        subprocess.run(
            [str(BIN), "--tiling", tiling, "--sheet", str(raw)],
            check=True,
            cwd=REPO,
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        img = Image.open(raw).convert("RGB")
    draw = ImageDraw.Draw(img)
    square = tiling == "carlson-smith"
    font_size = FONT_SIZE if square else 13
    font = ImageFont.truetype(FONT_PATH, font_size)
    cell = TILE + (SQUARE_GAP if square else HEX_GAP)
    margin = MARGIN
    groups = SQUARE_GROUPS if square else HEX_GROUPS
    names = SQUARE_NAMES if tiling == "carlson-smith" else HEX_NAMES
    index = 0
    for row, count in enumerate(groups):
        for col in range(count):
            name = names[index]
            index += 1
            cx = margin + col * cell + TILE // 2
            label_y = margin + row * cell + TILE + 40
            draw.text((cx, label_y), name, font=font, fill=(0, 0, 0), anchor="mt")
    img.save(out_png)
    print(f"wrote {out_png} ({img.width}x{img.height})")


def main() -> None:
    if not BIN.exists():
        raise SystemExit(f"missing release binary: {BIN} (run `cargo build --release`)")
    render_sheet("carlson-smith", MEDIA / "contact-sheet.png")
    render_sheet("hexagonal-carlson-smith", MEDIA / "hex-contact-sheet.png")


if __name__ == "__main__":
    main()
