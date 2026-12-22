# Susuki, for coding agents

Susuki is a pixel-art game engine in Rust, drawing sprite stacks with WebGPU (`wgpu`). Art, levels and games are code
and text files: there is no editor. Every run can be checked without a window. `README.md` has the details and the
measurements; "Not done yet" there lists the known limits.

## Commands

Run from the repository root. Drawing needs a GPU; `cargo test` does not.

```
cargo test --release                                                    # unit and save tests
cargo run --release --example field -- --bench --scene fight-test       # scripted fight: PASS/FAIL lines, exit code 1 on a failure
cargo run --release --example field -- --bench                          # a stand-in player plays the whole field; prints hits, stops and timings
cargo run --release -- --compare                                        # draws every object and counts pixels that differ from its reference picture
cargo run --release --example field -- --help                           # every flag
cargo run --release --example lamplighter -- --bench                    # a stand-in player wins the quiet game: PASS/FAIL. With --scene late it loses
cargo run --release --example rainstrike -- --bench                     # pictures of its districts and a scripted fight, in out/rainstrike-preview/
cargo run --release --example viraj -- --bench                          # the rally's autopilot drives all ten stages: PASS/FAIL, exit code 1 on a failure
cargo run --release --example stacks -- --bench --scene mixed --shot out/x.png   # see-through, tinted and tilted objects; --help lists the scenes
cargo run --release --example hooks -- --bench --scene director --ui sharp      # UI shapes, the sharp HUD and a game's own camera and drawing: PASS/FAIL
cargo run --release --example field -- --bench --scene tiles --shot out/tiles.png   # the ground tile demo
cargo run --release --example lab -- --bench --scene cutscene                     # a cutscene plays over a scene: PASS/FAIL
cargo test --release --example viraj                                    # a game's own tests; also with lamplighter and rainstrike. The rally's take 90 seconds
```

## See, hear and test a change

**Use `--bench`: it opens no window.** Without it a game opens one on the user's screen and waits for keys.

```
# frame 342 as a PNG, every pixel 2 x 2
cargo run --release --example field -- --bench --size 640x360 --frames 342 --shot out/shot.png --shot-scale 2
# what would be heard, as a WAV
cargo run --release --example field -- --bench --frames 600 --wav out/run.wav
# a clip (needs ffmpeg; lossless and large, about 45 MB a second at this size: shrink it before sharing)
cargo run --release --example field -- --bench --size 322x182 --frames 300 --video out/run.mkv --shot-scale 4
```

- Write pictures and recordings to `out/`, which git ignores, and open the PNG: a change that compiles can still look wrong.
- Frames are 1/60 s. The same flags give the same run, so a frame number from one report can be used in the next.
- These flags belong to the engine's `app` module, which the field and Lamplighter use. Rainstrike and the rally have their
  own `main` and know only what is listed in their READMEs; the rally's `--bench` also takes `--stage N` and `--wav FILE`.
- `--bench` stops after 3000 frames (50 seconds) unless `--frames N` says otherwise, and `--frames` does not stop when
  the game is done. It presses nothing in menus and ignores `Ask::Restart`: test those with unit tests that call
  `Play::ui` with a `UiInput`. For an ending that comes later, add a scene that starts near it.
- `--day T`, `--rain X`, `--fog X`, `--look X,Y`, `--turn DEG` and `--ui NAME` set up what a picture should show.

## Where things are

