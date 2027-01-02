# Skills / Notes — carlson-smith-wayland-live-wallpaper

Notes captured from building this project (Wayland layer-shell live wallpaper rendering a Carlson multi-scale Truchet pattern on niri/wlroots).

## Domain: Carlson multi-scale Truchet
- Based on Christopher Carlson, “Multi-Scale Truchet Patterns” (Bridges 2018) / reference `MultiScaleTruchetPatterns.wl` behavior.
- Start with a grid of base tiles (`--tile-size`), then run subdivision passes: each candidate tile subdivides into 4 with probability `clamp(--probability * subdivision_factor, 0..1)`.
- Subdivision strategy (`--subdivision-strategy`, config `subdivision_strategy`, older name `gradient` still accepted): `none = 1`. `left = 1 - t` (100% left, 0% right) and `right = t` over the full grid width. `radius` ramps linearly with distance from screen centre, normalised so the four corners reach 1.0; `radius-inv` inverts it. `symmetric-in` = same radial ramp as `radius-inv` (1 at centre, 0 at top-left corner), `symmetric-out` = same as `radius` — both build the pattern from the top-left quarter and mirror it. Clamp passes to `floor(log2(tile_size))`.
- Draw order: largest tiles first, smaller on top. Alternate fg/bg by subdivision depth (odd depth swaps).
- Motif = perfect matching of 8 edge connection points (2 per edge, at 1/3 and 2/3). Compute closed circuits by alternating internal/external connections; a circuit starting at an even-numbered point is ink, odd is background.
- Render circuits as arc polygons (circular arcs tangent to edge normals), filled with a **nonzero-winding** scanline rule (matches Mathematica `Polygon`; even-odd "xors" self-overlapping circuits and mangles tiles). 2x supersample then box-downsample for AA.
- Quarter-turn rotation is safe: connection points are invariant as a set under 0/90/180/270°, and arcs meet edges perpendicularly, so rotated tiles still join neighbors.
- The motif list is Carlson's 15 motifs plus a blank motif named `0` at index 15 (`BLANK_MOTIF_INDEX`, `BLANK_MOTIF_BIT`). `tile_polygons(&[])` returns no polygons, so the blank tile is completely transparent: nothing is drawn for it and whatever is underneath (the background at depth 0, or the parent tile when it is a subdivision child) shows through, for both normal and inverted tiles. The captured defaults are `Config::default().excluded = DEFAULT_EXCLUDED` (`1 << 9`, i.e. `+`) and `Settings::default().exclude = ["+"]`; `Settings::migrate` (config_version 1) still appends "0" to the exclude list of older config files. Use `1 << 15` / `BLANK_MOTIF_BIT` for the blank bit.

## Hexagonal Carlson-Smith tiling
- Config: `tiling` in `Settings`/`Config`, enum `Tiling { CarlsonSmith, HexagonalCarlsonSmith }`
  (`carlson-smith` default, `hexagonal-carlson-smith`); `Settings::CURRENT_VERSION = 5` (version 5 added the key;
  older files default to CarlsonSmith). GUI accordion `Tiling` (id `tiling`) sits immediately after Theme and before
  Subdivision; CLI `--tiling`. Presets include `tiling`.
