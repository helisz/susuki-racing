# Release notes: engine features, December 2026

Nine features for any game built on Susuki. They come from a list of what Aegean Rally had to add to its own copy of the
engine; each was rebuilt here as a general feature that knows no game. Nothing changes for a game that does not use them:
the field, Lamplighter, Rainstrike and the rally draw byte-identical pictures before and after.

Version in `Cargo.toml` is unchanged (0.1.0). Branch: `engine-features`, 188 files, about 5,960 lines added and 230 removed,
of which 3,680 are in `src/` and `Cargo.toml`.

## At a glance

| Feature | What a game writes |
| --- | --- |
| See-through and tinted objects | `Object::opacity`, `Object::tint`, alpha of `Sprite::tint` |
| Tilted objects | `Object::pitch`, `Object::roll`, `Object::tilt_at`, `scene::tilt_lift` |
| Animation speed per object | `Object::speed`, `Object::set_speed` |
| Ground tiles | `Scene::tiles`, `"tiles"` in a level file |
| Dithered shadow edges | `Scene::shadow_edge`, `--shadow-edge N` |
| Round and slanted UI shapes | `Ui::disc`, `ring`, `arc`, `pie`, `line`, `slant`, `slant_bar` |
| A HUD at the window's resolution | `Play::hud_scale` |
| A game's own camera, light and drawing | `Play::camera`, `tilt`, `frame`, `has_pass`, `pass`; `Setup::lighting`, `Setup::size` |
| A pack of its own on top of the shared one | `app::main_with`, `app::web_with`, `tools/export.js --over` |
| Tighter atlas packing | nothing: it is automatic |

## Changes that can affect existing code

Read these first.

- **`Object` has new fields.** A game that builds one with a full literal no longer compiles. `Object` now has `Default`:
  write `Object { def, pos, ..Object::default() }`. Every literal in `src/` and the four example games has been changed.
