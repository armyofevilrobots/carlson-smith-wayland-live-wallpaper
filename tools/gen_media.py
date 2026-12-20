#!/usr/bin/env python3
"""Regenerate media/animated.gif and all media/screen-*.png theme thumbnails.

Thumbnails are the truchet pattern with the egui Settings UI composited on
top (via examples/theme_shot), labeled with the theme name like before.

Usage: python3 tools/gen_media.py
"""

import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

REPO = Path(__file__).resolve().parent.parent
MEDIA = REPO / "media"
BIN = REPO / "target" / "release"
FONT = "/usr/share/fonts/adobe-source-code-pro/SourceCodePro-Medium.otf"

# Patterns and the settings UI render at these sizes; the README shows 256 wide.
PATTERN_W, PATTERN_H = 1024, 768
UI_W, UI_H = 420, 620
UI_MARGIN = 24

GIF_W, GIF_H, GIF_FRAMES = 800, 600, 50


def theme_names() -> list[str]:
    """CLI theme names, parsed from the generated palette table (skips 'default')."""
    import re
    text = (REPO / "src" / "settings" / "theme_palette.rs").read_text()
    names = re.findall(r'^    \("([^"]+)", &\[', text, re.M)
    return [n for n in names if n != "default"]


def label(path: Path, text: str) -> None:
    base = Image.open(path).convert("RGBA")
    overlay = Image.new("RGBA", base.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)
    font = ImageFont.truetype(FONT, 40)
    box = draw.textbbox((0, 0), text, font=font)
    tw, th = box[2] - box[0], box[3] - box[1]
    pad_x, pad_y = 22, 14
    x, y = 24, base.height - 24 - th - 2 * pad_y
    draw.rounded_rectangle(
        (x, y, x + tw + 2 * pad_x, y + th + 2 * pad_y),
        radius=10, fill=(0, 0, 0, 170),
    )
    draw.text((x + pad_x - box[0], y + pad_y - box[1]), text, font=font, fill=(255, 255, 255, 255))
    Image.alpha_composite(base, overlay).convert("RGB").save(path, optimize=True)


def display_name(theme: str) -> str:
    return " ".join(w.capitalize() for w in theme.split("-"))


def gen_gif(fg: str, bg: str) -> None:
    frames_dir = Path("/tmp/opencode/media-frames")
    frames_dir.mkdir(parents=True, exist_ok=True)
    for f in frames_dir.glob("frame*.png"):
        f.unlink()
    subprocess.run(
        [str(BIN / "examples/animate"), str(frames_dir), str(GIF_W), str(GIF_H),
         str(GIF_FRAMES), fg, bg],
        check=True, cwd=REPO,
    )
    frames = [Image.open(p).convert("RGB") for p in sorted(frames_dir.glob("frame*.png"))]
    palindrome = frames + list(reversed(frames[1:-1]))
    out = MEDIA / "animated.gif"
    palindrome[0].save(out, save_all=True, append_images=palindrome[1:], duration=100, loop=0, optimize=True)
    print(f"wrote {out} ({len(palindrome)} frames)")


def main() -> None:
    names = theme_names()
    print(f"{len(names)} themes")
    fg, bg = ("#2e3440", "#3b4252")  # nord-dark, matching the daemon's theme

    gen_gif(fg, bg)

    for i, theme in enumerate(sorted(names), 1):
        out = MEDIA / f"screen-{theme}.png"
        cmd = [
            str(BIN / "examples/theme_shot"), theme, str(out),
            str(PATTERN_W), str(PATTERN_H), str(UI_W), str(UI_H),
        ]
        # Headless EGL can flake under GPU load; retry once with stderr visible.
        try:
            subprocess.run(cmd, check=True, cwd=REPO, stderr=subprocess.PIPE)
        except subprocess.CalledProcessError as e:
            sys.stderr.write(e.stderr.decode(errors="replace"))
            subprocess.run(cmd, check=True, cwd=REPO)
        label(out, display_name(theme))
        if i % 20 == 0:
            print(f"  {i}/{len(names)}")

    print(f"wrote {len(names)} thumbnails in {MEDIA}")


if __name__ == "__main__":
    sys.exit(main())