| Path | What |
| --- | --- |
| `src/` | The engine, a library. `src/lib.rs` lists the modules. It knows no game: game rules do not go here |
| `src/app.rs` | The `Play` trait a game implements, `Setup`, the flags, the window and `--bench` |
| `src/shaders/` | WGSL. `slices` draws objects, `light` does light, ground and shadows |
| `examples/field/` | Starter game: a fight in a windy field. Runs from a fresh clone |
| `examples/lamplighter/` | Starter game without fighting, under 900 lines: walk, light lanterns, a timer, title, pause, won and lost screens, objects of its own |
| `examples/rainstrike/` | Starter game: a brawler in a harbor, with its own camera and ground shader |
| `examples/viraj/` | Starter game: Aegean Rally. Driving physics, rivals, its own light shader. About 240 MB of art and music; README.md says how to clone without it |
| `examples/lab/`, `web/lab.html` | The browser test page and its program: one live scene per engine feature, shown as tabs |
| `examples/stacks.rs`, `examples/hooks.rs` | Not games: demos and self-checks of how stacks are drawn, and of the UI shapes, HUD and `Play` hooks |
| `src/tiles.rs` | The ground's tile layer. `assets/tiles/ground.png` and `levels/tiles.json` are its demo, made by `node tools/make-tiles.js` |
| `src/shaders/slabs.wgsl`, `see_through.wgsl` | Tinted, see-through and tilted objects; appended to `slices` and `light` |
| `levels/field.json` | The field's level: objects, lights, wind, marks, walls |
| `tools/sculpt.js`, `tools/sculptor/` | The sculptor: a local page where a person turns an object and marks a part, an area or empty space, while the agent in the chat beside it writes the versions they choose from. `tools/sculptor/AGENT.md` says how |
| `art/*.html` | Objects drawn as code. `assets/` is made from these: do not edit it by hand |
| `web/` | The site. `web/pkg` and `web/img` are built |

## Start a new game

1. Copy `examples/field` for a game with fighting, or `examples/lamplighter` for anything else, to `examples/NAME`.
   Cargo finds it by itself: `cargo run --release --example NAME`.
2. In its `main.rs` change the title and the scenes in `make`. From the field, also change the name given to
   `SaveStore::new` in `settings.rs`, or the two games share their saved options. From Lamplighter, also change
   the second entry of `PACKS` to your copy's folder.
3. Lamplighter has no saved options, levels from files or browser build: take those from the field when you need them.
   For driving, read `physics.rs` and `track.rs` in `examples/viraj`, but start from Lamplighter: the rally does not use `Play`.
4. Delete what the game does not use. The field's `reel.rs` is only its trailer.
5. Write `Play::auto` and `Play::report` early. They let the game play itself under `--bench` and say PASS or FAIL,
   which is how you find out whether it works.

A game implements `Play`: `update` (one frame with a person at the keys), `auto`, `done`, `report` and `focus` (what
the camera follows) are required; `ui`, `sound`, `paused` and the rest have defaults. Some of the defaults a game may want to replace:

- `camera` and `tilt` set the camera every frame, in a window and under `--bench`. Such a camera is not smoothed or kept inside the
  world, and `--turn` and `--look` do not move it.
- `hud_scale` draws the UI at the window's resolution instead of into the low-res picture, so text stays sharp.
- `frame` changes a frame before it is drawn: add, remove or sort instances and sprites, change `Globals`.
- `sequence`, `direct`, `cue` and `finish_sequence` run a cutscene over the scene: a timed camera, hidden or temporary
  actors that leave the game's state alone, cues, and a handoff back. `docs/cinematics.md` says how.
- `has_pass` and `pass` draw with the game's own pipelines into the engine's colour, info and depth before the light
  (`Stage::Scene`), or into the finished picture (`Stage::Picture`).
- `Setup::lighting` gives a light shader (WGSL like `shaders/default.wgsl`) and `Setup::size` a fixed picture size.

What the window's keys do in a game (`Keys` in `src/app.rs`):

| Key | Reaches the game as |
| --- | --- |
| WASD, arrows, left stick | `mv`, as seen on screen: turn it with `scene::screen_to_world` |
| J, left mouse button | `primary` |
| Space, Shift | `secondary` (Shift held is also `sprint`) |
| F, right mouse button | `skills[2]` |
| Q, E | `skills[0]`, `skills[1]`, only if `Play::fixed_camera` is true. Otherwise they turn the camera |
| R | Starts again. With `fixed_camera` it is `secondary`: offer a restart in a menu, with `Ask::Restart` |
| Esc | `UiInput::back` if `Play::has_menu` is true. Otherwise it quits |
| N, B, P, M, L, O, 0 to 4 | Not the game's: time of day, weather, dither, sound, light, outlines, pixel size |

New objects are drawn in a page like `art/field-objects.html`:

1. For a variation of an object that is there, copy its page into your game's folder
   (`examples/lamplighter/art/lantern-out.html` is one), keep everything from
   `//CORE-START` to `//CORE-END`, and replace what is in `var OBJECTS = [`. Ids must be new. For something new, the
   [sprite-stack-object skill](https://github.com/andthattoo/sprite-stack-object-skill) helps, but is not needed.
2. Export only your own pages into a folder of your own, over the shared pack:
   `node tools/export.js --out examples/NAME/assets --over assets examples/NAME/art.html`
3. Start the game with `app::main_with(&["assets", "examples/NAME/assets"], ...)` instead of `app::main` (and
   `app::web_with` instead of `app::web`). The shared objects keep their indices and the game's own come after them.
   An id may be in one pack only; to draw your object in place of a shared one, export it with `--replace ID`.
   `--assets DIR` replaces the last folder only. (`app::main_in` with one folder still works: then the exporter must be
   given every page the game uses, because it rewrites `objects.json` with only the pages it is given.)

A lamp in the art (`emissive`) always glows. One that can be put out needs a second object without it: change `Object::def`.

## Make objects with the sculptor

The sculptor is a local page for making and changing sprite-stack objects together with a person. They look at the object,
turn and tilt it, and mark what should change. They say what they want in their chat with you. You write the code that draws
it. There are no painting tools and the page has no prompt box: everything is asked for in the chat.

### Start it

```
node tools/sculpt.js            # serves http://127.0.0.1:8090 until stopped: run it in the background
```

Ask the person to open that address beside the chat: in an app with a browser pane, open it there; otherwise any browser
window. `--port N` serves on another port; give the same `--port N` to the commands below. It listens on this machine only.

### The loop

Do these four steps for every request, in the repository root.

1. **Read what is open and selected.** `node tools/sculpt.js --state` prints JSON. Read it every time, even when you
   think you know: the selection is how the person points, and it changes between messages.

   | Field | Means |
   | --- | --- |
   | `page` | `"open"`, or a sentence saying the page is not open: ask the person to open it |
   | `id` | the open object. Missing: nothing is open, and what you make is a new object |
   | `screen` | `start`, `object`, `versions` (they are choosing; `choosing` lists what is on offer) or `changes` |
   | `object` | size `[w, h, count]`, the box the voxels fill, and each named part with its box |
   | `changes` | every change so far, oldest first: the sentence and the code that did it. The code says where everything is |
   | `selection` | present when something is marked: `kind` is `part`, `area` or `new` (empty space) |
   | `where` | the box round what may change: `from` and `to` corners, and `part` for a part |
   | `slices` | the voxels in and round the selection as text, a block per slice, with the colour of each character |
   | `rev` | a number that goes up whenever the object, selection or screen changes |

2. **Write the versions** to a file, by habit `out/sculpt/push.json` (git ignores `out/`):

   ```json
   { "prompt": "make the roof red clay tiles",
     "takes": [ { "note": "Red clay tiles in rows", "code": "S.part(\"roof\"); S.box(...);" },
                { "note": "Darker, weathered tiles", "code": "..." } ] }
   ```

   | Field | Means |
   | --- | --- |
   | `prompt` | what the person asked, in their words. It becomes the line in the object's list of changes |
   | `takes` | 1 to 4 versions; give 3 unless asked otherwise, and make them really different |
   | `takes[].code` | JavaScript that draws voxels through `S`. `tools/sculptor/AGENT.md` lists every call, the axes and how to make it look right: read it before the first take |
   | `takes[].note` | a few words shown under the version |
   | `takes[].size` | `[w, h, count]`, each 8 to 96: needed in every take of a new object, ignored otherwise |
   | `new` | `true` makes a new object although another is open |
   | `part`, `grow` | change this named part instead of what is selected, and the empty space within `grow` voxels of it (3 unless given, at most 8) |
   | `for` | the `rev` you read: the push is refused if anything changed since |

3. **Look before you show.** `node tools/sculpt.js --preview out/sculpt/push.json` runs each take on the open object,
   inside the selection, and prints how many voxels changed or why it failed. It writes `out/sculpt/preview/take1.png`,
   `take2.png`... : each version from four sides. Open the pictures. Fix what is wrong and preview again. `--preview` with no
   file writes `out/sculpt/preview/now.png`: the object as it is, with the selection lit and the rest dimmed.
4. **Show them.** `node tools/sculpt.js --push out/sculpt/push.json` puts the versions in the page, where they turn. The
   person keeps one, or cancels. Nothing is saved until they keep one, so say "the versions are in the page", not "done".
   After they keep one, `--state` shows it as the last of `changes`.

### What a selection allows

Only voxels inside the selection change, whatever the code does: the page enforces it, and `--preview` does the same.

| The person | `selection.kind` | Your code can |
| --- | --- | --- |
| selected nothing | none | change anything |
| clicked a part (Part) | `part` | change that part, and empty space within 3 voxels of it |
| painted over the object (Area) | `area` | change what was painted and a little round it. A brush reaches only the sides they could see |
| marked a box on a plane (Space) | `new` | fill the empty voxels of that box. What is already filled does not change: build in the space, touching what is next to it |

- "Make it bigger" needs room: a part can grow only into its margin, so use `"part"` with `"grow"` up to 8, or ask them
  to mark space.
- If they painted some of a part and plainly mean all of it, push with `"part"` and tell them you did.
- If "it" could be two things, say which you took it to be.
- A change runs on the object as it is. Change what was asked and leave the rest: do not redraw the object.
- Keep a part's name when you rebuild it (`S.part("roof")` before drawing), and name new parts: an unnamed voxel
  cannot be picked with Part.

### Objects, files and games

- An object is its list of changes, replayed in order. The person can take any line out and put it back in the page's
  list of changes; the first line cannot be removed.
- Kept objects are saved as `art/sculpts/ID.json`. Do not edit these by hand while the page has the object open.
- An object from `art/*.html` can be opened in the page ("open one from art/") and changed. It comes without named parts,
  so Part does nothing on it until a change names some. Objects with frames, moving parts or a bob cannot be opened.
- "Export to art/" in the page writes `art/sculpts/ID.html`, an art page like the others, with the empty room round the
  object cut away. To use it in a game:
  `node tools/export.js --out examples/NAME/assets --over assets art/sculpts/ID.html`, then as "Start a new game" says.
- Voxels are solid colours. Glass is painted to look like glass; see-through comes from `Object::opacity` in the game.
  A lamp colour (`S.glow`) glows in the engine.
- The preview pictures use the engine's camera angle, not the tilt the person has in the page.
- `node tools/test-sculpt.js` checks the object model and the export without a browser. Run it after changing
  `tools/sculpt.js` or `tools/sculptor/`. After changing those, the server must be started again and the page reloaded.

## Rules and traps

- The world is in px, x right and y down the screen; `alt` is height above the ground. One art px is one picture px: do not scale art to
  make it bigger, ask for another size with `Assets::sized`.
- The field's fight steps at a fixed 120 Hz, whatever the frame rate. Time anything that matters in ticks or seconds, not frames.
- After moving an object that is `Motion::Still`, call `Scene::regrid`, or it vanishes at the edge of the picture.
- `Scene::share_scenery = true` draws repeated still scenery (grass, trees) several times faster: store those objects first in
  `Scene::objects`. Sharing ends at the first object in view that moves, has frames, moving parts or a bob, is scaled, raised
  or flashing, or has its own `sway` or `solid`; it and everything stored after it are drawn the ordinary way, so a player stored
  first switches it off. `--bench` prints where it ended. Shared slices are not in `Frame::instances`.
- Only the 16 lights nearest the camera shine, and only as much as it is dark: their `strength` is
  multiplied by the sky's `dark`, 0 at noon, 0.35 at sunset, 1 at night. For a full light at dusk use `1.0 / dark`.
  Most of a light falls in the inner half of its `radius`.
- `Scene::dither` chooses how light, lamp glow and fog fade on the ground: `Pattern::Noise` (the default), `Fine` or `Coarse`,
  and the number of `steps` in a light (6; 4 shows the pattern more). Try it with `--dither fine --light-steps 4`.
- Build objects with `Object { def, pos, ..Object::default() }`: `Object` gains fields over time.
- `Object::opacity` (1 solid) and `Object::tint` make a see-through or coloured object, and the alpha of `Sprite::tint` does it
  for a character. A see-through object is one surface: it does not get denser where its slices overlap. Of two see-through
  things over one pixel only the nearer shows, and a see-through lamp glows but casts no halo.
- `Object::pitch` and `roll` (radians) tilt an object about a point `tilt_at` slices above its base: roll first (top toward the
  right of the art), then pitch (top toward the front), then `turn`. What dips under the ground is cut: add
  `scene::tilt_lift(def, pitch, roll, tilt_at, scale)` to `alt` to rest it on the ground. A tilted object does not sway. Its walls
  look slightly different from an upright one's, so keep an object that will fall at a roll of 1e-4 from the start.
- `Object::speed` (1 as drawn, 0 frozen, negative backwards) runs its frames, moving parts, bob and blinking lamps. Change it
  mid-run with `Object::set_speed(speed, scene.time)`, or the animation jumps.
- A game with its own `main` gets none of the three above, nor tiles, until it calls `Scene::emit_with`,
  `Scene::emit_sprites_with`, `Renderer::set_extras` and `Renderer::set_tiles` every frame. `app` does. Rainstrike and the
  rally make the first three calls (the rally has only sprites); neither calls `set_tiles`.
- Paint ground with `Scene::tiles`: a `TileMap` over a sheet PNG cut into squares. Tile 1 is top left, 0 is an empty cell,
  +4096 per quarter turn clockwise, +16384 mirrored. Empty cells and see-through pixels show the built-in ground. One layer only.
  In a level file: `"tiles": { "sheet": "assets/tiles/ground.png", "tile": 16, "origin": [240, 160], "rows": [[0, 1], [4099]] }`.
  A sheet in a game's own folder is packed for the browser only under `<assets>/tiles/`.
- Shadows darken what is painted on the ground and never cover it. `Scene::shadow_edge` (0 to 3 px, 0 by default) dithers a
  shadow's edge with `Scene::dither`'s pattern; thin shadows such as grass break up at 2 or 3. Try `--shadow-edge 2`.
- `Ui::disc`, `ring`, `arc`, `pie`, `line`, `slant` and `slant_bar`: angles are radians, 0 straight up, clockwise.
- With `Play::hud_scale` returning `Some(k)`, `Ui::size` is the window size divided by k: give a whole number, such as
  `(window[1] / 360.0).floor().max(1.0)`. `--bench --shot` shows such a HUD; `--video` and a window's `--shot` leave it out.
- Where a slice sits in the atlas changes whenever the assets do: never store atlas coordinates.
- Starting again keeps the old scene's time of day, weather and dither. If they are part of the game, set `Scene::day` every
  frame in `update` and leave `day_secs` at 0.
- Trees hide what stands up to about 190 px behind them at the field's tilt. Keep what must be seen clear, and add the player to
  `Scene::pushers` every frame: what covers a pusher turns see-through.
- `ui::Menu` is in the middle of the picture, over the player. Move `Play::focus` away if the player should be seen.
- Music can be Ogg Vorbis, MP3, FLAC or WAV. Opus does not play, even in a file called `.ogg`.
- Browser builds have no files: read through `susuki::files`, not `std::fs`. Assets, levels and music are packed in.
- `tools/` is Node without packages.

## Browser build

```
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version VERSION    # the wasm-bindgen version in Cargo.lock
node tools/build-web.js                             # builds the games into web/; add a new one to the list in this file
node tools/serve-web.js                             # then open http://localhost:8080
node tools/build-lab.js                             # the test page: then open http://localhost:8080/lab.html
node tools/test-lab.js                              # runs the test page in a hidden Chrome: PASS/FAIL, exit code 1 on a failure
node tools/sculpt.js                                # the sculptor: then open http://127.0.0.1:8090 beside the chat
node tools/sculpt.js --state                        # what is open and selected in the page. "Make objects with the sculptor" above has the rest
node tools/test-sculpt.js                           # the sculptor's object model and export, no browser: PASS/FAIL
```

`web/lab.html` is the browser test page: a tab for every engine feature, each a small live scene of `examples/lab` with a
list of what to look for. "Run every scene" opens them all and notes which start, draw and stay free of errors; a person
ticks the rest. After a change to drawing, the UI or `app`, build it and run `node tools/test-lab.js`: it opens no window, runs
every scene, moves a real pointer over the pointer scene and watches for frames that pop while the camera turns and things
fall. `--browser edge`, `--dpr 2` and `--phone` (a phone-sized page with touch) run it another way. A new feature gets a scene in
`examples/lab/main.rs` and a tab in the `TABS` list of `web/lab.html`. Link to one scene with `lab.html#tiles/1`.

## Before you finish

Run `cargo test --release` and the fight test, and the `--bench` of the game you changed. After a change to drawing also run `--compare`, which should report 0
pixels off, the `stacks` and `hooks` examples, and look at a picture. Say what you could not check: how a game feels and sounds needs a person.