- **`Play::camera` now applies in a window.** It used to be read under `--bench` only. A game that returned `Some` only to
  film itself (the field's `reel-*` scenes) now has that camera in a window too.
- **`Sprite::tint` alpha now counts for solid sprites.** It used to be read for effect sprites only. A character built with
  `Sprite::new` has alpha 255 and is unchanged; a game that set a lower alpha on a solid sprite now sees it fade.
- **Atlas positions moved.** Where a slice or sprite cell sits in the atlas is different, and will change again whenever
  assets change. Nothing in the repository stored positions; do not start.
- **Lamplighter loads two packs.** Its own folder now holds four objects (`lantern-out`, `lantern-out@1.5`,
  `lamplighter-idle`, `lamplighter-run`) and the rest come from `assets/`. Its constant is `PACKS`, not `ASSETS`. Because
  it now loads the whole shared pack, its atlas is 4096 x 1694 instead of 4096 x 953.
- **Games with their own `main` get nothing automatically.** Rainstrike and the rally call `Renderer::draw` themselves.
  `Renderer::draw`, `new` and `with_lighting` keep their signatures, so both still build and draw as before, but to use
  the new object fields or tiles such a game must call, every frame before `draw`:

  ```
  scene.emit_with(&assets, &cam, &opts, &mut instances, &mut extras);
  scene.emit_sprites_with(&assets, &cam, &mut solid, &mut effects, &mut extras);
  renderer.set_extras(&extras);
  renderer.set_tiles(scene.tiles.as_ref())?;
  ```

  The `app` module does this already, so the field and Lamplighter need no change. Rainstrike and the rally now make
  the first three calls and still draw byte-identical pictures; see-through, tinted and tilted objects were tried in
  both and work under their own light shaders. Neither calls `set_tiles`.
- **A custom light shader** given to `Renderer::with_lighting` or `Setup::lighting` must not define functions called
  `tiles_over`, `soft_shadow`, `st_under`, `st_over` or `st_grade`, nor bindings called `tile_map` or `tile_sheet`.

## How stacks are drawn

### See-through and tinted objects

`Object::opacity` runs from 1 (solid, the default) to 0 (not drawn). `Object::tint` multiplies the colour, for solid
objects too. Flat sprites use the alpha of `Sprite::tint` the same way, and their blob shadow fades with them.

- A see-through object is one surface at its opacity. It does not get denser where its own slices overlap, which is what
  blending slice by slice would do.
- It is still lit, shaded and outlined, casts a lighter shadow, is hidden by solid things in front of it and shows solid
  things behind it. It takes the time of day and scene lights for itself, so a see-through lantern still glows at night.
- A frame with nothing see-through runs the old passes at the old cost.

Limits:

- Of two see-through things over one pixel, only the nearer shows. They do not blend with each other.
- A see-through lamp glows but casts no halo.
- Effect particles are not hidden by see-through things.
- A see-through object has no outline where it crosses a solid one.
- A hit flash on a solid object also whitens a see-through thing in front of it.

### Tilted objects

`Object::pitch` and `Object::roll` are in radians; 0 and 0 is upright. Roll is applied first (the top goes toward the
right of the art), then pitch (the top goes toward the front), then `turn`. The pivot is `tilt_at` slices above the base,
so 0 falls over from the foot and half the height tumbles about the middle.

- Each slice is drawn as a slab one slice thick, and the shader finds the nearest painted surface for every pixel. The
  object is solid from every side through a full roll and sorts correctly against upright neighbours.
- What dips under the ground is cut. `scene::tilt_lift(def, pitch, roll, tilt_at, scale)` gives the `alt` that rests the
  tilted object on the ground.
- The shadow is the slabs projected straight down. It grows smoothly from the upright shadow as the object leans.
- Parts, scale, flash, blinking lamps, animation frames, opacity and tint all work on a tilted object.

Limits:

- A tilted object does not sway and is not seen through over a pusher.
- Light uses one height for each slab, so a tilted roof is lit evenly across it.
- An object at exactly 0 pitch and roll is drawn the old way, as flat cards. With any tilt its walls show slightly
  different pixels. To avoid a visible change at the moment a fall starts, keep an object that will fall at a roll of
  `1e-4` from the beginning.
- A resting tilted object's shadow sits a little further from it than an upright object's.

### Animation speed

`Object::speed` is 1 as drawn, 0 frozen, negative backwards. It runs frames, moving parts, bob and blinking lamps; wind
does not follow it. Change it during a run with `Object::set_speed(speed, scene.time)`, which keeps the animation where
it is. Setting the field directly makes it jump.

### Try it

```
cargo run --release --example stacks -- --bench --scene mixed --shot out/mixed.png
cargo run --release --example stacks -- --bench --scene roll-shrine --shot out/roll.png
cargo run --release --example stacks -- --help
```

## The ground

### Tiles

`Scene::tiles` holds a `TileMap`: a grid of tile numbers over the world, drawn from a sheet PNG cut into squares of one
size. Tile 1 is the top left square of the sheet and 0 is an empty cell. Add 4096 for each quarter turn clockwise and
16384 to mirror (mirroring is applied before the turn), so a road corner is drawn once.

- Empty cells, see-through pixels and numbers the sheet does not have show the built-in ground underneath, so a path can
  cross the meadow. Half-transparent pixels blend with it.
- Tiles turn and squash with the camera like the ground, are sampled without filtering, and take the time of day, lights,
  dither, fog and rain. Objects, shadows and outlines sit on top.
- In a level file:

  ```
  "tiles": { "sheet": "assets/tiles/ground.png", "tile": 16, "origin": [240, 160], "rows": [[0, 1], [4099]] }
  ```

  Rows may be ragged. `sheet` is the path from where the game runs.
- The sheet is read through `susuki::files`, so it works in a browser build. A sheet in a game's own folder is packed
  only if it is under `<assets>/tiles/`.
- `TileMap::colour_at` answers what colour a world point is painted, for game logic and tests.

Limits: one layer (a marking on a path is one tile with both painted in), no animated tiles, and the map and the sheet
must each fit the adapter's largest texture.

### Shadows

Shadows already darkened the ground rather than covering it, so markings stayed readable; there is now a GPU test that
proves it. New is `Scene::shadow_edge`, 0 to 3 px, 0 by default: it dithers a shadow's edge with the pattern
`Scene::dither` names. With `Pattern::Fine` or `Coarse` the edge is fixed to the ground as the camera moves; with the
default noise it may shimmer. Thin shadows such as grass break up at 2 or 3.

### Try it

```
cargo run --release --example field -- --bench --scene tiles --shot out/tiles.png
cargo run --release --example field -- --bench --scene tiles --shadow-edge 2 --dither fine --shot out/edge.png
node tools/make-tiles.js          # remakes the demo sheet and levels/tiles.json
```

## The screen

### UI shapes

`Ui::disc`, `ring`, `arc`, `pie`, `line`, `slant` and `slant_bar`, for dials, minimaps, cooldowns and angled bars. Angles
are radians, 0 straight up, clockwise; `ui::TURN` is a whole turn. Edges are hard and on whole pixels. Parts of a circle
side by side share no pixel, so see-through colours show no seam. A round shape costs about one quad per pixel row.

### A HUD at the window's resolution

By default the UI is drawn into the low-res picture and stretched with it. A game that returns `Some(k)` from
`Play::hud_scale(window, picture_scale)` has it drawn over the stretched picture instead, at k screen px per UI px.

- `Ui::size` is then the window size divided by k and covers the whole window, bars beside a letterboxed picture
  included. `UiInput::pointer` is in the same units. `Ui::over` still finds a world position on screen.
- Give a whole number so the font stays crisp: `(window[1] / 360.0).floor().max(1.0)` keeps the UI about 360 px tall.
- `--bench --shot` shows such a HUD as a window `--shot-scale` screen px per picture px would. `--video`, and `--shot` in
  a window, save the picture without it; `--video` prints a note.

### A game's own camera, light and drawing

Two of the four example games have their own `main` because `Play` could not give them what they needed. These hooks
cover the drawing side of that:

- `Play::camera` and `Play::tilt` set the camera every frame. Such a camera is not smoothed or kept inside the world, and
  `--turn` and `--look` do not move it.
- `Setup::lighting` gives a light shader, as `Renderer::with_lighting` takes. `Setup::size` fixes the picture size; in a
  larger window it is letterboxed at a whole-number scale.
- `Play::frame` receives the frame before it is drawn and may add, remove or sort instances and sprites and change
  `Globals`.
- `Play::has_pass` and `Play::pass` draw with the game's own pipelines: at `Stage::Scene` into the engine's colour, info
  and depth before the light, so what is drawn is lit and outlined like an object; at `Stage::Picture` into the finished
  picture. Begin the render pass with `LoadOp::Load` and `StoreOp::Store`.

They do not cover those games' input handling, sound, menus or bench flags, so neither game has been moved onto `Play`.

### Try it

```
cargo run --release --example hooks -- --bench --ui sharp --shot out/hud.png --shot-scale 4
cargo run --release --example hooks -- --bench --scene director --ui sharp
```

## Assets

### A pack of its own on top of the shared one

A game can load `assets/` and then a folder of its own:

```
node tools/export.js --out examples/NAME/assets --over assets examples/NAME/art.html
app::main_with(&["assets", "examples/NAME/assets"], ...)        // app::web_with in the browser
```

- Nothing shared is exported again. Objects of the first pack keep their indices; the game's own come after them.
- An id may be in one pack only. To draw an object in place of a shared one, export it with `--replace ID`; it must bring
  every size of that object.
- `--assets DIR` replaces the last folder only. Naming a folder twice is an error that says so.
- The background colour is the last pack's. All packs together may have 64 blinking lamps; `assets/` uses 15.
- Every pack's `sprites/` folder is loaded, under the same id rules.
- `app::main` and `app::main_in` work as before.

### Packing

A skyline packer, `assets::pack`, replaces the row packers for slices and for flat sprites. Atlas heights at 4096 px wide:

| Asset set | Before | Now |
| --- | --- | --- |
| `assets/` slices | 2521 | 1674 |
| Rainstrike slices | 2700 | 1698 |
| Rally flat sprites | 7292 | 5790 |

The result is within 1 to 3% of the smallest area possible. Packing takes 1 to 2 ms; loading `assets/` takes a few
milliseconds longer than before. A slice atlas taller than 65535 px is an error at load. To see the numbers again:

```
cargo test --release --lib atlas_report -- --ignored --nocapture
```

## New files

| Path | What |
| --- | --- |
| `src/tiles.rs` | The tile layer |
| `src/shaders/slabs.wgsl`, `src/shaders/see_through.wgsl` | Tinted, see-through and tilted objects |
| `examples/stacks.rs` | Pictures of see-through, tinted, tilted and speed-changed objects |
| `examples/hooks.rs` | Demo and self-check of UI shapes, the HUD and the `Play` hooks |
| `tools/make-tiles.js`, `assets/tiles/ground.png`, `levels/tiles.json` | The tile demo |

## Cost

Measured on an RTX 5080 under `--bench`.

- With none of the features in use, the field's GPU passes sum to 0.131 ms a frame, against 0.124 to 0.126 ms measured
  on main while other builds were running: no difference beyond the noise.
- See-through things: about 0.03 ms more in the light pass at 1920 x 1080, plus one draw pass that is not timed.
- Twelve tilted gunships at 1500 x 760: 0.139 ms in the slices pass.
- Tiles: a few microseconds of light pass at 640 x 360.

## How it was checked

On the merged branch:

- 22 pictures of the field, Lamplighter, the city, the sprite and sway tests and Rainstrike, and the rally's 10 stage
  pictures, are byte-identical to the same pictures from main.
- `cargo run --release -- --compare`: 0 pixels off.
- `cargo test --release`: 64 unit tests, 21 save tests and the doc test pass; the 4 normally skipped tests that need a
  GPU or a sound device pass too.
- The fight test (16 PASS), Lamplighter (7 PASS), all 10 rally stages (PASS) and the Rainstrike preview.
- The Lamplighter, Rainstrike and `hooks` example tests.
- `cargo check --release --target wasm32-unknown-unknown --lib`: the browser build compiles.

Each feature was built by one agent and then reviewed by a second, which re-ran the checks, drew the awkward cases
(turned cameras, odd picture sizes, night, fog, rain, scale) and fixed what it found. Among the fixes: see-through lamps
went grey at night; a refused tile map left an empty sheet bound; a thin UI line to a far point overflowed; a slant
leaning left was not the mirror of one leaning right; adjacent pies drew shared pixels twice.

## Not checked

- **Nothing was run in a window.** A game's own camera and tilt in a window, a fixed picture size on a real surface, the
  HUD on a real surface and its pointer mapping, the pixel-size keys with the HUD on, and soft shadow edges and tilting
  in motion were judged from code and still pictures only.
- **Chromium browsers only.** The test page (`node tools/build-lab.js`, then `lab.html`) shows every feature as a live
  scene, and `node tools/test-lab.js` runs it in a hidden Chrome or Edge. In both (version 159, Windows) all 32 scenes
  start and draw without an error, the pointer lands on the exact pixel at 1, 1.5, 2 and 3 device px to the CSS px, and
  no frame pops while the camera turns or things fall. Touch works on a phone-sized page. Safari, Firefox and a real
  phone have not been tried.
- The new object fields and tiles have not been tried in Rainstrike or the rally.
- Flat sprites from a second pack rest on a unit test: no game in the repository has a second sprite folder.
- Very large or very many tilted objects.

## Known rough edges

- `see_through.wgsl` repeats the relief shading and the time-of-day block of `light.wgsl`. Change both together, or make
  them shared functions.
- The see-through draw pass has no entry in `Renderer::pass_times`.
- An upright tinted or see-through object is drawn after the plain ones, so where it passes through a neighbour at equal
  depth a few pixels resolve differently than they would for a plain object.
- Thick UI lines can vary by a pixel in width as they turn.
- `tools/export.js` writes sheets before its last checks, so a failed export can leave new sheets beside an old
  `objects.json`.
- A `main_with` game whose packs have no `sprites/` folder gets no flat sprites.
- Lamplighter still has no browser build.
