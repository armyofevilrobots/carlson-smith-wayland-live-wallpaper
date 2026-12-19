# Carlson Smith Animated Wallpaper for Wayland
Looks great with niri/hyprland/sway/etc.

![Animated demo](media/animated.gif)

<a href="media/screen-catppuccin-frappe.png?raw=1"><img src="media/screen-catppuccin-frappe.png" alt="Catppuccin Frappe" width="256"></a> <a href="media/screen-catppuccin-latte.png?raw=1"><img src="media/screen-catppuccin-latte.png" alt="Catppuccin Latte" width="256"></a> <a href="media/screen-catppuccin-macchiato.png?raw=1"><img src="media/screen-catppuccin-macchiato.png" alt="Catppuccin Macchiato" width="256"></a> <a href="media/screen-catppuccin-mocha.png?raw=1"><img src="media/screen-catppuccin-mocha.png" alt="Catppuccin Mocha" width="256"></a> <a href="media/screen-gruvbox-dark.png?raw=1"><img src="media/screen-gruvbox-dark.png" alt="Gruvbox Dark" width="256"></a> <a href="media/screen-gruvbox-light.png?raw=1"><img src="media/screen-gruvbox-light.png" alt="Gruvbox Light" width="256"></a> <a href="media/screen-nord.png?raw=1"><img src="media/screen-nord.png" alt="Nord" width="256"></a> <a href="media/screen-nord-dark.png?raw=1"><img src="media/screen-nord-dark.png" alt="Nord Dark" width="256"></a> <a href="media/screen-nord-light.png?raw=1"><img src="media/screen-nord-light.png" alt="Nord Light" width="256"></a>

Animated wallpaper for Wayland/Niri/etc. Displays Carlson-Smith truchets with a variety of scales and themes.

## Usage

```text
Wayland layer-shell background with a Carlson multi-scale Truchet pattern

Usage: carlson-smith-wayland-live-wallpaper [OPTIONS]

Options:
      --sheet <SHEET>
          Write a debug contact sheet of Carlson's 15 tile motifs to this PNG and exit

      --dump <DUMP>
          Render a single static frame to this PNG and exit (uses --width/--height)

      --width <WIDTH>
          Width for --dump (pixels)
          
          [default: 1920]

      --height <HEIGHT>
          Height for --dump (pixels)
          
          [default: 1080]

      --gradient <GRADIENT>
          Gradient controlling subdivision probability: horizontal (left/right) or radial (radius/radius-inv)
          
          [default: none]
          [possible values: none, left, right, radius, radius-inv]

      --probability <PROBABILITY>
          Base subdivision probability (0.0-1.0), multiplied by gradient factor
          
          [default: 0.5]

      --tile-size <TILE_SIZE>
          Size of the largest (level 0) tile in pixels
          
          [default: 128]

      --theme <THEME>
          Color theme (sets default fg/bg colors)
          
          [possible values: nord, nord-dark, nord-light, catppuccin-mocha, catppuccin-macchiato, catppuccin-frappe, catppuccin-latte, gruvbox-dark, gruvbox-light]

      --fg <FG>
          Foreground (ink/shape) color: #rrggbb or a named color. Overrides --theme

      --bg <BG>
          Background color: #rrggbb or a named color. Overrides --theme

      --passes <PASSES>
          Number of subdivision passes (levels added beyond the base grid)
          
          [default: 3]

      --rotation-rate <ROTATION_RATE>
          Random tiles to rotate 90 degrees per second (0 = static)
          
          [default: 0]

      --rotation-type <ROTATION_TYPE>
          How rotations are scheduled: `batch` (all per second at once) or `continuous` (one tile at a time, evenly spaced)

          Possible values:
          - batch:      Apply `*-rate` operations in one batch each second (default)
          - continuous: Apply one operation at a time, spaced evenly to match `*-rate` per second
          
          [default: batch]

      --mutation-rate <MUTATION_RATE>
          Tiles to mutate per second (subdivide or rejoin; 0 = disabled)
          
          [default: 0]

      --mutation-type <MUTATION_TYPE>
          How mutations are scheduled: `batch` or `continuous`

          Possible values:
          - batch:      Apply `*-rate` operations in one batch each second (default)
          - continuous: Apply one operation at a time, spaced evenly to match `*-rate` per second
          
          [default: batch]

      --debug-tiles
          Draw a 1px red border around tiles that have been rotated

      --exclude <EXCLUDE>
          Comma-separated tile names to exclude from the background (and their inverses).
          
          A leading comma is ignored, so `--exclude ,-` excludes only the `-` tile.

  -h, --help
          Print help (see a summary with '-h')
```

## Reference

Based on Christopher Carlson's [Multi-Scale Truchet Patterns](https://christophercarlson.com/portfolio/multi-scale-truchet-patterns/).

## Tile motifs

The 15 motifs used by the wallpaper, labeled with Carlson's ASCII short names (generated with `--sheet`). These are the names accepted by `--exclude`:

![Carlson's 15 tile motifs with names](media/contact-sheet.png)

## AI disclosure

This project was developed with assistance from an LLM-based coding agent.

- **Model:** Big Pickle (`opencode/big-pickle`)
- **Harness/agent:** OpenCode