- Reference source: `/home/derek/workspace/creative/aoe_art_sketches`, `src/hexrecur/hextile.rs` and
  `tilecache.rs` (commit a2f7a5e). Ten motif families (6 hex, 2 diamond, 2 triangle), each with ink and inverse
  geometry; canonical r-0 outlines are baked into `truchet/src/hex/motif_data.rs` (20 cells, 63 exterior polygons,
  6855 exterior vertices + 90 hole vertices, 3 holes). Reference names: `hex-longdiv`, `hex-shortdiv`,
  `hex-sixdotsdonut`, `hex-foureyes`, `hex-sextopus`, `hex-sextopusback`; `diamond-shortarcs`, `diamond-joinall`;
  `tri-joinall`, `tri-threedots`. The reference's pre-rotated geometry and its double-rotated invert loop are not
  copied; we bake r-0 and rotate canonical outlines cleanly. `hex-foureyes` is corrected from the reference: four eye
  circles sit on edges p1-p2, p2-p3, p3-p4 and p4-p5, with the arc around p0 between the remaining edges (the
  reference's fourth point was on p5-p0 and merged into the arc, omitting the bottom eye).
- Shapes (normalized, size = circumradius for hex/tri, side for diamond; raw orientation matches `hextile.rs`):
  hex vertices `0°,60°,…,300°`; diamond vertices `(±0.5,0),(0,±√3/2)`; triangle vertices `0°,120°,240°`.
  Six equal-area decomposition rules (parent local frame, size 1):
  - Hex → 3 Diamonds (`hexagon_3sym`): offsets at radius 0.5 angles `0,120,240°`, rotation `0,120,240°`, scale 1.
  - Hex → 6 Triangles (`tri_for_symmetry`): offsets `(1/√3)(cos(60k+30°), sin(60k+30°))`, scale `1/√3`,
    rotation `210°+60k`.
  - Diamond → 2 Triangles: offsets `(0, ±√3/6)`, scale `1/√3`, rotation `90°/270°`.
  - Diamond → Hex + 2 Triangles: hex offset 0 scale 1/2; tri offsets `(0, ±1/√3)`, scale `1/(2√3)`,
    rotation `90°/270°`.
  - Triangle → 4 Triangles: corner offsets `0.5·v_k`, scale 1/2, rotation 0; central offset 0, scale 1/2,
    rotation 180°.
  - Triangle → Hex + 3 Triangles: hex offset 0 scale `1/√3`, rotation 30°; corner offsets `(2/3)·v_k`,
    scale 1/3, rotation 0.
  Note the reference `DecompositionStrategy::Default` currently uses a different mixed rule
  (Hex→3 half-hexes+3 half-diamonds, Tri→Diamond+2Tri); this app deliberately follows the six rules above.
- Lattice: flat-top hexes; rectangular period `3R × √3R` contains 2 hexes (`R = tile_size/2`, so `tile_size` is
  hex width). For screen `w×h`: `nx=ceil(w/(3R))`, `ny=ceil(h/(√3R))`, `grid_w=round(3R nx)`,
  `grid_h=round(√3R ny)`, `sx=grid_w/(3nx)`, `sy=grid_h/(√3ny)` (slight anisotropic rounding keeps the texture
  period exact). Centres are the two sublattices `(3a, √3b)` and `(3a+1.5, √3b+√3/2)` in normalized units,
  scaled by `(sx,sy)`. Example 1920x1080, tile_size 180: nx=8, ny=7, grid=2160x1091, 112 top-level hexes.
  Top-level cells straddle the period edges, so GPU and CPU render wrapped copies at ±grid_w/±grid_h.
- Per-cell state (`HexCell`): centre, `(rx,ry)` pixels per normalized unit, shape, design family, shape rotation
  (30° steps, fixed by decomposition), design rotation (30° steps, adds to shape rotation for ink), invert
  (rule-based child polarity, see below), depth, group id/parent snapshot for resorption. Shape rotation top-level is
  always 0; rotation animation changes only the design angle, stepping by the shape's valid symmetry rotation
  (60° hex, 180° diamond, 120° triangle), so the cell partition and inverse-base alignment stay exact.
- Motif selection: per-shape shuffled design decks (6/2/2 families), random design rotation from the reference set
  (`0..5` 60° steps for hex, `0,180°` for diamond, `0,120,240°` for triangle, stored in 30° units as
  `[0,2,4,6,8,10]`, `[0,6]`, `[0,4,8]`). Square `exclude` applies to square mode; hex mode uses
  `Settings.hex_exclude` (names from `HEX_MOTIF_NAMES`, default empty), decoded by `Settings::hex_exclude_mask`
  into `Config.hex_excluded: u16` for regular hex motifs and `Config.hex_excluded_inverse: u16` for inverse hex
  motifs, filtering each shape's regular/inverse `DesignDeck` (bit `global_family(shape, design)`). Names ending in
  `!` (or starting with `!` as an alias) select the inverse variant; e.g. `hex-sixdotsdonut` and
  `hex-sixdotsdonut!` are independent. All ten regular or all ten inverse hex motifs excluded is an error; if all
  families of one shape are excluded the engine falls back to that shape's full catalog for that polarity. The
  Settings GUI shows each family twice (regular row then inverted row with `!` appended to the image) in
  `HEX_MOTIF_GROUPS` rows (built with `hex_tile_shm` at radius 20) when Hexagonal Carlson-Smith is active. Square
  motifs use the same pattern with `Settings.exclude`, `Config.excluded` and `Config.excluded_inverse`
  (`MotifPicker` keeps one deck per polarity; SquarePattern tiles use depth parity). The Presets overwrite action
  uses a floppy-disk/save icon (`save_icon_button` in `ui.rs`).
- Round decorations / diameter collision check: every cell exposes a list of `CircleDecoration { x, y, radius }`
  (`truchet/src/hex/decorations.rs::cell_decorations`). Non-inverse cells have circles at all **edge midpoints**;
  inverse cells have circles at all **corners**. Normalized radii: Hex/Diamond ink `1/6` (diameter `1/3`), Hex/Diamond
  inverse `1/3` (diameter `2/3`); Triangle ink `√3/6` (diameter `1/√3`), Triangle inverse `1/√3` (diameter `2/√3`);
  the inverse radius is always exactly twice the ink radius, and triangle radii are expressed in triangle circumradius
  units so a hex's depth-1 children all have the same diameter at a given parent scale. `DecorationSet` keeps a
  toroidal multiset of circles for the whole pattern; `HexPattern::new_seeded` and `HexPattern::resorb` test every
  candidate decomposition's children against the circles of the cells that will remain and among the new children
  themselves. If two circles share a centre within `POSITION_TOLERANCE = 0.05px` but their radii differ by more than
  `RADIUS_TOLERANCE = 1e-3px`, that decomposition is skipped (another legal decomposition is chosen; if none is legal
  the cell stays undecomposed). Joining children back into a parent is checked the same way. This prevents e.g. a
  `triangle -> hex + 3 triangles` from replacing a large parent edge circle with the hex's three-times-smaller edge
  circle where a neighbour still has the large circle.
- Polarity: non-inverse motifs always have ink at every edge midpoint and no ink at vertices; inverse motifs have ink
  at every vertex and no ink at edge midpoints. A decomposition keeps child polarity when parent edge midpoints stay
  edge midpoints, and flips it when the decomposition cuts a parent edge at its midpoint so the midpoint becomes a
  child vertex. `HexDecomposition::invert_children`: Hex→3 Diamonds false, Hex→6 Triangles false, Diamond→2 Tri
  false, Diamond→Hex+2 Tri true, Triangle→4 Tri true, Triangle→Hex+3 Tri false. Top-level hexes are non-inverse.
  Diamond→2 Tri keeps polarity; only Diamond→Hex+2 Tri and Triangle→4 Tri cut parent edges at midpoints.
- Overhang margin: `OVERFLOW_SCALE = 0.6` of the cell radius (reference invert bases reach ~1.6), used for bounds,
  dirty rects and torus wrap tests. `MIN_CHILD_PX = 2`.
- The generated tile atlas is `media/hex-motif-atlas.png` (all 10 families × ink/inverse with red notional boundaries).
  `truchet::sheet()` (square) and `truchet::hex_sheet()` (hex) draw the `--sheet` contact sheets with red notional
  outlines; `--sheet` chooses based on the effective `tiling`. Like the square sheet's white corner circles,
  `hex_sheet()` draws a white circle of radius `side / 3` at every vertex of each hexagon, diamond and triangle (side
  length is computed from the shape polygon: 40px for hex/diamond and √3·40px for triangles at body 80).
  `tools/gen_contact_sheets.py` adds the motif-name labels to produce `media/contact-sheet.png` and
  `media/hex-contact-sheet.png`.
- Polygon holes are cut out via `raster::fill_rings` (rings wound opposite to the outer ring): `hex-sixdotsdonut`
  and `hex-sextopusback` ink keep their central holes transparent in both the CPU buffer and the GPU R8 atlas,
  instead of being filled with ink.
- `tri-mirror` subdivision strategy (`SubdivisionStrategy::TriMirror`, string `"tri-mirror"`, GUI option only shown when
  `Tiling::HexagonalCarlsonSmith`; switching back to square resets it to `symmetric-in` via UI and
  `Settings::clamp_values`/`to_config`): `truchet/src/hex/symmetry.rs` defines the geometric model. The screen centre
  (actually a hex-lattice centre, with the layout centred by `HexLayout::new_centred`/`centred_view` and padded by at
  least two hex radii so torus-seam cells stay off-screen) is the centre of a regular hexagon with circumradius
  `screen_w / 2`. Its 6 equilateral sectors start at 180°: T0 = [180°, 240°] (left/up-left), mirror across B = the
  240° (≡60°) edge gives [240°, 300°], and rotation by 120°/240° gives the other four. `TriMirrorSymmetry::fold`
  folds every cell centre into T0 and returns the D3 element mapping it back; `HexPattern::new_seeded` groups cells
  into orbits by folded position/shape/depth, makes one decomposition probability roll, decomposition-rule choice and
  motif choice per orbit, and maps motif rotation/reflection through the group (`mirror` flag on `HexCell` /
  `HexTileInstance`; CPU `design_point` and GPU `hex_tiles.wgsl` apply local reflection). Only orbits whose parent
  centre lies inside the big hexagon may decompose; animations (`rotate_tri_mirror`, `mutate_tri_mirror`,
  `resorb_tri_mirror`) also operate on whole orbits so the pattern stays symmetric. `subdivision_factor` returns 1.0
  for TriMirror; probability is the hexagon mask plus `Config::probability`.
- `tri-mirror-radius` (`SubdivisionStrategy::TriMirrorRadius`, string `"tri-mirror-radius"`, GUI option only for
  Hexagonal Carlson-Smith; config/CLI `tri_mirror_radius` / `--tri-mirror-radius`, GUI **Radius** slider, default 4.0,
  range 0.25..=16.0, constants in `truchet/src/config.rs`): uses the same TriMirror orbit/symmetry machinery and
  layout, but:
  1. During the first `passes` rounds every orbit is decomposed deterministically (probability is ignored for the
     base passes; `factor = 1.0`), not just orbits inside the big hexagon.
  2. Then the ring loop repeats with `k = 1, 2, …` and `threshold = clamp(tri_mirror_radius) * tile_size * k`.
     For every current orbit whose **notional shape corners** are all at toroidal distance `> threshold` from the
     symmetry centre, the orbit is decomposed one more level (same decoration-diameter filter and symmetric rule/design
     assignment as the base). Growth stops when a ring decomposes nothing (or `decomposition_fits` blocks children
     below `MIN_CHILD_PX = 2`), capped at 256 rings. A tile outside `k` rings therefore receives `k` extra
     decompositions beyond the base passes. The GUI slider appears only when `tri-mirror-radius` is selected;
     switching to square Carlson-Smith hides both tri-mirror options and resets the strategy to `symmetric-in`.
- CPU path: `truchet/src/hex/{geometry,motifs,motif_data,layout,draw,pattern}.rs`; `Pattern` in
  `truchet/src/pattern.rs` is a facade over `SquarePattern` (`truchet/src/square.rs`, the moved original engine)
  and `HexPattern`. Hex tiles are an ink-only overlay (like the reference vector output): `draw_cell` draws the
  motif ink / inverse geometry in `fg` and leaves polygon holes transparent (no opaque per-cell background). This is
  important because the reference designs intentionally overhang their cells (e.g. half-dots centred on shared hex
  edges); erasing each cell's background cut those overhangs into half circles and left straight cell-edge cuts,
  especially at mixed subdivision depths. The mapping pass clear colour is the background. Debug borders are bbox
  rectangles.
- GPU path: `src/app/gpu/hex_tiles.rs` + `wgsl/hex_tiles.wgsl`; 20-cell R8Unorm ink atlas from
  `truchet::media::hex_motif_atlas` (5×4; for base 180: 2880×2304, body 360, margin 108, ~6.3 MiB). The fragment
  shader samples ink only (no shape mask/background fill) and outputs `fg` with alpha = ink, rotated by the combined
  ink angle. Instances are `[cx, cy, rx, ry, atlas_cell, ink_rot30, 0, 0]`. The shader clamps the atlas lookup and
  masks points outside the cell (`within_cell`): the instance quad is square, so the corners of a rotated cell can
  fall outside its atlas cell and would otherwise sample neighbouring cells as knife-blade artifacts. `GpuSurface`
  switches tile pipeline/atlas when
  `cfg.tiling` changes; `atlas_key` includes tiling and `apply_settings` includes tiling in `tile_changed`.

## Wayland (wlroots/niri) layer-shell background
- Stack: `wayland-client` 0.31 + `smithay-client-toolkit` 0.21 (`zwlr_layer_shell_v1`, `wl_shm`).
- Background surface: `Layer::Background`, namespace `truchet-bg` (for niri `layer-rule`), anchor `TOP|BOTTOM|LEFT|RIGHT`, `exclusive_zone(-1)`, `KeyboardInteractivity::OnDemand` (so a shift-super-click can focus it and report modifiers), size `0x0` (compositor picks).
- Lifecycle: create surface -> set layer props -> initial `commit()` with no buffer; on `configure` (provides size) create shm buffer, draw, `attach`, `damage_buffer`, `commit`. Rebuild on configure/resize.
- `wl_shm::Format::Argb8888` is B,G,R,A bytes in memory on little-endian; convert when writing PNG/debug dumps.

## smithay-client-toolkit patterns
- Use `registry_queue_init` + `delegate_registry!`/dispatch handlers; bind compositor, shm, output, layer_shell, output state.
- `SlotPool`/slot buffers: `create_buffer()` is how you get writable canvas memory. For incremental updates keep a shadow `Vec<u8>` canvas, update it, then copy into a fresh buffer per tick (pool reuses released slots). Damage only dirty rects, but attach a buffer containing the full canvas.

## Event loop / animation gotchas
- Manual loop must mirror `blocking_dispatch` ordering: `dispatch_pending` -> `flush` -> `prepare_read` -> block (`poll`) -> `read()` -> `dispatch_pending`.
- Before blocking, always `dispatch_pending()`; if `prepare_read()` returns `None`, events were queued — loop back to dispatch (don’t block or you can starve configures).
- Handle `read()` `WouldBlock` as spurious readiness (retry). Treat socket EOF / `BrokenPipe` / `ConnectionReset` as clean compositor exit. Handle `EINTR` on poll.
- For timed animation use a `timerfd` (`CLOCK_MONOTONIC`, nonblock, `TFD_CLOEXEC`) polled alongside the Wayland fd. Drain it by reading the `u64` expiration count.
- Scheduling: `batch` = 1s interval, apply `rate` ops per tick. `continuous` = interval `1/rate` seconds, apply 1 op per tick (coalesce catch-up expirations to avoid storms).

## Rendering/state design
- Keep retained render state (`Pattern`): config, tile list, RNG, a shuffled deck of all allowed motif indices, polygon sets for all motifs (15 Carlson + blank `0`), and the supersampled pixel buffer. Don’t regenerate the whole pattern per tick. Each tile stores its own motif index; rotation keeps it, subdivision deals new ones.
- Initial generation uses a splitmix64 PRNG seeded from time entropy: `Rng::new(seed)` mixes in `time_nonce()` (wall-clock nanoseconds from `SystemTime` mixed with an atomic counter), and `Pattern::new` calls it as `Rng::new(time_nonce() ^ ((w as u64) << 32) ^ h as u64)` so each launch (and each pattern rebuild) gets a different tiling. `Rng::from_seed` is the deterministic variant; `Pattern::with_seed(w, h, cfg, seed)` + `rng::stable_seed(w, h)` (`MEDIA_SEED ^ (w<<32) ^ h`) keep the media examples reproducible.
- Rotation/resorption/shape-mutation operate on the live tile vec and RNG; resorption may restructure the tile list (keep it depth-sorted, largest first). Shape mutation only rewrites a tile’s motif.

## Dirty-rect repaint (critical for correctness)
- Tile arcs intentionally overhang the tile cell by up to `size/3`; overhang pixels are required for seamless joins.
- When a tile changes (rotate/mutate), dirty rect = affected tile/parent rect expanded by `ceil(size/3)+1` (clamped to canvas).
- Repaint: clear dirty rect to bg, then redraw every tile whose **expanded bounds** intersect the dirty rect, in depth order (largest first), drawing **clipped to the dirty rect**. Then downsample/damage only that rect.
- Without expanded bounds you truncate overhang. Without clipping, a redrawn tile (including its background polygons/overhang) overpaints neighbors outside the dirty rect and corrupts curves.

## Rotation / resorption / shape mutation
- Rotation: pick a random tile (any scale), `rot = (rot+1) % 4`; rotation is around tile center in unit coords before scaling into the tile rect.
- Resorption: pick a random tile; roll against the same `subdivision_strategy*probability`.
  - Subdivide (`roll < p`) only if `depth < max_depth` (replace with 4 children at `depth+1`, fresh random rotations). Skip if it would go below min size.
  - Join (`roll >= p`) only if `depth > 0` and the exact 4 sibling quadrants exist at the same depth (replace with parent at `depth-1`, fresh random rotation). Skip invalid/incomplete cases (no forced fallback).
- Shape mutation: like rotation (pure random picks, no probability roll), but the picked tile gets `motif_picker.random_other(rng, current)` — a random *different* allowed motif; position/size/rotation untouched.

## Debugging / verification
- Offline modes: `--dump` (render WxH to PNG) and `--sheet` (contact sheet of the 15 Carlson Figure 7 motifs plus the blank `0`; no other matchings). PNG output uses the `image` crate's PNG codec (`app/png.rs`).
- Sheet layout: tile size 80px, gap equal to one tile, outer margin of `ceil(tile/3)+1` for arc overhang; each motif clipped to its own padded cell so neighbours cannot repaint each other.
- Verify animation on a real output with `WAYLAND_DEBUG=1` for protocol flow; screenshot an empty workspace (`niri msg action focus-workspace ...`, `grim`) before/after and diff pixels to confirm updates.
- `--debug-tiles` draws a 1px red border on tiles changed by rotation, mutation or resorption (the border is drawn last, on top of all tile contents, and also in the GPU torus source).
- `--outline-hex-tiles` (config `outline_hex_tiles`, GUI Advanced checkbox "Outline hex tiles" directly below "Debug tile borders") draws a 1px outline one pixel inside every hexagonal tile's notional shape boundary (hexagon, diamond or triangle), never around the parts of a motif that extend outside that boundary. Non-inverted cells are outlined red; inverted cells are outlined blue. CPU: `hex::draw::draw_polygon_border` with `hex::geometry::shape_points_inset`; GPU: `src/app/gpu/wgsl/outline.wgsl` (one line-segment quad per shape edge with a per-segment colour, built by `hex_outline_segments`), rendered after the tile pass and before debug borders. Only applies to Hexagonal Carlson-Smith tiling.
- Process-control gotcha: `pkill -f name$` misses instances launched with args; match the actual command/args pattern.

## Two-process architecture (daemon + Settings GUI)
- `src/lib.rs` (`carlson_wallpaper`) holds the shared code: `settings` module
  (`Settings`/`ScheduleType`, theme palette `ThemeArg` + 142 themes, config load/save with atomic temp+rename,
  `to_toml_string`/`from_toml_str`), re-exports the pattern engine (`pub use truchet`, plus the config/motif types
  from it in `settings`), the daemon application module (`app/`, see below), `integration/` (D-Bus control service,
  DMS theme follower, power monitor, tray icon), `gui_manager` (Settings GUI process lifecycle) and the PNG wrapper
  (`app/png.rs` over the `image` crate, also re-exported as `carlson_wallpaper::png`) so examples can render media.
- Pattern engine lives in the `truchet` library crate (`truchet/`, a workspace member; root depends on it by path).
  Modules: `config` (`Config`, `Mapping`, `Tiling`, `SubdivisionStrategy`, defaults, `subdivision_factor`), `motifs` (the 15
  Figure 7 matchings plus the blank `0`, names/groups, arc geometry and `tile_polygons`), `rng` (`Rng`, `MotifPicker`),
  `raster` (`Rect`, `Clip`, scanline `fill`, downsampling, shm conversion), `tiles` (`TileState`, `HexTileInstance`, mirror flags,
  `draw_tile*`), `warp` (`WarpLut`, hyperbolic/gravity/sinusoidal/Perlin maps, `WarpMips`, `warp_image`),
  `square` (`SquarePattern`, the original square engine), `hex/` (`geometry` = shapes/decomposition transforms,
  `motifs` = 10 reference families, `motif_data` = baked canonical outlines, `layout` = hex lattice, `draw` = CPU
  cell rasterizer, `pattern` = `HexPattern`), `pattern` (`Pattern` facade dispatching to square/hex),
  `media` (`render_with`, `tile_shm`, `render_mosaic`, `sheet`, `hex_motif_atlas`, `hex_tile_shm`) and `tests/` grouped by module.
  `carlson_wallpaper::truchet::*` still resolves through the re-export, and `carlson_wallpaper::settings`
  re-exports `Config`/`Mapping`/`Tiling`/`SubdivisionStrategy`/`CARLSON_MOTIF*` for compatibility.
  Tests: `cargo test --workspace` (or `cargo nextest run --workspace`); `Makefile`'s `test` target uses `--workspace`
  because nextest/cargo otherwise only run the root package's tests.
- Daemon bin `carlson-smith-wayland-live-wallpaper` (`src/main.rs` poll loop): the application lives in `src/app/`:
  `mod.rs` = `App`/`SurfaceState` structs and constructor; `app_animation.rs` = `AppAnimation` trait (rates, timer
  dirty flag, `tick`/`tick_resorptions`/`tick_mutations`/`tick_animation`, `flush_redraws`); `app_settings.rs` = `AppSettings` trait (config reload,
  `apply_settings`, DMS follow, `poll_dms`); `app_frames.rs` = frame-callback throttle and shm commits
  (`commit_surface_canvas`, `on_frame_done`, `retry_stalled_frames`); `app_surfaces.rs` = background layer surface
  creation and sleep/wake (`is_asleep`, `set_asleep`); `app_input.rs` = pending-click / shortcut glue
  (`has_pending_click`, `expire_pending_click`, `trigger_settings_shortcut`); `frame_budget.rs` = `AnimationBudget`
  (8 ms one-per-frame pacing); `wayland/` = `mod.rs` (registry, shm,
  compositor, output, layer-shell and frame-callback handlers),
  `capabilities.rs` (seat keyboard/pointer capability handling), `seat_handler.rs`, `keyboard_handler.rs`,
  `pointer_handler.rs`. Other submodules: `app/args.rs` = CLI, `app/click.rs` = `ClickShortcut` state machine,
  `app/timerfd.rs` = timers, `app/png.rs` = PNG writer. `AppAnimation`/`AppSettings` are `pub` traits re-exported by
  `app` because the daemon binary is a separate crate from the `carlson_wallpaper` library (they are internal to the
  daemon in practice). With `src/gui_manager.rs` and `src/integration/{dbus,dms,power,tray}.rs` alongside. The daemon
  crate links wgpu but no egui/eframe.
- GPU renderer (`src/app/gpu/`: `mod.rs` = `GpuRenderer`/`GpuSurface` core; `pipelines.rs` = shaders, bind-group layouts, samplers, pipeline factories and Perlin buffer; `tiles.rs` = motif atlas, tile params/instances and tile pass; `borders.rs` = debug-border pass; `mapping.rs` = mapping pass; `mips.rs` = mip views/bind groups/downsampling; `surface.rs` = format selection and source textures; `uniforms.rs` = mapping uniforms; `tests.rs` = GPU tests; shaders in `wgsl/`: `mapping.wgsl`, `mip.wgsl`, `tiles.wgsl`, `hex_tiles.wgsl`, `outline.wgsl`, `border.wgsl`):
  the live daemon presents each background layer surface through a `wgpu::Surface` (Vulkan first, GLES fallback)
  created from the Wayland `wl_surface` via `Instance::create_surface_unsafe` (`RawDisplayHandle::Wayland` from
  `connection.backend().display_ptr()`, `RawWindowHandle::Wayland` from `layer.wl_surface().id().as_ptr()`).
  `GpuRenderer::new(&connection)` is created in `main.rs`; if it fails, the daemon logs a warning and uses the old
  CPU/shm path. GPU-mode `Pattern`s are created with `Pattern::new_gpu_source`: they hold only tile state (no ~130MB
  supersampled CPU buffer) and expose `Pattern::tile_instances()` (`TileInstance`). `tiles.wgsl` draws the tile list
  into the `Bgra8Unorm`/`Bgra8UnormSrgb` torus source texture at 2x output resolution, sampling a 4x4 mipmapped motif
  mask atlas from `truchet::motif_atlas` (white ink, black tile background, transparent outside) in depth order with
  alpha blending; the vertex shader maps padded cells into the texture and undoes rotation/mirror while selecting the
  motif cell, and the fragment shader colorizes the mask with fg/bg and applies subdivision inversion.
  `mapping.wgsl` computes the source coordinate for every output pixel for all six `Mapping` variants (linear uses
  `view`; hyperbolic/gravity/sinusoidal/sinusoidal-angle/Perlin mirror `truchet/src/warp.rs`) and samples the
  mipmapped torus texture with `AddressMode::Repeat`, so mip selection is automatic from coordinate derivatives.
  Uniform block `uniforms::Params` (688 bytes) carries screen size, period, view, base, hyperbolic radius/k,
  `animation_time`, `mapping_count`, padding and `specs: [GpuMappingSpec; MAX_MAPPINGS]` (8 entries of 80 bytes:
  mapping discriminant, hyperbolic scale, gravity rt/swirl/step, spin rate, zoom amplitude/rate, sinusoidal
  amplitude/scale/angle/cycle, Perlin octaves/amplitude/scale/rate, padding).
  The 4097-sample gravity arc-length table is a storage buffer of `MAX_MAPPINGS` blocks (indexed by mapping-spec
  index), and the 1024-entry Perlin permutation tables are a storage buffer.
  Debug borders (`border.wgsl`) are a separate GPU pass drawing 2-texel red outlines for
  `Pattern::changed_tile_rects()` into mip 0 after tile content and before mip generation.
  Hexagonal tiling uses `HexTileInstance` (`Pattern::hex_tile_instances()`, including wrapped torus copies),
  `hex_tiles.rs` (`create_hex_atlas`, `hex_tile_instance_data`, `build_hex_tile_params`) and `wgsl/hex_tiles.wgsl`;
  `GpuSurface` switches between the square and hex tile pipelines/atlases when `cfg.tiling` changes.
  `App::add_background_surface` ignores an output that already has a surface, and `OutputHandler::new_output` ignores
  events while asleep, so sleep/wake cannot create duplicate `truchet-bg` layers. Animation ticks call
  `GpuSurface::render_tiles` and mark `SurfaceState.needs_redraw`; `main.rs` calls `App::flush_redraws()` once after
  handling all poll roles, and `GpuSurface::draw` generates the mip chain once per changed frame. Mapping-only config
  changes call `GpuSurface::update_mapping` (uniforms only); only tile-affecting fields rebuild the texture/atlas.
  Device limits come from `adapter.limits()` because the 2x source (e.g. 11040px wide) exceeds wgpu's default 8192
  texture limit. On sleep the wgpu surface is dropped before destroying the Wayland surface. Offline modes (`--dump`,
  `--sheet`, media examples, tests) still use the CPU `Pattern`/warp path.
- Frame pacing / bankruptcy (`src/app/frame_budget.rs`): `FRAME_BUDGET = 8ms`. `AnimationBudget` allows at most one
  rotation/resorption/mutation change per rendered frame (round-robin fairness) and drops all pending tile changes
  when a timerfd expiration count is >1 or the previous/current frame's non-blocking work exceeds 8ms. Swapchain
  acquire wait is excluded from the budget (`GpuSurface::draw` returns the blocked duration, accumulated into
  `App::frame_blocked`). `main.rs` drains the three animation timerfds into `[u64; 3]`, calls
  `App::apply_animation_ticks`, `App::flush_redraws()` and `App::end_frame()` once per poll iteration.
  `CSW_DEBUG_ANIMATION=1` logs declared bankruptcies. The 60Hz animation timer (sinusoidal wave / gravity spin) is
  never dropped, so continuous motion keeps running smoothly while tile changes are dropped.
- Performance profile (2026-12-30, current sinusoidal config at 5120x1440, rates 50/50/50, cycle 1.0 Hz): before the
  GPU tile renderer, perf showed ~75% of daemon CPU in `truchet::raster::fill` (software tile rasterization on
  animation ticks), ~7% in `rgba_from_u32`, ~3.5% in `mirror_buffer_rect`; duplicate `truchet-bg` surfaces per output
  were also observed (20.9% CPU with two surfaces vs 7.2% with one). After moving tile drawing to the GPU and
  deduplicating surfaces, the same configuration measured ~4.9-5.0% of one core with debug borders off and
  ~5.25-5.4% with debug borders on (visible workspace, RADV RX 7600 XT); RSS dropped from ~210MB to ~90MB. The
  sinusoidal fragment shader is not a CPU bottleneck.
- GUI bin `carlson-smith-wallpaper-settings` (`src/bin/settings/`): ordinary winit/eframe (glow) window, `app_id = carlson-smith-wallpaper-settings`. Owns the config file; daemon only reads it.
- GUI lifecycle: `gui_manager` thread owns spawn/close/reap. Spawn = sibling of the daemon binary (`--settings-bin` to override), then it waits (bounded, `GUI_START_TIMEOUT`) for the new process to claim `org.carlsonsmith.Wallpaper.Settings`, so a repeated command during startup cannot spawn a second window. Close = D-Bus `Close` on the GUI's own name, which does `ctx.send_viewport_cmd(ViewportCommand::Close)` — thread-safe and wakes the winit loop; eframe then exits and the name is released. `Show` is **idempotent**: if the window is already running it does nothing (the old close-and-respawn behavior made repeated/stale clicks look like the window closed and immediately relaunched); `Hide` closes it, `Toggle` switches. The GUI claims its D-Bus name (with `DoNotQueue`) in `main()` *before* creating the eframe window, so a second launch exits without opening a window and the daemon sees it as running as soon as it starts.
- Daemon control service: `org.carlsonsmith.Wallpaper` (`Show`/`Hide`/`Toggle`/`GetEffectiveConfig`) on a zbus thread; methods only push to an mpsc consumed by `gui_manager` (it may block freely; the wallpaper loop never does). `--gui-show`/`--gui-hide` are clients handled before any Wayland/config init; error+exit(1) if no daemon owns the name.
- System tray icon (`src/integration/tray.rs`, started from `main` next to the control service): a StatusNotifierItem on the session bus. Owns `org.carlsonsmith.Wallpaper.Tray`, serves `/StatusNotifierItem` under `org.kde.StatusNotifierItem` (properties `Category=ApplicationStatus`, `Id`, `Title=CSW-wallpaper`, `Status=Active`, `IconName=csw-wallpaper-settings`, `IconPixmap` = 32/64/128/256 PNGs from `media/icons/` decoded with `image` into ARGB32 network byte order, `Menu=/NO_DBUSMENU`, `ToolTip`, empty overlay/attention icons). Registers with `org.kde.StatusNotifierWatcher` via `RegisterStatusNotifierItem`, and re-registers on `NameOwnerChanged` when the watcher appears/restarts. `Activate` sends `GuiCommand::Toggle` (so clicking the tray icon opens the Settings window, or closes it when already open); `SecondaryActivate`/`ContextMenu`/`ProvideXdgActivationToken`/`Scroll` are no-ops. Decoding/registration failures only print a warning and disable the icon, never the wallpaper. Tested live with Quickshell/DMS (the icon appears in the bar's system tray and `busctl --user call ... Activate ii 0 0` toggles the Settings window).
- Display/behavior toggles: `--show-settings-on-bg-click` (config `show_settings_on_bg_click`, default true, GUI "Show settings on super-shift-click on background" under Advanced) gates `App::trigger_settings_shortcut`; `--show-taskbar-icon` (config `show_taskbar_icon`, default true, GUI "Settings Taskbar icon" under Advanced) is passed to `tray::spawn_tray` and kept in sync from `App::apply_settings` via `TrayHandle::set_enabled` (show claims `org.carlsonsmith.Wallpaper.Tray` and registers with the watcher; hide releases the name so the host drops the item). Both default to true for missing config keys (`default_true`).
- Config sync: daemon keeps effective settings (file + CLI overrides) in `Arc<Mutex<Settings>>`; `GetEffectiveConfig` returns them as TOML so the GUI starts in sync. GUI saves edits to the file; a 1Hz `timerfd` in the daemon polls mtime and reloads **file-only** settings (CLI overrides stop re-applying once the file is externally edited — the file wins). Daemon never writes config.
- eframe 0.38 gotchas: `App::ui(&mut self, ui: &mut egui::Ui, frame)` (root viewport Ui, no margin — wrap in `Panel`/`CentralPanel` with `.show(ui, …)`, `show_inside` is deprecated); `CreationContext.egui_ctx` is the only real context — a `Context::default()` you make yourself is detached, so `set_visuals`/`send_viewport_cmd` on it do nothing; `on_exit(&mut self, Option<&glow::Context>)` for saving state.
- GUI theming: resolve the theme's **full registry palette** (`theme::resolve_palette` over the generated
  `settings/theme_palette.rs`, regenerated by `tools/gen_theme_palette.py`; it cross-checks its names against `ThemeArg`)
  — surface/containers/primary/outline/error+warning, not just the pattern's fg/bg pair. The lib resolver fills missing
  roles and fixes contrast (themes where every container equals the background, or black text on navy).
- App identity: `.desktop` files in `resources/` (`resources/carlson-smith-wayland-live-wallpaper.desktop` -> `Name=CSW-wallpaper`,
  `resources/carlson-smith-wallpaper-settings.desktop` -> `Name=CSW-wallpaper-settings`); `Exec` is the bare binary name (found
  on `$PATH`), `Icon=` matches the `csw-*` icon names in `media/icons/`.
- Display sleep handling: subscribe to dms `org.gnome.ScreenSaver.ActiveChanged` (session bus) and logind
  `PrepareForSleep` (system bus) in `integration/power.rs`; initial screen-saver state queried via `GetActive`.
  On asleep: destroy the background layer surfaces and pause animation timers; on wake: recreate them per output
  (a null-buffer unmap is rejected by niri on reuse, hence full destroy/recreate).
- Frame-callback throttle: after each background commit request `wl_surface.frame` and wait for `Done` before
  the next commit (dispatch routed by the callback's u64 user data = surface protocol id; the event's
  `callback_data` is the compositor timestamp, not client data). Deferred damage accumulates; if no callback
  arrives within `--retry-callback-delay` (config `retry_callback_delay`, default 30s) one retry commit is
  allowed, rate-limited to one per delay so a stalled GPU can't cause commit spam.
- Animation dirty rects: `Pattern::rotate/mutate/resorb` must return the *source* rects for linear mapping
  (`warped_dirty(rects)` passes them through) and the throttled full-warp rect for warped mappings. A regression here
  silently freezes the shm canvas while the pattern keeps changing (hard-edged artifacts that grow over time) -
  `incremental_repaints_match_a_full_redraw` compares the shadow canvas against a full render after each op.
- Warp LUTs (hyperbolic, gravity and sinusoidal) store *unwrapped* source coordinates: wrapping before interpolation
  tears the image along the wrap line (LUT nodes interpolate w-1 -> 0). Wrap only in the final sampling step.
  The GPU renderer samples a `Repeat` sampler instead.
- Warp performance (profile with `cargo test --release -p truchet --lib profile_hyperbolic -- --ignored --nocapture` or
  `profile_gravity`, 5120x1440): the warp dominated (~1.2s per refresh: warp_image 901ms, periodic_source 255ms,
  mips 28ms). Optimizations: warp_image uses fixed-point bilinear (weights sum to 256), a reciprocal-based wrap
  instead of fmod, per-row LUT interpolation, nearest mip level (not blended), and row-parallel threads
  (`std::thread::scope`, capped at 8); periodic_source splits the canvas into disjoint row bands and draws every
  tile reaching a band (with wrapped copies) clipped to it, in parallel; the warp is throttled to one refresh per
  `WARP_MIN_INTERVAL` (500ms). Now ~105ms wall per refresh and ~64% of one core while animating (from ~118%).
- The wrap period is the **tile grid** (`Pattern::grid` = `ncx*base x ncy*base`), not the screen size: the screen
  is often not a whole number of tiles, so wrapping at `w`/`h` slices tiles mid-shape and produces sharp cusps
  where mismatched tiles join.
- Warp source is drawn on a *torus* (`Pattern::periodic_source`): boundary tiles are also drawn at their
  wrapped offsets (`draw_tile_offset`, +/- canvas size) so wings complete across the pattern edges and
  wrapped sampling is continuous. Every mip level must stay periodic too (wrap indices when
  halving - clamping at the edges tears the minified regions at the wrap boundary).
  A null/off-canvas polygon must never be drawn: `fill` clamps its row bounds
  in i64 *before* casting to usize (a negative bound wrapped and spun the row loop forever).
- Hyperbolic mapping (`--mapping hyperbolic`, config `mapping`, GUI sub-accordion): conformal warp
  through the strip model of H², `w = tanh(z/2)` (disk -> strip: `q = (1+w)/(1-w) = e^z`, sample at
  `(Re z·k, Im z·k)` wrapped, `k = radius/2` gives 1:1 at the centre). The disk circumscribes the screen
  (radius = half-diagonal), so every pixel is defined; the ideal points sit at the left/right edge midpoints,
  where the compression (and thus the hyperbolic look) is strongest on wide screens. `--hyperbolic-scale`
  (`hyperbolic_scale`, default 1.0, range 0.1..=10.0) scales the pole distance: the effective disk radius is
  `radius * hyperbolic_scale` and `k = effective_radius / 2`, so 2.0 behaves like a screen twice as wide and
  the centre stays 1:1. Anti-aliasing = the
  pattern's own 2x supersampling + bilinear sampling of a box-filtered mip chain, with the mip level from the
  analytic footprint `1/|1 - w^2|` (finite differences alias at high minification). LUT of source coords per 8px
  node; warp is throttled (`WARP_MIN_INTERVAL`) and reports a full-canvas dirty rect. Source sampling is
  phase-shifted by half a period so the imperfectly-seamless wrapped edges don't cross the screen centre.
- Gravity mapping (`--mapping gravity`, config `mapping`, GUI sub-accordion; parameters
  `gravity_radius`/`gravity_depth`/`gravity_swirl` = throat as a fraction of min(w,h), slope multiplier at the
  throat, and swirl radians): Mirenberg's gravity well is the surface
  of revolution `Z(r) = -C/r` (hyperbola `X·Z = C`, from the banking formula `tan φ = V²/(Rg)` with `V² = GM/R`).
  The warp samples the surface arc length
  `rho(r) = ∫₀ʳ √(1 + (C/(r²+r_t²))²) dr` (softened at the throat so it is smooth at the centre; exactly
  `√(1+C²/r⁴)` outside it), with `C = depth·r_t²`, wound by `Omega(r) = swirl·r_t²/(r²+r_t²)`:
  `theta = atan2(dy, dx) + Omega(r)`, output `rho·(cos theta, sin theta)`. rho is a 4096-sample 1-D table built
  per warp; theta uses atan2. Mip level = largest singular value of the polar Jacobian
  `[[rho', 0], [rho·Omega', rho/r]]` (the `/r` matters: per pixel, not per radian). Gravity no longer spins; use
  the separate `spin` mapping for rotation.
- Spin mapping (`--mapping spin`, config `mapping`; parameter `spin_rate` in `0.0..=0.25` full rotations per
  second, default 0.0 = static): pure rotation without any other distortion. `angle = 2π · spin_rate ·
  animation_time`; the mapped offset is `(dx·cos - dy·sin, dx·sin + dy·cos)` around the screen centre, so the whole
  rendered tile field rotates around its centre. Rate is clamped by `clamp_spin_rate`; `MappingChain::has_spin_rate`
  activates the 60 Hz animation timer. CPU `Layer::Spin`; GPU `mapping.wgsl` case `6u` (`MAPPING_SPIN = 6`).
- Zoom mapping (`--mapping zoom`, config `mapping`; parameters `zoom_amplitude` in `0.5..=2.0`, default 1.5,
  and `zoom_rate` in `0.0..=1.0` where 0 = apply the amplitude directly, otherwise `0.05..=1.0` Hz, default 0.0):
  scales offsets from the screen centre by dividing by the zoom factor: `source = period/2 + (p - screen_centre) / f`
  (`f > 1` zooms in, `f < 1` zooms out).
  With `zoom_rate == 0`, `f = amplitude`.
  Otherwise `f = 1 + (amplitude - 1) * (1 - cos(2π * zoom_rate * animation_time)) / 2`, which oscillates smoothly
  between `1.0` (at t = 0) and `amplitude` (at half-periods).
  Rate 0 is static; a non-zero rate (with amplitude != 1) activates the 60 Hz animation timer
  (`MappingChain::has_zoom_rate`).
  CPU: `zoom_factor` + `Layer::Zoom{factor}`, mip level `log2(max(1, 1/f))`; GPU: `mapping.wgsl` case `7u`
  (`MAPPING_ZOOM = 7`), implicit derivatives handle mips.
- Sinusoidal mapping (`--mapping sinusoidal`, config `mapping`; parameters `sinusoidal_amplitude`
  (`MIN/MAX_SINUSOIDAL_AMPLITUDE`, limited to ±0.25, default 0.25) and `sinusoidal_scale` (k, radians per largest
  tile, default 1.0)): scales offsets from the screen centre about
  the torus centre by `f(r) = 1 + A·sin((r / base)·k - phase)`, where `r` is the pixel distance from the screen centre and
  `base` is the largest tile size (`Config::base`): `source = (period/2) + (p - screen_centre)·f(r)`. Coordinates stay
  unwrapped (wrap at sampling). Mip level from the Jacobian's singular values `|f|` (tangential) and `|f + r·f'|`
  (radial). Example with base 250, A 0.25, k 1.0 and the screen centre on a tile boundary: factor 1.0 at the centre,
  1.2494 at the second tile's centre (1.5 tiles out), 1.0353 at the outside edge of the third (3 tiles out).
  With negative amplitude the magnified/compressed rings swap. The amplitude is clamped in `SinusoidalProfile`, in
  `Settings::clamp_values`/`to_config`, in `uniforms::MappingUniforms`, and rejected by the CLI above ±0.25.
  Each sinusoidal `MappingSpec` has its own `sinusoidal_cycle` (`--sinusoidal-cycle`, default 0.0, range ±5.0 Hz):
  it advances that layer's wave phase by `2π * cycle * animation_time`: the sine argument is
  `(d/base)*scale - phase`, so positive values make crests move outward from the centre and negative values inward.
  `App` holds one global `animation_time` (seconds), `last_animation_tick` and `last_cpu_animation`;
  `AppAnimation::tick_animation` advances it from wall-clock time and redraws GPU surfaces via
  `GpuSurface::set_animation_time` (one uniform write + draw). `main.rs` runs a `Role::Animation` timerfd at 60 Hz
  only while `AppAnimation::animation_active()` (`MappingChain::has_sinusoidal_cycle()`,
  `MappingChain::has_spin_rate()`, `MappingChain::has_perlin_rate()` or `MappingChain::has_zoom_rate()`, and not
  asleep); CPU-fallback patterns are
  refreshed at most once per
  `WARP_MIN_INTERVAL` (500 ms) via `Pattern::set_animation_time` + full downsample. The shader computes
  `sinusoidal_phase = 2π * spec.sinusoidal_cycle * params.animation_time` per sinusoidal layer.
- Sinusoidal-angle mapping (`--mapping sinusoidal-angle`, config key `mapping`, parameter `sinusoidal_angle` in degrees,
  default 0.0, GUI slider "Angle" 0-360): the same profile and coordinate scaling as `sinusoidal`, but the distance is
  the 1-D absolute projection `d = |(p - centre)·(cos θ, sin θ)|` (0° = X distance, 90° = Y distance, etc.) instead of
  the radial `hypot(dx, dy)`, producing parallel bands. Mip level uses the largest singular value of the general
  Jacobian `J = f I + f'·p·gᵀ` (via `JᵀJ`; for the radial case this is symmetric with eigenvalues `f` and `f + r·f'`).
- Perlin-displacement mapping (`--mapping perlin-displacement`, config `mapping`; parameters `perlin_octaves`
  (1..=8, default 4), `perlin_amplitude` (largest-tile widths, 0..=1, default 0.5), `perlin_scale`
  (noise cells per largest tile, 0.01..=8.0, default 1.0) and `perlin_rate` (noise z-cells per second, 0.0..=5.0,
  default 0.0 = static)): two independent **3D** Perlin noise fields displace coordinates:
  `sample = ((p - screen_centre) / base) * scale`, `z = perlin_rate * animation_time`,
  `f = 1 + amplitude_sum` via 3D fBm over `perlin_octaves` (each octave doubles frequency and halves amplitude,
  normalised by the amplitude sum), then
  `source = period/2 + (p - screen_centre) + base * amplitude * (fbm_x(sample, z), fbm_y(sample, z))`. Moving z over
  time gives a "crawling noise" effect. The x and y fields use the same parameters but different fixed seeds
  (`PERLIN_SEED_X`, `PERLIN_SEED_Y`) mixed with one time-sourced nonce; their 512-entry permutation tables are built
  once per process with `Rng::from_seed` and cached in a `OnceLock`, then uploaded to the shader as one 1024-entry
  `u32` storage buffer (x table at offset 0, y table at offset 512). CPU implementation:
  `PerlinProfile::source_at`/`perlin3`/`perlin_fbm3` in `truchet/src/warp.rs`; GPU implementation:
  `mapping.wgsl` (`perlin3`/`perlin_fbm`, case `5u`). CPU mip level uses a finite-difference Jacobian; GPU uses
  texture-sampling derivatives.
- Multiple mappings: `Config.mappings: MappingChain` (`MAX_MAPPINGS = 8`) is a fixed-size Copy array of
  `MappingSpec { mapping, hyperbolic_scale, gravity_radius, gravity_depth, gravity_swirl, spin_rate,
  zoom_amplitude, zoom_rate, sinusoidal_amplitude, sinusoidal_scale, sinusoidal_angle, sinusoidal_cycle,
  perlin_octaves, perlin_amplitude, perlin_scale, perlin_rate }`. The chain order is **visual pipeline order**:
  the first mapping is applied to the tiles, the second to that output, etc. Because all mappings are pullback
  screen->source coordinates, sampling composes them from the end of the list to the start:
  `source = M_0(M_1(...M_n(p)))`; Linear is the identity in centered coordinates (all-linear uses `p + view`).
  CPU: `MappingChainEval` in `truchet/src/warp.rs`; single non-linear layers use the existing per-profile `source`
  fast paths, multi-layer chains compose offsets and estimate the mip level from a finite-difference Jacobian.
  GPU: `mapping.wgsl` loops `mapping_count` specs backwards applying `map_offset`, with `GpuMappingSpec` and
  per-index gravity tables; implicit derivatives handle mip selection for the whole chain.
- Settings/TOML: `Settings.mappings: Vec<MappingSpec>` is serialized as `[[mappings]]` tables. Each
  `MappingSpec` has `enabled: bool` (serde default true, GUI **Disabled** toggle left of the trashcan):
  `Settings::to_config` filters out disabled mappings before building the `MappingChain`, falling back to a single
  default Linear mapping if all are disabled; disabled mappings and their settings remain in `Settings` and in
  presets/TOML.
  `Settings::CURRENT_VERSION = 2`; `Settings::migrate` accepts legacy flat keys (`mapping`, `gravity_*`,
  `sinusoidal_*`, `perlin_*`, captured in private `legacy_*` fields) and turns them into a single-element
  `mappings` when none are present. `Settings::clamp_values` clamps every spec; `Settings::to_config` builds
  `MappingChain::try_from_slice` (1..=8 entries). `sinusoidal_cycle` is a per-`MappingSpec` field: a legacy
  top-level `sinusoidal_cycle` is applied to all sinusoidal mappings during migration. `MappingSpec::default()` is
  Linear with the captured defaults; `Config::default()` is a one-entry chain.
- Presets (`src/settings/presets.rs`, GUI **Presets** accordion between Exclude motifs and Advanced): files are
  `csw-preset-<name>.toml` in `settings::config_dir()`. `Preset` captures the Theme (`theme`, `fg`, `bg`,
  `follow_dux_theme`), Subdivision (`subdivision_strategy`, `probability`, `tile_size`, `passes`), Mapping
  (`mappings`), Entropy (`rotation_*`, `resorption_*`, `mutation_*`) and Exclude motifs (`exclude`) sections; it
  does not capture Advanced, GUI or accordion state. `validate_preset_name` trims the name and rejects empty names,
  names whose lowercase form starts with `csw-preset`, `.`/`..`, `/`, `\`, NUL/control characters, and names longer
  than 200 bytes. `list_preset_names` scans/sorts matching files, `save_preset` writes atomically via temp+rename
  (overwrites an existing preset of the same name), `load_preset` parses TOML, and `Preset::apply_to` replaces only
  the preset fields then calls `Settings::clamp_values`. The GUI keeps the text input/status in egui temp data; Save
  Preset is disabled while the name is empty/invalid. Each preset button is followed by a tiny painted circular-arrow overwrite button (`overwrite_icon_button(ui, PRESET_ICON_SIZE, …)`) and a tiny painted trashcan (`trash_icon_button(ui, PRESET_ICON_SIZE, …)`); `PRESET_ICON_SIZE = 14.0`, and each button+icons group gets an extra `2 * PRESET_ICON_SIZE` gap before the next preset. Clicking either icon stores that preset name in egui temp data and shows an `egui::Modal` on a following frame (the first frame of a new egui Area is a sizing pass, so a repaint is requested while pending): the overwrite modal shows exactly `Overwrite preset <name> with current state?` with Cancel/Overwrite and on confirm calls `presets::save_preset` (atomic overwrite); the delete modal shows `Delete preset?` / `Delete preset '<name>' and its file?` with Cancel/Delete and on confirm calls `presets::delete_preset` (removes `csw-preset-<name>.toml`; a missing file is treated as already deleted). Backdrop/Escape cancels both.
- GUI (`src/bin/settings/ui.rs`): top-level accordions in order are **Theme** (state key `appearance`; theme
  selector, follow DMS/Dux, fg/bg colors; closed header shows `Theme (<name>)`), **Subdivision** (strategy,
  probability, tile size, passes), **Mapping** (mapping list + "Add another mapping"), **Entropy**, **Exclude
  motifs**, **Presets** and **Advanced**. Inside Mapping each entry is its own sub-accordion built with
  `CollapsingState::load_with_default_open(...).show_header(...).body(...)`, showing the mapping combo and only
  that entry's parameters (including Cycle (Hz) for sinusoidal / sinusoidal-angle). The header has a painted 6-dot
  drag handle wrapped in `ui.dnd_drag_source` and a painted trashcan (`trash_button`); each accordion is wrapped in
  `ui.dnd_drop_zone::<usize, _>` with a `panel_fill` frame (so it matches the parent background instead of egui's
  inactive widget fill) and dropping reorders `settings.mappings`. The last mapping cannot be deleted. "Add another
  mapping" appends `MappingSpec::default()` (disabled at `MAX_MAPPINGS`). The default window size is 564x852
  (50% wider than the old 376x852; version-3 configs with the old default migrate), and `configure_slider_width`
  sets one uniform `spacing.slider_width` for all sliders from the available width minus the longest label/value
  box so labels don't wrap.
- CLI: mapping flags are repeatable (`Vec`) and `--next-mapping` (`ArgAction::Count`) separates segments.
  `Args::parse_with_mappings_from` pre-splits raw argv at the literal `--next-mapping`, parses each segment
  independently (duplicate options within one segment are rejected), builds one `MappingSpec` per segment starting
  from defaults (Linear if `--mapping` omitted), rejects empty segments and more than `MAX_MAPPINGS`, and only
  replaces `settings.mappings` when at least one mapping option was passed. Parameter-only flags also build a new
  chain (per user decision). Global options (including `--sinusoidal-cycle`) are read from the first segment.
  Example:
  `--mapping hyperbolic --next-mapping --mapping perlin-displacement --perlin-octaves 5 --next-mapping --mapping sinusoidal --sinusoidal-amplitude 0.2`.
- Subdivision strategies `symmetric-in`/`symmetric-out` (`SubdivisionStrategy::is_symmetric`): the tile grid is rounded
  up to an even tile count in each direction and centred on the screen (`Pattern::view`), so the mirror axes run
  through the screen centre. Only the top-left quarter is generated; `mirror_quarter` builds the other three quarters
  with `TileState::mirror` flags (`MIRROR_X`/`MIRROR_Y`, applied after the quarter-turn rotation in
  `draw_tile_offset`), and the three copies share depth/motif/rotation. The pattern buffer covers the whole torus grid
  (`grid.0*SS x grid.1*SS`); the screen is the window at `view`. The screen buffer is drawn for the top-left quarter
  only and pixel-mirrored into the other quadrants (`Pattern::mirror_buffer_rect`), so renders are exactly symmetric
  even where arc overhangs overlap. Animations pick a top-left tile, apply the op there, and call `rebuild_mirrors`
  (the top-left quarter is the source of truth), so symmetry survives rotate/mutate/resorb. Renamed from `gradient`:
  CLI `--subdivision-strategy` keeps `--gradient` as a hidden alias and config `subdivision_strategy` keeps a serde
  alias for `gradient`.
- Follow DMS/Dux theme (`--follow-dux-theme`, config key `follow_dux_theme`, GUI toggle right after the theme
  selector which disables it): daemon `integration/dms.rs` reads `~/.config/dms/settings.json` (`customThemeFile` +
  `registryThemeVariants`), maps id/variant/mode onto `--theme` names (candidates `{id}-{variant}-{mode}`,
  `{id}-{variant}`, `{id}-{mode}`, dark preferred), and falls back to the nearest `REGISTRY_PALETTES` entry by
  RGB when nothing matches. Raw inotify (libc, no crate) watches the dms dir for atomic saves; the fd joins the
  main poll loop. Applied themes clear fg/bg and are persisted. The GUI reloads config.toml when its mtime
  changes externally (guarded by tracking its own saves).
- Versioning reminder: **increment the MINOR version number every time a new feature is added, and the PATCH
  version number every time a bug is fixed or an existing feature is modified.** Keep `Cargo.toml`'s `version`
  and `PKGBUILD`'s `pkgver` in sync.
- Packaging: `PKGBUILD` builds from the checkout (`$startdir`) with `CARGO_TARGET_DIR=$srcdir/target` and installs via
  `make install PREFIX=$pkgdir/usr`; `make archinstall` runs `makepkg -si`. **Whenever the Cargo version differs from
  the PKGBUILD, update the PKGBUILD to match it** (`pkgver` = `Cargo.toml` `version`, and bump `pkgrel` for repackaging
  the same version).
- Icon generation: `examples/motif_icon.rs` renders the 256px 2x2 mosaic (seeded random motifs; bottom-right tile
  decomposed one level with parity inversion) via `truchet::render_mosaic`, then `tools/gen_icons.py` adds the gear
  overlay for the settings icon (the iconsdb.com "settings" glyph, vendored at `tools/assets/settings-25-xxl.png`;
  rotated at full resolution then LANCZOS-scaled), downscales both to 128/64/32, and assembles seamless
  ping-pong GIF loops (tiles rotate 0->270->0, gear rocks 0->45->0) into `media/icons/`.
- Build/media entry points: `Makefile` with `release`, `test`, `screenshots` (gen_media.py; depends on `release`), `install` (`/usr/local/...` as root, else `~/.local/...`; `PREFIX=` override; binaries via temp-file+rename so it works while a daemon runs; also installs icons to `share/icons/hicolor/<size>x<size>/apps/` and the `.desktop` files to `share/applications/`), `all`, `clean`.
- Theme screenshots are animated ping-pong GIFs (`media/screen-<theme>.gif`): `examples/theme_shot` can write a frame
  directory (pattern ticks rotate(4)+mutate(2) between frames, UI static), and gen_media assembles them with a global
  64-color palette and no dithering (per-frame palettes flicker; dithering triples the file size).
- Media regeneration: `examples/theme_shot.rs` (pattern + headless egui settings UI composite, EGL/GLES
  surfaceless -> FBO -> glReadPixels; first egui pass is the invisible sizing pass, run 3) and
  `examples/animate.rs` (pattern frames with rotate(4)+mutate(2) per tick) — both reuse the bin's `ui.rs`/
  `visuals.rs` via `#[path]` includes. Drive them with `tools/gen_media.py` (also assembles the ping-pong gif
  and bakes the theme-name labels). `python3 tools/gen_media.py mappings` regenerates only the animated
  `media/mapping-<name>.gif` previews (1024x576, captioned with `draw_label` like the theme tiles, same
  ping-pong loop via `save_pingpong_gif`): it runs the release example `examples/mapping_shot` for each
  `Mapping` with the same pattern config
  (`128px tiles, 3 passes, probability 0.8, subdivision-strategy symmetric-in, + excluded, gruvbox-dark`;
  `sinusoidal-angle` uses 45°). `mapping_shot` calls `Pattern::refresh_warp_now()` before capturing each frame
  because the live animation throttles warp refreshes (`WARP_MIN_INTERVAL` = 500ms), which would otherwise leave
  warped frames stale.
  Headless renderer deps are `[dev-dependencies]` only (egui_glow, khronos-egl), so the shipped binaries don't link them.
