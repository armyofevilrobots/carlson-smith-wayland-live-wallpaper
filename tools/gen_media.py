#!/usr/bin/env python3
"""Regenerate the media/ previews: animated.gif, the theme screenshots and the
mapping previews.

Each theme screenshot is an animated, seamless ping-pong loop (forward then
backward, so the last frame is adjacent to the first): the truchet pattern
animates behind the egui Settings UI, which is composited on top by
examples/theme_shot and labeled with the theme name.

Each mapping preview is an animated, seamless ping-pong loop (the same method
as the theme screenshots) of the pattern under one `--mapping` value,
`media/mapping-<name>.gif`, captioned with the mapping name.

The tiling previews (`media/tiling-<tiling>.gif`) show the regular square
Carlson-Smith tiling and the hexagonal Carlson-Smith tiling using the same
pattern configuration, animated as a seamless ping-pong loop.

Usage: python3 tools/gen_media.py [mappings|tiling]
"""

import shutil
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

# Forward frames per screenshot; the GIF plays them forward then backward.
SHOT_FRAMES = 8
SHOT_MS = 120
# One palette for all frames (no per-frame flicker), no dithering (small files).
SHOT_COLORS = 64

# Animated mapping preview tiles: (CLI mapping name, caption).
MAPPING_W, MAPPING_H = 1024, 576
MAPPING_THEME = "gruvbox-dark"
TILINGS = [
    ("carlson-smith", "Carlson-Smith"),
    ("hexagonal-carlson-smith", "Hexagonal Carlson-Smith"),
]
MAPPINGS = [
    ("linear", "Linear"),
    ("hyperbolic", "Hyperbolic"),
    ("gravity", "Gravity"),
    ("spin", "Spin"),
    ("zoom", "Zoom"),
    ("sinusoidal", "Sinusoidal"),
    ("sinusoidal-angle", "Sinusoidal-angle (45°)"),
    ("perlin-displacement", "Perlin-displacement"),
]

GIF_W, GIF_H, GIF_FRAMES = 800, 600, 50


def theme_names() -> list[str]:
    """CLI theme names, parsed from the ThemeArg enum (the authoritative list)."""
    import re
    text = (REPO / "src" / "settings" / "theme.rs").read_text()
    return re.findall(r'#\[value\(name = "([^"]+)"\)\]', text)


def draw_label(image: Image.Image, text: str) -> Image.Image:
    """Return `image` with the theme-name caption in the bottom-left corner.

    The caption wraps onto a second line when it would not fit, and the
    bubble grows to fit it (equal left/right padding). It is drawn on top of
    everything else, including the Settings UI.
    """
    base = image.convert("RGBA")
    overlay = Image.new("RGBA", base.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)
    # Caption for the 128px-wide README previews (1/8 scale).
    font = ImageFont.truetype(FONT, 56)
    pad_x, pad_y = 31, 20
    margin = 22
    spacing = 6

    max_text_w = base.width - 2 * margin - 2 * pad_x
    lines: list[str] = []
    current = ""
    for word in text.split():
        candidate = f"{current} {word}".strip()
        box = draw.textbbox((0, 0), candidate, font=font)
        if current and box[2] - box[0] > max_text_w:
            lines.append(current)
            current = word
        else:
            current = candidate
    if current:
        lines.append(current)

    joined = "\n".join(lines)
    box = draw.multiline_textbbox((0, 0), joined, font=font, spacing=spacing)
    tw, th = box[2] - box[0], box[3] - box[1]
    x = margin
    y = base.height - margin - th - 2 * pad_y
    draw.rounded_rectangle(
        (x, y, x + tw + 2 * pad_x, y + th + 2 * pad_y),
        radius=14, fill=(0, 0, 0, 170),
    )
    draw.multiline_text(
        (x + pad_x - box[0], y + pad_y - box[1]),
        joined,
        font=font,
        fill=(255, 255, 255, 255),
        spacing=spacing,
    )
    return Image.alpha_composite(base, overlay).convert("RGB")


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