- Background surface keeps `KeyboardInteractivity::OnDemand` only so shift-super-click can be read. Modifier handling uses `app::click::ClickShortcut`: `wl_keyboard.modifiers` only arrives while the layer has keyboard focus, so a press made before the focus-induced modifier event is held (pending) and evaluated when that event arrives (expires after `PENDING_TIMEOUT` = 250ms), and `KeyboardHandler::leave` clears the cached modifiers. Without this, the first click was lost (empty modifiers) while a stale cached Shift+Super made plain clicks on the desktop trigger the shortcut after the Settings window took focus. Set `CSW_DEBUG_INPUT=1` to log input decisions to stderr/journal. Shortcut is Shift+Super+left (button `0x110`).

## CLI/config surface (current)
- Captured defaults (match `Settings::default()` and serde defaults): `theme = "nord-dark"`,
  `subdivision_strategy = "symmetric-out"`, `mapping = "linear"`, `hyperbolic_scale = 1.0`,
  `gravity_* = 0.2/3.0/1.2`, `spin_rate = 0.0`, `zoom_* = 1.5/0.0`, `sinusoidal_* = 0.25/1.0/0.0`, `sinusoidal_cycle = 0.0`,
  `perlin_* = 4/0.5/1.0`, `perlin_rate = 0.0`, `probability = 0.9`, `tile_size = 180`, `passes = 3`,
  `rotation/resorption/mutation = 5/3/5` all `continuous`, `exclude = ["+"]`, `debug_tiles = false`, `outline_hex_tiles = false`,
  `follow_dux_theme = false`, `retry_callback_delay = 30.0`, `show_settings_on_bg_click = true`,
  `show_taskbar_icon = true`, `gui.size = [564.0, 852.0]`. `truchet::Config::default()` matches (`base` 180,
  `probability` 0.9, `subdivision_strategy` SymmetricOut, `excluded` bit for `+`). The default mapping chain is
  one `MappingSpec::default()` (Linear); `Settings.mappings` (TOML `[[mappings]]`) holds 1..=8 entries.
- `--subdivision-strategy` (alias `--gradient`), `--probability`, `--tile-size`, `--passes`
- `--fg`, `--bg`, `--theme` (named palettes, including themes imported from the dux-plugin-registry; explicit `--fg`/`--bg` override theme)
- `--rotation-rate` / `--rotation-type` (`batch|continuous`)
- `--resorption-rate` / `--resorption-type` (`batch|continuous`; subdivide/rejoin — the engine op is `Pattern::resorb`)
- `--mutation-rate` / `--mutation-type` (`batch|continuous`): works like rotation, but replaces picked tiles with a
  random *different* allowed motif (`Pattern::mutate`); excluded motifs are never used
- Rotation, resorption and mutation rates are capped at 50/s (`MAX_ANIMATION_RATE` in `src/settings/mod.rs`):
  the CLI parser rejects values above 50, configs are clamped by `Settings::migrate`/`Settings::clamp_rates`, the
  Settings GUI `DragValue` ranges are `0..=50`, and `App` clamps again when reading them (values above 50 burn CPU
  without looking better).
- `--exclude <LIST>`: comma-separated contact-sheet tile names to omit from the shuffled deck (and their inverses); the captured default is `+`; a leading comma is ignored so `--exclude ,-` excludes only `-`
- `--mapping` plus `--gravity-*` / `--sinusoidal-amplitude|scale|angle` / `--perlin-*` are repeatable; separate mappings with `--next-mapping` (e.g. `--mapping hyperbolic --next-mapping --mapping perlin-displacement --perlin-octaves 5`). Up to `MAX_MAPPINGS` (8) mappings. `--mapping` defaults to Linear per segment; `--perlin-octaves` (1-8), `--perlin-amplitude` (0..=1), `--perlin-scale` (0.01-8)
- `--sinusoidal-amplitude` is limited to ±0.25; `--sinusoidal-cycle` is limited to ±5 Hz (positive outward, negative
  inward); `--spin-rate` is 0.0-0.25 full rotations per second; `--hyperbolic-scale` is 0.1-10.0;
  `--perlin-octaves`/`--perlin-amplitude`/`--perlin-scale`/`--perlin-rate` are validated by clap, clamped by
  `Settings::clamp_values`/`to_config`, and updated live from the config file. `--sinusoidal-cycle`, `--spin-rate`
  and `--perlin-rate` are driven by `AppAnimation::tick_animation` on a 60 Hz timerfd, so changing them starts/stops
  the animation timer via `timers_dirty`.
- `--debug-tiles`, `--dump`/`--sheet` (`--width`/`--height` for dump)
- `--gui-show` / `--gui-hide`: D-Bus client to show/hide the Settings window on a running daemon, then exit
- `--settings-bin <PATH>`: where the daemon finds the Settings GUI binary (default: sibling of the daemon binary; install both together)