def save_pingpong_gif(frames: list[Image.Image], out: Path) -> None:
    """Save `frames` as a seamless ping-pong GIF with one global palette.

    The loop plays the frames forward then backward (without repeating the
    endpoints), so the last frame is adjacent to the first and the loop is
    seamless. A single palette for all frames avoids per-frame flicker; no
    dithering keeps the files small.
    """
    loop = frames + list(reversed(frames[1:-1]))
    palette = loop[0].quantize(
        colors=SHOT_COLORS, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE
    )
    quantized = [f.quantize(palette=palette, dither=Image.Dither.NONE) for f in loop]
    quantized[0].save(
        out,
        save_all=True,
        append_images=quantized[1:],
        duration=SHOT_MS,
        loop=0,
        optimize=True,
    )


def gen_theme_shot(theme: str) -> None:
    """Render one theme's animated screenshot (seamless ping-pong GIF)."""
    out = MEDIA / f"screen-{theme}.gif"
    frames_dir = Path("/tmp/opencode/shot-frames") / theme
    if frames_dir.exists():
        for f in frames_dir.glob("frame*.png"):
            f.unlink()
    cmd = [
        str(BIN / "examples/theme_shot"), theme, str(frames_dir),
        str(PATTERN_W), str(PATTERN_H), str(UI_W), str(UI_H), str(SHOT_FRAMES),
    ]
    try:
        subprocess.run(cmd, check=True, cwd=REPO, stderr=subprocess.PIPE)
    except subprocess.CalledProcessError as e:
        sys.stderr.write(e.stderr.decode(errors="replace"))
        subprocess.run(cmd, check=True, cwd=REPO)

    forward = [
        draw_label(Image.open(p).convert("RGB"), display_name(theme))
        for p in sorted(frames_dir.glob("frame*.png"))
    ]
    save_pingpong_gif(forward, out)
    for f in frames_dir.glob("frame*.png"):
        f.unlink()
    frames_dir.rmdir()


def gen_mapping_gifs() -> None:
    """Render one animated, captioned preview GIF per screen mapping into
    media/mapping-<name>.gif (seamless ping-pong, like the theme tiles)."""
    frames_root = Path("/tmp/opencode/mapping-frames")
    if frames_root.exists():
        shutil.rmtree(frames_root)
    for name, label in MAPPINGS:
        frames_dir = frames_root / name
        cmd = [
            str(BIN / "examples/mapping_shot"),
            str(frames_dir), name,
            str(MAPPING_W), str(MAPPING_H), str(SHOT_FRAMES), MAPPING_THEME,
        ]
        subprocess.run(cmd, check=True, cwd=REPO, stdout=subprocess.DEVNULL)
        forward = [
            draw_label(Image.open(p).convert("RGB"), label)
            for p in sorted(frames_dir.glob("frame*.png"))
        ]
        out = MEDIA / f"mapping-{name}.gif"
        save_pingpong_gif(forward, out)
        print(f"wrote {out}")
    shutil.rmtree(frames_root, ignore_errors=True)


def gen_tiling_gifs() -> None:
    """Render the two tiling preview GIFs, using the same ping-pong helper."""
    frames_root = Path("/tmp/opencode/tiling-frames")
    if frames_root.exists():
        shutil.rmtree(frames_root)
    for name, label in TILINGS:
        frames_dir = frames_root / name
        cmd = [
            str(BIN / "examples/tiling_shot"),
            str(frames_dir), name,
            str(MAPPING_W), str(MAPPING_H), str(SHOT_FRAMES), MAPPING_THEME,
        ]
        subprocess.run(cmd, check=True, cwd=REPO, stdout=subprocess.DEVNULL)
        forward = [
            draw_label(Image.open(p).convert("RGB"), label)
            for p in sorted(frames_dir.glob("frame*.png"))
        ]
        out = MEDIA / f"tiling-{name}.gif"
        save_pingpong_gif(forward, out)
        print(f"wrote {out}")
    shutil.rmtree(frames_root, ignore_errors=True)


def main() -> None:
    if len(sys.argv) > 1 and sys.argv[1] == "mappings":
        gen_mapping_gifs()
        return
    if len(sys.argv) > 1 and sys.argv[1] == "tiling":
        gen_tiling_gifs()
        return
    names = theme_names()
    print(f"{len(names)} themes")
    gen_gif("#2e3440", "#3b4252")  # nord-dark
    for i, theme in enumerate(sorted(names), 1):
        gen_theme_shot(theme)
        if i % 20 == 0:
            print(f"  {i}/{len(names)}")
    gen_mapping_gifs()
    gen_tiling_gifs()
    print(f"wrote {len(names)} theme screenshots in {MEDIA}")


if __name__ == "__main__":
    sys.exit(main())
